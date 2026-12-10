//! Actual packaged WebView, after the isolated OpenSSH session has been disconnected.
use crate::{workspaces::Context, AppCore};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tauri::{Listener, Manager};

pub(super) fn verify(
    handle: &tauri::AppHandle,
    core: &Arc<AppCore>,
    context: &Context,
) -> Result<(), String> {
    let record = core.connection_disconnection(context)?;
    let (sender, receiver) = std::sync::mpsc::channel();
    let listener = handle.listen("connection-end-native-result", move |event| {
        let _ = sender.send(event.payload().to_owned());
    });
    let script = include_str!("connection_end.js").replace(
        "__END_CONTEXT__",
        &serde_json::to_string(context).map_err(|e| e.to_string())?,
    );
    let result = handle
        .get_webview_window("main")
        .ok_or("连接详情原生窗口不存在")?
        .eval(&script)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            receiver
                .recv_timeout(Duration::from_secs(15))
                .map_err(|_| "连接详情原生回执超时".to_string())
        });
    handle.unlisten(listener);
    let result: serde_json::Value = serde_json::from_str(&result?).map_err(|e| e.to_string())?;
    std::fs::write(
        core.snapshot()
            .data_directory
            .join("connection-end-native.json"),
        serde_json::to_vec_pretty(&json!({"result":result,"record":record}))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if result["ok"] != true {
        return Err(format!("连接详情原生验收失败：{}", result["error"]));
    }
    Ok(())
}
