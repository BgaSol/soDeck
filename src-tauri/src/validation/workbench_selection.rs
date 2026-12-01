//! Selection boundaries in the actual packaged WebView; no business plugin is required.
use crate::AppCore;
use std::{sync::Arc, time::Duration};
use tauri::{Listener, Manager};

pub fn verify(handle: &tauri::AppHandle, core: &Arc<AppCore>) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = handle.listen("workbench-selection-native-result", move |event| {
        let _ = tx.send(event.payload().to_string());
    });
    let evaluated = handle
        .get_webview_window("main")
        .ok_or("选择边界原生验收主窗口不存在")?
        .eval(include_str!("workbench_selection.js"))
        .map_err(|e| e.to_string());
    let result = evaluated.and_then(|_| {
        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|_| "选择边界原生验收回执超时".to_string())
    });
    handle.unlisten(listener);
    let value: serde_json::Value = serde_json::from_str(&result?).map_err(|e| e.to_string())?;
    std::fs::write(
        core.snapshot()
            .data_directory
            .join("workbench-selection-native.json"),
        serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if value["ok"] != true {
        return Err(format!("选择边界原生验收失败：{}", value["error"]));
    }
    Ok(())
}
