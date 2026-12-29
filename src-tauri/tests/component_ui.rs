#![cfg(feature = "test-fixtures")]
use serde_json::{json, Value};
use sodeck::{workspaces::ConnectedSession, AppCore, TARGET};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
// Keep native process launch pressure out of the five-second initialization budget.
// Calls inside each fixture remain concurrent in the RPC integration tests.
static STARTUP: Mutex<()> = Mutex::new(());
#[test]
fn tool_tab_hide_requires_original_group_and_keeps_the_resource() {
    let f = Fixture::new();
    f.load().unwrap();
    let w = f.open("Tool tab");
    let snapshot = f.core.ui_snapshot("main").unwrap();
    let ui = &snapshot["workspaces"][&w.context.workspace_id];
    let id = ui["host"]["sidebars"]["left"]["top"]["activeViewId"]
        .as_str()
        .unwrap();
    let group = ui["host"]["focusedGroupId"].as_str().unwrap();
    let target = json!({"context":w.context,"hostId":ui["host"]["id"],"groupId":group});
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"moveView","viewId":id,"groupId":group}),
        )
        .unwrap();
    let split = f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"split","groupId":group,"axis":"x"}),
        )
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"moveView","viewId":id,"groupId":split["groupId"]}),
        )
        .unwrap();
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"hideTool","viewId":id,"expectedTabTarget":target})
        )
        .is_err());
    let current = json!({"context":w.context,"hostId":ui["host"]["id"],"groupId":split["groupId"]});
    f.core.ui_action("main",&w.context,json!({"op":"hideTool","viewId":id,"groupId":split["groupId"],"expectedTabTarget":current})).unwrap();
    let after = f.core.ui_snapshot("main").unwrap();
    assert!(after["workspaces"][&w.context.workspace_id]["views"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["id"] == id));
    assert!(
        !after["workspaces"][&w.context.workspace_id]["host"]["groups"]
            .as_object()
            .unwrap()
            .values()
            .any(|g| g["viewIds"].as_array().unwrap().iter().any(|v| v == id))
    );
}

#[test]
fn page_tab_close_and_hide_reject_a_page_moved_out_of_the_original_group() {
    use sodeck::lifecycle::{ExpectedTab, Target};
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    f.core.register_close_host("main").unwrap();
    let w = f.open("Tab close");
    let view = f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"open","key":"test.ui:editor","resourceKey":"middle-close","requestId":"tab-close-editor"}),
        )
        .unwrap();
    let id = view["viewId"].as_str().unwrap();
    let snapshot = f.core.ui_snapshot("main").unwrap();
    let host = &snapshot["workspaces"][&w.context.workspace_id]["host"];
    let group = host["focusedGroupId"].as_str().unwrap();
    let target = json!({"context":w.context,"hostId":host["id"],"groupId":group});
    let expected: ExpectedTab =
        serde_json::from_value(json!({"kind":"page","target":target})).unwrap();
    let split = f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"split","groupId":group,"axis":"x"}),
        )
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"moveView","viewId":id,"groupId":split["groupId"]}),
        )
        .unwrap();
    assert!(f
        .core
        .close_prepare_tab(
            "main",
            "stale-page",
            Target::Views {
                ids: vec![id.into()]
            },
            expected
        )
        .is_err());
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"hideTool","viewId":id,"expectedTabTarget":target})
        )
        .is_err());
    assert!(f.core.close_operations("main").is_empty());
    let current = json!({"context":w.context,"hostId":host["id"],"groupId":split["groupId"]});
    let expected: ExpectedTab =
        serde_json::from_value(json!({"kind":"page","target":current})).unwrap();
    assert!(f
        .core
        .close_prepare_tab(
            "main",
            "current-page",
            Target::Views {
                ids: vec![id.into()]
            },
            expected
        )
        .is_ok());
}

#[test]
fn exact_tab_targets_reject_replaced_hosts_moved_pages_and_changed_request_targets() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("Tab navigation");
    let snapshot = f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        snapshot["workspace"]["workspaces"][0]["context"],
        json!(w.context)
    );
    let host = &snapshot["workspaces"][&w.context.workspace_id]["host"];
    let group = host["focusedGroupId"].as_str().unwrap();
    let target = json!({"context":w.context,"hostId":host["id"],"groupId":group});
    let submit = json!({"op":"submit","expectedContext":w.context,"expectedTabTarget":target,"requestId":"exact-tab","name":"terminal.open.v1","groupId":group});
    let result = f.core.command_host_request("main", &submit).unwrap();
    let result = f.wait_command("main", &result);
    let view = result["viewId"].as_str().unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"select","viewId":view,"expectedTabTarget":target}),
        )
        .unwrap();
    let mut conflict = submit.clone();
    conflict["expectedTabTarget"]["hostId"] = json!("replaced-host");
    assert_eq!(
        f.core
            .command_host_request("main", &conflict)
            .unwrap_err()
            .code,
        "requestConflict"
    );
    conflict["requestId"] = json!("new-exact-tab");
    assert!(f.core.command_host_request("main", &conflict).is_err());
    let split = f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"split","groupId":group,"axis":"x"}),
        )
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"moveView","viewId":view,"groupId":split["groupId"]}),
        )
        .unwrap();
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"select","viewId":view,"expectedTabTarget":target})
        )
        .is_err());
    let mut old = w.context.clone();
    old.generation += 1;
    assert!(f.core.select_workspace_tab("main", &old).is_err());
    f.core.select_workspace_tab("main", &w.context).unwrap();
}
#[test]
fn shared_state_surface_receives_focus_freeze_and_resume_on_commit() {
    use sodeck::lifecycle::Target;
    let f = v2_fixture();
    f.core.register_close_host("main").unwrap();
    let w = f.open("presentation");
    let (id, token) = page(&f, &w.context, "main", "/presentation", None);
    let (send, events) = std::sync::mpsc::channel();
    f.core.set_listener(Arc::new(move |name, event| {
        if name == "component-state-changed" {
            let _ = send.send(event);
        }
    }));
    let request = |params: &Value| {
        f.core
            .state_surface_request("main", &token, params)
            .unwrap()
    };
    let mut subscribe = json!({
        "op":"subscribe", "expectedContext":w.context, "clientSubscriptionId":"watch",
        "filter":{"topics":["workspace.presentation.v1"]}
    });
    let initial = request(&subscribe);
    subscribe["acknowledgedRevision"] = initial["revision"].clone();
    request(&subscribe);
    // No state read or snapshot between the UI commit and the delivery.
    let receive = || {
        let event = events
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        assert_eq!(event["windowId"], "main");
        assert_eq!(event["surfaceId"], token);
        let frame = &event["data"];
        assert_eq!(frame["subscriptionId"], initial["subscriptionId"]);
        request(&json!({
            "op":"ack", "expectedContext":w.context, "subscriptionId":frame["subscriptionId"],
            "batchId":frame["batchId"], "part":frame["part"], "appliedRevision":frame["toRevision"]
        }));
        frame["changes"][0].clone()
    };
    f.core
        .ui_action("main", &w.context, json!({"op":"focus","viewId":id}))
        .unwrap();
    assert_eq!(receive()["record"]["value"]["focusedViewId"], id);
    let op = f
        .core
        .close_prepare(
            "main",
            "close-presentation",
            Target::Workspace {
                id: w.context.workspace_id.clone(),
            },
        )
        .unwrap();
    assert_eq!(receive()["scope"]["reason"], "workspaceClosing");
    f.core
        .close_decide("main", &op.id, op.decision_revision, "cancel")
        .unwrap();
    assert_eq!(receive()["scope"]["reason"], "resumed");
}

#[test]
fn shared_state_crosses_two_real_plugin_processes_and_cleans_stopped_sources() {
    let f = Fixture::new();
    f.load().unwrap();
    let second = f.root.join("consumer");
    fs::create_dir_all(second.join("ui")).unwrap();
    fs::copy(
        env!("CARGO_BIN_EXE_plugin-fixture"),
        second.join(format!("fixture{}", std::env::consts::EXE_SUFFIX)),
    )
    .unwrap();
    fs::write(second.join("ui/index.html"), "fixture").unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(f.plugin.join("plugin.json")).unwrap()).unwrap();
    manifest["id"] = json!("test.consumer");
    fs::write(second.join("plugin.json"), manifest.to_string()).unwrap();
    {
        let _startup = STARTUP.lock().unwrap();
        f.core.load(&second).unwrap();
    }
    let w = f.open("shared");
    f.core.ui_snapshot("main").unwrap();
    let mut surfaces = std::collections::HashMap::new();
    for plugin in ["test.ui", "test.consumer"] {
        let opened=f.core.ui_action("main",&w.context,json!({"op":"open","key":format!("{plugin}:browser"),"requestId":format!("open-{plugin}")})).unwrap();
        let mount = f
            .core
            .ui_attach("main", opened["viewId"].as_str().unwrap())
            .unwrap();
        let surface = mount["surfaceId"].as_str().unwrap().to_string();
        f.core.ui_surface_ready("main", &surface).unwrap();
        surfaces.insert(plugin, surface);
    }
    let invoke = |plugin: &str, method: &str, params: Value| {
        f.core
            .ui_event(
                "main",
                &surfaces[plugin],
                json!({"rpc":method,"params":params}),
            )
            .unwrap()
    };
    let initial = invoke(
        "test.consumer",
        "state.subscribe",
        json!({"clientSubscriptionId":"consumer","filter":{"topics":["test.shared.v1"]}}),
    );
    assert!(initial["records"].as_array().unwrap().is_empty());
    invoke(
        "test.consumer",
        "state.subscribe",
        json!({"clientSubscriptionId":"consumer","filter":{"topics":["test.shared.v1"]},"acknowledgedRevision":initial["revision"]}),
    );
    assert_eq!(
        invoke(
            "test.ui",
            "state.put",
            json!({"topic":"test.shared.v1","key":"current","expectedRevision":"0","value":{"path":"/shared"}})
        )["changed"],
        true
    );
    let frame = f.root.join("data/plugin-data/test.consumer/shared-frame");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        if let Ok(bytes) = fs::read(&frame) {
            let received: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(received["changes"][0]["record"]["value"]["path"], "/shared");
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    f.core.unload("test.ui").unwrap();
    assert!(invoke(
        "test.consumer",
        "state.list",
        json!({"filter":{"topics":["test.shared.v1"]}})
    )["records"]
        .as_array()
        .unwrap()
        .is_empty());
}
fn wait_close(
    core: &AppCore,
    id: &str,
    phase: sodeck::lifecycle::Phase,
) -> sodeck::lifecycle::Operation {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
    loop {
        let op = core.close_status("main", id).unwrap();
        if op.phase == phase {
            return op;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}: {:?}",
            op.phase,
            op.error
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
fn dispose_fixture(f: &Fixture, text: &str) -> (String, String, String) {
    f.load().unwrap();
    let w = f.open("dispose");
    let opened=f.core.ui_action("main",&w.context,json!({"op":"open","key":"test.ui:editor","resourceKey":"/dispose","requestId":"dispose"})).unwrap();
    let id = opened["viewId"].as_str().unwrap().to_owned();
    let mount = f.core.ui_attach("main", &id).unwrap();
    let token = mount["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("main", token).unwrap();
    f.core
        .ui_event("main", token, json!({"text":text}))
        .unwrap();
    let op = f
        .core
        .close_prepare(
            "main",
            "dispose",
            sodeck::lifecycle::Target::Views {
                ids: vec![id.clone()],
            },
        )
        .unwrap();
    f.core
        .close_report_inputs("main", &op.id, op.input_round, json!({"surfaces":[token]}))
        .unwrap();
    let ready = wait_close(&f.core, &op.id, sodeck::lifecycle::Phase::Deciding);
    let decision = f
        .core
        .close_decide("main", &op.id, ready.decision_revision, "discard")
        .unwrap();
    f.core
        .close_report_inputs("main", &op.id, decision.input_round, json!({}))
        .unwrap();
    (id, op.id, token.to_owned())
}
#[test]
fn confirmed_dispose_failure_retries_once_on_the_next_user_retry() {
    use sodeck::lifecycle::Phase;
    let f = Fixture::new();
    f.core.set_language("en").unwrap();
    let (view, op, token) = dispose_fixture(&f, "dispose-fail-once");
    let failed = wait_close(&f.core, &op, Phase::Failed);
    assert!(
        f.core
            .ui_read("main", &token, json!({"op":"window"}))
            .is_err(),
        "a discarded page accepted a new read during cleanup"
    );
    let error = failed.error.unwrap();
    assert!(
        error.contains("Could not release the page") && error.contains("dispose failed once"),
        "{error}"
    );
    let count = f
        .root
        .join(format!("data/plugin-data/test.ui/dispose-count-{view}"));
    assert_eq!(fs::read_to_string(&count).unwrap(), "1");
    f.core.close_retry("main", &op).unwrap();
    wait_close(&f.core, &op, Phase::Completed);
    assert_eq!(fs::read_to_string(count).unwrap(), "2");
}
#[test]
fn unknown_dispose_result_is_not_resent_and_late_success_finishes_the_original_request() {
    use sodeck::lifecycle::Phase;
    let f = Fixture::new();
    let (view, op, _) = dispose_fixture(&f, "dispose-late");
    let failed = wait_close(&f.core, &op, Phase::Failed);
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|s| s.contains("正在等待页面释放结果")),
        "{:?}",
        failed.error
    );
    let count = f
        .root
        .join(format!("data/plugin-data/test.ui/dispose-count-{view}"));
    f.core.close_retry("main", &op).unwrap();
    wait_close(&f.core, &op, Phase::Failed);
    assert_eq!(fs::read_to_string(&count).unwrap(), "1");
    fs::write(
        f.root
            .join(format!("data/plugin-data/test.ui/dispose-release-{view}")),
        "release",
    )
    .unwrap();
    f.core.close_retry("main", &op).unwrap();
    wait_close(&f.core, &op, Phase::Completed);
    assert_eq!(fs::read_to_string(count).unwrap(), "1");
}
#[test]
fn closing_background_workspace_cannot_recreate_views_before_parent_removal() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["ui"]["views"] = json!([{"id":"status","title":"状态","icon":"activity","container":"sidebar","instancePolicy":"perWorkspace","openOnWorkspace":"none","backgroundOnWorkspace":true}]);
    fs::write(path, manifest.to_string()).unwrap();
    f.load().unwrap();
    let w = f.open("close-background");
    let initial = f.core.ui_snapshot("main").unwrap();
    let original = initial["workspaces"][&w.context.workspace_id]["views"][0]["id"].clone();
    for _ in 0..20 {
        assert_eq!(
            f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["views"][0]
                ["id"],
            original
        );
    }
    let cancelled = f
        .core
        .ui_close_prepare("main", vec![w.context.workspace_id.clone()], None)
        .unwrap();
    f.finish(&cancelled, "cancel").unwrap();
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["views"][0]
            ["id"],
        original
    );
    let plan = f
        .core
        .ui_close_prepare("main", vec![w.context.workspace_id.clone()], None)
        .unwrap();
    f.finish(&plan, "discard").unwrap();
    let state = f.core.ui_snapshot("main").unwrap();
    assert!(
        state["workspaces"][&w.context.workspace_id].is_null(),
        "the lifecycle removes the parent before releasing admission"
    );
    f.core.shutdown().unwrap();
}
#[test]
fn hidden_background_mount_has_no_surface_and_does_not_block_a_move() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    m["ui"]["views"] = json!([{"id":"status","title":"状态","icon":"activity","container":"sidebar","instancePolicy":"perWorkspace","defaultSide":"right","defaultPinned":true,"openOnWorkspace":"none","backgroundOnWorkspace":true}]);
    fs::write(path, m.to_string()).unwrap();
    f.load().unwrap();
    let w = f.open("background");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
    let view = loop {
        let ids: Vec<_> = f
            .core
            .ui_state()
            .workspaces
            .get(&w.context.workspace_id)
            .map(|w| w.views.iter().map(|v| v.id.clone()).collect())
            .unwrap_or_default();
        if let Some(id) = ids.first().filter(|id| {
            f.root
                .join(format!("data/plugin-data/test.ui/mounted-{id}"))
                .is_file()
        }) {
            break id.clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "background mount never ran without ui_snapshot"
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
    };
    let ui = f.core.ui_state();
    let state = &ui.workspaces[&w.context.workspace_id];
    assert!(state
        .host("main")
        .unwrap()
        .sidebars
        .right
        .top
        .expanded_key
        .is_none());
    assert!(!state.views[0].ui_requested);
    assert_eq!(state.views.len(), 1);
    assert!(ui.target_ready(&w.context.workspace_id, "secondary"));
    drop(ui);
    f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        f.core.ui_state().workspaces[&w.context.workspace_id].views[0].id,
        view
    );
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"open","key":"test.ui:status","requestId":"reveal"}),
        )
        .unwrap();
    assert!(f.core.ui_state().workspaces[&w.context.workspace_id].views[0].ui_requested);
}
#[test]
fn component_settings_bind_reports_to_current_window_surface_and_revision() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["settings"] = json!({"schemaVersion":1,"pages":[{"id":"browser","title":"列表","viewTypes":["browser"],"groups":[{"id":"display","title":"显示","fields":[{"key":"hidden","type":"boolean","title":"隐藏条目","default":true,"apply":"live"}]}]}]});
    fs::write(path, manifest.to_string()).unwrap();
    let token = f.surface();
    let snapshot = f.core.settings_for_surface("main", &token).unwrap();
    assert_eq!(snapshot["values"]["hidden"], true);
    assert!(f.core.settings_for_surface("wrong-window", &token).is_err());
    let report = json!({"pageId":snapshot["pageId"],"definitionToken":snapshot["definitionToken"],"revision":snapshot["revision"]});
    assert!(f
        .core
        .settings_applied("wrong-window", &token, report.clone())
        .is_err());
    assert!(f
        .core
        .settings_applied("main", &token, report.clone())
        .is_ok());
    assert_eq!(
        f.core.settings_page("test.ui", "browser").unwrap()["applications"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // A backend acknowledgement can arrive before the first read after saving.
    // Observe it explicitly so the check is independent of process scheduling.
    let (send, events) = std::sync::mpsc::channel();
    f.core.set_listener(Arc::new(move |name, event| {
        if name == "core-settings-application" {
            let _ = send.send(event);
        }
    }));
    let saved=f.core.save_settings("test.ui","browser",json!({"definitionToken":snapshot["definitionToken"],"baseRevision":snapshot["revision"],"requestId":"settings-report","values":{"hidden":false}})).unwrap();
    assert_eq!(saved["snapshot"]["values"]["hidden"], false);
    assert!(f.core.settings_applied("main", &token, report).is_err());
    let applied = events
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(applied["target"], "backend");
    assert_eq!(applied["revision"], saved["snapshot"]["revision"]);
    assert!(applied["error"].is_null());
    assert_eq!(
        f.core.settings_page("test.ui", "browser").unwrap()["applications"],
        json!([applied])
    );
}
#[test]
fn separately_registered_plugins_keep_their_own_recommended_defaults() {
    let f = Fixture::new();
    f.load().unwrap();
    // Preferences already exist for another plugin: first launch is per declaration,
    // not per entire application. A user preference still wins on later snapshots.
    let second = f.root.join("second");
    fs::create_dir_all(second.join("ui")).unwrap();
    let binary = format!("fixture{}", std::env::consts::EXE_SUFFIX);
    fs::copy(env!("CARGO_BIN_EXE_plugin-fixture"), second.join(&binary)).unwrap();
    fs::write(second.join("ui/index.html"), "ok").unwrap();
    fs::write(second.join("plugin.json"),json!({"id":"test.second","name":"Second","version":"0.1.0","apiVersion":"2.2","target":TARGET,"entry":binary,"ui":{"entry":"ui/index.html","views":[{"id":"browser","title":"Second files","icon":"folder","container":"sidebar","instancePolicy":"perWorkspace","defaultPinned":true,"openOnWorkspace":"reveal"}]}}).to_string()).unwrap();
    f.core.ui_snapshot("main").unwrap();
    {
        let _startup = STARTUP.lock().unwrap();
        f.core.load(&second).unwrap();
    }
    let w = f.open("defaults");
    let state = f.core.ui_snapshot("main").unwrap();
    let p = &state["workspaces"][&w.context.workspace_id]["preferences"]["test.second:browser"];
    assert_eq!(p["pinned"], true);
    assert_eq!(p["startup"], "reveal");
}
#[test]
fn legacy_tool_defaults_follow_the_plugin_but_explicit_sides_and_saved_docks_survive() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let docker: Value = serde_json::from_slice(
        &fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/docker/release.json"),
        )
        .unwrap(),
    )
    .unwrap();
    manifest["ui"]["views"][0] = docker["ui"]["views"][0].clone();
    fs::write(path, manifest.to_string()).unwrap();
    fs::write(
        f.root.join("data/ui-layout.json"),
        json!({"schemaVersion":1,"definitions":{
            "test.ui:browser":{"side":"left","zone":"top","pinned":true,"startup":"reveal","order":0}
        }})
        .to_string(),
    )
    .unwrap();
    *f.core.ui_state() = sodeck::component_ui::Runtime::open(&f.root.join("data")).unwrap();
    f.load().unwrap();
    let w = f.open("legacy-default");
    let side = |workspace: &str| {
        let state = f.core.ui_snapshot("main").unwrap();
        state["workspaces"][workspace]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["key"] == "test.ui:browser")
            .unwrap()["location"]["side"]
            .clone()
    };
    assert_eq!(side(&w.context.workspace_id), "right");
    let state = f.core.ui_snapshot("main").unwrap();
    let view = state["workspaces"][&w.context.workspace_id]["host"]["sidebars"]["right"]["top"]
        ["activeViewId"]
        .as_str()
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"dock","viewId":view,"side":"left","zone":"top"}),
        )
        .unwrap();
    assert_eq!(side(&w.context.workspace_id), "left");
    let memory = sodeck::workbench_memory::Memory::open(&f.root.join("data"));
    assert_eq!(
        memory.primary(&w.context.server_id).unwrap().tools["test.ui:browser"]
            .location()
            .map(|l| l.side_name()),
        Some("left")
    );

    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"preference","key":"test.ui:browser","side":"left","zone":"top"}),
        )
        .unwrap();
    let explicit = f.open("explicit-default");
    assert_eq!(side(&explicit.context.workspace_id), "left");
    let disk: Value =
        serde_json::from_slice(&fs::read(f.root.join("data/ui-layout.json")).unwrap()).unwrap();
    assert_eq!(
        disk["definitions"]["test.ui:browser"]["sideCustomized"],
        true
    );

    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"recommend","key":"test.ui:browser"}),
        )
        .unwrap();
    let recommended = f.open("recommended-default");
    assert_eq!(side(&recommended.context.workspace_id), "right");
    assert_eq!(side(&w.context.workspace_id), "left");
    assert_eq!(side(&explicit.context.workspace_id), "left");
    let disk: Value =
        serde_json::from_slice(&fs::read(f.root.join("data/ui-layout.json")).unwrap()).unwrap();
    assert_eq!(
        disk["definitions"]["test.ui:browser"]["sideCustomized"],
        false
    );
}

struct Fixture {
    root: PathBuf,
    plugin: PathBuf,
    core: Arc<AppCore>,
}
impl Fixture {
    fn commands(&self, startup: bool) {
        self.actions();
        let path = self.plugin.join("plugin.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["commands"] = json!({"handlers":["terminal.open.v1"]});
        manifest["ui"]["actions"][0]["command"] = json!("terminal.open.v1");
        manifest["ui"]["views"][1]["createActionId"] = json!("create");
        manifest["ui"]["views"][1]["openOnWorkspace"] =
            json!(if startup { "createOne" } else { "none" });
        fs::write(path, manifest.to_string()).unwrap();
    }
    fn command(
        &self,
        window: &str,
        context: &sodeck::workspaces::Context,
        request: &str,
        payload: Value,
    ) -> Value {
        self.core.command_host_request(window,&json!({"op":"submit","expectedContext":context,"name":"terminal.open.v1","requestId":request,"payload":payload})).unwrap()
    }
    fn wait_command(&self, window: &str, receipt: &Value) -> Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let status=self.core.command_host_request(window,&json!({"op":"get","expectedContext":receipt["context"],"requestId":receipt["requestId"],"commandId":receipt["commandId"]})).unwrap();
            if status["status"] != "pending" {
                return status;
            }
            assert!(std::time::Instant::now() < deadline, "{status}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    fn command_sent(&self, receipt: &Value) {
        let marker = self.root.join(format!(
            "data/plugin-data/test.ui/command-{}",
            receipt["commandId"].as_str().unwrap()
        ));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !marker.exists() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    fn actions(&self) {
        let path = self.plugin.join("plugin.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["commands"] = json!({"handlers":["terminal.open.v1"]});
        manifest["ui"]["actions"] = json!([{"id":"create","title":"默认行为","defaultCreate":true,"dataVersion":1,"command":"terminal.open.v1"}]);
        fs::write(path, manifest.to_string()).unwrap();
    }
    fn invoke(&self, context: &sodeck::workspaces::Context, id: &str, data: Value) -> Value {
        let receipt = self
            .core
            .command_host_request(
                "main",
                &json!({"context":context,"requestId":id,"op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create","payload":data}),
            )
            .unwrap();
        self.wait_action("main", context, id, receipt)
    }
    fn wait_action(
        &self,
        window: &str,
        context: &sodeck::workspaces::Context,
        id: &str,
        mut receipt: Value,
    ) -> Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while receipt["status"] == "pending" && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
            receipt = self
                .core
                .command_host_request(
                    window,
                    &json!({"op":"get","context":context,"requestId":id}),
                )
                .unwrap();
        }
        receipt
    }
    fn load(&self) -> Result<sodeck::model::PluginView, String> {
        let _startup = STARTUP.lock().unwrap();
        self.core.load(&self.plugin)
    }
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "sodeck-components-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let plugin = root.join("plugin");
        fs::create_dir_all(plugin.join("ui")).unwrap();
        let binary = format!("fixture{}", std::env::consts::EXE_SUFFIX);
        fs::copy(env!("CARGO_BIN_EXE_plugin-fixture"), plugin.join(&binary)).unwrap();
        fs::write(plugin.join("ui/index.html"), "<p>fixture</p>").unwrap();
        fs::write(plugin.join("plugin.json"),json!({"id":"test.ui","name":"UI fixture","version":"0.1.0","apiVersion":"2.2","target":TARGET,"entry":binary,"ui":{"entry":"ui/index.html","views":[
            {"id":"browser","title":"Files","icon":"folder","container":"sidebar","instancePolicy":"perWorkspace","defaultPinned":true,"openOnWorkspace":"reveal"},
            {"id":"terminal","title":"Terminal","icon":"terminal","container":"editor","instancePolicy":"multiple","openOnWorkspace":"createOne","startupOrder":20},
            {"id":"editor","title":"Editor","icon":"log","container":"editor","instancePolicy":"perResource"}
        ]}}).to_string()).unwrap();
        let core = AppCore::open(root.join("data"), "test".into()).unwrap();
        core.set_language("zh-CN").unwrap();
        Self { root, plugin, core }
    }
    fn open(&self, name: &str) -> sodeck::workspaces::Workspace {
        let catalog = self.core.server_catalog();
        let result=self.core.change_catalog(catalog["revision"].as_u64().unwrap(),serde_json::from_value(json!({"op":"saveServer","draft":{"name":name,"host":"same.invalid","port":22,"username":"ops","authentication":{"type":"password","secret":{"action":"clear"}},"route":[]}})).unwrap()).unwrap();
        self.core
            .accept_connected(ConnectedSession {
                server_id: result["selectedId"].as_str().unwrap().into(),
                connection_id: name.into(),
                endpoint: "ops@same.invalid:22".into(),
            })
            .unwrap()
    }
    fn surface(&self) -> String {
        self.load().unwrap();
        let workspace = self.open("RPC");
        let state = self.core.ui_snapshot("main").unwrap();
        let view = state["workspaces"][&workspace.context.workspace_id]["host"]["sidebars"]["left"]
            ["top"]["activeViewId"]
            .as_str()
            .unwrap();
        let result = self.core.ui_attach("main", view).unwrap();
        let token = result["surfaceId"].as_str().unwrap();
        self.core.ui_surface_ready("main", token).unwrap();
        token.into()
    }
    fn finish(&self, plan: &Value, decision: &str) -> Result<(), String> {
        self.core.ui_close_finish(
            plan["token"].as_str().unwrap(),
            serde_json::from_value(plan["views"].clone()).unwrap(),
            decision,
        )
    }
}
#[test]
fn commands_deduplicate_in_parallel_and_retain_closed_page_receipts() {
    let f = Fixture::new();
    f.commands(false);
    let plugin = f.load().unwrap();
    let w = f.open("command");
    let gate = f.root.join("release");
    let payload = json!({"gate":gate,"params":{"b":2,"a":1}});
    let one = f.command("main", &w.context, "same", payload.clone());
    f.command_sent(&one);
    assert_eq!(one["status"], "pending");
    let retry = f.command(
        "main",
        &w.context,
        "same",
        json!({"params":{"a":1,"b":2},"gate":gate}),
    );
    assert_eq!(one["commandId"], retry["commandId"]);
    let conflict=f.core.command_host_request("main",&json!({"op":"submit","expectedContext":w.context,"name":"terminal.open.v1","requestId":"same","payload":{}})).unwrap_err();
    assert_eq!(conflict.code, "requestConflict");
    let second = f.command("main", &w.context, "second", json!({}));
    assert_ne!(one["commandId"], second["commandId"]);
    assert_eq!(f.wait_command("main", &second)["status"], "completed");
    fs::write(&gate, "").unwrap();
    let done = f.wait_command("main", &one);
    assert_eq!(done["status"], "completed");
    let view = done["viewId"].as_str().unwrap().to_owned();
    let plan = f
        .core
        .ui_close_prepare("main", vec![], Some(view.clone()))
        .unwrap();
    f.finish(&plan, "discard").unwrap();
    assert_eq!(
        f.command("main", &w.context, "same", payload)["status"],
        "completed"
    );
    let opened=f.core.ui_process_open("test.ui",plugin.instance_id.as_ref().unwrap(),&json!({"expectedContext":w.context,"commandId":one["commandId"],"requestId":format!("open:{}",one["commandId"].as_str().unwrap()),"viewType":"terminal","params":{"a":1,"b":2}})).unwrap();
    assert_eq!(opened["viewId"], view);
    assert_eq!(opened["closed"], true);
    assert_eq!(
        fs::read_to_string(f.root.join("data/plugin-data/test.ui/command-count")).unwrap(),
        "2"
    );
}
#[test]
fn commands_scope_identical_request_ids_to_real_origins_and_can_reenter_provider() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("origins");
    let browser = f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]
        ["host"]["sidebars"]["left"]["top"]["activeViewId"]
        .as_str()
        .unwrap()
        .to_owned();
    let mounted = f.core.ui_attach("main", &browser).unwrap();
    let surface = mounted["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("main", surface).unwrap();
    for invalid in [json!([]), json!(1), json!("invalid")] {
        let rejected = f
            .core
            .ui_event(
                "main",
                surface,
                json!({"rpc":"commands.submit","params":invalid}),
            )
            .unwrap();
        assert_eq!(rejected["rpcError"]["data"]["code"], "invalidParams");
    }
    for (field, value) in [
        ("groupId", json!(false)),
        ("startupDefinition", json!("x".repeat(257))),
        ("actionKey", json!({})),
    ] {
        let mut p = json!({"op":"submit","expectedContext":w.context,"name":"terminal.open.v1","requestId":"bad-envelope"});
        p[field] = value;
        assert_eq!(
            f.core.command_host_request("main", &p).unwrap_err().code,
            "invalidParams"
        );
    }
    let host = f.command("main", &w.context, "shared", json!({}));
    let process=f.core.ui_event("main",surface,json!({"rpc":"commands.submit","params":{"name":"terminal.open.v1","requestId":"shared","payload":{}}})).unwrap();
    assert_ne!(host["commandId"], process["commandId"]);
    let query = f.core.ui_event(
        "main",
        surface,
        json!({"rpc":"commands.get","params":{"requestId":"shared","commandId":host["commandId"]}}),
    );
    assert_eq!(query.unwrap()["rpcError"]["data"]["code"], "notFound");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let result = f
            .core
            .ui_event(
                "main",
                surface,
                json!({"rpc":"commands.get","params":{"requestId":"shared"}}),
            )
            .unwrap();
        if result["status"] != "pending" {
            assert_eq!(result["status"], "completed");
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
#[test]
fn close_reserves_zero_page_commands_and_cancel_does_not_revive_them() {
    use sodeck::lifecycle::{Phase, Target};
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("closing-command");
    let gate = f.root.join("release");
    let receipt = f.command("main", &w.context, "late", json!({"gate":gate}));
    f.command_sent(&receipt);
    let group = f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap()
        .focused_group_id
        .clone();
    let op = f
        .core
        .close_prepare(
            "main",
            "close-command",
            Target::Group {
                id: group,
                workspace_id: w.context.workspace_id.clone(),
            },
        )
        .unwrap();
    assert_eq!(f.wait_command("main", &receipt)["status"], "invalidated");
    fs::write(gate, "").unwrap();
    for window in op.inputs.keys() {
        f.core
            .close_report_inputs(window, &op.id, op.input_round, json!({}))
            .unwrap();
    }
    wait_close(&f.core, &op.id, Phase::Deciding);
    let state = f.core.close_status("main", &op.id).unwrap();
    f.core
        .close_decide("main", &op.id, state.decision_revision, "cancel")
        .unwrap();
    wait_close(&f.core, &op.id, Phase::Aborted);
    assert_eq!(
        f.command(
            "main",
            &w.context,
            "late",
            json!({"gate":f.root.join("release")})
        )["status"],
        "invalidated"
    );
    assert!(f.core.ui_state().workspaces[&w.context.workspace_id]
        .views
        .iter()
        .all(|v| v.definition_key != "test.ui:terminal"));
    let next = f.command("main", &w.context, "new", json!({}));
    assert_eq!(f.wait_command("main", &next)["status"], "completed");
}
#[test]
fn stopped_handler_keeps_unknown_and_never_replays_in_replacement_instance() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("unknown");
    let receipt = f.command("main", &w.context, "unknown", json!({"ignore":true}));
    f.command_sent(&receipt);
    f.core.unload("test.ui").unwrap();
    let result = f.wait_command("main", &receipt);
    assert_eq!(result["status"], "unknown");
    f.load().unwrap();
    assert_eq!(
        f.command("main", &w.context, "unknown", json!({"ignore":true}))["status"],
        "unknown"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("data/plugin-data/test.ui/command-count")).unwrap(),
        "1"
    );
    let next = f.command("main", &w.context, "new", json!({}));
    assert_eq!(f.wait_command("main", &next)["status"], "completed");
}
#[test]
fn command_limits_survive_invalidation_until_actual_worker_exit() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("bounded");
    for i in 0..32 {
        let receipt = f.command(
            "main",
            &w.context,
            &format!("hold-{i}"),
            json!({"ignore":true}),
        );
        f.command_sent(&receipt);
    }
    let p = json!({"op":"submit","expectedContext":w.context,"name":"terminal.open.v1","requestId":"overflow","payload":{}});
    assert_eq!(
        f.core.command_host_request("main", &p).unwrap_err().code,
        "resourceLimit"
    );
    f.core.workspace_state().disconnected(&w.context).unwrap();
    f.core.workspace_changed();
    let next = f
        .core
        .workspace_state()
        .reconnect(&w.context, "second".into(), "second".into(), None)
        .unwrap();
    f.core.workspace_changed();
    let mut p = p;
    p["expectedContext"] = json!(next);
    assert_eq!(
        f.core.command_host_request("main", &p).unwrap_err().code,
        "resourceLimit"
    );
    f.core.unload("test.ui").unwrap();
    f.load().unwrap();
    let one = f.command("main", &next, "new-instance", json!({}));
    assert_eq!(f.wait_command("main", &one)["status"], "completed");
}
#[test]
fn command_creation_follows_host_move_and_keeps_partial_effect_on_failure() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("moved-command");
    let gate = f.root.join("release");
    let receipt = f.command(
        "main",
        &w.context,
        "moving",
        json!({"gate":gate,"failAfterOpen":true}),
    );
    f.command_sent(&receipt);
    let m = f
        .core
        .prepare_workspace_move(
            "main",
            &w.context.workspace_id,
            "moved",
            0,
            "command-move".into(),
            true,
        )
        .unwrap();
    f.core.workspace_state().ready("moved").unwrap();
    f.core.commit_workspace_move(&m).unwrap();
    f.core.workspace_changed();
    fs::write(gate, "").unwrap();
    let result = f.wait_command("moved", &receipt);
    assert_eq!(result["status"], "failed");
    assert!(result["viewId"].is_string());
    assert!(f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("moved")
        .unwrap()
        .contains(result["viewId"].as_str().unwrap()));
    assert!(f
        .core
        .command_host_request(
            "main",
            &json!({"op":"get","context":w.context,"requestId":"moving"})
        )
        .is_err());
}
#[test]
fn a_late_command_page_preserves_the_later_active_page() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let w = f.open("command-focus");
    let gate = f.root.join("focus-release");
    let slow = f.command("main", &w.context, "slow", json!({"gate":gate}));
    f.command_sent(&slow);
    let fast = f.command("main", &w.context, "fast", json!({}));
    let fast = f.wait_command("main", &fast);
    fs::write(gate, "").unwrap();
    let slow = f.wait_command("main", &slow);
    assert_eq!(slow["status"], "completed");
    assert_ne!(slow["viewId"], fast["viewId"]);
    let ui = f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        ui["workspaces"][&w.context.workspace_id]["editor"],
        fast["viewId"]
    );
}
#[test]
fn commands_in_different_workspaces_keep_each_first_page_visible() {
    let f = Fixture::new();
    f.commands(false);
    f.load().unwrap();
    let a = f.open("first-workspace");
    let b = f.open("second-workspace");
    let gate = f.root.join("workspace-focus-release");
    let slow = f.command("main", &a.context, "slow", json!({"gate":gate}));
    f.command_sent(&slow);
    let fast = f.command("main", &b.context, "fast", json!({}));
    let fast = f.wait_command("main", &fast);
    fs::write(gate, "").unwrap();
    let slow = f.wait_command("main", &slow);
    let ui = f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        ui["workspaces"][&a.context.workspace_id]["editor"],
        slow["viewId"]
    );
    assert_eq!(
        ui["workspaces"][&b.context.workspace_id]["editor"],
        fast["viewId"]
    );
}
#[test]
fn startup_and_explicit_creation_share_the_command_handler() {
    let f = Fixture::new();
    f.commands(true);
    f.load().unwrap();
    let w = f.open("startup-command");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if f.core.ui_state().workspaces[&w.context.workspace_id]
            .views
            .iter()
            .any(|v| v.definition_key == "test.ui:terminal")
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let result = f
        .core
        .command_host_request(
            "main",
            &json!({"context":w.context,"requestId":"explicit","op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create"}),
        )
        .unwrap();
    assert_eq!(
        f.wait_action("main", &w.context, "explicit", result)["status"],
        "completed"
    );
    for _ in 0..3 {
        f.core.ui_snapshot("main").unwrap();
        f.core.workspace_changed();
    }
    assert_eq!(
        fs::read_to_string(f.root.join("data/plugin-data/test.ui/command-count")).unwrap(),
        "2"
    );
}
#[test]
fn explicit_page_wins_when_startup_handler_has_not_registered_its_page() {
    let f = Fixture::new();
    f.commands(true);
    fs::write(f.plugin.join("mode"), "hold-first-command").unwrap();
    f.load().unwrap();
    let w = f.open("startup-race");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let marker = f.root.join("data/plugin-data/test.ui/command-count");
    while !marker.exists() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let manual = f.command("main", &w.context, "manual", json!({}));
    assert_eq!(f.wait_command("main", &manual)["status"], "completed");
    fs::write(f.root.join("data/plugin-data/test.ui/startup-release"), "").unwrap();
    loop {
        let result=f.core.command_host_request("main",&json!({"op":"get","context":w.context,"requestId":"startup:terminal","startupDefinition":"test.ui:terminal"})).unwrap();
        if result["status"] != "pending" {
            assert_eq!(result["status"], "invalidated");
            assert_eq!(result["error"]["code"], "startupSuperseded");
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        f.core.ui_state().workspaces[&w.context.workspace_id]
            .views
            .iter()
            .filter(|v| v.definition_key == "test.ui:terminal")
            .count(),
        1
    );
}
#[test]
fn command_routing_requires_exactly_one_confirmed_handler() {
    let f = Fixture::new();
    let w = f.open("no-handler");
    let input =
        json!({"op":"submit","context":w.context,"requestId":"route","name":"terminal.open.v1"});
    assert_eq!(
        f.core
            .command_host_request("main", &input)
            .unwrap_err()
            .code,
        "noHandler"
    );
    f.commands(false);
    f.load().unwrap();
    let second = f.root.join("second");
    fs::create_dir_all(second.join("ui")).unwrap();
    let binary = format!("fixture{}", std::env::consts::EXE_SUFFIX);
    fs::copy(env!("CARGO_BIN_EXE_plugin-fixture"), second.join(&binary)).unwrap();
    fs::write(second.join("ui/index.html"), "fixture").unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(f.plugin.join("plugin.json")).unwrap()).unwrap();
    manifest["id"] = json!("test.second");
    fs::write(second.join("plugin.json"), manifest.to_string()).unwrap();
    {
        let _startup = STARTUP.lock().unwrap();
        f.core.load(&second).unwrap();
    }
    assert_eq!(
        f.core
            .command_host_request("main", &input)
            .unwrap_err()
            .code,
        "ambiguousHandler"
    );
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["actions"]["test.ui:create"]["available"],
        false
    );
    f.core.unload("test.second").unwrap();
    let one = f.core.command_host_request("main", &input).unwrap();
    assert_eq!(f.wait_command("main", &one)["status"], "completed");
}
#[test]
fn command_creation_binding_rejects_singletons_and_resource_key_views() {
    for (container, policy) in [
        ("sidebar", "perWorkspace"),
        ("editor", "perResource"),
        ("dialog", "perWorkspace"),
    ] {
        let f = Fixture::new();
        f.commands(false);
        let path = f.plugin.join("plugin.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["ui"]["views"][1]["container"] = json!(container);
        manifest["ui"]["views"][1]["instancePolicy"] = json!(policy);
        manifest["ui"]["views"][1]
            .as_object_mut()
            .unwrap()
            .remove("createAction");
        fs::write(path, manifest.to_string()).unwrap();
        assert!(f.load().unwrap_err().contains("createActionId"));
    }
}
#[test]
fn manifest_and_initialize_must_agree_on_command_handlers() {
    let f = Fixture::new();
    f.commands(false);
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["commands"]["handlers"] = json!(["other.open.v1"]);
    manifest["ui"]["actions"][0]["command"] = json!("other.open.v1");
    fs::write(path, manifest.to_string()).unwrap();
    assert!(f.load().unwrap_err().contains("声明不一致"));
}
#[test]
fn declared_behavior_chooses_own_page_and_deduplicates_without_a_surface() {
    let f = Fixture::new();
    f.actions();
    let plugin = f.load().unwrap();
    let w = f.open("action");
    let snapshot = f.core.ui_snapshot("main").unwrap();
    assert_eq!(snapshot["defaultCreateAction"], "test.ui:create");
    assert_eq!(snapshot["actions"]["test.ui:create"]["available"], true);
    let config =
        json!({"title":"application terminal","launch":{"kind":"command","command":"example"}});
    let result = f.invoke(&w.context, "create", json!({"params":config}));
    assert_eq!(result["status"], "completed");
    assert_eq!(
        f.invoke(&w.context, "create", json!({"params":config})),
        result
    );
    assert!(f.core.command_host_request("main",&json!({"context":w.context,"requestId":"create","op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create","payload":{}})).is_err());
    let process = json!({"expectedContext":w.context,"commandId":result["commandId"],"requestId":format!("open:{}",result["commandId"].as_str().unwrap()),"viewType":"terminal","params":config});
    assert_eq!(
        f.core
            .ui_process_open("test.ui", plugin.instance_id.as_ref().unwrap(), &process)
            .unwrap()["viewId"],
        result["viewId"]
    );
    let state = f.core.ui_snapshot("main").unwrap();
    let view = state["workspaces"][&w.context.workspace_id]["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == result["viewId"])
        .unwrap();
    assert_eq!(view["params"], config);
    assert!(f
        .core
        .ui_process_open("test.ui", "other-instance", &process)
        .is_err());
    let mut conflict = process.clone();
    conflict["params"] = json!({"different":true});
    assert!(f
        .core
        .ui_process_open("test.ui", plugin.instance_id.as_ref().unwrap(), &conflict)
        .is_err());
    let plan = f
        .core
        .ui_close_prepare(
            "main",
            vec![w.context.workspace_id.clone()],
            Some(result["viewId"].as_str().unwrap().into()),
        )
        .unwrap();
    f.finish(&plan, "discard").unwrap();
    assert_eq!(
        f.core
            .ui_process_open("test.ui", plugin.instance_id.as_ref().unwrap(), &process)
            .unwrap()["closed"],
        true
    );
}
#[test]
fn behavior_can_return_no_page_or_select_a_different_declared_view() {
    let f = Fixture::new();
    f.actions();
    f.load().unwrap();
    let w = f.open("no-view");
    let before = f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]
        ["views"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(
        f.invoke(&w.context, "none", json!({"none":true}))["status"],
        "completed"
    );
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["views"]
            .as_array()
            .unwrap()
            .len(),
        before
    );
    let result = f.invoke(&w.context, "sidebar", json!({"viewType":"browser"}));
    assert_eq!(result["status"], "completed");
    assert_eq!(
        result["viewId"],
        f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["host"]
            ["sidebars"]["left"]["top"]["activeViewId"]
    );
    let other = f.open("other");
    let other_view = f.core.ui_snapshot("main").unwrap()["workspaces"][&other.context.workspace_id]
        ["editor"]
        .clone();
    assert_eq!(
        f.invoke(
            &w.context,
            "wrong-context",
            json!({"returnViewId":other_view})
        )["status"],
        "failed"
    );
}
#[test]
fn behavior_error_keeps_the_page_that_was_already_committed() {
    let f = Fixture::new();
    f.actions();
    f.load().unwrap();
    let w = f.open("partial-result");
    let result = f.invoke(&w.context, "failure", json!({"failAfterOpen":true}));
    assert_eq!(result["status"], "failed");
    assert!(result["viewId"].is_string());
    assert_eq!(
        f.invoke(&w.context, "failure", json!({"failAfterOpen":true})),
        result
    );
}
#[test]
fn timeout_status_queries_original_delivery_and_late_creation_is_fenced_by_close() {
    let f = Fixture::new();
    f.actions();
    f.load().unwrap();
    let w = f.open("timeout");
    let result = f.invoke(&w.context, "late", json!({"delayMs":6100}));
    assert_eq!(result["status"], "pending");
    assert_eq!(
        f.core.command_host_request("main",&json!({"context":w.context,"requestId":"late","op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create","payload":{"delayMs":6100}})).unwrap()["status"],
        "pending"
    );
    let query = json!({"op":"get","context":w.context,"requestId":"late"});
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let status = f.core.command_host_request("main", &query).unwrap();
        if status["status"] == "completed" {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert_eq!(
        fs::read_to_string(f.root.join("data/plugin-data/test.ui/command-count")).unwrap(),
        "1"
    );
    assert_eq!(
        f.invoke(&w.context, "closed-late", json!({"delayMs":6100}))["status"],
        "pending"
    );
    let count = f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["views"]
        .as_array()
        .unwrap()
        .len();
    let plan = f
        .core
        .ui_close_prepare("main", vec![w.context.workspace_id.clone()], None)
        .unwrap();
    f.finish(&plan, "cancel").unwrap();
    assert_eq!(
        f.core
            .command_host_request(
                "main",
                &json!({"op":"get","context":w.context,"requestId":"closed-late"})
            )
            .unwrap()["status"],
        "invalidated"
    );
    std::thread::sleep(std::time::Duration::from_millis(1300));
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["views"]
            .as_array()
            .unwrap()
            .len(),
        count
    );
}
#[test]
fn saved_default_survives_provider_stop_and_unsupported_old_plugin_is_unavailable() {
    let f = Fixture::new();
    f.actions();
    f.load().unwrap();
    let saved = fs::read(f.root.join("data/ui-layout.json")).unwrap();
    f.core.unload("test.ui").unwrap();
    let snapshot = f.core.ui_snapshot("main").unwrap();
    assert_eq!(snapshot["defaultCreateAction"], "test.ui:create");
    assert_eq!(snapshot["actions"]["test.ui:create"]["available"], false);
    assert_eq!(fs::read(f.root.join("data/ui-layout.json")).unwrap(), saved);
    let old = Fixture::new();
    old.actions();
    let manifest_path = old.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["apiVersion"] = json!("1");
    fs::write(manifest_path, manifest.to_string()).unwrap();
    assert!(old.load().is_err());
    let snapshot = old.core.ui_snapshot("main").unwrap();
    assert_eq!(snapshot["actions"].get("test.ui:create"), None);
    assert!(snapshot["defaultCreateAction"].is_null());
}
#[test]
fn action_declaration_validates_ids_titles_versions_and_default_count() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for actions in [
        json!([{"id":"bad:id","title":"x","dataVersion":1,"command":"fixture.open.v1"}]),
        json!([{"id":"a","title":" ","dataVersion":1,"command":"fixture.open.v1"}]),
        json!([{"id":"a","title":"x","dataVersion":0,"command":"fixture.open.v1"}]),
        json!([{"id":"a","title":"x","dataVersion":1,"command":"fixture.open.v1"},{"id":"a","title":"y","dataVersion":1,"command":"fixture.open.v1"}]),
        json!([{"id":"a","title":"x","dataVersion":1,"command":"fixture.open.v1","defaultCreate":true},{"id":"b","title":"y","dataVersion":1,"command":"fixture.open.v1","defaultCreate":true}]),
    ] {
        let mut m = original.clone();
        m["ui"]["actions"] = actions;
        fs::write(&path, m.to_string()).unwrap();
        assert!(
            serde_json::from_value::<sodeck::component_ui::Declaration>(m["ui"].clone())
                .unwrap()
                .validate(&f.plugin.canonicalize().unwrap())
                .is_err()
        );
    }
    fs::write(path, original.to_string()).unwrap();
    assert!(
        serde_json::from_value::<sodeck::component_ui::Declaration>(original["ui"].clone())
            .unwrap()
            .validate(&f.plugin.canonicalize().unwrap())
            .is_ok()
    );
}
#[test]
fn startup_default_is_stable_across_saved_plugin_order_and_queries_do_not_write() {
    let f = Fixture::new();
    f.actions();
    let second = f.root.join("second");
    fs::create_dir_all(second.join("ui")).unwrap();
    fs::copy(
        env!("CARGO_BIN_EXE_plugin-fixture"),
        second.join(format!("fixture{}", std::env::consts::EXE_SUFFIX)),
    )
    .unwrap();
    fs::write(second.join("ui/index.html"), "fixture").unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(f.plugin.join("plugin.json")).unwrap()).unwrap();
    manifest["id"] = json!("aaa.default");
    manifest["commands"]["handlers"] = json!(["second.open.v1"]);
    manifest["ui"]["actions"][0]["command"] = json!("second.open.v1");
    fs::write(second.join("mode"), "second-command").unwrap();
    fs::write(second.join("plugin.json"), manifest.to_string()).unwrap();
    f.core.add_plugin(&f.plugin).unwrap();
    f.core.add_plugin(&second).unwrap();
    {
        let _startup = STARTUP.lock().unwrap();
        f.core.start_enabled();
    }
    let path = f.root.join("data/ui-layout.json");
    let saved = fs::read(&path).unwrap();
    for _ in 0..2 {
        assert_eq!(
            f.core.ui_snapshot("main").unwrap()["defaultCreateAction"],
            "aaa.default:create"
        );
    }
    assert_eq!(fs::read(path).unwrap(), saved);
}
#[test]
fn accepted_behavior_follows_workspace_ownership_and_disconnect_fences_new_creation() {
    let f = Fixture::new();
    f.actions();
    f.load().unwrap();
    let w = f.open("moving-action");
    let core = f.core.clone();
    let context = w.context.clone();
    let action = std::thread::spawn(move || {
        core.command_host_request("main",&json!({"context":context,"requestId":"moving","op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create","payload":{"delayMs":500}})).unwrap()
    });
    let marker = f.root.join("data/plugin-data/test.ui/command-count");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !marker.exists() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(f
        .core
        .command_host_request(
            "main",
            &json!({"context":w.context,"requestId":"second","op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create"})
        )
        .is_ok());
    let movement = f
        .core
        .prepare_workspace_move(
            "main",
            &w.context.workspace_id,
            "moved",
            0,
            "action-move".into(),
            true,
        )
        .unwrap();
    f.core.workspace_state().ready("moved").unwrap();
    f.core.commit_workspace_move(&movement).unwrap();
    f.core.workspace_changed();
    let result = f.wait_action("moved", &w.context, "moving", action.join().unwrap());
    assert_eq!(result["status"], "completed");
    let query = json!({"op":"get","context":w.context,"requestId":"moving"});
    assert!(f.core.command_host_request("main", &query).is_err());
    assert_eq!(
        f.core.command_host_request("moved", &query).unwrap()["viewId"],
        result["viewId"]
    );
    f.core.workspace_state().disconnected(&w.context).unwrap();
    f.core.workspace_changed();
    assert!(f
        .core
        .command_host_request(
            "moved",
            &json!({"context":w.context,"requestId":"offline","op":"submit","name":"terminal.open.v1","actionKey":"test.ui:create"})
        )
        .is_err());
    assert_eq!(
        f.core.command_host_request("moved", &query).unwrap()["status"],
        "completed"
    );
    let next = f
        .core
        .workspace_state()
        .reconnect(&w.context, "next".into(), "next".into(), None)
        .unwrap();
    f.core.workspace_changed();
    assert!(f.core.command_host_request("moved", &query).is_err());
    assert!(f
        .core
        .command_host_request(
            "moved",
            &json!({"op":"get","context":next,"requestId":"moving"})
        )
        .is_err());
    {
        let mut state = f.core.workspace_state();
        state.ready("main").unwrap();
        let m = state
            .prepare(
                "moved",
                &w.context.workspace_id,
                "main",
                0,
                "action-return".into(),
            )
            .unwrap();
        state.commit(&m).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let ids = self.core.workspace_state().ids();
        if let Ok(plan) = self.core.ui_close_prepare("main", ids, None) {
            let _ = self.finish(&plan, "discard");
        }
        let _ = self.core.shutdown();
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
fn plugin_request_can_reenter_the_same_plugin_without_blocking_its_response_reader() {
    use std::{sync::mpsc, time::Duration};
    let f = Fixture::new();
    f.load().unwrap();
    let workspace = f.open("RPC");
    let state = f.core.ui_snapshot("main").unwrap();
    let view_id = state["workspaces"][&workspace.context.workspace_id]["host"]["sidebars"]["left"]
        ["top"]["activeViewId"]
        .as_str()
        .unwrap()
        .to_owned();
    let surface = f.core.ui_attach("main", &view_id).unwrap();
    let token = surface["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("main", token).unwrap();
    let weak = Arc::downgrade(&f.core);
    let (sent, received) = mpsc::sync_channel(1);
    f.core.set_listener(Arc::new(move |name, payload| {
        if name == "core-message" && payload["title"] == "RPC reentry" {
            let result = weak.upgrade().unwrap().ui_attach("main", &view_id);
            let _ = sent.send(result);
        }
    }));
    let result = f.core.ui_event("main", token, json!({"rpc":"reentry"}));
    let nested = received.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(nested.is_ok(), "nested mount failed: {nested:?}");
    assert_eq!(result.unwrap()["reentered"], true);
}
#[test]
fn concurrent_plugin_responses_keep_their_request_ids_when_completed_out_of_order() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let f = Fixture::new();
    let token = f.surface();
    let core = f.core.clone();
    let first_token = token.clone();
    let first = thread::spawn(move || core.ui_event("main", &first_token, json!({"rpc":"defer"})));
    let path = f.root.join("data/plugin-data/test.ui/deferred");
    let deadline = Instant::now() + Duration::from_secs(3);
    while !path.exists() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        f.core
            .ui_event("main", &token, json!({"rpc":"release"}))
            .unwrap()["order"],
        2
    );
    assert_eq!(first.join().unwrap().unwrap()["order"], 1);
}
#[test]
fn missing_plugin_reply_times_out_without_preventing_further_requests() {
    let f = Fixture::new();
    let token = f.surface();
    let started = std::time::Instant::now();
    assert!(f
        .core
        .ui_event("main", &token, json!({"rpc":"ignore"}))
        .unwrap_err()
        .message
        .contains("超时"));
    assert!(started.elapsed() < std::time::Duration::from_secs(6));
    assert!(f
        .core
        .ui_event("main", &token, json!({"text":"still usable"}))
        .is_ok());
}
#[test]
fn stopping_a_plugin_cancels_waiting_requests_before_their_timeout() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let f = Fixture::new();
    let token = f.surface();
    let core = f.core.clone();
    let waiting = thread::spawn(move || core.ui_event("main", &token, json!({"rpc":"defer"})));
    let path = f.root.join("data/plugin-data/test.ui/deferred");
    let deadline = Instant::now() + Duration::from_secs(3);
    while !path.exists() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    let started = Instant::now();
    f.core.unload("test.ui").unwrap();
    assert!(waiting.join().unwrap().is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
}
#[test]
fn plugin_exit_releases_pending_call_instead_of_waiting_for_its_timeout() {
    let f = Fixture::new();
    let token = f.surface();
    let started = std::time::Instant::now();
    assert!(f
        .core
        .ui_event("main", &token, json!({"rpc":"exit"}))
        .is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !f.core.snapshot().plugins[0].cleanup_complete {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
#[test]
fn rpc_errors_distinguish_parameters_unknown_methods_and_persistence_failures() {
    let f = Fixture::new();
    let token = f.surface();
    let path = f.root.join("data/messages.json");
    // Initialization publishes one fixture message; wait for its acknowledgement.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while f.core.messages().is_empty() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let result = f
        .core
        .ui_event("main", &token, json!({"rpc":"probe"}))
        .unwrap();
    assert_eq!(result["probe-invalid"]["error"]["code"], -32602);
    assert_eq!(result["probe-unknown"]["error"]["code"], -32601);
    assert_eq!(result["probe-storage"]["error"]["code"], -32000);
    fs::remove_dir(&path).unwrap();
}
#[test]
fn external_manifest_ui_is_optional_but_invalid_paths_and_duplicates_are_rejected() {
    let f = Fixture::new();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(f.plugin.join("plugin.json")).unwrap()).unwrap();
    manifest["ui"]["entry"] = json!("../outside.html");
    fs::write(f.plugin.join("plugin.json"), manifest.to_string()).unwrap();
    assert!(f.core.add_plugin(&f.plugin).is_err());
    manifest["ui"]["entry"] = json!("ui/index.html");
    manifest["ui"]["views"][1]["id"] = json!("browser");
    fs::write(f.plugin.join("plugin.json"), manifest.to_string()).unwrap();
    assert!(f.core.add_plugin(&f.plugin).is_err());
    manifest.as_object_mut().unwrap().remove("ui");
    fs::write(f.plugin.join("plugin.json"), manifest.to_string()).unwrap();
    assert!(f.load().is_ok());
}
#[test]
fn defaults_resource_identity_retry_and_move_preserve_view_and_reject_old_surface() {
    let f = Fixture::new();
    let a = f.open("A");
    let b = f.open("B");
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["definitions"],
        json!({})
    );
    // A plugin arriving after workspace initialization does not steal focus.
    f.load().unwrap();
    let state = f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        state["workspaces"][&a.context.workspace_id]["views"],
        json!([])
    );
    let c = f.open("C");
    let state = f.core.ui_snapshot("main").unwrap();
    let browser = state["workspaces"][&c.context.workspace_id]["host"]["sidebars"]["left"]["top"]
        ["activeViewId"]
        .as_str()
        .unwrap();
    assert!(f
        .core
        .ui_action("main", &c.context, json!({"op":"select","viewId":browser}))
        .is_ok());
    assert_eq!(
        state["workspaces"][&c.context.workspace_id]["views"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let action = json!({"op":"open","key":"test.ui:editor","resourceKey":"/etc/Case","requestId":"same-click"});
    let one = f
        .core
        .ui_action("main", &a.context, action.clone())
        .unwrap();
    let retry = f
        .core
        .ui_action("main", &a.context, action.clone())
        .unwrap();
    assert_eq!(one, retry);
    assert_ne!(one, f.core.ui_action("main", &b.context, action).unwrap());
    let id = one["viewId"].as_str().unwrap();
    let mount = f.core.ui_attach("main", id).unwrap();
    let old = mount["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("main", old).unwrap();
    f.core
        .ui_event("main", old, json!({"text":"draft A"}))
        .unwrap();
    let movement = f
        .core
        .prepare_workspace_move(
            "main",
            &a.context.workspace_id,
            "child",
            0,
            "move".into(),
            true,
        )
        .unwrap();
    f.core.workspace_state().ready("child").unwrap();
    f.core.commit_workspace_move(&movement).unwrap();
    assert!(f
        .core
        .ui_event("main", old, json!({"text":"stale"}))
        .is_err());
    let remount = f.core.ui_attach("child", id).unwrap();
    assert_eq!(remount["data"]["text"], "draft A");
}
#[test]
fn save_failure_cancels_whole_close_and_layout_is_persisted_without_sessions() {
    let f = Fixture::new();
    f.load().unwrap();
    let a = f.open("A");
    f.core.ui_snapshot("main").unwrap();
    let mut ids = vec![];
    for (index, text) in ["draft", "fail"].iter().enumerate() {
        let result=f.core.ui_action("main",&a.context,json!({"op":"open","key":"test.ui:editor","resourceKey":format!("/{index}"),"requestId":format!("open{index}")})).unwrap();
        let id = result["viewId"].as_str().unwrap();
        let mount = f.core.ui_attach("main", id).unwrap();
        let surface = mount["surfaceId"].as_str().unwrap();
        f.core.ui_surface_ready("main", surface).unwrap();
        f.core
            .ui_event("main", surface, json!({"text":text}))
            .unwrap();
        ids.push(id.to_owned());
    }
    let plan = f
        .core
        .ui_close_prepare("main", vec![a.context.workspace_id.clone()], None)
        .unwrap();
    assert_eq!(plan["dirty"].as_array().unwrap().len(), 2);
    assert!(f
        .core
        .ui_action(
            "main",
            &a.context,
            json!({"op":"open","key":"test.ui:terminal","requestId":"during-close"})
        )
        .is_err());
    assert!(f.finish(&plan, "save").is_err());
    let state = f.core.ui_snapshot("main").unwrap();
    assert!(ids
        .iter()
        .all(|id| state["workspaces"][&a.context.workspace_id]["views"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == *id)));
    f.core
        .ui_action(
            "main",
            &a.context,
            json!({"op":"preference","key":"test.ui:browser","side":"right","zone":"top","pinned":false}),
        )
        .unwrap();
    f.core.ui_state().save_widths(300, 280).unwrap();
    let disk = fs::read_to_string(f.root.join("data/ui-layout.json")).unwrap();
    assert!(disk.contains("right"));
    assert!(!disk.contains("connectionId"));
    assert!(!disk.contains("draft"));
    let restored = sodeck::component_ui::Runtime::open(&f.root.join("data")).unwrap();
    assert_eq!(restored.widths(), (300, 280));
}

fn v2_fixture() -> Fixture {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["ui"].as_object_mut().unwrap().remove("apiVersion");
    manifest["ui"]["views"][1]["locateEntry"] = json!(true);
    manifest["ui"]["views"][1]["defaultPinned"] = json!(true);
    fs::write(path, manifest.to_string()).unwrap();
    f.load().unwrap();
    f
}
#[test]
fn per_view_entry_is_validated_persisted_and_resolved_independently() {
    let f = Fixture::new();
    let manifest_path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["ui"]["views"][1]["entry"] = json!("../outside.html");
    fs::write(&manifest_path, manifest.to_string()).unwrap();
    assert!(f.load().is_err());
    fs::write(f.plugin.join("ui/detail.html"), "detail").unwrap();
    manifest["ui"]["views"][1]["entry"] = json!("ui/detail.html");
    fs::write(&manifest_path, manifest.to_string()).unwrap();
    f.load().unwrap();
    let _ = f.open("entry");
    let ui = f.core.ui_state();
    assert_eq!(ui.definitions["test.ui:terminal"].entry, "ui/detail.html");
    assert_eq!(ui.definitions["test.ui:browser"].entry, "ui/index.html");
    let json = serde_json::to_string(&ui.definitions["test.ui:terminal"]).unwrap();
    assert_eq!(json.matches("\"entry\"").count(), 1);
    drop(ui);
    let installed = f.core.snapshot().plugins;
    assert_eq!(
        serde_json::to_value(&installed[0].manifest).unwrap()["ui"]["views"][1]["entry"],
        "ui/detail.html"
    );
}
#[test]
fn asynchronous_busy_updates_only_notify_real_changes() {
    let f = v2_fixture();
    let w = f.open("metadata");
    let (id, _) = page(&f, &w.context, "main", "/changes", None);
    let instance = f.core.ui_state().workspaces[&w.context.workspace_id].views[0]
        .plugin_instance_id
        .clone();
    let notifications = Arc::new(AtomicUsize::new(0));
    let observed = notifications.clone();
    f.core.set_listener(Arc::new(move |name, _| {
        if name == "workspaces-changed" {
            observed.fetch_add(1, Ordering::Relaxed);
        }
    }));
    for (busy, count) in [(false, 0), (true, 1), (true, 1), (false, 2)] {
        let update = json!({"viewId":id,"metadata":{"busy":busy}});
        f.core
            .ui_process_update("test.ui", &instance, &update)
            .unwrap();
        assert_eq!(notifications.load(Ordering::Relaxed), count);
    }
}

#[test]
fn asynchronous_busy_updates_survive_inflight_metadata_replies() {
    let f = v2_fixture();
    let w = f.open("metadata-order");
    for method in ["ui.event", "ui.getView", "ui.beforeClose"] {
        let opened = f
            .core
            .ui_action(
                "main",
                &w.context,
                json!({
                    "op":"open", "key":"test.ui:editor", "resourceKey":method, "requestId":method,
                    "params":{"interleaveBusy":method}
                }),
            )
            .unwrap();
        let id = opened["viewId"].as_str().unwrap();
        let view = || {
            f.core.ui_state().workspaces[&w.context.workspace_id]
                .views
                .iter()
                .find(|v| v.id == id)
                .unwrap()
                .clone()
        };
        let mount = f.core.ui_attach("main", id).unwrap();
        let token = mount["surfaceId"].as_str().unwrap();
        f.core.ui_surface_ready("main", token).unwrap();
        if method == "ui.getView" {
            assert_eq!(mount["view"]["busy"], true);
        } else if method == "ui.event" {
            f.core
                .ui_event("main", token, json!({"text":"draft"}))
                .unwrap();
            assert!(view().dirty, "non-busy fields must still be committed");
        } else if method == "ui.beforeClose" {
            let plan = f
                .core
                .ui_close_prepare("main", vec![], Some(id.into()))
                .unwrap();
            assert!(plan["dirty"].as_array().unwrap().is_empty());
            assert!(
                !view().busy,
                "a frozen push must not change the close decision"
            );
            f.finish(&plan, "cancel").unwrap();
        }
        assert!(view().busy, "lost asynchronous busy during {method}");
    }
}

#[test]
fn frozen_busy_updates_preserve_close_checks_and_resume_after_host_loss() {
    let f = v2_fixture();
    let w = f.open("frozen-metadata");
    let (id, _) = page(&f, &w.context, "main", "/freeze", None);
    let view = || {
        f.core.ui_state().workspaces[&w.context.workspace_id]
            .views
            .iter()
            .find(|v| v.id == id)
            .unwrap()
            .clone()
    };
    let instance = view().plugin_instance_id;
    let push = |metadata: Value| {
        f.core.ui_process_update(
            "test.ui",
            &instance,
            &json!({"viewId":id,"metadata":metadata}),
        )
    };
    let prepare = || {
        f.core
            .ui_close_prepare("main", vec![], Some(id.clone()))
            .unwrap()
    };

    let plan = prepare();
    for invalid in [
        json!({"busy":true,"dirty":true}),
        json!({"busy":1}),
        json!({"title":"changed"}),
    ] {
        assert!(push(invalid).is_err());
    }
    assert_eq!(push(json!({"busy":true})).unwrap()["accepted"], true);
    assert!(!view().busy && !view().dirty);
    // This recheck starts after the push and reports idle. Cancelling must not resurrect it.
    let result = f
        .core
        .ui_close_poll("main", plan["token"].as_str().unwrap(), true)
        .unwrap();
    assert!(result["waiting"].as_array().unwrap().is_empty());
    f.finish(&plan, "cancel").unwrap();
    assert!(!view().busy);

    let plan = prepare();
    for busy in [true, false] {
        push(json!({"busy":busy})).unwrap();
        assert!(!view().busy);
    }
    f.finish(&plan, "cancel").unwrap();
    assert!(!view().busy);

    let _plan = prepare();
    push(json!({"busy":true})).unwrap();
    f.core.close_host_lost("main");
    assert!(view().busy);

    let plan = prepare();
    push(json!({"busy":true})).unwrap();
    f.finish(&plan, "discard").unwrap();
    assert!(push(json!({"busy":false})).is_err());
}

#[test]
fn private_view_changes_are_versioned_directed_and_retried_until_the_matching_ack() {
    use sodeck::component_ui::dispatch;
    use std::time::Duration;
    let f = changes_fixture();
    let w = f.open("notify");
    let (id, token) = page(&f, &w.context, "main", "/watch", None);
    let (send, events) = std::sync::mpsc::channel();
    f.core.set_listener(Arc::new(move |name, event| {
        if matches!(name, "component-view-changed" | "workspaces-changed") {
            let _ = send.send(event);
        }
    }));
    assert_eq!(
        f.core.ui_read("main", &token, json!({})).unwrap()["observe"],
        true
    );
    let notify = |revision: &str, context: Value| {
        f.core.ui_event("main",&token,json!({
        "rpc":"ui.changed","params":{"viewId":id,"expectedContext":context,"revision":revision}
    })).unwrap()
    };
    let send = |revision: &str| {
        assert_eq!(
            notify(revision, json!(w.context)),
            json!({"accepted":true,"revision":revision})
        )
    };
    let receive = |revision: &str| {
        let message = events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(
            message,
            json!({"windowId":"main","surfaceId":token,"viewId":id,"context":w.context,"revision":revision})
        );
        message
    };
    for invalid in ["", "-1", "+1", "00", "18446744073709551616"] {
        assert_eq!(
            notify(invalid, json!(w.context))["rpcError"]["code"],
            -32602
        );
    }
    let mut stale = w.context.clone();
    stale.connection_id.push('x');
    assert_eq!(
        notify("1", json!(stale))["rpcError"]["data"]["code"],
        "staleContext"
    );
    let first = "9007199254740993";
    let second = "18446744073709551615";
    send(first);
    let old = receive(first);
    receive(first);
    send(second);
    let current = receive(second);
    let ack = |window, payload| dispatch(&f.core, window, "viewChangedAck", payload);
    assert!(ack("wrong", current.clone()).is_err());
    for (name, value) in [
        ("viewId", json!("other")),
        ("surfaceId", json!("other")),
        ("context", json!(stale)),
    ] {
        let mut wrong = current.clone();
        wrong[name] = value;
        assert!(ack("main", wrong).is_err());
    }
    ack("main", old).unwrap();
    receive(second);
    ack("main", current.clone()).unwrap();
    ack("main", current).unwrap();
    send(first);
    send(second);
    assert!(events.recv_timeout(Duration::from_millis(1100)).is_err());
}

fn changes_fixture() -> Fixture {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["apiVersion"] = json!("2.5");
    fs::write(&path, manifest.to_string()).unwrap();
    fs::write(f.plugin.join("mode"), "view-changes").unwrap();
    f.load().unwrap();
    f
}

#[test]
fn private_view_changes_follow_the_active_surface_through_freeze_rollback_move_and_remount() {
    use sodeck::component_ui::dispatch;
    use sodeck::workbench_move::{Destination, Scope};
    use std::time::Duration;
    let f = changes_fixture();
    let w = f.open("observe");
    let (id, original) = page(&f, &w.context, "main", "/changes", None);
    let (_, control) = page(&f, &w.context, "main", "/control", None);
    let (tx, events) = std::sync::mpsc::channel();
    f.core.set_listener(Arc::new(move |name, event| {
        if name == "component-view-changed" {
            let _ = tx.send(event);
        }
    }));
    let observed = |window: &str, token: &str| {
        f.core
            .ui_read(window, token, json!({"observe":true}))
            .unwrap()["observe"]
            == true
    };
    let notify = |revision: &str| {
        let response = f
            .core
            .ui_event(
                "main",
                &control,
                json!({"rpc":"ui.changed","params":{
                    "viewId":id,"expectedContext":w.context,"revision":revision
                }}),
            )
            .unwrap();
        assert_eq!(response["accepted"], true);
    };
    let receive = |window: &str, token: &str, revision: &str| {
        let message = events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(
            message,
            json!({"windowId":window,"surfaceId":token,"viewId":id,"context":w.context,"revision":revision})
        );
        message
    };
    let start = |request: &str, register| {
        f.core
            .prepare_workbench_move(
                "main",
                &w.context.workspace_id,
                "child",
                0,
                request.to_owned(),
                register,
                Scope::View { id: id.clone() },
                Destination::default(),
            )
            .unwrap()
    };
    let attach = || {
        let mount = f.core.ui_attach("child", &id).unwrap();
        assert_eq!(mount["capabilities"]["viewChanged"], true);
        let token = mount["surfaceId"].as_str().unwrap().to_owned();
        assert!(!observed("child", &token));
        f.core.ui_surface_ready("child", &token).unwrap();
        token
    };
    let plan = f
        .core
        .ui_close_prepare("main", vec![], Some(id.clone()))
        .unwrap();
    assert!(!observed("main", &original));
    notify("1");
    f.finish(&plan, "cancel").unwrap();
    assert!(observed("main", &original));

    let m = start("cancel-move", true);
    f.core.workspace_state().ready("child").unwrap();
    let candidate = attach();
    assert!(!observed("child", &candidate));
    assert!(observed("main", &original));
    notify("2");
    let old = receive("main", &original, "2");
    dispatch(&f.core, "main", "viewChangedAck", old.clone()).unwrap();
    f.core.begin_transfer_drain(&m).unwrap();
    f.core.transfer_drained("main", &m.token).unwrap();
    assert!(!observed("main", &original));
    notify("3");
    let restored = attach();
    assert!(!observed("child", &restored));
    f.core.cancel_workbench_move(&m);
    assert!(observed("main", &original));
    assert!(f.core.ui_read("child", &restored, json!({})).is_err());
    notify("4");
    dispatch(
        &f.core,
        "main",
        "viewChangedAck",
        receive("main", &original, "4"),
    )
    .unwrap();

    let m = start("commit-move", false);
    finish_transfer(&f, &m, std::slice::from_ref(&id));
    let moved = f.core.ui_state().mounted_surface(&id, "child").unwrap();
    assert!(observed("child", &moved));
    assert!(dispatch(&f.core, "main", "viewChangedAck", old).is_err());
    notify("5");
    let pending = receive("child", &moved, "5");
    f.core.ui_detach("child", &moved);
    notify("6");
    let remounted = attach();
    assert!(observed("child", &remounted));
    assert!(dispatch(&f.core, "child", "viewChangedAck", pending).is_err());
    notify("7");
    dispatch(
        &f.core,
        "child",
        "viewChangedAck",
        receive("child", &remounted, "7"),
    )
    .unwrap();
    assert!(events.recv_timeout(Duration::from_millis(350)).is_err());
}

#[test]
fn ui_read_bounds_local_pages_and_fences_detached_replies() {
    let f = v2_fixture();
    let w = f.open("read");
    let (id, token) = page(&f, &w.context, "main", "/read", None);
    f.core
        .ui_event("main", &token, json!({"text":"preserved"}))
        .unwrap();
    let metadata = || {
        let ui = f.core.ui_state();
        let v = ui.workspaces[&w.context.workspace_id]
            .views
            .iter()
            .find(|v| v.id == id)
            .unwrap();
        (v.title.clone(), v.dirty)
    };
    let title = metadata().0;
    assert!(f
        .core
        .ui_read("main", &token, json!({"observe":true}))
        .unwrap()["observe"]
        .is_null());
    let old = f
        .core
        .ui_event(
            "main",
            &token,
            json!({"rpc":"ui.changed",
        "params":{"viewId":id,"expectedContext":w.context,"revision":"1"}}),
        )
        .unwrap();
    assert!(old["rpcError"].is_object());
    assert_eq!(
        f.core
            .ui_read("main", &token, json!({"op":"window"}))
            .unwrap()["text"],
        "preserved"
    );
    assert_eq!(metadata().0, title);
    assert!(metadata().1);
    assert!(f
        .core
        .ui_read("main", &token, json!({"text":"x".repeat(25*1024)}))
        .is_err());
    assert!(f
        .core
        .ui_read("main", &token, json!({"oversized":true}))
        .is_err());
    assert!(f.core.ui_read("main", &token, json!([])).is_err());
    let core = f.core.clone();
    let read_token = token.clone();
    let pending =
        std::thread::spawn(move || core.ui_read("main", &read_token, json!({"delay":true})));
    let marker = f.root.join("data/plugin-data/test.ui/read-pending");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !marker.exists() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    f.core.ui_detach("main", &token);
    assert!(pending.join().unwrap().is_err());
}
#[test]
fn relocated_tool_entry_uses_actual_side_and_excludes_editor_locate_entry() {
    let f = v2_fixture();
    let w = f.open("tool-entry");
    let initial = f.core.ui_snapshot("main").unwrap();
    let id = initial["workspaces"][&w.context.workspace_id]["host"]["sidebars"]["left"]["top"]
        ["activeViewId"]
        .as_str()
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"dock","viewId":id,"side":"right","zone":"top"}),
        )
        .unwrap();
    let snapshot = f.core.ui_snapshot("main").unwrap();
    let tools = snapshot["workspaces"][&w.context.workspace_id]["tools"]
        .as_array()
        .expect("Core must project tool entries from actual placement");
    let browser = tools
        .iter()
        .find(|t| t["key"] == "test.ui:browser")
        .unwrap();
    assert_eq!(browser["location"]["side"], "right");
    assert_eq!(browser["viewId"], id);
    assert!(tools.iter().all(|t| t["key"] != "test.ui:terminal"));
}

#[test]
fn tool_toggle_and_hide_use_actual_dock_after_moving_without_changing_default_side() {
    let f = v2_fixture();
    let w = f.open("actual-dock");
    let id = f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap()
        .sidebars
        .left
        .top
        .view_ids()[0]
        .clone();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"dock","viewId":id,"side":"right","zone":"top"}),
        )
        .unwrap();
    assert_eq!(
        f.core.ui_state().workspaces[&w.context.workspace_id].preferences["test.ui:browser"].side,
        "left"
    );
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"toggle","key":"test.ui:browser","requestId":"toggle-actual"}),
        )
        .unwrap();
    assert!(f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap()
        .sidebars
        .right
        .top
        .expanded_key
        .is_none());
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"open","key":"test.ui:browser","requestId":"reveal-actual"}),
        )
        .unwrap();
    f.core
        .ui_action("main", &w.context, json!({"op":"hideTool","viewId":id}))
        .unwrap();
    let state = f.core.ui_state();
    let host = state.workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap();
    assert!(
        host.sidebars.right.top.view_ids().contains(&id)
            && host.sidebars.right.top.expanded_key.is_none()
    );
    assert!(!host.sidebars.left.top.view_ids().contains(&id));
}

#[test]
fn tool_slots_move_without_creating_views_and_receipts_preserve_the_committed_result() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["ui"].as_object_mut().unwrap().remove("apiVersion");
    for id in ["second", "third"] {
        manifest["ui"]["views"].as_array_mut().unwrap().push(json!({"id":id,"title":id,"icon":"folder","container":"sidebar","instancePolicy":"perWorkspace","defaultPinned":true}));
    }
    fs::write(path, manifest.to_string()).unwrap();
    f.load().unwrap();
    let w = f.open("slot-move");
    let other = f.open("untouched-server");
    let snapshot =
        || f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id].clone();
    let before = snapshot();
    let unchanged = f.core.ui_snapshot("main").unwrap()["workspaces"][&other.context.workspace_id]
        ["host"]
        .clone();
    let action = json!({"op":"moveTool","requestId":"empty-slot","key":"test.ui:second","side":"right","zone":"top","beforeKey":null,"revision":before["host"]["revision"],"hostId":before["host"]["id"]});
    let result = f
        .core
        .ui_action("main", &w.context, action.clone())
        .unwrap();
    assert_eq!(result["status"], "completed");
    assert_eq!(result["persistence"], "saved");
    let moved = snapshot();
    assert_eq!(
        moved["views"].as_array().unwrap().len(),
        before["views"].as_array().unwrap().len()
    );
    assert!(moved["host"]["sidebars"]["right"]["top"]["activeViewId"].is_null());
    assert!(moved["host"]["sidebars"]["right"]["top"]["entries"][0]["viewId"].is_null());
    assert_eq!(
        f.core
            .ui_action("main", &w.context, action.clone())
            .unwrap(),
        result
    );
    assert_eq!(
        f.core.workbench_move_status("main", "empty-slot").unwrap(),
        result
    );
    assert!(f
        .core
        .workbench_move_status("other-window", "empty-slot")
        .is_err());
    let mut conflict = action.clone();
    conflict["side"] = json!("left");
    assert!(f.core.ui_action("main", &w.context, conflict).is_err());
    let mut stale = action;
    stale["requestId"] = json!("stale-slot");
    assert_eq!(
        f.core.ui_action("main", &w.context, stale).unwrap()["status"],
        "failed"
    );
    assert_eq!(snapshot()["host"], moved["host"]);
    for (request, key, side, before_key) in [
        ("editor-slot", "test.ui:terminal", "right", Value::Null),
        ("bad-before", "test.ui:third", "right", json!("missing")),
        ("bad-side", "test.ui:third", "bottom", Value::Null),
    ] {
        assert_eq!(f.core.ui_action("main", &w.context, json!({"op":"moveTool","requestId":request,"key":key,"side":side,"zone":"top","beforeKey":before_key,"revision":moved["host"]["revision"],"hostId":moved["host"]["id"]})).unwrap()["status"], "failed");
        assert_eq!(snapshot()["host"], moved["host"]);
    }
    let opened = f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"open","key":"test.ui:second","requestId":"open-moved"}),
        )
        .unwrap()["viewId"]
        .clone();
    assert_eq!(
        snapshot()["host"]["sidebars"]["right"]["top"]["activeViewId"],
        opened
    );
    let state = snapshot();
    f.core.ui_action("main", &w.context, json!({"op":"moveTool","requestId":"visible-slot","key":"test.ui:browser","side":"right","zone":"top","beforeKey":"test.ui:second","revision":state["host"]["revision"],"hostId":state["host"]["id"]})).unwrap();
    let state = snapshot();
    assert!(state["host"]["sidebars"]["left"]["top"]["activeViewId"].is_null());
    assert_eq!(
        state["host"]["sidebars"]["right"]["top"]["activeViewId"],
        before["host"]["sidebars"]["left"]["top"]["activeViewId"]
    );
    assert_eq!(
        state["host"]["sidebars"]["right"]["top"]["entries"][0]["definitionKey"],
        "test.ui:browser"
    );
    f.core.ui_action("main", &w.context, json!({"op":"moveTool","requestId":"hidden-slot","key":"test.ui:second","side":"left","zone":"top","beforeKey":"test.ui:third","revision":state["host"]["revision"],"hostId":state["host"]["id"]})).unwrap();
    assert!(snapshot()["host"]["sidebars"]["left"]["top"]["activeViewId"].is_null());
    assert_eq!(
        snapshot()["host"]["sidebars"]["right"]["top"]["activeViewId"],
        before["host"]["sidebars"]["left"]["top"]["activeViewId"]
    );
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["workspaces"][&other.context.workspace_id]["host"],
        unchanged
    );
    let text = fs::read_to_string(f.root.join("data/workbench-layout.json")).unwrap();
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["schemaVersion"], 3);
    assert_eq!(
        saved["servers"][&w.context.server_id]["hosts"]["0"]["tools"]["test.ui:third"]["visible"],
        false
    );
    assert!(!text.contains(opened.as_str().unwrap()));
    let plan = f
        .core
        .ui_close_prepare("main", vec![w.context.workspace_id.clone()], None)
        .unwrap();
    f.finish(&plan, "discard").unwrap();
    assert_eq!(
        f.core.workbench_move_status("main", "empty-slot").unwrap()["status"],
        "completed"
    );
    let reopened = f
        .core
        .accept_connected(ConnectedSession {
            server_id: w.context.server_id,
            connection_id: "reopened-slot".into(),
            endpoint: w.endpoint,
        })
        .unwrap();
    let restored =
        f.core.ui_snapshot("main").unwrap()["workspaces"][&reopened.context.workspace_id].clone();
    assert_eq!(
        restored["host"]["sidebars"]["left"]["top"]["entries"][0]["definitionKey"],
        "test.ui:second"
    );
    assert!(restored["host"]["sidebars"]["left"]["top"]["viewIds"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(restored["views"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["definitionKey"] != "test.ui:second" && v["definitionKey"] != "test.ui:third"));
}

#[test]
fn local_tool_save_failure_and_deferred_save_retry_never_replay_the_move() {
    let f = v2_fixture();
    let w = f.open("save-slot");
    let path = f.root.join("data/workbench-layout.json");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let revision = f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]
        ["host"]["revision"]
        .clone();
    let result = f.core.ui_action("main", &w.context, json!({"op":"moveTool","requestId":"failed-save","key":"test.ui:browser","side":"right","zone":"top","revision":revision,"hostId":f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["host"]["id"]})).unwrap();
    assert_eq!(result["status"], "completed");
    assert_eq!(result["persistence"], "failed");
    assert!(f.core.ui_snapshot("main").unwrap()["layoutSaveError"].is_string());
    fs::remove_dir(&path).unwrap();
    assert_eq!(
        sodeck::component_ui::dispatch(&f.core, "main", "retryLayoutSave", json!({})).unwrap()
            ["persistence"],
        "saved"
    );
    assert!(f.core.ui_snapshot("main").unwrap()["layoutSaveError"].is_null());
    assert_eq!(
        f.core.workbench_move_status("main", "failed-save").unwrap()["persistence"],
        "saved"
    );
    let other = f.open("closing-other");
    let plan = f
        .core
        .ui_close_prepare("main", vec![other.context.workspace_id.clone()], None)
        .unwrap();
    let revision = f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]
        ["host"]["revision"]
        .clone();
    let result = f.core.ui_action("main", &w.context, json!({"op":"moveTool","requestId":"deferred-save","key":"test.ui:browser","side":"left","zone":"top","revision":revision,"hostId":f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["host"]["id"]})).unwrap();
    assert_eq!(result["persistence"], "pending");
    f.finish(&plan, "cancel").unwrap();
    sodeck::component_ui::dispatch(&f.core, "main", "retryLayoutSave", json!({})).unwrap();
    assert_eq!(
        f.core
            .workbench_move_status("main", "deferred-save")
            .unwrap()["persistence"],
        "saved"
    );
    assert_eq!(
        f.core.ui_snapshot("main").unwrap()["workspaces"][&w.context.workspace_id]["host"]
            ["revision"],
        result["revision"]
    );
}

#[test]
fn page_split_preserves_only_the_intended_empty_source_and_merge_keeps_instances() {
    for axis in ["x", "y"] {
        let f = v2_fixture();
        let w = f.open("page-split");
        let state = f.core.ui_state();
        let workspace = &state.workspaces[&w.context.workspace_id];
        let host = workspace.host("main").unwrap();
        let original = host.focused_group_id.clone();
        let page = host.groups[&original].view_ids[0].clone();
        let views = workspace.views.clone();
        drop(state);
        let split = f
            .core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"split","axis":axis,"groupId":original,"viewId":page}),
            )
            .unwrap()["groupId"]
            .as_str()
            .unwrap()
            .to_owned();
        let state = f.core.ui_state();
        let host = state.workspaces[&w.context.workspace_id]
            .host("main")
            .unwrap();
        assert_eq!(host.groups.len(), 2);
        assert!(host.groups[&original].view_ids.is_empty());
        assert!(host.groups[&original].explicit_empty);
        assert_eq!(host.groups[&split].view_ids, [page.clone()]);
        let revision = host.revision;
        drop(state);
        assert!(f.core.ui_action("main", &w.context, json!({"op":"mergeGroup","sourceGroupId":split,"groupId":original,"revision":revision-1})).is_err());
        f.core.ui_action("main", &w.context, json!({"op":"mergeGroup","sourceGroupId":split,"groupId":original,"revision":revision})).unwrap();
        let state = f.core.ui_state();
        let workspace = &state.workspaces[&w.context.workspace_id];
        assert_eq!(workspace.host("main").unwrap().groups.len(), 1);
        assert_eq!(
            serde_json::to_value(&workspace.views).unwrap(),
            serde_json::to_value(&views).unwrap()
        );
        drop(state);
        // A populated explicit-empty group becomes ordinary again and prunes on its last move.
        let empty = f
            .core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"split","axis":axis,"groupId":original}),
            )
            .unwrap()["groupId"]
            .as_str()
            .unwrap()
            .to_owned();
        f.core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"moveView","viewId":page,"groupId":empty}),
            )
            .unwrap();
        let state = f.core.ui_state();
        let host = state.workspaces[&w.context.workspace_id]
            .host("main")
            .unwrap();
        assert_eq!(host.groups.len(), 1);
        assert!(!host.groups[&empty].explicit_empty);
        drop(state);
        let key = &views.iter().find(|v| v.id == page).unwrap().definition_key;
        let other = f
            .core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"open","key":key,"groupId":empty,"requestId":"second-page"}),
            )
            .unwrap()["viewId"]
            .as_str()
            .unwrap()
            .to_owned();
        let split = f
            .core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"split","axis":axis,"groupId":empty,"viewId":page}),
            )
            .unwrap()["groupId"]
            .as_str()
            .unwrap()
            .to_owned();
        let state = f.core.ui_state();
        let host = state.workspaces[&w.context.workspace_id]
            .host("main")
            .unwrap();
        assert!(
            !host.groups[&empty].explicit_empty,
            "Moving one of several pages must not pin its source open"
        );
        drop(state);
        f.core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"moveView","viewId":other,"groupId":split}),
            )
            .unwrap();
        assert_eq!(
            f.core.ui_state().workspaces[&w.context.workspace_id]
                .host("main")
                .unwrap()
                .groups
                .len(),
            1
        );
    }
}

#[test]
fn layout_memory_restores_empty_groups_and_tools_without_runtime_identities() {
    let f = v2_fixture();
    let w = f.open("remember-layout");
    let group = f
        .core
        .ui_action("main", &w.context, json!({"op":"split","axis":"y"}))
        .unwrap()["groupId"]
        .as_str()
        .unwrap()
        .to_owned();
    let state = f.core.ui_snapshot("main").unwrap();
    let tool = state["workspaces"][&w.context.workspace_id]["host"]["sidebars"]["left"]["top"]
        ["activeViewId"]
        .as_str()
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"moveView","viewId":tool,"groupId":group}),
        )
        .unwrap();
    let state = f.core.ui_snapshot("main").unwrap();
    let split = state["workspaces"][&w.context.workspace_id]["host"]["center"]["id"]
        .as_str()
        .unwrap();
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"splitRatio","splitId":split,"ratio":0.65}),
        )
        .unwrap();
    let path = f.root.join("data/workbench-layout.json");
    let text = fs::read_to_string(&path).unwrap();
    for value in [
        &w.context.workspace_id,
        &w.context.connection_id,
        tool,
        split,
    ] {
        assert!(!text.contains(value));
    }
    let memory = sodeck::workbench_memory::Memory::open(&f.root.join("data"));
    assert!(memory.error.is_none());
    let saved = memory.primary(&w.context.server_id).unwrap();
    let host = saved.seed("new-container".into()).unwrap();
    assert_eq!(host.groups.len(), 2);
    assert!(host.view_ids().is_empty());
    assert_eq!(serde_json::to_value(&host.center).unwrap()["ratio"], 0.65);
    assert!(saved.tools["test.ui:browser"].group().is_some());
    assert!(f.root.join("data/workbench-layout.json.bak").exists());
    let plan = f
        .core
        .ui_close_prepare("main", vec![w.context.workspace_id.clone()], None)
        .unwrap();
    f.finish(&plan, "discard").unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        text,
        "server close preserves its last configured containers"
    );
    let reopened = f
        .core
        .accept_connected(ConnectedSession {
            server_id: w.context.server_id,
            connection_id: "new-session".into(),
            endpoint: w.endpoint,
        })
        .unwrap();
    let ui = f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        ui["workspaces"][&reopened.context.workspace_id]["host"]["groups"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    assert!(ui["workspaces"][&reopened.context.workspace_id]["views"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["resourceKey"].is_null()));
}

#[test]
fn corrupt_or_unknown_layout_is_preserved_and_does_not_disable_workbench() {
    let f = Fixture::new();
    let root = f.root.join("invalid-layout");
    fs::create_dir_all(&root).unwrap();
    for original in ["{broken", "{\"schemaVersion\":99,\"servers\":{}}"] {
        fs::write(root.join("workbench-layout.json"), original).unwrap();
        let mut memory = sodeck::workbench_memory::Memory::open(&root);
        assert!(memory.error.is_some());
        assert!(memory.primary("server").is_none());
        assert!(memory
            .capture(
                &[],
                &Default::default(),
                &Default::default(),
                &Default::default(),
            )
            .is_err());
        assert_eq!(
            fs::read_to_string(root.join("workbench-layout.json")).unwrap(),
            original
        );
    }
}

#[test]
fn closing_one_host_keeps_other_window_pages_and_server_context_alive() {
    use sodeck::{
        lifecycle::{Phase, Target},
        workbench_move::{Destination, Scope},
    };
    let f = v2_fixture();
    let w = f.open("two-hosts");
    let (remote, token) = page(&f, &w.context, "main", "/remote-host", None);
    let (local, _) = page(&f, &w.context, "main", "/local-host", None);
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "host-child",
            0,
            "host-move".into(),
            true,
            Scope::View { id: remote.clone() },
            Destination::default(),
        )
        .unwrap();
    finish_transfer(&f, &m, std::slice::from_ref(&remote));
    let remote_surface = f.core.ui_attach("host-child", &remote).unwrap();
    let active = remote_surface["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("host-child", active).unwrap();
    f.core
        .ui_event("host-child", active, json!({"text":"child draft"}))
        .unwrap();
    let op = f
        .core
        .close_prepare(
            "main",
            "close-main-host",
            Target::Host {
                id: w.context.workspace_id.clone(),
            },
        )
        .unwrap();
    assert!(op.views.contains(&local));
    assert!(!op.views.contains(&remote));
    f.core
        .close_report_inputs("main", &op.id, op.input_round, json!({}))
        .unwrap();
    let ready = wait_close(&f.core, &op.id, Phase::Deciding);
    let decision = f
        .core
        .close_decide("main", &op.id, ready.decision_revision, "discard")
        .unwrap();
    f.core
        .close_report_inputs("main", &op.id, decision.input_round, json!({}))
        .unwrap();
    // The other window prepares and restores the singleton tools being returned.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
    let result = loop {
        let snapshot = f.core.ui_snapshot("host-child").unwrap();
        for transfer in snapshot["transfers"].as_array().unwrap() {
            for view in transfer["viewIds"].as_array().unwrap() {
                if let Ok(surface) = f.core.ui_attach("host-child", view.as_str().unwrap()) {
                    let _ = f
                        .core
                        .ui_surface_ready("host-child", surface["surfaceId"].as_str().unwrap());
                }
            }
        }
        let current = f.core.close_status("main", &op.id).unwrap();
        if current.phase == Phase::Completed {
            break current;
        }
        assert!(
            current.phase != Phase::Failed && std::time::Instant::now() < deadline,
            "{:?}: {:?}",
            current.phase,
            current.error
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert_eq!(result.phase, Phase::Completed);
    f.core
        .workspace_state()
        .validate_owned("host-child", &w.context)
        .unwrap();
    assert!(f
        .core
        .ui_event("main", &token, json!({"text":"retired"}))
        .is_err());
    f.core
        .ui_event("host-child", active, json!({"text":"still usable"}))
        .unwrap();
}

#[test]
fn move_receipt_retries_keep_identity_and_reject_changed_scope_or_target() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("receipts");
    let (id, _) = page(&f, &w.context, "main", "/receipt", None);
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "receipt-child",
            0,
            "receipt".into(),
            true,
            Scope::View { id: id.clone() },
            Destination::default(),
        )
        .unwrap();
    let retry = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "receipt-child",
            0,
            "receipt".into(),
            true,
            Scope::View { id: id.clone() },
            Destination::default(),
        )
        .unwrap();
    assert_eq!(retry.token, m.token);
    assert_eq!(
        f.core.workbench_move_status("main", "receipt").unwrap()["status"],
        "pending"
    );
    assert!(f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "different",
            0,
            "receipt".into(),
            true,
            Scope::View { id: id.clone() },
            Destination::default()
        )
        .is_err());
    finish_transfer(&f, &m, std::slice::from_ref(&id));
    f.core.commit_workbench_move(&m).unwrap();
    assert_eq!(
        f.core.workbench_move_status("main", "receipt").unwrap()["status"],
        "completed"
    );
    assert!(f
        .core
        .workbench_move_status("unrelated", "receipt")
        .is_err());
}
fn page(
    f: &Fixture,
    c: &sodeck::workspaces::Context,
    window: &str,
    name: &str,
    group: Option<&str>,
) -> (String, String) {
    let opened=f.core.ui_action(window,c,json!({"op":"open","key":"test.ui:editor","resourceKey":name,"requestId":name,"groupId":group})).unwrap();
    let id = opened["viewId"].as_str().unwrap().to_owned();
    let surface = f.core.ui_attach(window, &id).unwrap();
    let token = surface["surfaceId"].as_str().unwrap().to_owned();
    f.core.ui_surface_ready(window, &token).unwrap();
    (id, token)
}
fn finish_transfer(f: &Fixture, m: &sodeck::workspaces::Move, views: &[String]) {
    restore_transfer(f, m, views);
    f.core.commit_workbench_move(m).unwrap();
    f.core.workspace_changed();
}
fn restore_transfer(f: &Fixture, m: &sodeck::workspaces::Move, views: &[String]) {
    f.core.workspace_state().ready(&m.target).unwrap();
    for view in views {
        let s = f.core.ui_attach(&m.target, view).unwrap();
        assert_eq!(s["readOnly"], true);
        f.core
            .ui_surface_ready(&m.target, s["surfaceId"].as_str().unwrap())
            .unwrap();
    }
    f.core.begin_transfer_drain(m).unwrap();
    f.core.transfer_drained(&m.source, &m.token).unwrap();
    for view in views {
        let s = f.core.ui_attach(&m.target, view).unwrap();
        f.core
            .ui_surface_ready(&m.target, s["surfaceId"].as_str().unwrap())
            .unwrap();
    }
}
#[test]
fn window_return_commits_every_host_together_and_failed_member_preserves_all_sources() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let a = f.open("return-a");
    let b = f.open("return-b");
    for (at, w) in [&a, &b].iter().enumerate() {
        let ids = f.core.ui_state().workspaces[&w.context.workspace_id]
            .host("main")
            .unwrap()
            .view_ids();
        for id in &ids {
            let s = f.core.ui_attach("main", id).unwrap();
            f.core
                .ui_surface_ready("main", s["surfaceId"].as_str().unwrap())
                .unwrap();
        }
        let m = f
            .core
            .prepare_workbench_move(
                "main",
                &w.context.workspace_id,
                "return-child",
                at,
                format!("detach-{at}"),
                at == 0,
                Scope::Host,
                Destination::default(),
            )
            .unwrap();
        finish_transfer(&f, &m, &ids);
    }
    let old: Vec<_> = [&a, &b]
        .iter()
        .map(|w| {
            let ids = f.core.ui_state().workspaces[&w.context.workspace_id]
                .host("return-child")
                .unwrap()
                .view_ids();
            let surface = f.core.ui_attach("return-child", &ids[0]).unwrap();
            f.core
                .ui_surface_ready("return-child", surface["surfaceId"].as_str().unwrap())
                .unwrap();
            (ids, surface["surfaceId"].as_str().unwrap().to_owned())
        })
        .collect();
    let moves = f
        .core
        .prepare_window_return("return-child", "all-fail".into())
        .unwrap();
    assert_eq!(moves.len(), 2);
    assert_eq!(
        f.core
            .workspace_projection("main")
            .unwrap()
            .incoming_workspaces
            .len(),
        2
    );
    restore_transfer(&f, &moves[0], &old[0].0);
    assert!(f.core.commit_workbench_moves(&moves).is_err());
    for (w, (ids, _)) in [&a, &b].iter().zip(&old) {
        assert_eq!(
            f.core.ui_state().workspaces[&w.context.workspace_id]
                .view_window(&ids[0])
                .as_deref(),
            Some("return-child")
        );
    }
    for m in &moves {
        f.core.cancel_workbench_move(m);
    }
    for (_, token) in &old {
        assert!(f
            .core
            .ui_event(
                "return-child",
                token,
                json!({"text":"source still writable"})
            )
            .is_ok());
    }
    let moves = f
        .core
        .prepare_window_return("return-child", "all-ok".into())
        .unwrap();
    for (m, (ids, _)) in moves.iter().zip(&old) {
        restore_transfer(&f, m, ids);
    }
    f.core.commit_workbench_moves(&moves).unwrap();
    f.core.commit_workbench_moves(&moves).unwrap();
    assert!(f
        .core
        .workspace_projection("return-child")
        .unwrap()
        .workspaces
        .is_empty());
    assert_eq!(
        f.core
            .workspace_projection("main")
            .unwrap()
            .workspaces
            .len(),
        2
    );
    assert_eq!(
        f.core
            .workbench_move_status("return-child", "all-ok")
            .unwrap()["status"],
        "completed"
    );
    for (_, token) in &old {
        assert!(f
            .core
            .ui_event("return-child", token, json!({"text":"stale"}))
            .is_err());
    }
}
#[test]
fn return_bookmark_restores_original_group_between_neighboring_tabs_and_tool_dock() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("return-bookmark");
    let (a, _) = page(&f, &w.context, "main", "/before", None);
    let (b, _) = page(&f, &w.context, "main", "/return", None);
    let (c, _) = page(&f, &w.context, "main", "/after", None);
    let group = f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap()
        .group_of(&b)
        .unwrap();
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "book-child",
            0,
            "book-detach".into(),
            true,
            Scope::View { id: b.clone() },
            Destination::default(),
        )
        .unwrap();
    finish_transfer(&f, &m, std::slice::from_ref(&b));
    f.core
        .ui_action("main", &w.context, json!({"op":"split","axis":"y"}))
        .unwrap();
    let scope = Scope::View { id: b.clone() };
    let (target, destination) = f
        .core
        .resolve_workbench_return("book-child", &w.context.workspace_id, &scope)
        .unwrap();
    assert_eq!(target, "main");
    assert_eq!(destination.group_id.as_deref(), Some(group.as_str()));
    let m = f
        .core
        .prepare_workbench_move(
            "book-child",
            &w.context.workspace_id,
            &target,
            0,
            "book-return".into(),
            false,
            scope,
            destination,
        )
        .unwrap();
    finish_transfer(&f, &m, std::slice::from_ref(&b));
    let ids = f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap()
        .groups[&group]
        .view_ids
        .clone();
    let at = ids.iter().position(|id| id == &b).unwrap();
    assert_eq!(&ids[at - 1], &a);
    assert_eq!(&ids[at + 1], &c);
    assert!(!f.core.ui_state().workspaces[&w.context.workspace_id]
        .return_locations
        .contains_key(&b));
    let tool = f.core.ui_state().workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap()
        .sidebars
        .left
        .top
        .view_ids()[0]
        .clone();
    let s = f.core.ui_attach("main", &tool).unwrap();
    f.core
        .ui_surface_ready("main", s["surfaceId"].as_str().unwrap())
        .unwrap();
    f.core
        .ui_state()
        .workspaces
        .get_mut(&w.context.workspace_id)
        .unwrap()
        .host_mut("main")
        .unwrap()
        .sidebars
        .left
        .top
        .entries
        .push(sodeck::workbench_layout::ToolSlot {
            definition_key: "missing.plugin:uncreated".into(),
            view_id: None,
        });
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "book-child",
            0,
            "tool-detach".into(),
            false,
            Scope::View { id: tool.clone() },
            Destination::default(),
        )
        .unwrap();
    finish_transfer(&f, &m, std::slice::from_ref(&tool));
    let (_, destination) = f
        .core
        .resolve_workbench_return(
            "book-child",
            &w.context.workspace_id,
            &Scope::View { id: tool },
        )
        .unwrap();
    assert_eq!(
        destination.dock_location().unwrap().map(|l| l.side_name()),
        Some("left")
    );
    assert_eq!(
        destination.before_tool_key.as_deref(),
        Some("missing.plugin:uncreated")
    );
}
#[test]
fn group_transfer_keeps_group_identity_tab_order_and_return_bookmark_in_an_empty_window() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("group-identity");
    let group = f
        .core
        .ui_action("main", &w.context, json!({"op":"split","axis":"y"}))
        .unwrap()["groupId"]
        .as_str()
        .unwrap()
        .to_owned();
    let (a, _) = page(&f, &w.context, "main", "/group-a", Some(&group));
    let (b, _) = page(&f, &w.context, "main", "/group-b", Some(&group));
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "group-child",
            0,
            "whole-group".into(),
            true,
            Scope::Group { id: group.clone() },
            Destination::default(),
        )
        .unwrap();
    finish_transfer(&f, &m, &[a.clone(), b.clone()]);
    let ui = f.core.ui_state().workspaces[&w.context.workspace_id].clone();
    assert!(!ui.host("main").unwrap().groups.contains_key(&group));
    assert_eq!(
        ui.host("group-child").unwrap().groups[&group].view_ids,
        vec![a, b.clone()]
    );
    assert_eq!(
        ui.host("group-child").unwrap().groups[&group]
            .active_view_id
            .as_deref(),
        Some(b.as_str())
    );
    assert_eq!(ui.group_return_locations[&group].window_id, "main");
}
#[test]
fn v2_page_transfer_keeps_draft_denies_candidate_input_and_retires_old_surface() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("transfer");
    let (id, old) = page(&f, &w.context, "main", "/draft", None);
    f.core
        .ui_event("main", &old, json!({"text":"unsaved"}))
        .unwrap();
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "child",
            0,
            "transfer".into(),
            true,
            Scope::View { id: id.clone() },
            Destination::default(),
        )
        .unwrap();
    let candidate = f.core.ui_attach("child", &id).unwrap();
    let token = candidate["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("child", token).unwrap();
    assert_eq!(candidate["data"]["text"], "unsaved");
    assert_eq!(candidate["capabilities"]["viewRead"], true);
    assert_eq!(
        f.core
            .ui_read("child", token, json!({"op":"window"}))
            .unwrap()["text"],
        "unsaved"
    );
    assert!(f.core.ui_read("main", token, json!({})).is_err());
    assert!(f
        .core
        .ui_event("child", token, json!({"text":"wrong"}))
        .is_err());
    assert!(f.core.commit_workbench_move(&m).is_err());
    finish_transfer(&f, &m, std::slice::from_ref(&id));
    assert!(f
        .core
        .ui_event("main", &old, json!({"text":"stale"}))
        .is_err());
    let current = f.core.ui_attach("child", &id).unwrap();
    assert_eq!(current["data"]["text"], "unsaved");
    assert_eq!(current["readOnly"], false);
    assert!(f.core.ui_read("main", &old, json!({})).is_err());
    assert!(f
        .root
        .join(format!("data/plugin-data/test.ui/created-{id}"))
        .exists());
    assert_eq!(
        f.core.workspace_projection("main").unwrap().workspaces[0].context,
        w.context
    );
    assert_eq!(
        f.core.workspace_projection("child").unwrap().workspaces[0].context,
        w.context
    );
}
#[test]
fn disjoint_groups_remain_editable_and_commit_preserves_their_changes() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("groups");
    let (a, _) = page(&f, &w.context, "main", "/a", None);
    let group = f
        .core
        .ui_action("main", &w.context, json!({"op":"split","axis":"x"}))
        .unwrap()["groupId"]
        .as_str()
        .unwrap()
        .to_owned();
    let (b, _) = page(&f, &w.context, "main", "/b", Some(&group));
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "child",
            0,
            "moving-a".into(),
            true,
            Scope::View { id: a.clone() },
            Destination::default(),
        )
        .unwrap();
    let (c, _) = page(&f, &w.context, "main", "/c", Some(&group));
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"moveView","viewId":a,"groupId":group})
        )
        .is_err());
    finish_transfer(&f, &m, std::slice::from_ref(&a));
    let state = f.core.ui_state();
    let host = state.workspaces[&w.context.workspace_id]
        .host("main")
        .unwrap();
    assert!(host.contains(&b) && host.contains(&c) && !host.contains(&a));
    host.validate().unwrap();
}
#[test]
fn lost_secondary_recovers_the_same_view_without_recreating_the_plugin_instance() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("recovery");
    let (id, old) = page(&f, &w.context, "main", "/recover", None);
    f.core
        .ui_event("main", &old, json!({"text":"preserved"}))
        .unwrap();
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "child",
            0,
            "recover".into(),
            true,
            Scope::View { id: id.clone() },
            Destination::default(),
        )
        .unwrap();
    finish_transfer(&f, &m, std::slice::from_ref(&id));
    let before = f.core.ui_attach("child", &id).unwrap();
    let instance = before["view"]["pluginInstanceId"].clone();
    f.core.close_host_lost("child");
    let recovered = f.core.ui_attach("main", &id).unwrap();
    assert_eq!(recovered["data"]["text"], "preserved");
    assert_eq!(recovered["view"]["pluginInstanceId"], instance);
    assert!(f.core.workspace_projection("child").is_err());
}
#[test]
fn generation_change_fences_a_prepared_transfer_and_cancel_preserves_source() {
    use sodeck::workbench_move::{Destination, Scope};
    let f = v2_fixture();
    let w = f.open("generation");
    let (id, _) = page(&f, &w.context, "main", "/generation", None);
    let m = f
        .core
        .prepare_workbench_move(
            "main",
            &w.context.workspace_id,
            "child",
            0,
            "generation".into(),
            true,
            Scope::View { id: id.clone() },
            Destination::default(),
        )
        .unwrap();
    f.core.workspace_state().ready("child").unwrap();
    let s = f.core.ui_attach("child", &id).unwrap();
    f.core
        .ui_surface_ready("child", s["surfaceId"].as_str().unwrap())
        .unwrap();
    f.core.begin_transfer_drain(&m).unwrap();
    f.core.transfer_drained("main", &m.token).unwrap();
    let s = f.core.ui_attach("child", &id).unwrap();
    f.core
        .ui_surface_ready("child", s["surfaceId"].as_str().unwrap())
        .unwrap();
    f.core.workspace_state().disconnected(&w.context).unwrap();
    f.core
        .workspace_state()
        .reconnect(&w.context, "next".into(), "next".into(), None)
        .unwrap();
    assert!(f.core.commit_workbench_move(&m).is_err());
    f.core.cancel_workbench_move(&m);
    assert_eq!(
        f.core.ui_state().workspaces[&w.context.workspace_id]
            .view_window(&id)
            .as_deref(),
        Some("main")
    );
}

#[test]
fn four_sidebar_regions_keep_instances_selections_and_saved_geometry_independent() {
    let f = Fixture::new();
    let path = f.plugin.join("plugin.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for id in ["second", "third", "fourth", "fifth"] {
        manifest["ui"]["views"].as_array_mut().unwrap().push(json!({"id":id,"title":id,"icon":"folder","container":"sidebar","instancePolicy":"perWorkspace","defaultPinned":true}));
    }
    fs::write(path, manifest.to_string()).unwrap();
    f.load().unwrap();
    let w = f.open("four-regions");
    let wid = &w.context.workspace_id;
    let snapshot = || f.core.ui_snapshot("main").unwrap()["workspaces"][wid].clone();
    let move_tool = |key: &str, side: &str, zone: &str| {
        let host = snapshot()["host"].clone();
        let result=f.core.ui_action("main",&w.context,json!({"op":"moveTool","requestId":format!("move-{key}-{side}-{zone}"),"hostId":host["id"],"revision":host["revision"],"key":key,"side":side,"zone":zone})).unwrap();
        assert_eq!(result["status"], "completed");
    };
    let open = |key: &str| {
        f.core
            .ui_action(
                "main",
                &w.context,
                json!({"op":"open","requestId":format!("open-{key}"),"key":key}),
            )
            .unwrap()["viewId"]
            .clone()
    };
    let initial = snapshot();
    let browser = initial["host"]["sidebars"]["left"]["top"]["activeViewId"].clone();
    for (key, side, zone) in [
        ("test.ui:second", "left", "bottom"),
        ("test.ui:third", "right", "top"),
        ("test.ui:fourth", "right", "bottom"),
        ("test.ui:fifth", "left", "bottom"),
    ] {
        move_tool(key, side, zone);
    }
    assert_eq!(
        snapshot()["views"],
        initial["views"],
        "Arranging uncreated entries cannot create views"
    );
    let second = open("test.ui:second");
    let third = open("test.ui:third");
    let fourth = open("test.ui:fourth");
    let state = snapshot();
    assert_eq!(
        state["host"]["sidebars"]["left"]["top"]["activeViewId"],
        browser
    );
    assert_eq!(
        state["host"]["sidebars"]["left"]["bottom"]["activeViewId"],
        second
    );
    assert_eq!(
        state["host"]["sidebars"]["right"]["top"]["activeViewId"],
        third
    );
    assert_eq!(
        state["host"]["sidebars"]["right"]["bottom"]["activeViewId"],
        fourth
    );
    let right_before = state["host"]["sidebars"]["right"].clone();
    let fifth = open("test.ui:fifth");
    let state = snapshot();
    assert_eq!(
        state["host"]["sidebars"]["left"]["bottom"]["activeViewId"],
        fifth
    );
    assert_eq!(state["host"]["sidebars"]["right"], right_before);
    assert!(state["views"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["id"] == second));
    let terminal = state["editor"].clone();
    let before = state["host"].clone();
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"dock","viewId":terminal,"side":"left","zone":"bottom"})
        )
        .is_err());
    assert_eq!(snapshot()["host"], before);
    let result=f.core.ui_action("main",&w.context,json!({"op":"sidebarSize","requestId":"ratio-four","hostId":before["id"],"revision":before["revision"],"side":"left","kind":"ratio","value":0.7})).unwrap();
    assert_eq!(result["status"], "completed");
    f.core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"collapse","key":"test.ui:fifth","side":"left","zone":"bottom"}),
        )
        .unwrap();
    let state = snapshot();
    assert_eq!(
        state["host"]["sidebars"]["left"]["top"]["activeViewId"],
        browser
    );
    assert!(state["host"]["sidebars"]["left"]["bottom"]["activeViewId"].is_null());
    assert_eq!(
        state["host"]["sidebars"]["right"]["bottom"]["activeViewId"],
        fourth
    );
    let memory = sodeck::workbench_memory::Memory::open(&f.root.join("data"));
    let saved = memory.primary(&w.context.server_id).unwrap();
    assert_eq!(saved.left_ratio, 0.7);
    assert_eq!(
        saved.tools["test.ui:fifth"].location().unwrap().zone,
        sodeck::workbench_layout::Zone::Bottom
    );
    assert!(!saved.tools["test.ui:fifth"].visible);
    let seeded = saved.seed("restored-four".into()).unwrap();
    assert!(seeded.view_ids().is_empty());
    assert_eq!(seeded.sidebars.left.bottom.entries.len(), 2);
    assert_eq!(seeded.sidebars.left.ratio, 0.7);
}

#[test]
fn region_transfer_reserves_only_its_region_and_returns_to_the_same_bottom_slot() {
    let f = v2_fixture();
    let w = f.open("bottom-return");
    let wid = &w.context.workspace_id;
    let state = f.core.ui_snapshot("main").unwrap();
    let host = state["workspaces"][wid]["host"].clone();
    let id = host["sidebars"]["left"]["top"]["activeViewId"]
        .as_str()
        .unwrap()
        .to_owned();
    let surface = f.core.ui_attach("main", &id).unwrap();
    f.core
        .ui_surface_ready("main", surface["surfaceId"].as_str().unwrap())
        .unwrap();
    let result=f.core.ui_action("main",&w.context,json!({"op":"moveTool","requestId":"bottom-first","hostId":host["id"],"revision":host["revision"],"key":"test.ui:browser","side":"left","zone":"bottom"})).unwrap();
    assert_eq!(result["status"], "completed");
    let movement = f
        .core
        .prepare_workbench_move(
            "main",
            wid,
            "region-child",
            0,
            "region-move".into(),
            true,
            sodeck::workbench_move::Scope::View { id: id.clone() },
            sodeck::workbench_move::Destination {
                side: Some("right".into()),
                zone: Some("bottom".into()),
                ..Default::default()
            },
        )
        .unwrap();
    // A different region remains editable while the source bottom region is reserved.
    let host = f.core.ui_snapshot("main").unwrap()["workspaces"][wid]["host"].clone();
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"collapse","key":"test.ui:browser","side":"left","zone":"bottom"})
        )
        .is_err());
    let group = host["focusedGroupId"].clone();
    assert!(f
        .core
        .ui_action(
            "main",
            &w.context,
            json!({"op":"focusGroup","groupId":group})
        )
        .is_ok());
    finish_transfer(&f, &movement, &[id.clone()]);
    let (window, destination) = f
        .core
        .resolve_workbench_return(
            "region-child",
            wid,
            &sodeck::workbench_move::Scope::View { id: id.clone() },
        )
        .unwrap();
    assert_eq!(window, "main");
    assert_eq!(
        destination.dock_location().unwrap(),
        Some(sodeck::workbench_layout::DockLocation::LEFT_BOTTOM)
    );
    let returned = f
        .core
        .prepare_workbench_move(
            "region-child",
            wid,
            "main",
            0,
            "region-return".into(),
            false,
            sodeck::workbench_move::Scope::View { id: id.clone() },
            destination,
        )
        .unwrap();
    finish_transfer(&f, &returned, &[id.clone()]);
    let state = f.core.ui_snapshot("main").unwrap();
    assert_eq!(
        state["workspaces"][wid]["host"]["sidebars"]["left"]["bottom"]["activeViewId"],
        id
    );
}
