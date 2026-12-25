//! Opt-in native-package validation. Uses the actual WebView-created surfaces.
use crate::{workspaces::Context, AppCore};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
async fn wait<T>(stage: &str, mut read: impl FnMut() -> Option<T>) -> Result<T, String> {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(v) = read() {
                break v;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| format!("原生插件等待超时（{stage}，15 秒）"))
}
fn view(core: &AppCore, context: &Context, key: &str) -> Option<String> {
    core.ui_snapshot("main").ok()?["workspaces"][&context.workspace_id]["views"]
        .as_array()?
        .iter()
        .find(|v| v["definitionKey"] == key)?["id"]
        .as_str()
        .map(str::to_string)
}
async fn file_job(
    core: &Arc<AppCore>,
    token: &str,
    id: &str,
    request: &str,
) -> Result<Value, String> {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let v = core
                .files_data(
                    "main",
                    token,
                    json!({"id":id,"action":"save.status","requestId":request}),
                )
                .await?;
            match v["state"].as_str() {
                Some("committed") => return Ok(v["result"].clone()),
                Some("notCommitted" | "unknown") => {
                    return Err(v["error"].as_str().unwrap_or("文件提交未确认").into())
                }
                _ => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    })
    .await
    .map_err(|_| "原生文件任务超时".to_string())?
}
async fn terminal_settings(
    core: &Arc<AppCore>,
    view_id: &str,
    surface: &str,
) -> Result<(), String> {
    let initial = core.settings_page("sodeck.terminal", "appearance")?;
    if std::env::args().any(|a| a == "--verify-persisted")
        && (initial["values"]["fontSize"] != 18
            || initial["values"]["paddingBottom"] != 40
            || initial["values"]["font"]["id"] != "ibm-plex-mono")
    {
        return Err("实际包重开后未恢复终端外观设置".into());
    }
    let terminal_id = core
        .terminals
        .validation_surface(view_id)
        .ok_or("设置修改前终端不存在")?
        .0;
    let mut fonts = vec![
        json!({"source":"preset","id":"jetbrains-mono"}),
        json!({"source":"preset","id":"source-code-pro"}),
    ];
    if cfg!(windows) {
        fonts.push(json!({"source":"local","family":"Consolas"}));
    }
    fonts.push(json!({"source":"preset","id":"ibm-plex-mono"}));
    for font_value in fonts {
        let font = font_value["id"]
            .as_str()
            .or_else(|| font_value["family"].as_str())
            .unwrap();
        let current = core.settings_page("sodeck.terminal", "appearance")?;
        let mut values = current["values"].clone();
        values["font"] = font_value.clone();
        values["fontSize"] = json!(18);
        values["paddingBottom"] = json!(40);
        let saved = core.save_settings(
            "sodeck.terminal",
            "appearance",
            json!({"definitionToken":current["definitionToken"],"baseRevision":current["revision"],"requestId":format!("native-font-{font}"),"values":values}),
        )?;
        if saved["persisted"] != true {
            return Err("实际包终端设置保存冲突".into());
        }
        // This report comes from the shipped iframe after native FontFace.load and PTY resize.
        // No injected browser transport or font mock participates in this validation.
        wait(&format!("终端字体 {font} 应用"), || {
            core.settings_page("sodeck.terminal", "appearance").ok()?["applications"]
                .as_array()?
                .iter()
                .find(|a| {
                    a["surfaceId"] == surface && a["revision"] == saved["snapshot"]["revision"]
                })
                .map(|a| match a["error"].as_str() {
                    Some(error) => Err(format!("实际包字体 {font} 应用失败：{error}")),
                    None => Ok(()),
                })
        })
        .await??;
        if core
            .terminals
            .validation_surface(view_id)
            .is_none_or(|(id, _)| id != terminal_id)
        {
            return Err("修改外观重新创建了 PTY".into());
        }
    }
    Ok(())
}
pub(super) async fn roundtrip(
    core: &Arc<AppCore>,
    context: &Context,
    remote: &str,
) -> Result<(), String> {
    let (Ok(terminal), Ok(files)) = (
        std::env::var("SODECK_TEST_TERMINAL_PLUGIN"),
        std::env::var("SODECK_TEST_FILES_PLUGIN"),
    ) else {
        return Ok(());
    };
    for (id, path) in [("sodeck.terminal", terminal), ("sodeck.files", files)] {
        if !core
            .snapshot()
            .plugins
            .iter()
            .any(|p| p.manifest.id == id && p.status == crate::model::PluginStatus::Running)
        {
            core.load(std::path::Path::new(&path))?;
        }
    }
    core.ui_snapshot("main")?;
    core.ui_action(
        "main",
        context,
        json!({"op":"open","key":"sodeck.terminal:terminal","requestId":"native-terminal-open"}),
    )?;
    core.workspace_changed();
    let tv = wait("终端视图创建", || {
        view(core, context, "sodeck.terminal:terminal")
    })
    .await
    .map_err(|e| format!("terminal view: {e}"))?;
    let (window, token) = wait("终端界面挂载", || core.ui_ready_surface(&tv))
        .await
        .map_err(|e| {
            format!(
                "terminal surface: {e}; {}",
                core.ui_snapshot("main").unwrap_or_default()
            )
        })?;
    let (id, output) = wait("终端资源绑定", || {
        core.terminals.validation_surface(&tv)
    })
    .await?;
    terminal_settings(core, &tv, &token).await?;
    let command = if cfg!(windows) {
        b"echo sodeck-native-pty-ok\r".to_vec()
    } else {
        b"printf 'sodeck-native-pty-ok\\n'\r".to_vec()
    };
    core.terminal_validation_write(&window, &token, &id, command)
        .await
        .map_err(|e| format!("terminal native checkpoint: {e}"))?;
    // Only the shipped xterm UI can create this checkpoint: PTY -> Tauri Channel ->
    // iframe -> xterm -> serialized display -> native IPC. No browser transport mock.
    wait("终端显示检查点", || {
        output
            .checkpoint_bytes()
            .windows(b"sodeck-native-pty-ok".len())
            .any(|s| s == b"sodeck-native-pty-ok")
            .then_some(())
    })
    .await?;
    let automatic_location = if cfg!(target_os = "linux") {
        Some(wait("自动 shell 目录报告", || {
            let result = core.state_surface_request(&window, &token, &json!({"op":"get","expectedContext":context,"topic":"terminal.location.v1","key":"current"})).ok()?;
            let value = &result["record"]["value"];
            (value["state"] == "known" && value["filesystemView"] == "shell-reported").then(|| value.clone())
        }).await?)
    } else {
        None
    };
    if cfg!(target_os = "linux")
        && core.snapshot().plugins.iter().any(|p| {
            p.manifest.id == "sodeck.terminal"
                && semver::Version::parse(&p.manifest.version)
                    .is_ok_and(|v| v >= semver::Version::new(0, 12, 0))
        })
    {
        wait("通用目录发布",||{let result=core.state_surface_request(&window,&token,&json!({"op":"get","expectedContext":context,"topic":"workspace.location.v1","key":"current"})).ok()?;let v=&result["record"]["value"];(v["version"]==1&&v["filesystemView"]=="shell-reported"&&v["path"].is_string()&&v["witness"]["value"].is_string()).then_some(())}).await?;
    }
    let opened=core.ui_action("main",context,json!({"op":"open","key":"sodeck.files:editor","requestId":"native-file-open","resourceKey":remote,"params":{"path":remote}}))?;
    let fv = opened["viewId"].as_str().ok_or("没有编辑器视图")?;
    let (_, token) = wait("文件编辑器界面挂载", || core.ui_ready_surface(fv)).await?;
    let id = core.files.validation_handle(fv).ok_or("文件原语未创建")?;
    if let Some(mut location) = automatic_location {
        location["id"] = json!(id);
        location["action"] = json!("resolveLocation");
        core.files_data("main", &token, location.clone())
            .await
            .map_err(|e| format!("自动目录文件系统对应: {e}"))?;
        location["witness"]["value"] = json!("incorrect-witness");
        if core.files_data("main", &token, location).await.is_ok() {
            return Err("文件服务接受了错误的终端文件系统标记".into());
        }
    }
    // The iframe reads its document itself over the real native data endpoint.
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let d = core
                .files_data("main", &token, json!({"id":id,"action":"draft.describe"}))
                .await?;
            if d["size"].as_u64().is_some() {
                break Ok::<_, String>(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| "原生文件正文没有读入".to_string())??;
    {
        let settings = core.settings_page("sodeck.files", "editor")?;
        // Mounting and describe do not prove that the iframe consumed all chunks.
        // The current editor reports its applied preferences after reading the document.
        wait("文件编辑器设置应用", || {
            core.settings_page("sodeck.files", "editor").ok()?["applications"]
                .as_array()?
                .iter()
                .find(|a| a["surfaceId"] == token && a["revision"] == settings["revision"])
                .map(|a| match a["error"].as_str() {
                    Some(error) => Err(format!("实际包文件编辑器应用设置失败：{error}")),
                    None => Ok(()),
                })
        })
        .await??;
    }
    use sha2::{Digest, Sha256};
    let bytes = b"sodeck-native-file-save\n";
    let draft = core
        .files_data("main", &token, json!({"id":id,"action":"draft.describe"}))
        .await?;
    let document = &draft["draftRef"]["documentId"];
    let upload = "native-save-draft";
    for p in [
        json!({"id":id,"action":"draft.begin","documentId":document,"uploadId":upload,"uploadSequence":"1","editRevision":"1","size":bytes.len(),"sha256":Sha256::digest(bytes).iter().map(|b|format!("{b:02x}")).collect::<String>()}),
        json!({"id":id,"action":"draft.append","documentId":document,"uploadId":upload,"uploadSequence":"1","offset":0,"data":bytes}),
        json!({"id":id,"action":"draft.commit","documentId":document,"uploadId":upload,"uploadSequence":"1"}),
    ] {
        core.files_data("main", &token, p).await?;
    }
    let draft = core
        .files_data("main", &token, json!({"id":id,"action":"draft.describe"}))
        .await?;
    core.files_data("main", &token, json!({"id":id,"action":"save.start","requestId":"native-save","sequence":"1","expectedContext":context,"expectedDraftRef":draft["draftRef"]})).await?;
    file_job(core, &token, &id, "native-save").await?;
    let local = core
        .snapshot()
        .data_directory
        .join("native-file-download.txt");
    let browser = core.ui_action(
        "main",
        context,
        json!({"op":"open","key":"sodeck.files:files","requestId":"native-file-browser"}),
    )?;
    let browser_id = browser["viewId"].as_str().ok_or("没有文件浏览器视图")?;
    let (_, token) = wait("文件浏览器界面挂载", || {
        core.ui_ready_surface(browser_id)
    })
    .await?;
    let id = core
        .files
        .validation_handle(browser_id)
        .ok_or("文件浏览器原语未创建")?;
    let input = core
        .files_register_input("main", &token, &id, vec![local.clone()], true)
        .map_err(|e| e.to_string())?;
    let batch = core.ui_event("main", &token, json!({"action":"startBatch","parameters":{"kind":"download","inputId":input["inputId"],"single":true,"roots":[remote]}}))?;
    wait("原生文件下载", || {
        let page = core
            .ui_read("main", &token, json!({"action":"readTasks"}))
            .ok()?;
        // Earlier files packages return the mount payload with a nested task page.
        let tasks = &page["tasks"];
        let value = tasks
            .get("tasks")
            .unwrap_or(tasks)
            .as_array()?
            .iter()
            .find(|v| v["id"] == batch["batchId"])?;
        if value["awaitingReceipt"] == true {
            return None;
        }
        match value["state"].as_str()? {
            "completed" => Some(Ok(())),
            "failed" | "partial" | "needsReview" => Some(Err(format!("下载未完成：{value}"))),
            _ => None,
        }
    })
    .await??;
    if std::fs::read(&local).map_err(|e| e.to_string())? != bytes {
        return Err("实际包保存/下载内容不一致".into());
    }
    std::fs::remove_file(local).map_err(|e| e.to_string())?;
    Ok(())
}
