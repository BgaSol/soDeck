use sodeck_plugin_client::protocol::requests as api;
mod browser;
mod cli;
mod collaboration;
mod commands;
mod compose;
mod connection;
mod logs;
mod object;
mod port_tunnels;
mod ports;
mod pulls;
mod refresh;
mod resources;
mod runtime;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
mod localization;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let holder = Arc::new(Mutex::new(None::<runtime::Shared>));
    let log_holder = Arc::new(Mutex::new(None::<Arc<logs::Logs>>));
    let pull_holder = Arc::new(Mutex::new(None::<Arc<pulls::Pulls>>));
    let threads = Arc::new(Mutex::new(Vec::new()));
    let workers = threads.clone();
    let result = sodeck_plugin_client::run(move |client, callback| {
        let (method, p) = callback.into_parts();
        if method == "initialize" {
            let directory = p["dataDirectory"].as_str().ok_or(localization::t(
                client,
                "backend.missing.plugin.data.directory",
                json!({}),
                "缺少插件数据目录",
            ))?;
            let mut state = runtime::App::new(client.locale().language, directory.into())?;
            let settings = client.request(api::call::Settings(api::Page {
                page_id: "display".to_string(),
            }))?;
            apply_settings(&mut state, &settings["values"])?;
            let app = Arc::new(Mutex::new(state));
            workers
                .lock()
                .unwrap()
                .push(runtime::start(app.clone(), client.clone()));
            *pull_holder.lock().unwrap() =
                Some(pulls::Pulls::new(app.clone(), client.clone(), &workers));
            *log_holder.lock().unwrap() = Some(logs::Logs::new(
                client.clone(),
                app.clone(),
                workers.clone(),
            ));
            *holder.lock().unwrap() = Some(app);
            return Ok(json!({}));
        }
        let app = holder.lock().unwrap().clone().ok_or(localization::t(
            client,
            "backend.docker.plugin.is.not.initialized",
            json!({}),
            "Docker 插件未初始化",
        ))?;
        if method == "settings.changed" {
            let mut a = app.lock().unwrap();
            a.language = client.locale().language;
            if p["pageId"] != "display" {
                return Err(localization::t(
                    client,
                    "backend.unknown.settings.page",
                    json!({}),
                    "未知设置页",
                )
                .into());
            }
            let revision = p["revision"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or(localization::t(
                    client,
                    "backend.invalid.settings.revision",
                    json!({}),
                    "设置修订无效",
                ))?;
            if revision > a.settings_revision {
                apply_settings(&mut a, &p["values"])?;
                a.settings_revision = revision;
            }
            return Ok(json!({"accepted":true,"revision":revision.to_string()}));
        }
        let id = p["viewId"].as_str().ok_or(localization::t(
            client,
            "backend.missing.viewid",
            json!({}),
            "缺少 viewId",
        ))?;
        if method == "ui.getView" && p["data"].get("read").is_some() {
            let query = &p["data"]["read"];
            let observe = p["data"]["observe"] == true;
            {
                let mut a = app.lock().unwrap();
                let v = a.views.get(id).ok_or("view closed")?;
                if p["context"] != v.context {
                    return Err("staleContext".into());
                }
                if v.kind == "browser" {
                    let value = a.browser_read(id, query)?;
                    let data =
                        a.read_result(client, id, value, query["action"] == "snapshot", observe)?;
                    return Ok(json!({"data":data}));
                }
            }
            let logs = log_holder.lock().unwrap().clone().ok_or(localization::t(
                client,
                "backend.log.service.is.not.ready",
                json!({}),
                "日志服务未就绪",
            ))?;
            let value = logs.read(id, &p["context"], query, observe)?;
            return Ok(json!({"data":value}));
        }
        if method == "ui.disposeView" || method == "ui.endConnection" {
            if let Some(pulls) = pull_holder.lock().unwrap().as_ref() {
                pulls.dispose(id);
            }
            if let Some(logs) = log_holder.lock().unwrap().as_ref() {
                logs.dispose(id)
            }
        }
        if method == "ui.event"
            && p["data"]["action"]
                .as_str()
                .is_some_and(|s| s.starts_with("pull."))
        {
            let service = pull_holder.lock().unwrap().clone().ok_or(localization::t(
                client,
                "backend.pull.service.is.not.ready",
                json!({}),
                "拉取服务未就绪",
            ))?;
            let result = service.event(id, &p["data"])?;
            return app.lock().unwrap().response(id, result).map_err(Into::into);
        }
        if method == "ui.event"
            && p["data"]["action"]
                .as_str()
                .is_some_and(|s| s.starts_with("logs."))
        {
            let target = {
                let a = app.lock().unwrap();
                let v = a.views.get(id).ok_or(localization::t(
                    client,
                    "backend.log.page.is.closed",
                    json!({}),
                    "日志页已关闭",
                ))?;
                if v.kind != "logs" {
                    return Err(localization::t(
                        client,
                        "backend.this.is.not.a.log.page",
                        json!({}),
                        "不是日志页面",
                    )
                    .into());
                }
                if v.frozen && p["data"]["action"] != "logs.status" {
                    return Err(localization::t(
                        client,
                        "backend.log.page.is.closing",
                        json!({}),
                        "日志页面正在关闭",
                    )
                    .into());
                }
                a.snapshot(id)?
            };
            let service = log_holder.lock().unwrap().clone().ok_or(localization::t(
                client,
                "backend.log.service.is.not.ready",
                json!({}),
                "日志服务尚未就绪",
            ))?;
            let result = service.event(id, target, &p["data"])?;
            return app.lock().unwrap().response(id, result).map_err(Into::into);
        }
        if method == "ui.event" && p["data"]["action"] == "openLogs" {
            let d = &p["data"];
            let (context, resource) = {
                let a = app.lock().unwrap();
                a.check_scope(id, d)?;
                let v = a.views.get(id).ok_or(localization::t(
                    client,
                    "backend.view.is.closed",
                    json!({}),
                    "视图已关闭",
                ))?;
                let container = d["id"].as_str().ok_or(localization::t(
                    client,
                    "backend.missing.container.id",
                    json!({}),
                    "缺少容器 ID",
                ))?;
                commands::id(client.locale().language, container)?;
                if v.kind != "browser" || !v.container_rows().iter().any(|r| r["id"] == container) {
                    return Err(localization::t(
                        client,
                        "backend.select.a.container.in.the.resource.tree",
                        json!({}),
                        "请从资源树选择容器",
                    )
                    .into());
                }
                (
                    v.context.clone(),
                    json!({"id":container,"engineId":v.expected_engine,"endpoint":v.endpoint})
                        .to_string(),
                )
            };
            let request = d["requestId"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or(localization::t(
                    client,
                    "backend.invalid.request.id",
                    json!({}),
                    "请求 ID 无效",
                ))?;
            let result=serde_json::from_value::<api::OpenView>(json!({"expectedContext":context,"requestId":request,"viewType":"logs","resourceKey":resource,"sourceViewId":id})).map_err(|_| sodeck_plugin_client::RpcError::invalid(localization::t(client, "backend.invalid.core.request.parameters", json!({}), "核心请求参数无效"))).and_then(|params| client.request(api::call::OpenView(params))).map_err(|e|e.message)?;
            return app
                .lock()
                .unwrap()
                .response(id, json!({"viewId":result.view_id}))
                .map_err(Into::into);
        }
        let mut a = app.lock().unwrap();
        if method != "ui.getView" {
            a.wake();
        }
        if method == "ui.endConnection" {
            if let Some(v) = a.views.get_mut(id) {
                v.cancelled = true;
                v.frozen = true;
                v.observer = Default::default();
                v.refresh.cancel();
                v.clear_commands();
                v.target = None;
                v.epoch += 1;
            }
            return Ok(json!({}));
        }
        match method {
            "ui.createView" => a.create(&p)?,
            "ui.disposeView" => {
                a.views.remove(id);
                a.prune_bindings();
                return Ok(json!({}));
            }
            "ui.getView" => {
                if let Some(v) = a
                    .views
                    .get_mut(id)
                    .filter(|v| !p["context"].is_null() && v.context != p["context"])
                {
                    v.clear_commands();
                    v.target = None;
                    v.epoch += 1;
                    if let Some(b) = &mut v.browser {
                        *b = browser::BrowserState::default();
                    }
                    if v.kind == "browser" {
                        v.expected_engine.clear();
                        v.endpoint.clear();
                    }
                    v.data["engine"] = Value::Null;
                    v.observer = Default::default();
                    v.context = p["context"].clone();
                    v.cancelled = true;
                    v.refresh = Default::default();
                    v.busy = false;
                    v.data["state"] = json!("stale");
                    v.data["error"] = json!(localization::t(
                        client,
                        "backend.connection.generation.changed.refresh.to.retry",
                        json!({}),
                        "连接代次改变，请刷新"
                    ));
                    if matches!(
                        v.data["operation"]["state"].as_str(),
                        Some("checking" | "running")
                    ) {
                        v.data["operation"]["state"] =
                            json!(if v.data["operation"]["state"] == "running" {
                                "unknown"
                            } else {
                                "failed"
                            });
                        v.data["operation"]["message"] =
                            json!(localization::t(client, "backend.connection.context.changed.operations.are.not.replayed.refresh.the.state", json!({}), "连接上下文改变；操作不会自动重发，请刷新状态"));
                    }
                    v.changed();
                    a.wake();
                }
            }
            "ui.beforeClose" => {
                let v = a.views.get_mut(id).ok_or(localization::t(
                    client,
                    "backend.view.is.closed",
                    json!({}),
                    "视图已关闭",
                ))?;
                v.frozen = true;
                v.refresh.cancel();
                if let Some(b) = v.browser.as_mut() {
                    b.invalidate();
                }
            }
            "ui.save" => {
                if a.views
                    .get(id)
                    .ok_or(localization::t(
                        client,
                        "backend.view.is.closed",
                        json!({}),
                        "视图已关闭",
                    ))?
                    .busy
                {
                    return Err(localization::t(
                        client,
                        "backend.wait.for.the.docker.request.to.finish.or.cancel.it.before.closing",
                        json!({}),
                        "请等待 Docker 请求结束，或取消请求后关闭",
                    )
                    .into());
                }
            }
            "ui.event" => {
                let data = a.event(id, &p["data"])?;
                return a.response(id, data).map_err(Into::into);
            }
            _ => {
                return Err(localization::t(
                    client,
                    "backend.unknown.docker.method",
                    json!({}),
                    "未知 Docker 方法",
                )
                .into())
            }
        }
        let data = a.snapshot(id)?;
        a.prune_bindings();
        let is_logs = data["kind"] == "logs";
        let mut response = a.response(id, data)?;
        drop(a);
        if is_logs {
            if let Some(logs) = log_holder.lock().unwrap().as_ref() {
                response["data"]["logCapture"] = logs.snapshot(id)?;
            }
        }
        Ok(response)
    });
    // The transport has drained pending RPCs and woken blocked workers.
    for worker in std::mem::take(&mut *threads.lock().unwrap()) {
        let _ = worker.join();
    }
    result
}
type Workers = Arc<Mutex<Vec<std::thread::JoinHandle<()>>>>;

fn apply_settings(a: &mut runtime::App, values: &Value) -> Result<(), String> {
    let read = |key: &str, default: u64| {
        values[key]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .or_else(|| values[key].as_u64())
            .unwrap_or(default)
    };
    let refresh = read("refreshSeconds", 5);

    if ![5, 10, 30].contains(&refresh) {
        return Err(crate::localization::in_language(
            a.language,
            "backend.invalidDockerSettings",
            serde_json::json!({}),
            "Docker 设置值无效",
        ));
    }
    a.set_refresh_seconds(refresh);
    Ok(())
}
