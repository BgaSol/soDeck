use crate::{cli, commands, connection::Snapshot, resources, runtime};
use serde_json::{json, Value};
use sodeck_plugin_client::protocol::requests as api;
use sodeck_plugin_client::Client;
use std::{
    collections::BTreeMap,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
#[derive(Clone)]
struct Pull {
    ticket: Option<Value>,
    target: Snapshot,
    id: Option<String>,
    created: Instant,
    cancelled: bool,
    finished: bool,
    epoch: u64,
    reference: String,
    request: String,
}
pub struct Pulls {
    app: runtime::Shared,
    client: Client,
    items: Mutex<BTreeMap<String, Pull>>,
    admission: Mutex<()>,
    wake: mpsc::SyncSender<()>,
}
impl Pulls {
    pub fn new(app: runtime::Shared, client: Client, workers: &crate::Workers) -> Arc<Self> {
        let (wake, rx) = mpsc::sync_channel(1);
        let service = Arc::new(Self {
            app,
            client,
            items: Mutex::new(BTreeMap::new()),
            admission: Mutex::new(()),
            wake: wake.clone(),
        });
        let weak = Arc::downgrade(&service);
        workers.lock().unwrap().push(std::thread::spawn(move || {
            let Some(service) = weak.upgrade() else {
                return;
            };
            let _stop = service.client.on_close(move || {
                let _ = wake.try_send(());
            });
            drop(service);
            loop {
                let Some(service) = weak.upgrade() else { break };
                if service.client.is_closed() {
                    break;
                }
                service.poll();
                let active = service.items.lock().unwrap().values().any(|p| !p.finished);
                drop(service);
                if active {
                    let _ = rx.recv_timeout(Duration::from_millis(500));
                } else if rx.recv().is_err() {
                    break;
                }
            }
        }));
        service
    }
    pub fn event(&self, view: &str, input: &Value) -> Result<Value, String> {
        let language = self.client.locale().language;
        if input["action"] == "pull.cancel" {
            let mut items = self.items.lock().unwrap();
            let p = items.get_mut(view).ok_or(crate::localization::in_language(
                language,
                "pulls.none",
                serde_json::json!({}),
                "没有拉取任务",
            ))?;
            p.cancelled = true;
            let _ = self.wake.try_send(());
            return Ok(json!({"accepted":true}));
        }
        if input["action"] != "pull.start" {
            return Err(crate::localization::in_language(
                language,
                "pulls.action",
                serde_json::json!({}),
                "未知拉取动作",
            ));
        }
        let reference = resources::pull_reference(
            self.client.locale().language,
            input["reference"]
                .as_str()
                .ok_or(crate::localization::in_language(
                    language,
                    "pulls.referenceMissing",
                    serde_json::json!({}),
                    "缺少镜像引用",
                ))?,
        )?;
        // Reserve the view and capacity together without nesting App/items locks.
        let admission = self.admission.lock().unwrap();
        let a = self.app.lock().unwrap();
        let v = a.views.get(view).ok_or(crate::localization::in_language(
            language,
            "pulls.viewClosed",
            serde_json::json!({}),
            "页面已关闭",
        ))?;
        if let Some((_, _, old)) = v.intent_receipt(input["requestId"].as_str().unwrap_or("")) {
            if *old != *input {
                return Err(crate::localization::in_language(
                    language,
                    "pulls.requestConflict",
                    serde_json::json!({}),
                    "相同请求参数不同",
                ));
            }
            return Ok(json!({"accepted":true,"replayed":true}));
        }
        a.check_scope(view, input)?;
        if a.views[view].kind != "browser" {
            return Err(crate::localization::in_language(
                language,
                "pulls.useTree",
                serde_json::json!({}),
                "请从资源树拉取镜像",
            ));
        }
        drop(a);
        {
            let items = self.items.lock().unwrap();
            if items.get(view).is_some_and(|p| !p.finished) {
                return Err(crate::localization::in_language(
                    language,
                    "pulls.treeBusy",
                    serde_json::json!({}),
                    "当前资源树已有拉取任务",
                ));
            }
            if items.values().filter(|p| !p.finished).count() >= 2 {
                return Err(crate::localization::in_language(
                    language,
                    "pulls.limit",
                    serde_json::json!({}),
                    "插件已有两个镜像拉取任务，请稍后重试",
                ));
            }
        }
        let mut a = self.app.lock().unwrap();
        a.check_scope(view, input)?;
        a.record_intent(view, input, input.clone())?;
        let v = a.views.get_mut(view).unwrap();
        let target = v
            .target
            .as_ref()
            .ok_or(crate::localization::in_language(
                language,
                "pulls.unidentified",
                serde_json::json!({}),
                "Docker 连接尚未识别",
            ))?
            .clone();
        v.pull = json!({"state":"opening","reference":reference,"context":v.context,"endpoint":v.endpoint,"engineId":v.expected_engine,"scopeEpoch":v.epoch.to_string(),"message":crate::localization::in_language(language, "pulls.starting", serde_json::json!({}), "正在启动公开镜像拉取"),"requestId":input["requestId"]});
        v.changed();
        let epoch = v.epoch;
        drop(a);
        let mut items = self.items.lock().unwrap();
        let old_id = items.remove(view).and_then(|p| p.id);
        items.insert(
            view.into(),
            Pull {
                ticket: None,
                target,
                id: None,
                created: Instant::now(),
                cancelled: false,
                finished: false,
                epoch,
                reference,
                request: input["requestId"].as_str().unwrap().into(),
            },
        );
        drop(items);
        drop(admission);
        let _ = self.wake.try_send(());
        if let Some(id) = old_id {
            let _ = self
                .client
                .request(api::call::ProcessRelease(api::Process {
                    process_id: id.to_string(),
                }))
                .map_err(|e| e.message);
        }
        Ok(json!({"accepted":true}))
    }
    pub fn dispose(&self, view: &str) {
        let removed = self.items.lock().unwrap().remove(view);
        if let Some(p) = removed {
            let _ = self.wake.try_send(());
            if let Some(id) = p.id {
                let _ = self
                    .client
                    .request(api::call::ProcessRelease(api::Process {
                        process_id: id.to_string(),
                    }))
                    .map_err(|e| e.message);
            }
        }
    }
    fn poll(&self) {
        let language = self.client.locale().language;
        let mut items = self.items.lock().unwrap().clone();
        let alive = self
            .app
            .lock()
            .unwrap()
            .views
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        for view in items
            .keys()
            .filter(|id| !alive.contains(*id))
            .cloned()
            .collect::<Vec<_>>()
        {
            self.dispose(&view);
            items.remove(&view);
        }
        for (view, p) in items.iter_mut().filter(|(_, p)| !p.finished) {
            let expired = p.created.elapsed() > Duration::from_secs(15 * 60);
            let current = self.app.lock().unwrap().views.get(view).is_some_and(|v| {
                v.epoch == p.epoch
                    && v.pull["requestId"] == p.request
                    && v.target.as_ref().is_some_and(|t| t.same(&p.target))
            });
            if !current {
                p.cancelled = true;
            }
            if p.ticket.is_none() && !p.cancelled && !expired {
                let result = cli::prepare(
                    &self.client,
                    view,
                    &p.target,
                    &["image", "pull", &p.reference],
                    None,
                    false,
                )
                .map_err(|e| e.message)
                .and_then(|prepared| {
                    runtime::open_stream(
                        &self.app,
                        &self.client,
                        view,
                        &p.target,
                        "pull",
                        prepared,
                        4 * 1024 * 1024,
                        true,
                    )
                });
                match result {
                    Ok((ticket, reply)) => {
                        p.ticket = Some(ticket);
                        p.id = reply.and_then(|r| r["processId"].as_str().map(str::to_string));
                    }
                    Err(error) => {
                        p.finished = true;
                        self.finish(view, p, "failed", &error);
                        continue;
                    }
                }
            }
            if p.ticket.is_none() {
                p.finished = true;
                self.finish(
                    view,
                    p,
                    "failed",
                    crate::localization::in_language(
                        language,
                        "pulls.cancelledBeforeSend",
                        serde_json::json!({}),
                        "拉取尚未发送，已取消或目标改变",
                    ),
                );
                continue;
            }
            if p.id.is_none() {
                let found = serde_json::from_value::<
                    sodeck_plugin_client::protocol::session::ProcessStart,
                >(p.ticket.as_ref().unwrap().clone())
                .map_err(|_| {
                    sodeck_plugin_client::RpcError::invalid(crate::localization::in_language(
                        language,
                        "pulls.coreParams",
                        serde_json::json!({}),
                        "核心请求参数无效",
                    ))
                })
                .and_then(|params| self.client.request(api::call::ProcessLookup(params)));
                let result = match found {
                    Ok(r) if r.known => Ok(json!(r)),
                    Ok(_) if !p.cancelled && !expired => serde_json::from_value::<
                        sodeck_plugin_client::protocol::session::ProcessStart,
                    >(
                        p.ticket.as_ref().unwrap().clone()
                    )
                    .map_err(|_| {
                        sodeck_plugin_client::RpcError::invalid(crate::localization::in_language(
                            language,
                            "pulls.coreParams",
                            serde_json::json!({}),
                            "核心请求参数无效",
                        ))
                    })
                    .and_then(|params| self.client.request(api::call::ProcessStart(params)))
                    .map(|reply| json!(reply)),
                    Ok(_) => {
                        p.finished = true;
                        self.finish(
                            view,
                            p,
                            "unknown",
                            crate::localization::in_language(
                                language,
                                "pulls.startUnconfirmed",
                                serde_json::json!({}),
                                "原拉取启动回执未确认；不会生成新的操作意图",
                            ),
                        );
                        continue;
                    }
                    Err(e) => Err(e),
                };
                match result {
                    Ok(r) => p.id = r["processId"].as_str().map(str::to_owned),
                    Err(e) if e.code == -32003 => continue,
                    Err(e) => {
                        p.finished = true;
                        self.finish(view, p, "failed", &e.message);
                        continue;
                    }
                }
            }
            let Some(id) = &p.id else { continue };
            if p.cancelled || expired {
                let _ = self
                    .client
                    .request(api::call::ProcessCancel(api::Process {
                        process_id: id.to_string(),
                    }))
                    .map_err(|e| e.message);
            }
            match self
                .client
                .request(api::call::ProcessStatus(api::Process {
                    process_id: id.to_string(),
                }))
                .map_err(|e| e.message)
            {
                Ok(status) => {
                    if status.finished || expired {
                        let mut a = self.app.lock().unwrap();
                        if let Some(v) = a.views.get_mut(view).filter(|v| {
                            v.epoch == p.epoch
                                && v.pull["requestId"] == p.request
                                && v.target.as_ref().is_some_and(|t| t.same(&p.target))
                        }) {
                            v.pull["producedBytes"] = json!(status.produced_bytes);
                        }
                    }
                    if status.finished || expired {
                        p.finished = true;
                        if let Some(message) = cli::startup_error(
                            self.client.locale().language,
                            &json!(status.startup),
                        ) {
                            self.finish(view, p, "failed", &message);
                            continue;
                        }
                        let (state, message) = if status.finished
                            && status.state == "completed"
                            && status.remote_exit_confirmed
                            && status.exit_code == Some(0)
                        {
                            (
                                "succeeded",
                                crate::localization::in_language(
                                    language,
                                    "pulls.succeeded",
                                    serde_json::json!({}),
                                    "镜像拉取成功；资源索引待刷新",
                                ),
                            )
                        } else if status.state == "completed" && status.remote_exit_confirmed {
                            (
                                "failed",
                                crate::localization::in_language(language, "pulls.failed", serde_json::json!({}), "拉取失败，请查看命令输出；当前仅管理公开源，不保存 Registry 凭据"),
                            )
                        } else {
                            (
                                "unknown",
                                crate::localization::in_language(language, "pulls.unknown", serde_json::json!({}), "取消、超时或连接中断，远端结果未确认；请刷新镜像，不会自动重发"),
                            )
                        };
                        self.finish(view, p, state, message);
                    } else {
                        let mut a = self.app.lock().unwrap();
                        if let Some(v) = a.views.get_mut(view).filter(|v| {
                            v.epoch == p.epoch
                                && v.pull["requestId"] == p.request
                                && v.target.as_ref().is_some_and(|t| t.same(&p.target))
                        }) {
                            let previous = v.pull.clone();
                            v.pull["state"] = json!("running");
                            v.pull["processId"] = json!(id);
                            v.pull["producedBytes"] = json!(status.produced_bytes);
                            v.pull["message"] = json!(crate::localization::in_language(
                                language,
                                "pulls.running",
                                serde_json::json!({}),
                                "正在拉取 · Docker 尚未确认退出"
                            ));
                            if previous != v.pull {
                                v.progress(Duration::from_millis(500));
                            }
                        }
                    }
                }
                Err(error) => {
                    let mut a = self.app.lock().unwrap();
                    if let Some(v) = a.views.get_mut(view).filter(|v| {
                        v.epoch == p.epoch
                            && v.pull["requestId"] == p.request
                            && v.target.as_ref().is_some_and(|t| t.same(&p.target))
                    }) {
                        let message = json!(commands::text(&error, 1024));
                        if v.pull["message"] != message {
                            v.pull["message"] = message;
                            v.changed();
                        }
                    }
                }
            }
            if expired {
                if let Some(id) = &p.id {
                    let _ = serde_json::from_value::<api::Process>(json!({"processId":id}))
                        .map_err(|_| {
                            sodeck_plugin_client::RpcError::invalid(
                                crate::localization::in_language(
                                    language,
                                    "pulls.coreParams",
                                    serde_json::json!({}),
                                    "核心请求参数无效",
                                ),
                            )
                        })
                        .and_then(|params| self.client.request(api::call::ProcessRelease(params)))
                        .map_err(|e| e.message);
                }
                p.id = None;
            }
        }
        let mut orphaned = vec![];
        {
            let mut registry = self.items.lock().unwrap();
            for (view, mut p) in items {
                if let Some(current) = registry
                    .get_mut(&view)
                    .filter(|old| old.created == p.created)
                {
                    p.cancelled |= current.cancelled;
                    *current = p;
                } else if let Some(id) = p.id {
                    orphaned.push(id);
                }
            }
            while registry.len() > 8 {
                let oldest = registry
                    .iter()
                    .filter(|(_, p)| p.finished)
                    .min_by_key(|(_, p)| p.created)
                    .map(|(id, _)| id.clone());
                let Some(view) = oldest else { break };
                if let Some(id) = registry.remove(&view).and_then(|p| p.id) {
                    orphaned.push(id);
                }
            }
        }
        for id in orphaned {
            let _ = self
                .client
                .request(api::call::ProcessRelease(api::Process {
                    process_id: id.to_string(),
                }))
                .map_err(|e| e.message);
        }
    }
    fn finish(&self, view: &str, p: &Pull, state: &str, message: impl AsRef<str>) {
        let language = self.client.locale().language;
        let mut a = self.app.lock().unwrap();
        if let Some(v) = a.views.get_mut(view).filter(|v| {
            v.epoch == p.epoch
                && v.pull["requestId"] == p.request
                && v.target.as_ref().is_some_and(|t| t.same(&p.target))
        }) {
            v.pull["state"] = json!(state);
            v.pull["processId"] = json!(p.id);
            v.pull["message"] = json!(commands::text(message.as_ref(), 2048));
            v.pull["reference"] = json!(p.reference);
            let task = v.pull.clone();
            v.tasks.push_front(task);
            if v.tasks.len() > 64 {
                v.tasks.pop_back();
            }
            v.changed();
            if v.epoch == p.epoch && v.pull["requestId"] == p.request && state == "succeeded" {
                a.refresh_loaded(view);
                a.wake();
            }
        }
        drop(a);
        let _=serde_json::from_value::<api::Log>(json!({"level":if state=="succeeded"{"info"}else{"warn"},"message":crate::localization::in_language(language, "pulls.completedTitle", serde_json::json!({}), "Docker 镜像拉取完成"),"fields":{"viewId":view,"reference":p.reference,"result":state}})).map_err(|_| sodeck_plugin_client::RpcError::invalid(crate::localization::in_language(language, "pulls.coreParams", serde_json::json!({}), "核心请求参数无效"))).and_then(|params| self.client.request(api::call::Log(params))).map_err(|e|e.message);
        if state != "succeeded" {
            let _=serde_json::from_value::<api::Message>(json!({"title":crate::localization::in_language(language, "pulls.incompleteTitle", serde_json::json!({}), "Docker 镜像拉取未完成"),"body":crate::localization::in_language(language,"pulls.resultBody",json!({"reference":p.reference}),"{reference}：请在 Docker 任务中查看结果"),"level":"warning","notify":false})).map_err(|_| sodeck_plugin_client::RpcError::invalid(crate::localization::in_language(language, "pulls.coreParams", serde_json::json!({}), "核心请求参数无效"))).and_then(|params| self.client.request(api::call::Message(params))).map_err(|e|e.message);
        }
    }
}
