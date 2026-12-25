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
    struct Running {
        state: Arc<Mutex<scheduler::App>>,
        scheduler: std::thread::JoinHandle<()>,
    }
    let owner = Arc::new(Mutex::new(None::<Running>));
    let app = owner.clone();
    let result = sodeck_plugin_client::run(move |client, callback| {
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
            let mut running = app.lock().unwrap();
            if !client.is_closed() {
                let scheduler = scheduler::start(state.clone(), client.clone());
                *running = Some(Running { state, scheduler });
            }
            return Ok(json!({}));
        }
        let state = app
            .lock()
            .unwrap()
            .as_ref()
            .map(|r| r.state.clone())
            .ok_or(localization::t(
                client,
                "backend.plugin.is.not.initialized",
                json!({}),
                "插件未初始化",
            ))?;
        let mut a = state.lock().unwrap();
        // Hold the state lock through the mutation. A coalesced wakeup cannot
        // observe the old state, and ordinary projection reads stay passive.
        if matches!(
            method,
            "settings.changed"
                | "ui.createView"
                | "ui.disposeView"
                | "ui.endConnection"
                | "ui.event"
        ) {
            a.wake();
        }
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
                a.settings_revision = revision;
                if a.interval != n {
                    a.interval = n;
                    for v in a.views.values_mut() {
                        v.changed();
                    }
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
        if method == "ui.getView" && !p["data"].is_null() {
            let query = &p["data"]["read"];
            let data = a.read(id, &p["context"], query)?;
            if p["data"]["observe"] == true && query["action"] == "snapshot" {
                // Still holding the scheduler lock for this validated snapshot.
                let view = a.views.get_mut(id).unwrap();
                view.observer
                    .observe(client, id, &view.context, view.revision)?;
            }
            return Ok(json!({"data": data}));
        }
        if matches!(method, "ui.disposeView" | "ui.endConnection") {
            if a.current_view(id, &p["context"]).is_ok() {
                a.views.remove(id);
            }
            return Ok(json!({}));
        }
        if matches!(
            method,
            "ui.getView" | "ui.event" | "ui.beforeClose" | "ui.save"
        ) {
            a.current_view(id, &p["context"])?;
        }
        a.language = client.locale().language;
        let data = match method {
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
                a.snapshot(id, None)?
            }
            "ui.getView" | "ui.beforeClose" | "ui.save" => a.snapshot(id, None)?,
            "ui.event" => {
                let d = &p["data"];
                a.control(id, d["action"].as_str().unwrap_or(""), d)?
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
        };
        Ok(
            json!({"metadata":{"title":localization::t(client,"titles.overview",json!({}),"系统状态"),"titleMessage":{"key":"titles.overview","args":{}},"dirty":false,"busy":false},"data":data}),
        )
    });
    // The client has closed its pending RPCs. Neither the reader nor the
    // registration callback can block while the scheduler reaps the workers.
    let running = owner.lock().unwrap().take();
    if let Some(running) = running {
        let _ = running.scheduler.join();
    }
    result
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
