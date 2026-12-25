use sodeck_plugin_client::protocol::requests as api;
mod app;
mod collector;
mod connections;
mod evidence;
mod identity;
mod input;
mod mcp;
mod query;
mod response;
mod schema;
mod servers;
mod targets;
mod task;
mod tasks;
mod ui;
use serde_json::json;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
};
fn token(
    language: sodeck_plugin_client::protocol::localization::Language,
    root: &Path,
) -> Result<String, String> {
    let path = root.join("access-token");
    match fs::read_to_string(&path) {
        Ok(value) => {
            if value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(value);
            }
            return Err(crate::localization::in_language(
                language,
                "mcp.tokenFileInvalid",
                serde_json::json!({}),
                "接入 Token 文件无效",
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let value = rand::random::<[u8; 32]>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.write_all(value.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(value)
}
mod localization;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let handle = runtime.handle().clone();
    let state = Arc::new(Mutex::new(None::<Arc<app::App>>));
    let app_state = state.clone();
    let settings_cache = sodeck_plugin_client::settings::SettingsCache::default();
    let result = sodeck_plugin_client::run(move |client, callback| {
        let (method, p) = callback.into_parts();
        if method == "initialize" {
            let root =
                std::path::PathBuf::from(p["dataDirectory"].as_str().ok_or(localization::t(
                    client,
                    "backend.missing.plugin.data.directory",
                    json!({}),
                    "缺少插件数据目录",
                ))?);
            fs::create_dir_all(&root).map_err(|e| e.to_string())?;
            fs::create_dir_all(root.join("evidence")).map_err(|e| e.to_string())?;
            let settings = client.request(api::call::Settings(api::Page {
                page_id: "connection".to_string(),
            }))?;
            let port = settings["values"]["port"]
                .as_u64()
                .or_else(|| {
                    settings["values"]["port"]
                        .as_str()
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(19846);
            if !(1024..=65535).contains(&port) {
                return Err(
                    localization::t(client, "backend.invalid.port", json!({}), "端口无效").into(),
                );
            }
            let app = Arc::new(app::App::new(
                client.clone(),
                root.clone(),
                token(client.locale().language, &root)?,
                port as u16,
                handle.clone(),
            ));
            *app_state.lock().unwrap() = Some(app.clone());
            handle.spawn(async move {
                if let Err(e) = mcp::serve(app.clone()).await {
                    app.service_changed(e.clone());
                    let _ = tokio::task::spawn_blocking(move || {
                        serde_json::from_value::<api::Log>(json!({"level":"error","message":e}))
                            .map_err(|_| {
                                sodeck_plugin_client::RpcError::invalid(localization::t(
                                    &app.client,
                                    "backend.invalid.core.request.parameters",
                                    json!({}),
                                    "核心请求参数无效",
                                ))
                            })
                            .and_then(|params| app.client.request(api::call::Log(params)))
                    })
                    .await;
                }
            });
            return Ok(json!({}));
        }
        let app = app_state.lock().unwrap().clone().ok_or(localization::t(
            client,
            "backend.plugin.is.not.initialized",
            json!({}),
            "插件未初始化",
        ))?;
        if method == "settings.changed" {
            return settings_cache
                .changed(&p, &["connection"])
                .map_err(Into::into);
        }
        if method == "connections.changed" {
            app.core_changes.send_modify(|n| *n += 1);
            app.invalidate_targets();
            return Ok(json!({}));
        }
        let view = p["viewId"].as_str().ok_or(localization::t(
            client,
            "backend.missing.viewid",
            json!({}),
            "缺少 viewId",
        ))?;
        if matches!(method, "ui.beforeClose" | "ui.save") {
            return Ok(json!({"allow":true}));
        }
        if method == "ui.disposeView" || method == "ui.endConnection" {
            app.dispose(view, &p["context"])?;
            return Ok(json!({}));
        }
        match method {
            "ui.createView" => {
                if p["viewType"] != "status" {
                    return Err(localization::t(
                        client,
                        "backend.unknown.view",
                        json!({}),
                        "未知视图",
                    )
                    .into());
                }
                app.mount(view, &p["context"])?;
                return Ok(json!({"metadata":{"title":"Agent MCP","dirty":false,"busy":false}}));
            }
            "ui.getView" if p["data"].is_null() => {}
            "ui.getView" => {
                let target = ui::target(&app, view, &p["context"]).map_err(ui::rpc_error)?;
                let data = ui::read(&app, &target, &p["data"]).map_err(ui::rpc_error)?;
                return Ok(json!({"data":data}));
            }
            "ui.event" => match p["data"]["action"].as_str().unwrap_or("") {
                "refreshTarget" => {
                    let target = ui::target(&app, view, &p["context"]).map_err(ui::rpc_error)?;
                    if p["data"]["force"] == true
                        || target.sidebar.lock().unwrap().needs_observation()
                    {
                        let _ = app.observe_target(&target);
                    }
                    return Ok(json!({}));
                }
                "config" => return Ok(json!({"data":{"config":app.config(),"token":app.token}})),
                "cancel" => {
                    let target = app.view_target(view).map_err(|e| e.to_string())?;
                    let result = app
                        .cancel(&p["data"], Some(&target.id))
                        .map_err(|e| e.to_string())?;
                    return Ok(json!({"data":response::ui_cancel(&result)}));
                }
                _ => {
                    return Err(localization::t(
                        client,
                        "backend.unknown.operation",
                        json!({}),
                        "未知操作",
                    )
                    .into())
                }
            },
            _ => {
                return Err(localization::t(
                    client,
                    "backend.unknown.method",
                    json!({}),
                    "未知方法",
                )
                .into())
            }
        }
        Ok(
            json!({"metadata":{"title":"Agent MCP","dirty":false,"busy":false},"data":ui::mount(&app,view).map_err(|e|e.to_string())?}),
        )
    });
    if let Some(app) = state.lock().unwrap().as_ref() {
        app.shutdown.cancel();
    }
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    result
}
