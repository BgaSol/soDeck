//! Actual packaged WebViews in the isolated smoke directory; no plugins are required.
use crate::AppCore;
use std::{sync::Arc, time::Duration};
use tauri::{Listener, Manager};

pub fn verify(handle: &tauri::AppHandle, core: &Arc<AppCore>) -> Result<(), String> {
    const CHILD: &str = "workspace-localization-probe";
    let original = core.locale();
    core.workspace_state().register(CHILD)?;
    let (loaded_tx, loaded_rx) = std::sync::mpsc::channel();
    let child = tauri::WebviewWindowBuilder::new(
        handle,
        CHILD,
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("SoDeck")
    .visible(false)
    .focused(false)
    .on_page_load(move |_, payload| {
        if payload.event() == tauri::webview::PageLoadEvent::Finished {
            let _ = loaded_tx.send(());
        }
    })
    .build();
    let child = match child {
        Ok(window) => window,
        Err(error) => {
            core.workspace_state().lost_window(CHILD);
            return Err(error.to_string());
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = handle.listen("localization-native-result", move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let result = (|| {
        loaded_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "Native localization window did not load".to_string())?;
        let mut reports = vec![];
        for (phase, language) in [
            ("initial", original.language.as_str()),
            ("english", "en"),
            ("chinese", "zh-CN"),
        ] {
            if phase != "initial" {
                core.set_language(language)?;
            }
            for label in ["main", CHILD] {
                let prefix = format!(
                    "const probeLanguage={},probePhase={},probeWindow={};\n",
                    serde_json::to_string(language).unwrap(),
                    serde_json::to_string(phase).unwrap(),
                    serde_json::to_string(label).unwrap()
                );
                handle
                    .get_webview_window(label)
                    .ok_or("Localization probe window disappeared")?
                    .eval(format!("{{{prefix}{}}}", include_str!("localization.js")))
                    .map_err(|e| e.to_string())?;
            }
            let mut received = std::collections::HashSet::new();
            while received.len() < 2 {
                let raw = rx
                    .recv_timeout(Duration::from_secs(12))
                    .map_err(|_| "Native localization probe timed out".to_string())?;
                let value: serde_json::Value =
                    serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                if value["ok"] != true {
                    return Err(format!(
                        "Native localization probe failed: {}",
                        value["error"]
                    ));
                }
                if value["phase"] != phase || value["language"] != language {
                    return Err("Native localization probe received an unexpected state".into());
                }
                let label = value["window"].as_str().ok_or("Missing probe window")?;
                if !["main", CHILD].contains(&label) || !received.insert(label.to_string()) {
                    return Err("Duplicate or unknown native probe window".into());
                }
                reports.push(value);
            }
        }
        Ok(
            serde_json::json!({"ok":true,"initial":original,"mainWebView":true,"retainedShell":true,"languages":["en","zh-CN"],"nativeMultiWindow":true,"reports":reports}),
        )
    })();
    handle.unlisten(listener);
    let preference = match original.preference {
        sodeck_plugin_protocol::localization::Preference::System => "system",
        sodeck_plugin_protocol::localization::Preference::ZhCn => "zh-CN",
        sodeck_plugin_protocol::localization::Preference::En => "en",
    };
    let restore = core.set_language(preference);
    let cleanup = child.destroy().map_err(|e| e.to_string());
    core.workspace_state().lost_window(CHILD);
    restore?;
    cleanup?;
    let report = result?;
    std::fs::write(
        core.snapshot()
            .data_directory
            .join("localization-native.json"),
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
