//! Explicit package-only validation with isolated data; no network or installer is run.
use crate::{desktop_updates::UpdateService, updates::*, AppCore, TARGET};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tauri::{Listener, Manager};

pub fn verify(handle: &tauri::AppHandle, core: &Arc<AppCore>) -> Result<(), String> {
    core.pause_update_downloads(true)?;
    let manifest = serde_json::from_value(json!({
        "id": CORE_ID, "version": "999.0.0", "apiVersion": crate::API_VERSION,
        "manifestUrl": "https://example.invalid/core-update.json",
        "source": {"repository": REPOSITORY, "tagPrefix": "v"},
        "platforms": {TARGET: {"url": "https://example.invalid/package", "signature": "discovery-only"}}
    })).map_err(|e| e.to_string())?;
    let service = Arc::new(UpdateService::verification(core.clone(), vec![manifest])?);
    tauri::async_runtime::block_on(service.check(handle, Some(CORE_ID.into()), false))?;
    let snapshot = core.update_snapshot();
    let view = &snapshot.items[CORE_ID];
    let supported = crate::desktop_updates::CoreUpdater::supported(handle);
    if snapshot.overview.busy || view.phase != if supported { "waiting" } else { "unsupported" } {
        return Err("原生更新发现没有结束或状态不正确".into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = handle.listen("updates-native-result", move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    // Simulate a slow commit: reads and native events must not wait for this admission mutex.
    let mutation = core.mutations.lock().unwrap();
    let evaluation = handle
        .get_webview_window("main")
        .ok_or("更新验收窗口不存在")?
        .eval(include_str!("updates.js"))
        .map_err(|e| e.to_string());
    let held = evaluation.and_then(|_| {
        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|_| "更新持锁期间原生界面没有响应".to_string())
    });
    drop(mutation);
    let result = held.and_then(|text| {
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if value["phase"] != "held" {
            return Err(format!("原生更新读取失败：{value}"));
        }
        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|_| "更新控制没有实际收尾".into())
    });
    handle.unlisten(listener);
    core.invalidate_update(CORE_ID);
    core.pause_update_downloads(false)?;
    let value: serde_json::Value = serde_json::from_str(&result?).map_err(|e| e.to_string())?;
    std::fs::write(
        core.snapshot().data_directory.join("updates-native.json"),
        serde_json::to_vec_pretty(&json!({"supported":supported,"result":value})).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    if value["ok"] != true {
        return Err(format!("更新原生回归失败：{value}"));
    }
    Ok(())
}
