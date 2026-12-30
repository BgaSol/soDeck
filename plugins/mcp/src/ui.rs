//! The sidebar observes one local target. It never owns a task or its collector.
mod pages;
mod usage;

use crate::{
    app::App,
    query, response,
    targets::{self, Observation, Target},
    task::CapturedTask,
    tasks::failure,
};
use serde_json::{json, Value};
use sodeck_plugin_client::{RpcError, ViewObserver};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

#[derive(Default)]
pub struct Sidebar {
    observer: ViewObserver,
    revision: u64,
    ticket: u64,
    observation: Option<Value>,
    pages: pages::Pages,
}

impl Sidebar {
    pub fn changed(&mut self, urgent: bool) {
        self.revision += 1;
        let delay = if urgent {
            Duration::ZERO
        } else {
            Duration::from_millis(1500)
        };
        self.observer.changed(self.revision, delay);
    }
    pub fn begin_observation(&mut self) -> u64 {
        self.ticket += 1;
        self.ticket
    }
    pub fn needs_observation(&self) -> bool {
        self.observation.is_none()
    }
    pub fn observed(&mut self, ticket: u64, result: &Result<Observation, Value>) {
        if self.ticket != ticket {
            return;
        }
        let observation = match result {
            Ok(s) => json!({"descriptor":s.target,"targetSource":s.target_source,
                "availability":s.availability(),"capabilities":s.capabilities,"error":null}),
            Err(e) => json!({"descriptor":null,"targetSource":"unknown",
                "availability":targets::error_availability(e),"capabilities":null,"error":response::brief_error(e)}),
        };
        if self.observation.as_ref() != Some(&observation) {
            self.observation = Some(observation);
            self.changed(true);
        }
    }
}

impl App {
    pub fn service_changed(&self, state: String) {
        *self.http_state.lock().unwrap() = state;
        for target in self.views.lock().unwrap().values() {
            target.sidebar.lock().unwrap().changed(true);
        }
    }
    pub fn invalidate_targets(&self) {
        for target in self.views.lock().unwrap().values() {
            let mut ui = target.sidebar.lock().unwrap();
            ui.begin_observation(); // Reject late descriptions, even if already invalid.
            if ui.observation.take().is_some() {
                ui.changed(true);
            }
        }
    }
}

fn stale(app: &App) -> Value {
    failure(
        "staleContext",
        crate::localization::t(
            &app.client,
            "mcp.connection.generation.changed.while.reading",
            json!({}),
            "读取期间连接代次已改变",
        ),
    )
}
pub fn rpc_error(error: Value) -> RpcError {
    RpcError::session(
        error["code"].as_str().unwrap_or("requestFailed"),
        error["message"].as_str().unwrap_or_default().to_owned(),
    )
}

pub fn target(app: &App, view: &str, context: &Value) -> Result<Arc<Target>, Value> {
    let target = app.view_target(view)?;
    if json!(target.context) != *context {
        return Err(stale(app));
    }
    Ok(target)
}

fn current(app: &App, target: &Target) -> Result<(), Value> {
    if target.closed.load(Ordering::Acquire) {
        return Err(stale(app));
    }
    Ok(())
}

pub fn mount(app: &App, view: &str) -> Result<Value, Value> {
    let target = app.view_target(view)?;
    let _ = app.observe_target(&target);
    let data = snapshot(app, &target, false, true)?;
    current(app, &target)?;
    Ok(data)
}

fn snapshot(app: &App, target: &Target, observe: bool, mounting: bool) -> Result<Value, Value> {
    // Arm before scanning. Concurrent changes can only advance the next
    // notification. Never acquire a task, registry or service lock under UI.
    let (revision, observation) = {
        let mut ui = target.sidebar.lock().unwrap();
        current(app, target)?;
        let revision = ui.revision;
        if observe {
            ui.observer
                .observe(&app.client, &target.view, &json!(target.context), revision)
                .map_err(|e| failure("unavailable", e.message))?;
        }
        (revision, ui.observation.clone())
    };
    let mut tasks: Vec<_> = app
        .records()
        .into_iter()
        .filter(|t| t.target.id == target.id)
        .map(|t| ((t.done(), std::cmp::Reverse(t.order)), t))
        .collect();
    tasks.sort_unstable_by_key(|(key, _)| *key);
    let count = tasks.len();
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (_, task) in tasks.into_iter().take(50) {
        let row = response::ui_row(&CapturedTask::new(task));
        // The mount is an optional preview. The first active read always gets all 50.
        if mounting {
            bytes += serde_json::to_vec(&row).unwrap().len();
            if bytes > 40 * 1024 {
                break;
            }
        }
        rows.push(row);
    }
    Ok(
        json!({"revision":revision.to_string(),"changeRevision":revision.to_string(),"runId":app.run,"targetId":target.id,
        "needsObservation":observation.is_none(),
        "target":observation.unwrap_or_else(|| json!({"availability":"unavailable"})),
        "endpoint":format!("http://127.0.0.1:{}/mcp",app.port),"service":*app.http_state.lock().unwrap(),
        "tasks":rows,"recordCount":count,"evidenceDirectory":app.root.join("evidence")}),
    )
}

fn invalid(app: &App) -> Value {
    failure(
        "invalidParams",
        crate::localization::t(
            &app.client,
            "mcp.invalid.sidebar.read.parameters",
            json!({}),
            "侧栏读取参数无效",
        ),
    )
}

pub fn read(app: &App, target: &Target, data: &Value) -> Result<Value, Value> {
    let p = &data["read"];
    let items = p.as_object().ok_or_else(|| invalid(app))?;
    let value = match p["action"].as_str() {
        Some("snapshot") if items.len() == 1 => {
            snapshot(app, target, data["observe"] == true, false)?
        }
        Some("evidenceUsage") if items.len() == 1 => {
            current(app, target)?;
            let result = usage::read(app, target);
            current(app, target)?;
            return result;
        }
        Some("task") => {
            let task = app.resolve(p, Some(&target.id))?;
            let options = query::parse_ui_read(app.client.locale().language, p)?;
            let read = query::ui_read(app, task, options).map_err(response::ui_read_error)?;
            response::ui_task(&read)
        }
        Some("part") if items.len() == 3 => {
            let id = p["id"].as_str().ok_or_else(|| invalid(app))?;
            let offset = p["offset"].as_u64().ok_or_else(|| invalid(app))?;
            let mut ui = target.sidebar.lock().unwrap();
            current(app, target)?;
            return ui.pages.next(id, offset).ok_or_else(|| {
                failure(
                    "invalidCursor",
                    crate::localization::t(
                        &app.client,
                        "mcp.sidebar.pageExpired",
                        json!({}),
                        "侧栏分页已过期，请刷新。",
                    ),
                )
            });
        }
        _ => return Err(invalid(app)),
    };
    let encoded = serde_json::to_string(&value).unwrap();
    let mut ui = target.sidebar.lock().unwrap();
    current(app, target)?;
    if encoded.len() <= pages::LIMIT {
        return Ok(value);
    }
    ui.pages
        .first(encoded, value.get("changeRevision"))
        .ok_or_else(|| {
            failure(
                "resourceLimit",
                crate::localization::t(
                    &app.client,
                    "mcp.details.exceed.the.ui.transfer.limit.read.local.evidence.or.use.mcp",
                    json!({}),
                    "详情超过界面传输大小，请使用本地证据或 MCP 读取",
                ),
            )
        })
}
