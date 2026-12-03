#![cfg(feature = "test-fixtures")]
#[path = "support/write_failure.rs"]
mod write_failure;
use serde_json::json;
use sodeck::{
    model::{LogFilter, PluginStatus},
    AppCore, TARGET,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
struct Fixture {
    root: PathBuf,
    plugin: PathBuf,
}
impl Fixture {
    fn new(mode: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "sodeck-test-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let plugin = root.join("external plugin");
        fs::create_dir_all(&plugin).unwrap();
        let binary = format!("fixture{}", std::env::consts::EXE_SUFFIX);
        fs::copy(env!("CARGO_BIN_EXE_plugin-fixture"), plugin.join(&binary)).unwrap();
        fs::write(plugin.join("plugin.json"),json!({"id":"test.fixture","name":"Fixture","version":"0.1.0","apiVersion":"2.2","target":TARGET,"entry":binary}).to_string()).unwrap();
        fs::write(plugin.join("mode"), mode).unwrap();
        Self { root, plugin }
    }
    fn open(&self) -> std::sync::Arc<AppCore> {
        AppCore::open(self.root.join("data"), "test".into()).unwrap()
    }
    fn set_manifest_field(&self, key: &str, value: &str) {
        let path = self.plugin.join("plugin.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest[key] = json!(value);
        fs::write(path, manifest.to_string()).unwrap();
    }
    fn pid(&self, file: &str) -> u32 {
        fs::read_to_string(self.root.join("data/plugin-data/test.fixture").join(file))
            .unwrap()
            .parse()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn wait_for(mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !check() {
        assert!(Instant::now() < deadline, "condition timed out");
        thread::sleep(Duration::from_millis(20));
    }
}
#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == 259
    }
}
#[cfg(unix)]
fn alive(pid: u32) -> bool {
    if cfg!(target_os = "linux")
        && fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
            s.rsplit_once(')')
                .is_some_and(|(_, s)| s.trim_start().starts_with('Z'))
        })
    {
        return false;
    }
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[test]
fn load_stop_reload_and_persist() {
    let f = Fixture::new("");
    let core = f.open();
    let first = core.load(&f.plugin).unwrap();
    let initialization: serde_json::Value = serde_json::from_slice(
        &fs::read(f.root.join("data/plugin-data/test.fixture/initialize.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(initialization["coreVersion"], "test");
    assert_eq!(initialization["coreApiVersion"], sodeck::API_VERSION);
    assert!(
        initialization.get("locale").is_none(),
        "API2.2 keeps its strict initialization envelope"
    );
    assert!(initialization.get("capabilities").is_none());
    wait_for(|| !core.messages().is_empty());
    assert_eq!(
        core.messages().len(),
        1,
        "error log must not create a message"
    );
    let msg = core.messages()[0].clone();
    assert_eq!(msg.plugin_id.as_deref(), Some("test.fixture"));
    assert_eq!(msg.instance_id, first.instance_id);
    assert!(core.load(&f.plugin).is_err());
    let pid = f.pid("pid");
    core.unload("test.fixture").unwrap();
    assert!(!alive(pid));
    assert!(core
        .logs(&LogFilter::default())
        .iter()
        .any(|l| l.message == "fixture stopping"));
    let second = core.load(&f.plugin).unwrap();
    assert_ne!(first.instance_id, second.instance_id);
    wait_for(|| core.messages()[0].count == 2);
    core.unload("test.fixture").unwrap();
    core.mark_read(None).unwrap();
    core.set_theme("dark").unwrap();
    core.shutdown().unwrap();
    drop(core);
    let reopened = f.open();
    assert_eq!(
        reopened.snapshot().plugins[0].status,
        PluginStatus::Unloaded
    );
    assert!(reopened.messages()[0].read);
    assert_eq!(reopened.snapshot().preferences.theme, "dark");
    reopened.forget("test.fixture").unwrap();
    assert!(f.plugin.exists());
    assert!(!reopened.messages().is_empty());
}
#[test]
fn runtime_failures_localize_at_source_and_preserve_earlier_messages() {
    for kind in ["startup", "init-error", "api-mismatch"] {
        let f = Fixture::new(if kind == "init-error" { kind } else { "" });
        if kind == "startup" {
            let binary = format!("fixture{}", std::env::consts::EXE_SUFFIX);
            let path = f.plugin.join(binary);
            fs::write(&path, b"not a native executable").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                // macOS may run an executable text file through a shell; deny execution instead.
                fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
            }
        } else if kind == "api-mismatch" {
            f.set_manifest_field("apiVersion", "2.3");
        }
        let core = f.open();
        core.set_language("en").unwrap();
        let english = core.load(&f.plugin).unwrap_err();
        let (en, zh) = match kind {
            "startup" => ("Unable to start the plugin program: ", "无法启动插件程序："),
            "init-error" => ("Plugin initialization failed: ", "插件初始化失败："),
            _ => (
                "The plugin initialization response API version does not match.",
                "插件初始化响应的 API 版本不匹配",
            ),
        };
        assert!(english.starts_with(en), "{kind}: {english}");
        if kind == "init-error" {
            assert!(english.contains("fixture init failure"));
        }
        let first = core
            .messages()
            .into_iter()
            .find(|message| message.plugin_id.as_deref() == Some("test.fixture"))
            .unwrap();
        assert_eq!(first.body, english);
        assert!(core.snapshot().plugins[0].cleanup_complete);
        if kind != "startup" {
            assert!(!alive(f.pid("pid")));
        }
        core.set_language("zh-CN").unwrap();
        assert_eq!(
            core.messages()
                .iter()
                .find(|message| message.id == first.id)
                .unwrap()
                .body,
            english
        );
        assert!(core
            .logs(&LogFilter::default())
            .iter()
            .any(|log| log.message == english));
        f.set_manifest_field("id", "test.second");
        let chinese = core.load(&f.plugin).unwrap_err();
        assert!(chinese.starts_with(zh), "{kind}: {chinese}");
        if kind == "init-error" {
            assert!(chinese.contains("fixture init failure"));
        }
        assert_eq!(
            core.messages()
                .iter()
                .find(|message| message.id == first.id)
                .unwrap()
                .body,
            english
        );
        assert_eq!(
            core.messages()
                .iter()
                .find(|message| message.plugin_id.as_deref() == Some("test.second"))
                .unwrap()
                .body,
            chinese
        );
        assert!(core
            .snapshot()
            .plugins
            .iter()
            .all(|plugin| plugin.cleanup_complete));
        core.shutdown().unwrap();
    }
}
#[test]
fn invalid_manifest_and_api_are_rejected_without_starting() {
    let f = Fixture::new("");
    let core = f.open();
    let path = f.plugin.join("plugin.json");
    let original = fs::read(&path).unwrap();
    for (key, value) in [
        ("apiVersion", "2"),
        ("target", "wrong"),
        ("entry", "../escape"),
        ("version", "01.2.3"),
        ("version", "1.2"),
        ("version", "1.2.3-"),
        ("version", "1.2.3-01"),
        ("version", "1.2.3-a b"),
    ] {
        f.set_manifest_field(key, value);
        assert!(core.add_plugin(&f.plugin).is_err(), "{key}={value}");
        assert!(core.load(&f.plugin).is_err(), "{key}={value}");
        assert!(core.snapshot().plugins.is_empty(), "{key}={value}");
        assert!(
            !f.root.join("data/plugin-data/test.fixture/pid").exists(),
            "{key}={value}"
        );
        fs::write(&path, &original).unwrap();
    }
    core.shutdown().unwrap();
}

#[test]
fn manifest_failures_use_the_saved_language_and_preserve_the_source_manifest() {
    let fixture = Fixture::new("");
    let core = fixture.open();
    let path = fixture.plugin.join("plugin.json");
    for (field, value, english, chinese) in [
        (
            "target",
            "wrong",
            "The plugin targets wrong",
            "插件适用 wrong",
        ),
        (
            "version",
            "01.2.3",
            "The plugin version must",
            "插件版本应为",
        ),
        (
            "entry",
            "../escape",
            "The plugin entry must",
            "插件入口必须",
        ),
    ] {
        fixture.set_manifest_field(field, value);
        let original = fs::read(&path).unwrap();
        core.set_language("en").unwrap();
        let error = core.add_plugin(&fixture.plugin).unwrap_err();
        assert!(error.starts_with(english), "{error}");
        core.set_language("zh-CN").unwrap();
        let translated = core.load(&fixture.plugin).unwrap_err();
        assert!(translated.starts_with(chinese), "{translated}");
        assert!(
            error.starts_with(english),
            "Already produced errors stay unchanged"
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(core.snapshot().plugins.is_empty());
        // Restore the valid original fields before testing the next failure.
        fixture.set_manifest_field("target", TARGET);
        fixture.set_manifest_field("version", "0.1.0");
        fixture.set_manifest_field("entry", &format!("fixture{}", std::env::consts::EXE_SUFFIX));
    }
    core.shutdown().unwrap();
}

#[test]
fn retired_installed_plugins_keep_registration_update_source_and_user_data() {
    for enabled in [false, true] {
        let f = Fixture::new("");
        fs::create_dir_all(f.root.join("data/plugin-data/test.fixture")).unwrap();
        let settings = f.root.join("data/plugin-data/test.fixture/settings.json");
        fs::write(&settings, b"{\"userValue\":\"keep\"}").unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(f.plugin.join("plugin.json")).unwrap()).unwrap();
        manifest["apiVersion"] = json!("1");
        manifest["ui"] = json!({"apiVersion":"1","views":[{"legacyField":true}]});
        manifest["commands"] = json!({"apiVersion":"1","oldHandlers":[]});
        manifest["settings"] = json!({"apiVersion":"1","schemaVersion":1,"pages":[]});
        manifest["updateSource"] =
            json!({"repository":"BgaSol/soDeck","tagPrefix":"plugin-fixture-v"});
        fs::write(f.plugin.join("plugin.json"), manifest.to_string()).unwrap();
        let record = json!({"directory":f.plugin,"manifest":manifest,"enabled":enabled,
            "previous":{"directory":f.plugin,"manifest":manifest}});
        fs::write(
            f.root.join("data/plugins.json"),
            json!([record]).to_string(),
        )
        .unwrap();
        let core = f.open();
        core.start_enabled();
        let view = core.snapshot().plugins.remove(0);
        assert_eq!(view.manifest.id, "test.fixture");
        assert_eq!(view.enabled, enabled);
        assert_eq!(view.status, PluginStatus::Failed);
        assert!(view.pid.is_none());
        assert!(view.manifest.ui.is_none());
        assert!(core
            .update_check_ids()
            .contains(&"test.fixture".to_string()));
        assert!(!f.root.join("data/plugin-data/test.fixture/pid").exists());
        core.shutdown().unwrap();
        drop(core);
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(f.root.join("data/plugins.json")).unwrap()).unwrap();
        assert_eq!(saved[0]["manifest"]["apiVersion"], "1");
        assert_eq!(saved[0]["previous"]["manifest"]["apiVersion"], "1");
        assert_eq!(fs::read(&settings).unwrap(), b"{\"userValue\":\"keep\"}");
        assert_eq!(f.open().snapshot().plugins.len(), 1);
    }
}
#[test]
fn local_semver_versions_are_registered_and_loaded_unchanged() {
    for version in ["1.2.3", "1.2.3-rc.1", "1.2.3+local.7", "1.2.3-rc.1+local.7"] {
        let f = Fixture::new("");
        f.set_manifest_field("version", version);
        let core = f.open();

        assert_eq!(core.add_plugin(&f.plugin).unwrap(), "test.fixture");
        assert_eq!(core.snapshot().plugins[0].manifest.version, version);
        assert!(!f.root.join("data/plugin-data/test.fixture/pid").exists());

        let loaded = core.load(&f.plugin).unwrap();
        assert_eq!(loaded.manifest.version, version);
        assert_eq!(loaded.status, PluginStatus::Running);

        let pid = f.pid("pid");
        core.unload("test.fixture").unwrap();
        assert!(!alive(pid));
        core.shutdown().unwrap();
    }
}

#[test]
fn fixture_shutdown_consumes_out_of_order_initial_replies() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let f = Fixture::new("");
    let data = f.root.join("fixture-data");
    fs::create_dir_all(&data).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_plugin-fixture"))
        .current_dir(&f.plugin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let output = child.stdout.take().unwrap();
    thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if tx
                .send(serde_json::from_str::<serde_json::Value>(&line.unwrap()).unwrap())
                .is_err()
            {
                break;
            }
        }
    });
    let mut send = |frame: serde_json::Value| {
        writeln!(input, "{frame}").unwrap();
        input.flush().unwrap();
    };
    let receive = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
    send(json!({"id":"initialize","method":"initialize","params":{"dataDirectory":data}}));
    for id in [json!("initialize"), json!(1), json!(2)] {
        assert_eq!(receive()["id"], id);
    }
    send(json!({"id":"shutdown","method":"shutdown","params":{}}));
    assert_eq!(receive()["id"], 3);
    send(json!({"id":3,"result":{}}));
    // This callback proves the process keeps reading after the shutdown log reply.
    send(json!({"id":"barrier","method":"settings.changed","params":{}}));
    assert_eq!(receive()["id"], "barrier");
    send(json!({"id":2,"result":{}}));
    send(json!({"id":1,"result":{}}));
    assert_eq!(receive()["id"], "shutdown");
    assert!(child.wait().unwrap().success());
}
#[test]
fn timeout_and_ignored_shutdown_are_bounded() {
    for mode in ["timeout", "no-read", "ignore-stop"] {
        let f = Fixture::new(mode);
        let core = f.open();
        let start = Instant::now();
        if mode == "ignore-stop" {
            core.load(&f.plugin).unwrap();
            core.unload("test.fixture").unwrap();
        } else {
            assert!(core.load(&f.plugin).is_err());
        }
        assert!(
            start.elapsed() < Duration::from_secs(7),
            "mode={mode}, elapsed={:?}, status={:?}",
            start.elapsed(),
            core.snapshot().plugins[0].error
        );
        if mode != "no-read" {
            assert!(!alive(f.pid("pid")));
        }
        assert!(core.snapshot().plugins[0].cleanup_complete);
        core.shutdown().unwrap();
    }
}
#[test]
fn shutdown_cleans_managed_children() {
    let f = Fixture::new("child");
    let core = f.open();
    core.load(&f.plugin).unwrap();
    let parent = f.pid("pid");
    let child = f.pid("child-pid");
    assert!(alive(child));
    core.shutdown().unwrap();
    wait_for(|| !alive(parent) && !alive(child));
}
#[test]
fn crashes_and_broken_protocol_leave_core_usable() {
    for mode in ["crash", "oversized", "write-flood"] {
        let f = Fixture::new(mode);
        let core = f.open();
        let _ = core.load(&f.plugin);
        wait_for(|| core.snapshot().plugins[0].cleanup_complete);
        assert_eq!(core.snapshot().plugins[0].status, PluginStatus::Failed);
        assert!(!alive(f.pid("pid")));
        fs::write(f.plugin.join("mode"), "").unwrap();
        core.load(&f.plugin).unwrap();
        core.shutdown().unwrap();
    }
}
#[test]
fn oversized_stderr_is_omitted_and_later_diagnostics_keep_working() {
    let f = Fixture::new("oversized-stderr");
    let core = f.open();
    core.set_language("zh-CN").unwrap();
    let loaded = core.load(&f.plugin).unwrap();
    wait_for(|| {
        core.logs(&LogFilter::default())
            .iter()
            .any(|record| record.message == "fixture diagnostic after oversized line")
    });
    let logs = core.logs(&LogFilter::default());
    for message in [
        "诊断日志行过长，已省略",
        "fixture diagnostic after oversized line",
    ] {
        let record = logs
            .iter()
            .find(|record| record.message == message)
            .unwrap();
        assert_eq!(record.plugin_id.as_deref(), Some("test.fixture"));
        assert_eq!(record.instance_id, loaded.instance_id);
    }
    assert!(!logs
        .iter()
        .any(|record| record.message.contains(&"x".repeat(100))));
    assert_eq!(core.snapshot().plugins[0].status, PluginStatus::Running);
    let pid = f.pid("pid");
    assert!(alive(pid));
    core.unload("test.fixture").unwrap();
    assert!(!alive(pid));
    assert!(core.snapshot().plugins[0].cleanup_complete);
    core.shutdown().unwrap();
}

#[test]
fn output_flood_does_not_block_shutdown() {
    let f = Fixture::new("flood");
    let core = f.open();
    core.load(&f.plugin).unwrap();
    thread::sleep(Duration::from_millis(150));
    let start = Instant::now();
    core.shutdown().unwrap();
    assert!(start.elapsed() < Duration::from_secs(6));
    assert!(!alive(f.pid("pid")));
}
#[test]
fn corrupt_and_unwritable_storage_preserves_original() {
    let f = Fixture::new("");
    fs::create_dir_all(f.root.join("data")).unwrap();
    let path = f.root.join("data/preferences.json");
    fs::write(&path, "broken json").unwrap();
    let core = f.open();
    assert!(core.set_theme("dark").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "broken json");
    assert!(!core.snapshot().storage_errors.is_empty());
    drop(core);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let core = f.open();
    assert!(core.set_theme("dark").is_err());
    core.shutdown().unwrap();
}

#[test]
fn retired_examples_are_removed_before_startup_and_removal_is_persisted() {
    let f = Fixture::new("");
    let core = f.open();
    core.add_plugin(&f.plugin).unwrap();
    drop(core);
    let path = f.root.join("data/plugins.json");
    let mut records: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for id in ["sodeck.hello", "sodeck.ui-example"] {
        let mut record = records[0].clone();
        record["manifest"]["id"] = json!(id);
        record["enabled"] = json!(true);
        records.push(record);
    }
    fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();
    // An unwritable migration leaves the original records available for recovery.
    let Some(_blocked_write) = write_failure::block(&path) else {
        return;
    };
    assert!(AppCore::open(f.root.join("data"), "test".into()).is_err());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
        json!(records)
    );
    drop(_blocked_write);
    for _ in 0..2 {
        let core = f.open();
        core.start_enabled();
        let snapshot = core.snapshot();
        assert_eq!(snapshot.plugins.len(), 1);
        assert_eq!(snapshot.plugins[0].manifest.id, "test.fixture");
        assert_eq!(snapshot.plugins[0].status, PluginStatus::Running);
        assert!(snapshot.storage_errors.is_empty());
        core.shutdown().unwrap();
    }
    let saved: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved.len(), 1);
    assert!(f.plugin.join("plugin.json").is_file());
}
