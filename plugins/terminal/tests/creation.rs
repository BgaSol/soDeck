//! Exercise the actual plugin process against a deterministic core RPC peer.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};
struct Plugin {
    child: Child,
    input: ChildStdin,
    frames: Receiver<Value>,
}
impl Plugin {
    fn new() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sodeck-terminal"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, frames) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else {
                    break;
                };
                if tx.send(serde_json::from_str(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut plugin = Self {
            child,
            input,
            frames,
        };
        plugin.request(
            "init",
            "initialize",
            json!({"coreApiVersion":sodeck_plugin_client::API_VERSION,"coreVersion":"2.0.0","dataDirectory":".","settings":[],"locale":{"preference":"zh-CN","language":"zh-CN","revision":"1"}}),
        );
        let initialized = plugin.next();
        assert_eq!(
            initialized["result"]["apiVersion"],
            sodeck_plugin_client::API_VERSION
        );
        assert_eq!(
            initialized["result"]["commandHandlers"],
            json!(["terminal.open.v1"])
        );
        plugin
    }
    fn start(&mut self, id: &str, view: &str, cols: u32, rows: u32) {
        let mut p = mount(view, Value::Null);
        p["data"] = json!({"action":"startTerminal","cols":cols,"rows":rows});
        self.request(id, "ui.event", p);
    }
    fn create(&mut self, view: &str) {
        self.request("create", "ui.createView", mount(view, config()));
        assert_eq!(
            self.next()["result"]["data"]["startup"]["state"],
            "waitingSize"
        );
    }
    fn send(&mut self, frame: Value) {
        writeln!(self.input, "{frame}").unwrap();
        self.input.flush().unwrap();
    }
    fn request(&mut self, id: &str, method: &str, params: Value) {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
    }
    fn reply(&mut self, request: &Value, value: Value) {
        self.send(json!({"jsonrpc":"2.0","id":request["id"],"result":value}));
    }
    fn next(&self) -> Value {
        self.frames
            .recv_timeout(Duration::from_secs(3))
            .expect("plugin response")
    }
}
impl Drop for Plugin {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn config() -> Value {
    json!({"version":1,"title":"container shell","launch":{"kind":"command","command":"container exec --interactive shell"},"directoryIntegration":"off"})
}
#[test]
fn shell_probes_use_plain_task_ids_and_increasing_sequences() {
    let mut p = Plugin::new();
    p.request(
        "create",
        "ui.createView",
        mount("probe", json!({"directoryIntegration":"manual"})),
    );
    let settings = p.next();
    assert_eq!(settings["method"], "settings.get");
    p.reply(&settings, json!({"values":{"readingMode":"auto"}}));
    for (sequence, task, output, exit) in [
        ("1", "posix-task", "", 1),
        (
            "2",
            "windows-task",
            "SODECK-POWERSHELL:C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\n",
            0,
        ),
    ] {
        let start = p.next();
        assert_eq!(start["method"], "session.exec.start");
        assert_eq!(start["params"]["sequence"], sequence);
        p.reply(&start, json!({"taskId":task,"state":"running"}));
        let poll = p.next();
        assert_eq!(poll["method"], "session.exec.poll");
        assert_eq!(poll["params"]["taskId"], task);
        p.reply(&poll, json!({"state":"completed","outputComplete":true,"exitCode":exit,"exitSignal":null,"error":null,"remoteExitConfirmed":true,"execSent":true,"elapsedMs":1,"outputLimitExceeded":false,"stdout":{"dataBase64":sodeck_plugin_client::encoding::base64(output.as_bytes()),"nextOffset":output.len().to_string()},"stderr":{"dataBase64":"","nextOffset":"0"}}));
        let release = p.next();
        assert_eq!(release["method"], "session.exec.release");
        assert_eq!(release["params"]["taskId"], task);
        p.reply(&release, json!({"released":true}));
    }
    assert_eq!(
        p.next()["result"]["data"]["startup"]["state"],
        "waitingSize"
    );
    p.start("start", "probe", 61, 27);
    let open = p.next();
    assert_eq!(open["method"], "terminal.open");
    assert!(open["params"]["command"]
        .as_str()
        .unwrap()
        .contains("-EncodedCommand"));
    p.reply(&open, json!({"id":"pty"}));
    assert_eq!(p.next()["result"]["data"]["integration"]["mode"], "manual");
}
#[test]
fn commands_register_pages_and_reopen_preserves_ticket_across_lost_receipts() {
    let mut plugin = Plugin::new();
    let context = json!({"workspaceId":"w","serverId":"s","connectionId":"c","generation":1});
    plugin.request("command","commands.handle",json!({"commandId":"command-1","context":context,"name":"terminal.open.v1","payload":config()}));
    let open = plugin.next();
    assert_eq!(open["method"], "ui.openView");
    assert_eq!(open["params"]["commandId"], "command-1");
    assert_eq!(open["params"]["requestId"], "open:command-1");
    assert_eq!(open["params"]["params"], config());
    plugin.reply(&open, json!({"viewId":"page"}));
    assert_eq!(plugin.next()["result"]["viewId"], "page");
    plugin.request("rejected","commands.handle",json!({"commandId":"command-2","context":context,"name":"terminal.open.v1","payload":config()}));
    let rejected = plugin.next();
    plugin.send(json!({"jsonrpc":"2.0","id":rejected["id"],"error":{"code":-32000,"message":"目标正在交接","data":{"code":"targetBusy"}}}));
    let rejected = plugin.next();
    assert_eq!(rejected["error"]["data"]["code"], "targetBusy");
    assert_eq!(rejected["error"]["message"], "目标正在交接");
    let event = json!({"viewId":"source","context":context,"data":{"action":"createTerminal","requestId":"intent-1","params":config()}});
    plugin.request("reopen", "ui.event", event.clone());
    let submit = plugin.next();
    assert_eq!(submit["method"], "commands.submit");
    assert_eq!(submit["params"]["sourceViewId"], "source");
    plugin
        .send(json!({"jsonrpc":"2.0","id":submit["id"],"error":{"code":-32003,"message":"lost"}}));
    assert_eq!(plugin.next()["result"]["data"]["status"], "pending");
    plugin.request(
        "check",
        "ui.event",
        json!({"viewId":"source","context":context,"data":{"action":"terminalCommandStatus"}}),
    );
    let get = plugin.next();
    assert_eq!(get["method"], "commands.get");
    assert_eq!(get["params"]["requestId"], "intent-1");
    plugin.reply(&get, json!({"status":"completed","viewId":"next"}));
    assert_eq!(plugin.next()["result"]["data"]["viewId"], "next");
    plugin.request("same", "ui.event", event);
    assert_eq!(plugin.next()["result"]["data"]["viewId"], "next");
    assert!(plugin
        .frames
        .recv_timeout(Duration::from_millis(100))
        .is_err());
}
fn mount(view: &str, params: Value) -> Value {
    json!({"viewId":view,"params":params,"context":{"workspaceId":"w","serverId":"s","connectionId":"c","generation":1}})
}

#[test]
fn a_mismatched_core_api_is_rejected_without_creating_a_pty() {
    let mut plugin = Plugin::new();
    plugin.request(
        "legacy",
        "initialize",
        json!({"coreApiVersion":"1.0","coreVersion":"1.12.0","dataDirectory":".","settings":[]}),
    );
    let response = plugin.next();
    assert!(response["error"].to_string().contains("API"));
    assert!(plugin
        .frames
        .recv_timeout(Duration::from_millis(100))
        .is_err());
}

#[test]
fn action_and_reopen_create_pages_before_pty_and_preserve_config() {
    let mut p = Plugin::new();
    let context = mount("v", Value::Null)["context"].clone();
    p.request(
        "action",
        "commands.handle",
        json!({"context":context,"commandId":"r","name":"terminal.open.v1","payload":config()}),
    );
    let open = p.next();
    assert_eq!(open["method"], "ui.openView");
    assert_eq!(open["params"]["params"], config());
    assert_eq!(open["params"]["expectedContext"], context);
    p.reply(&open, json!({"viewId":"v"}));
    assert_eq!(p.next()["result"]["viewId"], "v");
    p.request("uncreated", "ui.getView", mount("v", config()));
    assert!(p.next().get("error").is_some());
    assert!(p.frames.recv_timeout(Duration::from_millis(100)).is_err());
    p.create("v");
    p.start("start", "v", 60, 26);
    let launch = p.next();
    assert_eq!(launch["method"], "terminal.open");
    assert_eq!(launch["params"]["command"], config()["launch"]["command"]);
    p.reply(&launch, json!({"id":"pty"}));
    let mounted = p.next();
    assert_eq!(mounted["result"]["data"]["createParams"], config());
    assert_eq!(mounted["result"]["data"]["integration"]["mode"], "off");
    p.request(
        "remount",
        "ui.getView",
        mount("v", json!({"launch":{"kind":"invalid"}})),
    );
    assert_eq!(p.next()["result"]["data"]["streamId"], "pty");
    p.request("reopen","ui.event",json!({"viewId":"v","context":context,"data":{"action":"createTerminal","requestId":"r2","params":config()}}));
    let reopen = p.next();
    assert_eq!(reopen["method"], "commands.submit");
    assert_eq!(reopen["params"]["payload"], config());
    p.reply(&reopen, json!({"status":"completed","viewId":"v2"}));
    assert_eq!(p.next()["result"]["data"]["viewId"], "v2");
}
#[test]
fn concurrent_starts_share_one_resource_and_reads_do_not_start() {
    let mut p = Plugin::new();
    p.create("one");
    p.request("read", "ui.getView", mount("one", Value::Null));
    assert_eq!(
        p.next()["result"]["data"]["startup"]["state"],
        "waitingSize"
    );
    p.start("first", "one", 61, 27);
    let open = p.next();
    assert_eq!(open["params"]["cols"], 61);
    assert_eq!(open["params"]["rows"], 27);
    p.start("same", "one", 120, 40);
    assert_eq!(p.next()["result"]["data"]["startup"]["state"], "opening");
    p.request("candidate", "ui.getView", mount("one", Value::Null));
    assert_eq!(p.next()["result"]["data"]["startup"]["confirm"], false);
    p.create("two");
    p.start("second", "two", 100, 30);
    let second = p.next();
    assert_eq!(second["params"]["viewId"], "two");
    p.reply(&second, json!({"id":"pty-two"}));
    assert_eq!(p.next()["id"], "second");
    p.reply(&open, json!({"id":"pty-one"}));
    let opened = p.next()["result"]["data"].clone();
    assert_eq!(opened["streamId"], "pty-one");
    assert_eq!(opened["initialSize"], json!({"cols":61,"rows":27}));
    p.start("repeat", "one", 80, 24);
    assert_eq!(p.next()["result"]["data"], opened);
    assert!(p.frames.recv_timeout(Duration::from_millis(100)).is_err());
}
#[test]
fn disposal_closes_late_resource_and_confirmed_failure_is_cached() {
    let mut p = Plugin::new();
    p.create("closing");
    p.start("start", "closing", 60, 26);
    let launch = p.next();
    p.request("dispose", "ui.disposeView", json!({"viewId":"closing"}));
    assert_eq!(p.next()["id"], "dispose");
    p.reply(&launch, json!({"id":"late-pty"}));
    let close = p.next();
    assert_eq!(close["method"], "terminal.close");
    assert_eq!(close["params"]["id"], "late-pty");
    p.reply(&close, json!({}));
    assert!(p.next().get("error").is_some());
    p.create("failed");
    p.start("failure", "failed", 60, 26);
    let launch = p.next();
    p.send(
        json!({"jsonrpc":"2.0","id":launch["id"],"error":{"code":-32000,"message":"PTY failure"}}),
    );
    assert_eq!(p.next()["result"]["data"]["startup"]["state"], "failed");
    p.start("repeat", "failed", 60, 26);
    assert_eq!(p.next()["result"]["data"]["startup"]["state"], "failed");
    assert!(p.frames.recv_timeout(Duration::from_millis(100)).is_err());
}
#[test]
fn unknown_start_confirmation_preserves_exact_request_and_read_is_pure() {
    let mut p = Plugin::new();
    p.create("one");
    p.start("first", "one", 61, 27);
    let first = p.next();
    p.send(json!({"jsonrpc":"2.0","id":first["id"],"error":{"code":-32003,"message":"lost","data":{"dispatch":"unknown"}}}));
    assert_eq!(p.next()["result"]["data"]["startup"]["confirm"], true);
    p.request("read", "ui.getView", mount("one", Value::Null));
    assert_eq!(p.next()["result"]["data"]["startup"]["state"], "opening");
    p.start("confirm", "one", 120, 40);
    let confirm = p.next();
    assert_eq!(confirm["params"], first["params"]);
    p.reply(&confirm, json!({"id":"original-pty"}));
    assert_eq!(p.next()["result"]["data"]["streamId"], "original-pty");
}
#[test]
fn invalid_dimensions_and_stale_context_never_start() {
    let mut p = Plugin::new();
    p.create("one");
    for (cols, rows) in [(1, 24), (80, 0), (1001, 24), (80, 501)] {
        p.start("bad", "one", cols, rows);
        assert!(p.next().get("error").is_some());
    }
    let mut stale = mount("one", Value::Null);
    stale["context"]["generation"] = json!(2);
    stale["data"] = json!({"action":"startTerminal","cols":80,"rows":24});
    p.request("stale", "ui.event", stale);
    assert!(p.next().get("error").is_some());
    assert!(p.frames.recv_timeout(Duration::from_millis(100)).is_err());
}
#[test]
fn explicit_off_opens_a_plain_shell_when_reading_integration_is_manual() {
    let mut p = Plugin::new();
    p.request(
        "invalid",
        "ui.createView",
        mount("invalid", json!({"launch":{"kind":"command","command":""}})),
    );
    assert!(p.next().get("error").is_some());
    p.request(
        "host",
        "ui.createView",
        mount("host", json!({"directoryIntegration":"off"})),
    );
    let settings = p.next();
    assert_eq!(settings["method"], "settings.get");
    p.reply(&settings, json!({"values":{"readingMode":"manual"}}));
    assert_eq!(
        p.next()["result"]["data"]["startup"]["state"],
        "waitingSize"
    );
    p.start("start", "host", 80, 24);
    let launch = p.next();
    assert_eq!(launch["method"], "terminal.open");
    assert!(launch["params"].get("command").is_none());
    p.reply(&launch, json!({"id":"host-pty"}));
    assert_eq!(p.next()["result"]["data"]["integration"]["mode"], "off");
}

#[test]
fn locale_callback_changes_new_validation_without_recreating_existing_pages() {
    let mut p = Plugin::new();
    p.create("existing");
    p.request(
        "locale",
        "locale.changed",
        json!({"preference":"en","language":"en","revision":"2"}),
    );
    assert_eq!(p.next()["id"], "locale");
    p.request(
        "invalid-en",
        "ui.createView",
        mount("invalid-en", json!({"title":1})),
    );
    assert_eq!(
        p.next()["error"]["message"],
        "The terminal title must be a string."
    );
    p.request("read", "ui.getView", mount("existing", config()));
    let result = p.next();
    assert_eq!(result["result"]["data"]["startup"]["state"], "waitingSize");
    assert_eq!(result["result"]["metadata"]["title"], "container shell");
    assert!(result["result"]["metadata"]["titleMessage"].is_null());
    let mut generated = config();
    generated.as_object_mut().unwrap().remove("title");
    p.request("generated", "ui.createView", mount("generated", generated));
    assert_eq!(
        p.next()["result"]["metadata"]["titleMessage"]["key"],
        "titles.terminal"
    );
}
