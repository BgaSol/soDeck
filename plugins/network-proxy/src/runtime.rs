use crate::failure;
use crate::{
    rules::{Kind, Rule, Rules},
    socks5::{Action, Socks},
};
use serde_json::{json, Value};
use sodeck_plugin_client::protocol::network::{FailureCode, FailureStage, NetworkFailure};
use sodeck_plugin_client::protocol::requests as api;
use sodeck_plugin_client::Client;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
pub struct View {
    pub page: crate::projection::Page,
    pub server: String,
    pub kind: String,
    pub context: Value,
    pub draft: Value,
    pub draft_base: Value,
    pub dirty: bool,
    pub navigation: Value,
    pub draft_revision: u64,
    pub navigation_revision: u64,
}
impl View {
    pub fn navigate(&mut self, state: Value) -> Result<(), String> {
        self.navigation_revision = self
            .navigation_revision
            .checked_add(1)
            .ok_or("导航序号已用尽")?;
        self.navigation = state;
        self.page.changed(Duration::ZERO);
        Ok(())
    }
}
pub struct Run {
    pub rule: Rule,
    pub view: String,
    pub listener: String,
    pub snapshot: Value,
    pub request: Value,
    pub auto_check: bool,
    probe_only: bool,
    pub stop_requested: bool,
    pub query_error: Option<String>,
    pub observed_at: Option<u64>,
    sent: bool,
    pub released: bool,
    pub last_error: Option<Value>,
    clients: HashMap<String, Peer>,
}
struct Peer {
    socks: Option<Socks>,
    remote: Option<String>,
    created: Instant,
    target: Option<Value>,
}
pub struct App {
    pub rules: Rules,
    pub views: HashMap<String, View>,
    pub runs: HashMap<String, Run>,
    pub checks: HashMap<String, Value>,
    pub sequence: u64,
    pub write_view: Option<String>,
    pub creation: Option<crate::target_selection::Creation>,
}
pub fn name(rule: &Rule) -> String {
    name_localized(
        rule,
        sodeck_plugin_client::protocol::localization::Language::ZhCn,
    )
}
fn name_localized(
    rule: &Rule,
    language: sodeck_plugin_client::protocol::localization::Language,
) -> String {
    let r = rule.value();
    r["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if r["type"] == "socks5" {
                crate::localization::text(language, "runtime.socksName", &json!({}), "SOCKS5 代理")
                    .into()
            } else {
                crate::localization::text(
                    language,
                    "runtime.forwardName",
                    &json!({"host":r["target"]["host"],"port":r["target"]["port"]}),
                    "TCP forward",
                )
            }
        })
}
impl Run {
    fn finished(&self) -> bool {
        self.released && self.snapshot["cleanupComplete"] == true
    }
}
impl App {
    pub fn changed_server(&mut self, server: &str, delay: Duration) {
        for v in self.views.values_mut().filter(|v| v.server == server) {
            v.page.changed(delay);
        }
    }
    pub fn changed_view(&mut self, view: &str) {
        if let Some(v) = self.views.get_mut(view) {
            v.page.changed(Duration::ZERO);
        }
    }
    pub fn changed_run(&mut self, id: &str, delay: Duration) {
        if let Some(run) = self.runs.get(id).filter(|r| !r.probe_only) {
            let server = run.rule.server.clone();
            self.changed_server(&server, delay);
        }
    }
    pub fn stop_view(&mut self, view: &str) {
        let ids = self
            .runs
            .iter()
            .filter(|(_, r)| r.view == view)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            let _ = self.stop(&id);
            if self.runs[&id].finished() {
                let run = self.runs.remove(&id).unwrap();
                if !run.probe_only {
                    self.changed_server(&run.rule.server, Duration::ZERO);
                }
            }
        }
    }
    pub fn has_work(&self) -> bool {
        self.runs.values().any(|r| !r.finished())
    }
    pub fn snapshot(&self, server: &str, offset: usize) -> Value {
        let total = self
            .rules
            .items
            .iter()
            .filter(|r| r.server == server)
            .count();
        let offset = offset.min(total.saturating_sub(1) / 20 * 20);
        let rows:Vec<_>=self.rules.items.iter().filter(|r|r.server==server).skip(offset).take(20).map(|r|json!({"rule":r.value(),"name":name(r),"run":self.runs.get(r.id.as_str()).map(|v|json!({"ruleRevision":v.rule.revision,"rule":v.rule.value(),"canStart":v.snapshot["cleanupComplete"]==true&&v.released&&v.query_error.is_none(),"lastError":v.last_error,"queryError":v.query_error,"observedAt":v.observed_at,"stopRequested":v.stop_requested,"snapshot":({let mut snapshot=v.snapshot.clone();snapshot.as_object_mut().map(|s|s.remove("clients"));snapshot})}))})).collect();
        let checks: serde_json::Map<String, Value> = rows
            .iter()
            .filter_map(|row| {
                let id = row["rule"]["id"].as_str()?;
                self.checks
                    .get(id)
                    .map(|check| (id.to_owned(), check.clone()))
            })
            .collect();
        json!({"rules":rows,"storageError":self.rules.error,"checks":checks,"total":total,"offset":offset})
    }
    pub fn start(
        &mut self,
        view: &str,
        id: &str,
        language: sodeck_plugin_client::protocol::localization::Language,
    ) -> Result<(), String> {
        let rule = self
            .rules
            .items
            .iter()
            .find(|r| r.id == id && self.views.get(view).is_some_and(|v| r.server == v.server))
            .ok_or(crate::localization::text(
                language,
                "runtime.missingRule",
                &json!({}),
                "规则不存在",
            ))?
            .clone();
        self.start_rule(view, rule, language, false)
    }
    pub(crate) fn start_rule(
        &mut self,
        view: &str,
        rule: Rule,
        language: sodeck_plugin_client::protocol::localization::Language,
        probe_only: bool,
    ) -> Result<(), String> {
        let id = rule.id.clone();
        let v = self.views.get(view).ok_or(crate::localization::text(
            language,
            "runtime.workspaceClosed",
            &json!({}),
            "工作区已关闭",
        ))?;
        if v.kind != "manager" {
            return Err(crate::localization::text(
                language,
                "runtime.sidebar",
                &json!({}),
                "需要网络侧栏",
            )
            .into());
        }
        if self.runs.get(&id).is_some_and(|r| {
            r.snapshot["cleanupComplete"] != true || !r.released || r.query_error.is_some()
        }) {
            return Err(crate::localization::text(
                language,
                "runtime.cleanup",
                &json!({}),
                "原监听尚未确认清理，请先停止并核对",
            )
            .into());
        }
        if self.runs.values().any(|r| {
            r.view == view && r.listener.is_empty() && r.snapshot["cleanupComplete"] != true
        }) {
            return Err(crate::localization::text(
                language,
                "runtime.pendingStart",
                &json!({}),
                "此页面有尚未确认的启动，请先查询或停止",
            )
            .into());
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or(crate::localization::text(
                language,
                "runtime.sequence",
                &json!({}),
                "操作序号已用尽，请重启插件",
            ))?;
        let request = json!({"viewId":view,"expectedContext":v.context,"operationId":format!("{id}/{}",self.sequence),"sequence":self.sequence.to_string(),"bind":rule.value()["bind"]});
        self.runs.insert(
            id.clone(),
            Run {
                rule,
                view: view.into(),
                listener: String::new(),
                snapshot: json!({"state":"starting","cleanupComplete":false}),
                request,
                stop_requested: false,
                auto_check: false,
                probe_only,
                query_error: None,
                observed_at: None,
                sent: false,
                released: false,
                last_error: None,
                clients: HashMap::new(),
            },
        );
        self.checks.remove(&id);
        self.changed_run(&id, Duration::ZERO);
        Ok(())
    }
    pub fn stop(&mut self, id: &str) -> Result<(), String> {
        let mut changed = self.checks.remove(id).is_some();
        if let Some(r) = self.runs.get_mut(id) {
            changed |= !r.stop_requested;
            r.stop_requested = true;
            r.auto_check = false;
        }
        if changed {
            self.changed_run(id, Duration::ZERO);
        }
        Ok(())
    }
}

// Snapshot requests and stream negotiation never hold App while waiting for RPC.
pub fn tick(service: &crate::service::Service, c: &Client) {
    let shared = &service.state;
    let mut ids = {
        let state = shared.lock().unwrap();
        let a = &*state;
        a.runs
            .iter()
            .filter(|(_, r)| !r.finished())
            .map(|(id, r)| (id.clone(), !r.stop_requested))
            .collect::<Vec<_>>()
    };
    ids.sort_by_key(|(_, normal)| *normal);
    for (id, _) in ids {
        let (request, method) = {
            let mut state = shared.lock().unwrap();
            let Some(r) = state.runs.get_mut(&id) else {
                continue;
            };
            if r.snapshot["cleanupComplete"] == true && r.released {
                continue;
            }
            let method = if r.snapshot["cleanupComplete"] == true {
                "net.listener.release"
            } else if r.stop_requested {
                "net.listener.cancel"
            } else if !r.sent {
                r.sent = true;
                "net.listener.create"
            } else {
                "net.listener.lookup"
            };
            (r.request.clone(), method)
        };
        let result = (|| {
            use api::{call, ListenerCreate, ListenerIntent};
            let intent = || {
                serde_json::from_value::<ListenerIntent>({
                    let mut p = request.clone();
                    p.as_object_mut().unwrap().remove("bind");
                    p
                })
                .map_err(|_| {
                    sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                        c.locale().language,
                        "params.listener",
                        &serde_json::json!({}),
                        "监听请求参数无效",
                    ))
                })
            };
            match method {
                "net.listener.create" => c.request(call::ListenerCreate(
                    serde_json::from_value::<ListenerCreate>(request.clone()).map_err(|_| {
                        sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                            c.locale().language,
                            "params.listenerCreate",
                            &serde_json::json!({}),
                            "监听创建参数无效",
                        ))
                    })?,
                )),
                "net.listener.lookup" => c.request(call::ListenerLookup(intent()?)),
                "net.listener.cancel" => c.request(call::ListenerCancel(intent()?)),
                "net.listener.release" => c.request(call::ListenerRelease(intent()?)),
                _ => unreachable!(),
            }
        })();
        let mut state = shared.lock().unwrap();
        let Some(r) = state.runs.get_mut(&id).filter(|r| r.request == request) else {
            continue;
        };
        let was_failed = r.snapshot["state"] == "failed";
        let mut changed = false;
        let mut progress = false;
        let old_error = r.query_error.take();
        match result {
            Ok(mut value) => {
                if method == "net.listener.release" {
                    r.released = true;
                    r.clients.clear();
                    if r.probe_only {
                        service.selection_changed.notify_all();
                    } else {
                        state.changed_run(&id, Duration::ZERO);
                        service.publish();
                    }
                    continue;
                }
                if let Some(listener) = value["listenerId"].as_str() {
                    changed = r.listener != listener;
                    r.listener = listener.into();
                }
                if value["state"] == "retired" && value["cleanupComplete"] == true {
                    changed = true;
                    r.snapshot["cleanupComplete"] = json!(true);
                    r.snapshot["state"] = json!("closed");
                } else if value["snapshot"].is_object() {
                    let mut next = value["snapshot"].take();
                    // Negotiating clients have their own lifecycle. They are not
                    // part of the management page or the shared projection.
                    next.as_object_mut().unwrap().remove("clients");
                    if r.snapshot != next {
                        progress = !changed
                            && [
                                "state",
                                "address",
                                "cleanupComplete",
                                "failure",
                                "listenerId",
                                "path",
                                "error",
                            ]
                            .iter()
                            .all(|key| r.snapshot[*key] == next[*key]);
                        changed = true;
                        r.snapshot = next;
                    }
                } else {
                    r.query_error = Some(
                        crate::localization::text(
                            c.locale().language,
                            "runtime.notObserved",
                            &json!({}),
                            "核心尚未观测到创建；可以继续查询或停止原启动",
                        )
                        .into(),
                    );
                }
                if r.query_error.is_none() {
                    r.observed_at = Some(crate::service::now() / 1000);
                }
            }
            Err(e) => r.query_error = Some(e.message),
        }
        let notification=(!r.probe_only&&!was_failed&&r.snapshot["state"]=="failed"&&!r.stop_requested).then(||json!({"title":crate::localization::text(c.locale().language,"runtime.interrupted",&json!({}),"网络隧道已中断"),"body":format!("{}：{}",name_localized(&r.rule,c.locale().language),r.snapshot["error"]["message"].as_str().unwrap_or(&crate::localization::text(c.locale().language,"runtime.disconnected",&json!({}),"连接已断开"))),"level":"warning","notify":true,"dedupeKey":format!("tunnel-{}",r.rule.server)}));
        let error_changed = old_error != r.query_error;
        if changed || error_changed {
            if r.probe_only {
                service.selection_changed.notify_all();
            } else {
                let delay = if progress && !error_changed {
                    Duration::from_millis(800)
                } else {
                    Duration::ZERO
                };
                state.changed_run(&id, delay);
                // Byte counters are private to the manager. Public liveness
                // uses real observations at the publisher's heartbeat.
                if delay.is_zero() {
                    service.publish();
                }
            }
        }
        drop(state);
        if let Some(message) = notification {
            let _ = serde_json::from_value::<api::Message>(message)
                .map_err(|_| {
                    sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                        c.locale().language,
                        "params.core",
                        &serde_json::json!({}),
                        "核心请求参数无效",
                    ))
                })
                .and_then(|params| c.request(api::call::Message(params)))
                .map_err(|e| e.message);
        }
    }
    let views = {
        let state = shared.lock().unwrap();
        let a = &*state;
        a.views
            .iter()
            .filter(|(_, v)| v.kind == "manager")
            .filter(|(view, _)| {
                a.runs.values().any(|r| {
                    r.view == **view
                        && !r.finished()
                        && !r.stop_requested
                        && !r.listener.is_empty()
                        && r.snapshot["state"] == "running"
                        && r.query_error.is_none()
                }) && !a.runs.values().any(|r| {
                    r.view == **view
                        && r.listener.is_empty()
                        && r.snapshot["cleanupComplete"] != true
                })
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    };
    for view in views {
        let Ok(result) = c
            .request(api::call::NetPoll(api::NetPoll {
                view_id: view.to_string(),
            }))
            .map_err(|e| e.message)
        else {
            continue;
        };
        let mut close = Vec::new();
        {
            let mut state = shared.lock().unwrap();
            let a = &mut *state;
            for item in result["items"].as_array().into_iter().flatten() {
                let Some(id) = item["streamId"].as_str() else {
                    continue;
                };
                if let Some(r) = a.runs.values_mut().find(|r| {
                    r.view == view
                        && !r.finished()
                        && !r.listener.is_empty()
                        && r.listener == item["listenerId"].as_str().unwrap_or("")
                        && !r.stop_requested
                        && r.query_error.is_none()
                }) {
                    if r.clients.len() < 16 && (!r.probe_only || id.contains("@probe:")) {
                        r.clients.entry(id.into()).or_insert(Peer {
                            socks: if matches!(r.rule.kind, Kind::Socks5) {
                                Some(Socks::default())
                            } else {
                                None
                            },
                            remote: None,
                            created: Instant::now(),
                            target: None,
                        });
                        continue;
                    }
                }
                close.push(id.to_owned());
            }
        }
        for id in close {
            let _ = c
                .request(api::call::StreamClose(api::Resource { id: id.to_string() }))
                .map_err(|e| e.message);
        }
    }
    let ids = {
        let state = shared.lock().unwrap();
        let a = &*state;
        a.runs
            .iter()
            .filter(|(_, r)| !r.finished() && !r.clients.is_empty())
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    };
    for id in ids {
        let (request, listener, rule, mut clients) = {
            let mut state = shared.lock().unwrap();
            let Some(r) = state.runs.get_mut(&id) else {
                continue;
            };
            if r.stop_requested || r.query_error.is_some() || r.snapshot["state"] != "running" {
                continue;
            }
            (
                r.request.clone(),
                r.listener.clone(),
                r.rule.clone(),
                std::mem::take(&mut r.clients),
            )
        };
        let mut last_error = None;
        clients.retain(|peer_id, peer| {
            let active = { let state = shared.lock().unwrap(); state.runs.get(&id).is_some_and(|r| r.request == request && !r.stop_requested) };
            let result = if active { advance(c, &listener, &rule, peer_id, peer) } else { Err(failure::cancelled(c.locale().language,FailureStage::Negotiation)) };
            match result {
                Ok(done) => !done,
                Err(error) => {
                    finish_peer(c, peer_id, peer, active, &error);
                    if active && error.code != FailureCode::Cancelled {
                        // Core-created probes belong to the check, not ordinary client history.
                        if !peer_id.contains("@probe:") {
                            last_error = Some(json!({"message":error.message,"failure":error,"target":peer.target,"observedAt":crate::service::now()}));
                        }
                        let _ = serde_json::from_value::<api::Log>(json!({"level":"warn","message":"隧道目标连接或协商失败","fields":{"ruleId":id,"runId":request["operationId"],"target":peer.target,"failure":error}}))
                            .map_err(|_| sodeck_plugin_client::RpcError::invalid(crate::localization::text(c.locale().language, "params.core", &serde_json::json!({}), "核心请求参数无效")))
                            .and_then(|params| c.request(api::call::Log(params)));
                    }
                    false
                }
            }
        });
        let mut state = shared.lock().unwrap();
        if let Some(r) = state
            .runs
            .get_mut(&id)
            .filter(|r| r.request == request && !r.stop_requested)
        {
            r.clients.extend(clients);
            if last_error.is_some() {
                r.last_error = last_error;
                state.changed_run(&id, Duration::ZERO);
                service.publish();
            }
        }
    }
    let mut state = shared.lock().unwrap();
    let a = &mut *state;
    let mut removed = Vec::new();
    a.runs.retain(|_, r| {
        if a.views.contains_key(&r.view) || !r.finished() {
            return true;
        }
        if !r.probe_only {
            removed.push(r.rule.server.clone());
        }
        false
    });
    for server in removed {
        a.changed_server(&server, Duration::ZERO);
        service.publish();
    }
}

fn finish_peer(c: &Client, id: &str, peer: &mut Peer, active: bool, failure: &NetworkFailure) {
    let response = peer
        .socks
        .as_mut()
        .and_then(|s| s.failure_reply(failure::socks_reply(failure)));
    if active {
        if let Some(bytes) = response {
            let _ =
                serde_json::from_value::<api::StreamWrite>(json!({"streamId":id,"bytes":bytes}))
                    .map_err(|_| {
                        sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                            c.locale().language,
                            "params.core",
                            &serde_json::json!({}),
                            "核心请求参数无效",
                        ))
                    })
                    .and_then(|params| c.request(api::call::StreamWrite(params)));
            let _ = c.request(api::call::StreamFinish(api::Stream {
                stream_id: id.to_owned(),
            }));
        } else {
            let _ = c.request(api::call::StreamClose(api::Resource { id: id.to_owned() }));
        }
    }
    if let Some(remote) = &peer.remote {
        let _ = c.request(api::call::StreamClose(api::Resource { id: remote.clone() }));
    }
}

fn target(
    c: &Client,
    listener: &str,
    id: &str,
    host: &str,
    port: u16,
) -> Result<String, NetworkFailure> {
    serde_json::from_value::<api::TcpOpen>(json!({"listenerId":listener,"clientStreamId":id,"operationId":"target","host":host,"port":port})).map_err(|_| sodeck_plugin_client::RpcError::invalid(crate::localization::text(c.locale().language, "params.core", &serde_json::json!({}), "核心请求参数无效"))).and_then(|params| c.request(api::call::TcpOpen(params))).map_err(|error|failure::rpc(c.locale().language,error))?["streamId"].as_str().map(str::to_owned).ok_or_else(||failure::protocol(crate::localization::text(c.locale().language, "runtime.remoteStreamMissing", &serde_json::json!({}), "没有返回远端流")))
}
fn advance(
    c: &Client,
    listener: &str,
    rule: &Rule,
    id: &str,
    p: &mut Peer,
) -> Result<bool, NetworkFailure> {
    if p.created.elapsed() > Duration::from_secs(14) {
        return Err(NetworkFailure::timeout(
            FailureStage::Negotiation,
            &crate::localization::text(
                c.locale().language,
                "runtime.proxyNegotiationTimeout",
                &serde_json::json!({}),
                "代理协商超时",
            ),
        ));
    }
    if let Some(remote) = &p.remote {
        let status = c
            .request(api::call::StreamStatus(api::Stream {
                stream_id: remote.to_string(),
            }))
            .map_err(|error| failure::rpc(c.locale().language, error))?;
        return match status["state"].as_str() {
            Some("ready") => {
                if let Some(socks) = &mut p.socks {
                    serde_json::from_value::<api::StreamWrite>(
                        json!({"streamId":id,"bytes":socks.succeeded()}),
                    )
                    .map_err(|_| {
                        sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                            c.locale().language,
                            "params.core",
                            &serde_json::json!({}),
                            "核心请求参数无效",
                        ))
                    })
                    .and_then(|params| c.request(api::call::StreamWrite(params)))
                    .map_err(|error| failure::rpc(c.locale().language, error))?;
                }
                serde_json::from_value::<api::StreamSplice>(json!({"listenerId":listener,"leftId":id,"rightId":remote,"operationId":"relay"})).map_err(|_| sodeck_plugin_client::RpcError::invalid(crate::localization::text(c.locale().language, "params.core", &serde_json::json!({}), "核心请求参数无效"))).and_then(|params| c.request(api::call::StreamSplice(params))).map_err(|error|failure::rpc(c.locale().language,error))?;
                Ok(true)
            }
            Some("failed" | "closed") => Err(failure::read(c.locale().language, &status)),
            _ => Ok(false),
        };
    }
    let Some(socks) = &mut p.socks else {
        p.target = Some(
            json!({"host":rule.target().map(|t| &t.host),"port":rule.target().map(|t| t.port)}),
        );
        p.remote = Some(target(
            c,
            listener,
            id,
            &rule
                .target()
                .ok_or_else(|| {
                    failure::protocol(crate::localization::text(
                        c.locale().language,
                        "runtime.targetMissing",
                        &serde_json::json!({}),
                        "TCP 规则缺少目标",
                    ))
                })?
                .host,
            rule.target()
                .ok_or_else(|| {
                    failure::protocol(crate::localization::text(
                        c.locale().language,
                        "runtime.targetMissing",
                        &serde_json::json!({}),
                        "TCP 规则缺少目标",
                    ))
                })?
                .port,
        )?);
        return Ok(false);
    };
    let read =
        serde_json::from_value::<api::StreamRead>(json!({"streamId":id,"maxBytes":socks.next()}))
            .map_err(|_| {
                sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                    c.locale().language,
                    "params.core",
                    &serde_json::json!({}),
                    "核心请求参数无效",
                ))
            })
            .and_then(|params| c.request(api::call::StreamRead(params)))
            .map_err(|error| failure::rpc(c.locale().language, error))?;
    if read["pending"] == true {
        return Ok(false);
    }
    if read["eof"] == true {
        let _ = c.request(api::call::StreamClose(api::Resource { id: id.to_owned() }));
        return Ok(true);
    }
    let bytes: Vec<u8> = serde_json::from_value(read["data"].clone()).map_err(|_| {
        failure::protocol(crate::localization::text(
            c.locale().language,
            "runtime.negotiationResponse",
            &serde_json::json!({}),
            "协商响应无效",
        ))
    })?;
    match socks
        .feed(c.locale().language, &bytes)
        .map_err(failure::protocol)?
    {
        Action::Read(needed) => {
            debug_assert!(needed > 0);
        }
        Action::Write(bytes) => {
            serde_json::from_value::<api::StreamWrite>(json!({"streamId":id,"bytes":bytes}))
                .map_err(|_| {
                    sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                        c.locale().language,
                        "params.core",
                        &serde_json::json!({}),
                        "核心请求参数无效",
                    ))
                })
                .and_then(|params| c.request(api::call::StreamWrite(params)))
                .map_err(|error| failure::rpc(c.locale().language, error))?;
        }
        Action::Reject(bytes) => {
            serde_json::from_value::<api::StreamWrite>(json!({"streamId":id,"bytes":bytes}))
                .map_err(|_| {
                    sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                        c.locale().language,
                        "params.core",
                        &serde_json::json!({}),
                        "核心请求参数无效",
                    ))
                })
                .and_then(|params| c.request(api::call::StreamWrite(params)))
                .map_err(|error| failure::rpc(c.locale().language, error))?;
            c.request(api::call::StreamFinish(api::Stream {
                stream_id: id.to_string(),
            }))
            .map_err(|error| failure::rpc(c.locale().language, error))?;
            return Ok(true);
        }
        Action::Connect(host, port) => {
            p.target = Some(json!({"host":host,"port":port}));
            p.remote = Some(target(c, listener, id, &host, port)?);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pagination_clamps_after_delete_and_keeps_checks_with_their_server_page() {
        let mut rules = Rules::open(
            std::env::temp_dir().join(format!("sodeck-network-page-test-{}", std::process::id())),
        );
        rules.items = (0..21)
            .map(|i| Rule::parse(&json!({"id":format!("rule-{i}"),"serverId":"server","name":"rule","revision":1,"type":"socks5","bind":{"host":"127.0.0.1","port":0}})).unwrap())
            .collect();
        let mut app = App {
            rules,
            views: HashMap::new(),
            runs: HashMap::new(),
            checks: (0..21)
                .map(|i| (format!("rule-{i}"), json!({"ok":true})))
                .collect(),
            creation: None,
            sequence: 0,
            write_view: None,
        };
        let page = app.snapshot("server", 20);
        assert_eq!(page["rules"].as_array().unwrap().len(), 1);
        assert_eq!(page["checks"].as_object().unwrap().len(), 1);
        assert_eq!(page["checks"]["rule-20"]["ok"], true);
        app.rules.items.pop();
        let page = app.snapshot("server", 20);
        assert_eq!(page["offset"], 0);
        assert_eq!(page["rules"].as_array().unwrap().len(), 20);
        assert!(page["checks"].get("rule-20").is_none());
        let page = app.snapshot("another-server", 0);
        assert_eq!(page["total"], 0);
        assert!(page["checks"].as_object().unwrap().is_empty());
    }
}
