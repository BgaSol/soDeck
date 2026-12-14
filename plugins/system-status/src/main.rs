use sodeck_plugin_client::protocol::requests as api;
#[cfg(test)]
mod collection_tests;
mod collectors;
mod filesystem;
mod metrics;
mod model;
mod mounts;
mod scheduler;
mod shared_state;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
mod localization;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = Arc::new(Mutex::new(None::<Arc<Mutex<scheduler::App>>>));
    sodeck_plugin_client::run(move |client, callback| {
        let (method, p) = callback.into_parts();
        if method == "initialize" {
            let settings = client.request(api::call::Settings(api::Page {
                page_id: "sampling".to_string(),
            }))?;
            let interval = interval(
                client.locale().language,
                &settings["values"]["dynamicIntervalSeconds"],
            )?;
            let state = Arc::new(Mutex::new(scheduler::App::new(interval)));
            scheduler::start(state.clone(), client.clone());
            *app.lock().unwrap() = Some(state);
            return Ok(json!({}));
        }
        let state = app.lock().unwrap().clone().ok_or(localization::t(
            client,
            "backend.plugin.is.not.initialized",
            json!({}),
            "插件未初始化",
        ))?;
        let mut a = state.lock().unwrap();
        a.language = client.locale().language;
        if method == "settings.changed" {
            if p["pageId"] != "sampling" {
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
            let n = interval(
                client.locale().language,
                &p["values"]["dynamicIntervalSeconds"],
            )?;
            if revision > a.settings_revision {
                a.interval = n;
                a.settings_revision = revision;
                for v in a.views.values_mut() {
                    v.revision += 1;
                }
            }
            return Ok(json!({"accepted":true,"revision":revision.to_string()}));
        }
        let id = p["viewId"].as_str().ok_or(localization::t(
            client,
            "backend.missing.view",
            json!({}),
            "缺少视图",
        ))?;
        match method {
            "ui.createView" => {
                if p["viewType"] != "overview" {
                    return Err(localization::t(
                        client,
                        "backend.unknown.view",
                        json!({}),
                        "未知视图",
                    )
                    .into());
                }
                a.mount(id, &p["context"])?;
            }
            "ui.disposeView" | "ui.endConnection" => {
                a.views.remove(id);
                return Ok(json!({}));
            }
            "ui.getView" | "ui.beforeClose" | "ui.save" => {}
            "ui.event" => {
                let d = &p["data"];
                let data = match d["action"].as_str().unwrap_or("") {
                    "snapshot" => a.snapshot(id, d["knownRevision"].as_u64())?,
                    "list" => a.list(id, d)?,
                    "history" => {
                        let v = a.views.get(id).ok_or(localization::t(
                            client,
                            "backend.view.is.closed",
                            json!({}),
                            "视图已关闭",
                        ))?;
                        let key = d["seriesKey"].as_str().filter(|s| s.len() <= 320).ok_or(
                            localization::t(
                                client,
                                "backend.invalid.series.identifier",
                                json!({}),
                                "曲线标识无效",
                            ),
                        )?;
                        json!({"revision":v.revision,"points":v.history.get(key).cloned().unwrap_or_default()})
                    }
                    action => a.control(id, action, d)?,
                };
                if serde_json::to_vec(&data).map_err(|e| e.to_string())?.len() > 24 * 1024 {
                    return Err(localization::t(
                        client,
                        "backend.data.exceeds.the.display.limit",
                        json!({}),
                        "数据超出单次展示范围",
                    )
                    .into());
                }
                return Ok(
                    json!({"metadata":{"title":localization::t(client,"titles.overview",json!({}),"系统状态"),"titleMessage":{"key":"titles.overview","args":{}},"dirty":false,"busy":false},"data":data}),
                );
            }
            _ => {
                return Err(localization::t(
                    client,
                    "backend.unknown.system.status.method",
                    json!({}),
                    "未知系统状态方法",
                )
                .into())
            }
        }
        Ok(
            json!({"metadata":{"title":localization::t(client,"titles.overview",json!({}),"系统状态"),"titleMessage":{"key":"titles.overview","args":{}},"dirty":false,"busy":false},"data":a.snapshot(id,None)?}),
        )
    })
}
fn interval(
    language: sodeck_plugin_client::protocol::localization::Language,
    v: &Value,
) -> Result<u64, String> {
    let n = v
        .as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(5);
    if ![3, 5, 10, 30].contains(&n) {
        return Err(crate::localization::in_language(
            language,
            "backend.invalidInterval",
            serde_json::json!({}),
            "采样间隔无效",
        ));
    }
    Ok(n)
}
