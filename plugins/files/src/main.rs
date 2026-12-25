mod localization;
use serde_json::json;
use sodeck_plugin_client::file_editor::EditorHost;
use sodeck_plugin_client::protocol::requests as api;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
mod busy;
mod file_clipboard;
mod tasks;
type Views = Arc<Mutex<HashMap<String, View>>>;
struct View {
    id: String,
    path: String,
    ended: bool,
    busy: busy::Busy,
    navigation: serde_json::Value,
    context: serde_json::Value,
}
struct Selection {
    view: String,
    context: serde_json::Value,
    roots: Vec<serde_json::Value>,
    at: std::time::Instant,
}
fn selection_parameters(
    language: sodeck_plugin_client::protocol::localization::Language,
    selections: &HashMap<String, Selection>,
    view: &str,
    context: &serde_json::Value,
    parameters: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut value = parameters.clone();
    if let Some(id) = parameters["selectionId"].as_str() {
        let selection = selections
            .get(id)
            .filter(|s| s.view == view && s.context == *context && s.at.elapsed().as_secs() < 60)
            .ok_or(crate::localization::text(
                language,
                "selection.expired",
                &json!({}),
                "选择集合已失效，请重新选择",
            ))?;
        value["roots"] = json!(selection.roots);
    }
    Ok(value)
}
fn can_rebind(previous: &serde_json::Value, next: &serde_json::Value) -> bool {
    previous["workspaceId"] == next["workspaceId"]
        && previous["serverId"] == next["serverId"]
        && next["generation"].as_u64() > previous["generation"].as_u64()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let views = Views::default();
    let editors = Arc::new(EditorHost::new("editor"));
    let settings = sodeck_plugin_client::settings::SettingsCache::default();
    let clipboard = Mutex::new(serde_json::Value::Null);
    let selections = Mutex::new(HashMap::<String, Selection>::new());
    let task_manager = Mutex::new(None);
    let workers = Arc::new(Mutex::new(Vec::new()));
    let handles = workers.clone();
    let result = sodeck_plugin_client::run(move |client, callback| {
        let (method, p) = callback.into_parts();
        if method == "initialize" {
            let directory = p["dataDirectory"]
                .as_str()
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join("sodeck-files"));
            let (views, editors, host) = (views.clone(), editors.clone(), client.clone());
            let mut handles = handles.lock().unwrap();
            if client.is_closed() {
                return Ok(json!({}));
            }
            let manager =
                tasks::Tasks::new(client.clone(), directory, &mut handles, move |id, tasks| {
                    busy::sync(&host, &views, &editors, tasks, id);
                })?;
            *task_manager.lock().unwrap() = Some(Arc::new(manager));
            return Ok(json!({}));
        }
        if method == "settings.changed" {
            return settings
                .changed(&p, &["browser", "editor"])
                .map_err(Into::into);
        }
        let tasks = task_manager
            .lock()
            .unwrap()
            .clone()
            .ok_or(crate::localization::text(
                client.locale().language,
                "tasks.uninitialized",
                &json!({}),
                "文件任务尚未初始化",
            ))?;
        let view = p["viewId"].as_str().ok_or(crate::localization::text(
            client.locale().language,
            "params.view",
            &json!({}),
            "缺少 viewId",
        ))?;
        let context = &p["context"];
        let stale = || {
            sodeck_plugin_client::RpcError::session(
                "staleContext",
                localization::text(
                    client.locale().language,
                    "tasks.staleContext",
                    &json!({}),
                    "视图或连接已更换",
                ),
            )
        };
        // Local reads must not wait on the views lock held across task admission,
        // open a resource, refresh editor facts or rebind a view.
        if method == "ui.getView" && !p["data"].is_null() {
            let data = &p["data"];
            let result = if data["read"]["action"] == "clipboardStatus" {
                let copied = clipboard.lock().unwrap();
                if p["viewType"] != "files" || !tasks.tree_bound(view, context) {
                    return Err(stale());
                }
                let consumed = copied["batchId"]
                    .as_str()
                    .is_some_and(|id| tasks.succeeded(id));
                file_clipboard::read_status(
                    client.locale().language,
                    data,
                    &copied,
                    context,
                    consumed,
                )?
            } else {
                tasks.read(view, context, data)?
            };
            return Ok(json!({"data": result}));
        }
        let creating = method == "ui.createView";
        let closing = matches!(method, "ui.beforeClose" | "ui.save");
        let is_editor = p["viewType"] == "editor";
        let needs_open = {
            let all = views.lock().unwrap();
            match all.get(view) {
                Some(v) if v.context == *context => {
                    if v.ended
                        && (method == "ui.event"
                            || (!is_editor && (creating || method == "ui.getView")))
                    {
                        return Err(stale());
                    }
                    false
                }
                Some(v) if creating && !is_editor && can_rebind(&v.context, context) => true,
                None if creating && context.is_object() => true,
                None if method == "ui.disposeView" => false,
                _ => return Err(stale()),
            }
        };
        // Keep the logical view and its single publisher across a refresh.
        // A retained editor still owns its local draft after connection end.
        let retire = || {
            let mut all = views.lock().unwrap();
            tasks.forget_view(view);
            selections.lock().unwrap().retain(|_, s| s.view != view);
            if method == "ui.endConnection" {
                if let Some(v) = all.get_mut(view) {
                    v.ended = true;
                }
                None
            } else {
                all.remove(view)
            }
        };
        if matches!(method, "ui.disposeView" | "ui.endConnection")
            || (method == "ui.beforeClose" && p["data"]["cancelTasks"] == true)
        {
            tasks.cancel_view(view);
        }
        if method == "ui.save" && tasks.waiting_conflict(view) {
            return Err(localization::text(
                client.locale().language,
                "tasks.conflictPending",
                &json!({}),
                "文件任务正在等待同名处理；请取消关闭并处理冲突，或选择放弃并关闭以取消任务",
            )
            .into());
        }
        if method == "ui.event"
            && p["data"]["action"]
                .as_str()
                .is_some_and(|a| a.starts_with("fileEditor."))
        {
            let result = editors.source_event(client, &p)?;
            return Ok(json!({"data":result}));
        }
        let editor_event = method == "ui.event"
            && [
                "save",
                "editorState",
                "dirty",
                "staged",
                "saved",
                "busy",
                "position",
                "error",
            ]
            .contains(&p["data"]["action"].as_str().unwrap_or(""));
        if (creating && is_editor)
            || (editors.contains(view) && (method != "ui.event" || editor_event))
        {
            let response = editors.handle(client, &method, &p, |context, path| {
                // Serialize this short check with file-batch acceptance; no SDK RPC holds it.
                let _business = views.lock().unwrap();
                if tasks.blocks(context, path) {
                    Err(crate::localization::text(
                        client.locale().language,
                        "tasks.pathBusy",
                        &json!({}),
                        "此路径有文件任务正在修改，请等待任务结束后再操作",
                    )
                    .into())
                } else {
                    Ok(())
                }
            });
            if matches!(method, "ui.disposeView" | "ui.endConnection") {
                let response = response?;
                retire();
                return Ok(response);
            }
            if creating && response.is_ok() {
                let editor = editors.view(view)?;
                let mut all = views.lock().unwrap();
                let v = all.entry(view.into()).or_insert_with(|| View {
                    id: editor.id,
                    path: editor.path,
                    ended: false,
                    busy: busy::Busy::idle(),
                    navigation: serde_json::Value::Null,
                    context: context.clone(),
                });
                if !v.ended {
                    tasks.observe_view(view, context, false);
                }
            }
            busy::sync(client, &views, &editors, &tasks, view);
            let mut response = response?;
            if let Some(metadata) = response["metadata"].as_object_mut() {
                if closing {
                    metadata.insert(
                        "busy".into(),
                        json!(metadata["busy"] == true || tasks.busy(view)),
                    );
                } else {
                    metadata.remove("busy");
                }
            }
            return Ok(response);
        }
        if method == "ui.disposeView" {
            editors.dispose_source(client, view)?;
            if let Some(v) = retire() {
                client.request(api::call::FileClose(api::Resource { id: v.id }))?;
            }
            return Ok(json!({}));
        }
        if method == "ui.endConnection" {
            retire();
            return Ok(json!({}));
        }
        if needs_open {
            let result = client.request(api::call::FileOpen(api::FileOpen {
                view_id: view.to_string(),
            }))?;
            let mut all = views.lock().unwrap();
            if let Some(v) = all.get_mut(view) {
                if !can_rebind(&v.context, context) {
                    return Err(stale());
                }
                selections.lock().unwrap().retain(|_, s| s.view != view);
                v.context = context.clone();
                v.id = result.id;
                v.ended = false;
                v.busy.rebind();
            } else {
                all.insert(
                    view.into(),
                    View {
                        id: result.id,
                        ended: false,
                        path: p["params"]["path"].as_str().unwrap_or("").to_string(),
                        busy: busy::Busy::idle(),
                        navigation: serde_json::Value::Null,
                        context: context.clone(),
                    },
                );
            }
            tasks.observe_view(view, context, p["viewType"] == "files");
        }
        if creating || method == "ui.getView" || closing {
            busy::sync(client, &views, &editors, &tasks, view);
        }
        let mut all = views.lock().unwrap();
        let v = all
            .get_mut(view)
            .filter(|v| v.context == *context)
            .ok_or_else(stale)?;
        if method == "ui.event"
            && p["data"]["action"]
                .as_str()
                .is_some_and(|s| s.starts_with("selection."))
        {
            let d = &p["data"];
            let id = d["selectionId"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or(crate::localization::text(
                    client.locale().language,
                    "selection.invalidId",
                    &json!({}),
                    "选择集合 ID 无效",
                ))?;
            let mut selections = selections.lock().unwrap();
            selections.retain(|_, s| s.at.elapsed().as_secs() < 60);
            match d["action"].as_str() {
                Some("selection.begin") => {
                    if selections.len() >= 16 || selections.contains_key(id) {
                        return Err(crate::localization::text(
                            client.locale().language,
                            "selection.fullOrDuplicate",
                            &json!({}),
                            "选择集合已满或重复",
                        )
                        .into());
                    }
                    selections.insert(
                        id.into(),
                        Selection {
                            view: view.into(),
                            context: p["context"].clone(),
                            roots: Vec::new(),
                            at: std::time::Instant::now(),
                        },
                    );
                }
                Some("selection.append") => {
                    let s = selections
                        .get_mut(id)
                        .filter(|s| s.view == view && s.context == p["context"])
                        .ok_or(crate::localization::text(
                            client.locale().language,
                            "selection.stale",
                            &json!({}),
                            "选择集合已失效",
                        ))?;
                    let roots = d["roots"].as_array().ok_or(crate::localization::text(
                        client.locale().language,
                        "selection.invalid",
                        &json!({}),
                        "选择集合无效",
                    ))?;
                    if s.roots.len() + roots.len() > 4096
                        || roots
                            .iter()
                            .any(|r| r.as_str().is_none_or(|r| r.is_empty() || r.len() > 4096))
                    {
                        return Err(crate::localization::text(
                            client.locale().language,
                            "selection.limit",
                            &json!({}),
                            "选择集合超过限制",
                        )
                        .into());
                    }
                    s.roots.extend(roots.iter().cloned());
                    s.at = std::time::Instant::now();
                }
                Some("selection.release") => {
                    if selections.get(id).is_some_and(|s| s.view == view) {
                        selections.remove(id);
                    }
                }
                _ => {
                    return Err(crate::localization::text(
                        client.locale().language,
                        "selection.unknownAction",
                        &json!({}),
                        "未知选择操作",
                    )
                    .into())
                }
            }
            return Ok(json!({"data":{}}));
        }
        if method == "ui.event"
            && ["prepareBatch", "startBatch"].contains(&p["data"]["action"].as_str().unwrap_or(""))
        {
            let parameters = selection_parameters(
                client.locale().language,
                &selections.lock().unwrap(),
                view,
                &p["context"],
                &p["data"]["parameters"],
            )?;
            let kind = parameters["kind"].as_str().unwrap_or("");
            if ["move", "rename"].contains(&kind) {
                return Err(crate::localization::text(
                    client.locale().language,
                    "operation.moveUnsupported",
                    &json!({}),
                    "当前后端不支持原子无覆盖移动/改名",
                )
                .into());
            }
            let mut affected = Vec::new();
            if kind != "download" {
                for (id, editor) in editors.entries(&p["context"]) {
                    if tasks::affected_paths(&parameters)
                        .iter()
                        .any(|path| tasks::within(&editor.path, path))
                    {
                        affected.push(id);
                    }
                }
            }
            if p["data"]["action"] == "prepareBatch" {
                return Ok(json!({"data":{"closeViews":affected}}));
            }
            if !affected.is_empty() {
                return Err(crate::localization::text(
                    client.locale().language,
                    "operation.editorOpen",
                    &json!({}),
                    "目标包含已打开的编辑器，请先处理保存并关闭后再操作",
                )
                .into());
            }
        }
        if closing {
            return Ok(json!({"metadata":{"busy":tasks.busy(view)}}));
        }
        if method == "ui.event" {
            let d = &p["data"];
            let task_result = match d["action"].as_str() {
                Some("copyEntries") => {
                    if d["cut"] == true {
                        return Err(crate::localization::text(
                            client.locale().language,
                            "operation.copyInstead",
                            &json!({}),
                            "当前后端不支持原子无覆盖移动；请使用复制",
                        )
                        .into());
                    }
                    let copied = selection_parameters(
                        client.locale().language,
                        &selections.lock().unwrap(),
                        view,
                        &p["context"],
                        d,
                    )?;
                    if copied["roots"]
                        .as_array()
                        .is_none_or(|v| v.len() > 4096 || v.iter().any(|p| !p.is_string()))
                    {
                        return Err(crate::localization::text(
                            client.locale().language,
                            "selection.copyInvalid",
                            &json!({}),
                            "复制选择无效",
                        )
                        .into());
                    }
                    *clipboard.lock().unwrap() = json!({"id":d["selectionId"],"roots":copied["roots"],"context":p["context"],"revision":d["revision"],"cut":d["cut"]==true});
                    Some(json!({"copied":true}))
                }
                Some("pasteEntries") => {
                    let mut copied = clipboard.lock().unwrap();
                    if let Some(expected) = d["clipboardId"].as_str() {
                        if copied["id"] != expected {
                            return Err(crate::localization::text(
                                client.locale().language,
                                "clipboard.changed",
                                &json!({}),
                                "剪贴板已变化，请重新粘贴",
                            )
                            .into());
                        }
                    }
                    if copied["batchId"]
                        .as_str()
                        .is_some_and(|id| tasks.succeeded(id))
                    {
                        *copied = serde_json::Value::Null;
                    }
                    if copied.is_null() || copied["revision"] != d["revision"] {
                        *copied = serde_json::Value::Null;
                        Some(json!({"local":true}))
                    } else if copied["context"] != p["context"] {
                        return Err(crate::localization::text(
                            client.locale().language,
                            "clipboard.connection",
                            &json!({}),
                            "复制来源不属于当前连接；请回到原服务器操作，或重新复制本地文件",
                        )
                        .into());
                    } else {
                        let id = d["selectionId"].as_str().ok_or(crate::localization::text(
                            client.locale().language,
                            "params.targetSelection",
                            &json!({}),
                            "缺少目标选择集合",
                        ))?;
                        let mut selections = selections.lock().unwrap();
                        selections.retain(|_, s| s.at.elapsed().as_secs() < 60);
                        if selections.len() >= 16 {
                            return Err(crate::localization::text(
                                client.locale().language,
                                "selection.full",
                                &json!({}),
                                "选择集合已满，请稍后重试",
                            )
                            .into());
                        }
                        selections.insert(
                            id.into(),
                            Selection {
                                view: view.into(),
                                context: p["context"].clone(),
                                roots: copied["roots"].as_array().cloned().unwrap_or_default(),
                                at: std::time::Instant::now(),
                            },
                        );
                        Some(
                            json!({"selectionId":id,"kind":if copied["cut"]==true{"move"}else{"copy"}}),
                        )
                    }
                }
                Some("startBatch") => {
                    let parameters = selection_parameters(
                        client.locale().language,
                        &selections.lock().unwrap(),
                        view,
                        &p["context"],
                        &d["parameters"],
                    )?;
                    let cut = parameters["clipboard"] == true && parameters["kind"] == "move";
                    let result = tasks.start(view, &v.id, p["context"].clone(), parameters)?;
                    if cut {
                        clipboard.lock().unwrap()["batchId"] = result["batchId"].clone();
                    }
                    Some(result)
                }
                Some(
                    "confirmBatch" | "cancelBatch" | "resolveConflict" | "retryFailed"
                    | "clearBatch",
                ) => {
                    let mut command = d.clone();
                    command["context"] = p["context"].clone();
                    command["fileId"] = json!(v.id);
                    Some(tasks.command(view, &command)?)
                }
                _ => None,
            };
            if let Some(result) = task_result {
                drop(all);
                if matches!(d["action"].as_str(), Some("startBatch" | "retryFailed")) {
                    busy::sync(client, &views, &editors, &tasks, view);
                }
                return Ok(json!({"data":result}));
            }
            match d["action"].as_str() {
                Some("error") => {
                    drop(all);
                    serde_json::from_value::<api::Log>(json!({
                        "level":"error", "message":d["message"].as_str().unwrap_or(&crate::localization::text(client.locale().language, "operation.failed", &json!({}), "文件操作失败")),
                        "fields":{"viewId":view}
                    }))
                    .map_err(|_| sodeck_plugin_client::RpcError::invalid(crate::localization::text(client.locale().language, "params.core", &json!({}), "核心请求参数无效")))
                    .and_then(|params| client.request(api::call::Log(params)))?;
                    return Ok(json!({"data":{}}));
                }
                Some("directory") => {
                    v.path = d["path"]
                        .as_str()
                        .ok_or(crate::localization::text(
                            client.locale().language,
                            "params.path",
                            &json!({}),
                            "缺少 path",
                        ))?
                        .into()
                }
                Some("navigation") => {
                    let state = &d["state"];
                    if state.to_string().len() > 12000
                        || !state["expanded"].as_array().is_some_and(|a| {
                            a.len() <= 128
                                && a.iter()
                                    .all(|p| p.as_str().is_some_and(|s| s.len() <= 4096))
                        })
                        || !state["root"].is_string()
                        || !state["selected"].is_string()
                    {
                        return Err(crate::localization::text(
                            client.locale().language,
                            "navigation.invalid",
                            &json!({}),
                            "文件导航状态无效或过大",
                        )
                        .into());
                    }
                    if let Some(follow) = state.get("follow") {
                        if follow["version"] != 1
                            || follow["context"] != p["context"]
                            || follow.to_string().len() > 1024
                            || follow["seenThrough"]
                                .as_str()
                                .and_then(|s| s.parse::<u64>().ok())
                                .is_none()
                            || !follow["handled"].is_boolean()
                            || !follow["manual"].is_boolean()
                            || !(follow["target"].is_null()
                                || follow["target"].as_str().is_some_and(|s| s.len() <= 800))
                        {
                            return Err(crate::localization::text(
                                client.locale().language,
                                "follow.invalidCheckpoint",
                                &json!({}),
                                "目录跟随检查点无效",
                            )
                            .into());
                        }
                    }
                    v.path = state["selected"].as_str().unwrap().into();
                    v.navigation = state.clone();
                }
                _ => {
                    return Err(crate::localization::text(
                        client.locale().language,
                        "operation.unknown",
                        &json!({}),
                        "未知文件交互",
                    )
                    .into())
                }
            }
        } else if !["ui.createView", "ui.getView"].contains(&method) {
            return Err(crate::localization::text(
                client.locale().language,
                "method.unknown",
                &json!({}),
                "未知文件插件方法",
            )
            .into());
        }
        let title = localization::text(client.locale().language, "plugin.name", &json!({}), "文件");
        Ok(json!({
            "data":{"fileId":v.id,"path":v.path,"navigation":v.navigation,"directoryRevision":tasks.directory_revision(context)},
            "metadata":{"title":title,"titleMessage":{"key":"titles.files","args":{}}}
        }))
    });
    // Pending core requests and decision waits have already been unblocked.
    let handles = std::mem::take(&mut *workers.lock().unwrap());
    for worker in handles {
        let _ = worker.join();
    }
    result
}
