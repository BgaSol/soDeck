use crate::{
    creation::{DirectoryIntegration, Launch},
    integration,
};
use serde_json::{json, Value};
use sodeck_plugin_client::{protocol::requests as api, Client, RpcError};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
};

#[derive(Clone, Copy)]
struct Size {
    cols: u32,
    rows: u32,
}
impl Size {
    fn parse(data: &Value, client: &Client) -> Result<Self, RpcError> {
        let cols = data["cols"]
            .as_u64()
            .filter(|n| (2..=1000).contains(n))
            .ok_or_else(|| {
                RpcError::invalid(crate::localization::text(
                    client.locale().language,
                    "validation.columns",
                    &serde_json::json!({}),
                    "终端列数无效",
                ))
            })?;
        let rows = data["rows"]
            .as_u64()
            .filter(|n| (1..=500).contains(n))
            .ok_or_else(|| {
                RpcError::invalid(crate::localization::text(
                    client.locale().language,
                    "validation.rows",
                    &serde_json::json!({}),
                    "终端行数无效",
                ))
            })?;
        Ok(Self {
            cols: cols as u32,
            rows: rows as u32,
        })
    }
    fn value(self) -> Value {
        json!({"cols":self.cols,"rows":self.rows})
    }
}
enum Startup {
    Waiting,
    Opening { size: Size, in_flight: bool },
    Opened { size: Size, id: String },
    Failed { size: Size, error: RpcError },
}
struct Session {
    title: String,
    title_message: Value,
    context: Value,
    config: Value,
    command: Option<String>,
    integration: Value,
    startup: Mutex<Startup>,
}
#[derive(Default)]
struct Slot {
    closed: AtomicBool,
    session: OnceLock<Result<Session, RpcError>>,
}
#[derive(Default)]
pub struct Sessions {
    entries: Mutex<HashMap<String, Arc<Slot>>>,
}

impl Sessions {
    pub fn create(&self, client: &Client, p: &Value) -> Result<(), RpcError> {
        let view = p["viewId"].as_str().ok_or(crate::localization::text(
            client.locale().language,
            "validation.viewId",
            &serde_json::json!({}),
            "缺少 viewId",
        ))?;
        let (slot, next) = {
            let mut all = self.entries.lock().unwrap();
            let next = all.len() + 1;
            (all.entry(view.into()).or_default().clone(), next)
        };
        slot.session.get_or_init(|| {
            let resolved = crate::resolve(client, &p["params"])?;
            let reading_auto = if resolved.launch == Launch::LoginShell && resolved.directory != DirectoryIntegration::Auto {
                let settings = client.request(api::call::Settings(api::Page { page_id: "appearance".into() }))?;
                settings["values"]["readingMode"].as_str().ok_or(crate::localization::text(client.locale().language, "validation.reading", &serde_json::json!({}), "终端阅读设置无效"))? == "auto"
            } else { true };
            let (command, integration) = match &resolved.launch {
                Launch::Command(command) => (Some(command.clone()), json!({"mode":"off"})),
                Launch::LoginShell if !reading_auto => (None, json!({"mode":resolved.directory.name()})),
                Launch::LoginShell => match integration::prepare(client, view, &p["context"]) {
                    Ok((command, mut state)) => {
                        if resolved.directory != DirectoryIntegration::Auto { state["mode"] = json!(resolved.directory.name()); }
                        (Some(command), state)
                    },
                    Err(reason) => (None, json!({"mode":if resolved.directory == DirectoryIntegration::Auto {"unavailable"} else {resolved.directory.name()},"reasonCode":reason})),
                },
            };
            Ok(Session {
                title: resolved.title.clone().unwrap_or_else(|| format!("终端 {next}")),
                title_message: if resolved.title.is_none() {json!({"key":"titles.terminal","args":{"number":next}})} else {Value::Null},
                context: p["context"].clone(), config: resolved.value(), command, integration,
                startup: Mutex::new(Startup::Waiting),
            })
        }).as_ref().map_err(Clone::clone)?;
        if slot.closed.load(Ordering::Acquire) {
            return Err(crate::localization::text(
                client.locale().language,
                "session.closed",
                &serde_json::json!({}),
                "终端页面已关闭",
            )
            .into());
        }
        Ok(())
    }
    fn slot(&self, view: &str, client: &Client) -> Result<Arc<Slot>, RpcError> {
        self.entries
            .lock()
            .unwrap()
            .get(view)
            .cloned()
            .ok_or_else(|| {
                crate::localization::text(
                    client.locale().language,
                    "session.notCreated",
                    &serde_json::json!({}),
                    "终端尚未创建",
                )
                .into()
            })
    }
    pub fn read(&self, client: &Client, p: &Value) -> Result<Value, RpcError> {
        let slot = self.slot(
            p["viewId"].as_str().ok_or(crate::localization::text(
                client.locale().language,
                "validation.viewId",
                &serde_json::json!({}),
                "缺少 viewId",
            ))?,
            client,
        )?;
        let session = slot.get(p, client)?;
        Ok(session.value())
    }
    pub fn start(&self, client: &Client, p: &Value) -> Result<Value, RpcError> {
        let view = p["viewId"].as_str().ok_or(crate::localization::text(
            client.locale().language,
            "validation.viewId",
            &serde_json::json!({}),
            "缺少 viewId",
        ))?;
        let supplied = Size::parse(&p["data"], client)?;
        let slot = self.slot(view, client)?;
        let session = slot.get(p, client)?;
        let size = {
            let mut state = session.startup.lock().unwrap();
            match &*state {
                Startup::Waiting => {
                    *state = Startup::Opening {
                        size: supplied,
                        in_flight: true,
                    };
                    supplied
                }
                Startup::Opening {
                    size,
                    in_flight: false,
                } => {
                    let size = *size;
                    *state = Startup::Opening {
                        size,
                        in_flight: true,
                    };
                    size
                }
                _ => {
                    drop(state);
                    return Ok(session.value());
                }
            }
        };
        // Confirmation reuses the original request; the core owns one resource per view.
        let result = client.request(api::call::TerminalOpen(api::TerminalOpen {
            view_id: view.into(),
            cols: size.cols,
            rows: size.rows,
            command: session.command.clone(),
        }));
        let mut state = session.startup.lock().unwrap();
        if slot.closed.load(Ordering::Acquire) {
            drop(state);
            if let Ok(resource) = result {
                close(client, resource.id)?;
            }
            return Err(crate::localization::text(
                client.locale().language,
                "session.closed",
                &serde_json::json!({}),
                "终端页面已关闭",
            )
            .into());
        }
        *state = match result {
            Ok(resource) => Startup::Opened {
                size,
                id: resource.id,
            },
            Err(error) if error.data["dispatch"] == "unknown" || error.code == -32003 => {
                Startup::Opening {
                    size,
                    in_flight: false,
                }
            }
            Err(error) => Startup::Failed { size, error },
        };
        drop(state);
        Ok(session.value())
    }
    pub fn dispose(&self, client: &Client, view: &str) -> Result<(), RpcError> {
        let Some(slot) = self.entries.lock().unwrap().remove(view) else {
            return Ok(());
        };
        // Synchronize closure with startup result publication, without holding a lock over RPC.
        let id = if let Some(Ok(session)) = slot.session.get() {
            let state = session.startup.lock().unwrap();
            slot.closed.store(true, Ordering::Release);
            match &*state {
                Startup::Opened { id, .. } => Some(id.clone()),
                _ => None,
            }
        } else {
            slot.closed.store(true, Ordering::Release);
            None
        };
        if let Some(id) = id {
            close(client, id)?;
        }
        Ok(())
    }
}
impl Slot {
    fn get(&self, p: &Value, client: &Client) -> Result<&Session, RpcError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(crate::localization::text(
                client.locale().language,
                "session.closed",
                &serde_json::json!({}),
                "终端页面已关闭",
            )
            .into());
        }
        let session = self
            .session
            .get()
            .ok_or(crate::localization::text(
                client.locale().language,
                "session.preparing",
                &serde_json::json!({}),
                "终端仍在准备",
            ))?
            .as_ref()
            .map_err(Clone::clone)?;
        if session.context != p["context"] {
            return Err(crate::localization::text(
                client.locale().language,
                "session.contextChanged",
                &serde_json::json!({}),
                "终端上下文已改变",
            )
            .into());
        }
        Ok(session)
    }
}
impl Session {
    fn value(&self) -> Value {
        let state = self.startup.lock().unwrap();
        let (startup, id, size) = match &*state {
            Startup::Waiting => (json!({"state":"waitingSize"}), None, None),
            Startup::Opening { size, in_flight } => (
                json!({"state":"opening","confirm":!in_flight}),
                None,
                Some(*size),
            ),
            Startup::Opened { size, id } => (json!({"state":"opened"}), Some(id), Some(*size)),
            Startup::Failed { size, error } => (
                json!({"state":"failed","error":{"message":error.message,"code":error.code}}),
                None,
                Some(*size),
            ),
        };
        json!({"startup":startup,"streamId":id,"initialSize":size.map(Size::value),"title":self.title,"titleMessage":self.title_message,"openedContext":self.context,"integration":self.integration,"createParams":self.config})
    }
}
fn close(client: &Client, id: String) -> Result<(), RpcError> {
    client.request(api::call::TerminalClose(api::Resource { id }))?;
    Ok(())
}
