use crate::{
    collectors::{self, Family},
    metrics::{self, Baseline},
};
use serde::Serialize;
use serde_json::{json, Value};
use sodeck_plugin_client::protocol::requests as api;
use sodeck_plugin_client::{Client, RpcError, ViewObserver};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod read;

pub const GROUPS: [&str; 5] = ["identity", "dynamic", "topology", "capacity", "uptime"];
pub struct Group {
    due: Option<Instant>,
    manual_pending: bool,
    pub observed: Option<u64>,
    pub success: Option<Instant>,
    pub error: Option<String>,
    failures: u8,
    quarantined: bool,
}
pub struct View {
    publisher: crate::shared_state::Publisher,
    pub context: Value,
    pub paused: bool,
    pub connected: bool,
    pub revision: u64,
    pub observer: ViewObserver,
    // Last revision that could affect a list or history page.
    data_revision: u64,
    pub data: crate::model::StatusState,
    pub navigation: Value,
    pub groups: Vec<Group>,
    pub history: BTreeMap<String, VecDeque<Point>>,
    family: Option<Family>,
    epoch: u64,
    sequence: u64,
    state_due: Instant,
    pending: Option<u64>,
    ticket: Option<Ticket>,
    probe: u8,
    baseline: Baseline,
    manual: bool,
    capacity_page: usize,
}
impl View {
    fn publish(&mut self, delay: Duration) {
        self.revision += 1;
        self.observer.changed(self.revision, delay);
    }

    pub fn changed(&mut self) {
        self.publish(Duration::ZERO);
    }

    fn data_changed(&mut self) {
        self.changed();
        self.data_revision = self.revision;
    }

    fn collection_due(&self, now: Instant) -> Option<Instant> {
        if !self.connected || (self.paused && !self.manual) {
            return None;
        }
        if self.family.is_none() {
            return (self.probe < 3).then_some(now);
        }
        self.groups
            .iter()
            .filter(|g| !g.quarantined)
            .filter_map(|g| {
                if g.manual_pending {
                    Some(now)
                } else if self.paused {
                    None
                } else {
                    g.due
                }
            })
            .min()
    }

    fn deadline(&self, now: Instant, slot: bool) -> Option<Instant> {
        if self.pending.is_some() {
            return None;
        }
        if let Some(t) = &self.ticket {
            let stale = t.epoch != self.epoch;
            if t.id.is_some() && (stale || (self.paused && !self.manual)) {
                return Some(now);
            }
            return Some(if stale {
                t.poll_due
            } else {
                t.poll_due.min(self.state_due)
            });
        }
        let mut due = self.state_due;
        if self.connected {
            if let Some(at) = self.publisher.deadline(now) {
                due = due.min(at);
            }
            if slot {
                if let Some(at) = self.collection_due(now) {
                    due = due.min(at);
                }
            }
        }
        Some(due)
    }

    fn cancel_ticket(&mut self) -> Option<Ticket> {
        let ticket = self.ticket.take()?;
        self.changed();
        Some(ticket)
    }
}
#[derive(Clone, Serialize)]
pub struct Point {
    at: u64,
    value: Option<f64>,
}
struct Ticket {
    epoch: u64,
    id: Option<String>,
    params: Value,
    nonce: String,
    group: usize,
    stdout: Vec<u8>,
    stderr: usize,
    a: String,
    b: String,
    paths: Vec<String>,
    targets: Vec<crate::mounts::Target>,
    poll_due: Instant,
}
pub struct App {
    pub language: sodeck_plugin_client::protocol::localization::Language,
    pub views: BTreeMap<String, View>,
    pub interval: u64,
    pub settings_revision: u64,
    round: usize,
    work_sequence: u64,
    last_tick: Instant,
    last_wall: SystemTime,
    scheduled: Option<Instant>,
    wake: Option<mpsc::SyncSender<()>>,
}
struct Work {
    view: String,
    // Cleanup runs independently and never owns a View's pending slot.
    request: Option<u64>,
    epoch: u64,
    kind: Kind,
    method: &'static str,
    params: Value,
}
#[derive(Clone, Copy)]
enum Kind {
    SharedGet,
    SharedPut,
    SharedRemove,
    State,
    Start,
    Poll,
    Cancel,
    Release,
}
struct Result {
    work: Work,
    result: std::result::Result<Value, RpcError>,
}
pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn stale_context(language: sodeck_plugin_client::protocol::localization::Language) -> RpcError {
    RpcError::session(
        "staleContext",
        crate::localization::in_language(
            language,
            "backend.staleContext",
            json!({}),
            "视图或连接已更换",
        ),
    )
}
impl App {
    pub fn new(interval: u64) -> Self {
        Self {
            views: BTreeMap::new(),
            interval,
            language: sodeck_plugin_client::protocol::localization::Language::ZhCn,
            settings_revision: 0,
            round: 0,
            work_sequence: 0,
            last_tick: Instant::now(),
            last_wall: SystemTime::now(),
            scheduled: None,
            wake: None,
        }
    }
    fn enforce_budget(&mut self) {
        for v in self.views.values_mut() {
            while cache_size(v) > 2 * 1024 * 1024 {
                if !shrink(v) {
                    break;
                }
            }
        }
        while self.views.values().map(cache_size).sum::<usize>() > 64 * 1024 * 1024 {
            let Some(id) = self
                .views
                .iter()
                .max_by_key(|(_, v)| cache_size(v))
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            if !shrink(self.views.get_mut(&id).unwrap()) {
                break;
            }
        }
    }
    pub fn current_view(&self, id: &str, context: &Value) -> std::result::Result<&View, RpcError> {
        self.views
            .get(id)
            .filter(|v| context.is_object() && v.context == *context)
            .ok_or_else(|| stale_context(self.language))
    }
    pub fn mount(&mut self, id: &str, context: &Value) -> std::result::Result<(), RpcError> {
        let language = self.language;
        if let Some(v) = self.views.get_mut(id).filter(|v| v.context != *context) {
            // Reconnection reuses the logical view; target.describe requires the new exact Context.
            if context["workspaceId"] != v.context["workspaceId"]
                || context["serverId"] != v.context["serverId"]
                || context["generation"].as_u64().unwrap_or(0)
                    <= v.context["generation"].as_u64().unwrap_or(0)
            {
                return Err(stale_context(language));
            }
            v.observer = ViewObserver::default();
            v.context = context.clone();
            v.epoch += 1;
            v.connected = false;
            v.family = None;
            v.probe = 0;
            v.data = crate::model::StatusState::default();
            v.groups = groups();
            v.baseline.clear();
            v.history.clear();
            v.publisher = crate::shared_state::Publisher::default();
            v.state_due = Instant::now();
            v.capacity_page = 0;
            v.data_changed();
        }
        if !self.views.contains_key(id) {
            if self.views.len() >= 128 {
                return Err(crate::localization::in_language(
                    language,
                    "backend.system.status.workspace.limit.reached",
                    json!({}),
                    "系统状态工作区已达上限",
                )
                .into());
            }
            self.views.insert(
                id.into(),
                View {
                    publisher: crate::shared_state::Publisher::default(),
                    context: context.clone(),
                    paused: false,
                    connected: false,
                    revision: 1,
                    observer: ViewObserver::default(),
                    data_revision: 1,
                    data: crate::model::StatusState::default(),
                    navigation: json!({}),
                    groups: groups(),
                    history: BTreeMap::new(),
                    family: None,
                    epoch: 1,
                    sequence: 0,
                    state_due: Instant::now(),
                    pending: None,
                    ticket: None,
                    probe: 0,
                    baseline: Baseline::default(),
                    manual: false,
                    capacity_page: 0,
                },
            );
        }
        Ok(())
    }
    pub fn control(
        &mut self,
        id: &str,
        action: &str,
        p: &Value,
    ) -> std::result::Result<Value, String> {
        let language = self.language;
        let v = self
            .views
            .get_mut(id)
            .ok_or(crate::localization::in_language(
                language,
                "backend.view.is.closed",
                json!({}),
                "视图已关闭",
            ))?;
        let was_paused = v.paused;
        let quarantined = v.groups.iter().any(|g| g.quarantined);
        match action {
            "refresh" => {
                v.manual = true;
                for (i, g) in v.groups.iter_mut().enumerate() {
                    g.manual_pending = v.ticket.as_ref().is_none_or(|t| t.group != i);
                    g.quarantined = false;
                    g.failures = 0;
                }
                if v.family.is_none() {
                    v.probe = 0;
                }
            }
            "pause" => {
                v.paused = true;
                v.manual = false;
                v.epoch += 1;
                v.baseline.clear();
                for g in &mut v.groups {
                    g.manual_pending = false;
                }
            }
            "resume" => {
                v.paused = false;
                v.epoch += 1;
                v.baseline.clear();
                for g in &mut v.groups {
                    g.due = Some(Instant::now());
                    g.quarantined = false;
                }
            }
            "navigation" => {
                let n = &p["state"];
                if !n.is_object() || serde_json::to_vec(n).unwrap().len() > 2048 {
                    return Err(crate::localization::in_language(
                        language,
                        "backend.invalid.navigation.state",
                        json!({}),
                        "导航状态无效",
                    )
                    .into());
                }
                let mut selection_changed = false;
                let mut navigation = v.navigation.clone();
                for key in ["interfaceId", "diskId"] {
                    if let Some(id) = n[key].as_str() {
                        if id.len() > 256 {
                            return Err(crate::localization::in_language(
                                language,
                                "backend.device.identifier.is.too.long",
                                json!({}),
                                "设备标识过长",
                            )
                            .into());
                        }
                        selection_changed |= navigation[key] != id;
                        navigation[key] = json!(id);
                    }
                }
                if let Some(top) = n["scrollTop"]
                    .as_f64()
                    .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 1000000.0)
                {
                    navigation["scrollTop"] = json!(top);
                }
                if let Some(a) = n["expandedGroups"].as_array().filter(|a| a.len() <= 8) {
                    navigation["expandedGroups"] = json!(a
                        .iter()
                        .filter(|v| v.as_str().is_some_and(|s| [
                            "device",
                            "collection",
                            "disks",
                            "memory",
                            "other-mounts"
                        ]
                        .contains(&s)))
                        .collect::<Vec<_>>());
                }
                v.navigation = navigation;
                // Persist scroll and disclosure state for the next mount without
                // invalidating a reader that is assembling the current pages.
                if !selection_changed {
                    return Ok(json!({"accepted":true,"revision":v.revision.to_string()}));
                }
            }
            _ => {
                return Err(crate::localization::in_language(
                    language,
                    "backend.unknown.system.status.action",
                    json!({}),
                    "未知系统状态操作",
                )
                .into())
            }
        }
        if action == "navigation"
            || was_paused != v.paused
            || quarantined != v.groups.iter().any(|g| g.quarantined)
        {
            v.changed();
        }
        if ["pause", "resume"].contains(&action) {
            v.publisher.observe(
                &v.data.mounts,
                timestamp(),
                v.groups[2].error.as_deref(),
                v.paused,
            );
        }
        Ok(json!({"accepted":true,"revision":v.revision.to_string()}))
    }
    pub fn wake(&self) {
        if let Some(tx) = &self.wake {
            let _ = tx.try_send(());
        }
    }
    fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let slot = self.views.values().filter(|v| v.ticket.is_some()).count() < 4;
        self.views
            .values()
            .filter_map(|v| v.deadline(now, slot))
            .min()
    }
    fn take_work(&mut self) -> Option<Work> {
        let language = self.language;
        let now = Instant::now();
        let wall = SystemTime::now();
        let mono = now.duration_since(self.last_tick).as_secs_f64();
        let clock = wall
            .duration_since(self.last_wall)
            .map(|d| d.as_secs_f64())
            .unwrap_or(-1.0);
        let late = self
            .scheduled
            .take()
            .is_some_and(|due| now.saturating_duration_since(due) > Duration::from_secs(3));
        if late || (mono - clock).abs() > 2.0 {
            for v in self.views.values_mut() {
                v.baseline.clear();
                v.groups[4].due = Some(now);
                v.changed();
            }
        }
        self.last_tick = now;
        self.last_wall = wall;
        let slot = self.views.values().filter(|v| v.ticket.is_some()).count() < 4;
        let ids: Vec<_> = self.views.keys().cloned().collect();
        for _ in 0..ids.len() {
            let id = ids[self.round % ids.len()].clone();
            self.round = self.round.wrapping_add(1);
            let v = self.views.get_mut(&id).unwrap();
            if v.pending.is_some() {
                continue;
            }
            let mut make = |v: &mut View, kind, method, params| {
                self.work_sequence += 1;
                v.pending = Some(self.work_sequence);
                Work {
                    view: id.clone(),
                    request: v.pending,
                    epoch: v.epoch,
                    kind,
                    method,
                    params,
                }
            };
            if v.ticket.as_ref().is_some_and(|t| t.epoch != v.epoch) {
                let t = v.ticket.as_ref().unwrap();
                if let Some(task) = t.id.clone() {
                    v.cancel_ticket();
                    return Some(make(
                        v,
                        Kind::Cancel,
                        "session.exec.release",
                        json!({"taskId":task}),
                    ));
                }
                if t.poll_due > now {
                    continue;
                }
                let epoch = t.epoch;
                let params = t.params.clone();
                let mut work = make(v, Kind::Start, "session.exec.start", params);
                work.epoch = epoch;
                return Some(work);
            }
            if v.paused && !v.manual && v.ticket.as_ref().is_some_and(|t| t.id.is_some()) {
                let t = v.cancel_ticket().unwrap();
                if let Some(task) = t.id {
                    return Some(make(
                        v,
                        Kind::Cancel,
                        "session.exec.release",
                        json!({"taskId":task}),
                    ));
                }
            }
            if v.state_due <= now {
                v.state_due = now + Duration::from_secs(5);
                return Some(make(
                    v,
                    Kind::State,
                    "session.target.describe",
                    json!({"viewId":id,"expectedContext":v.context}),
                ));
            }
            if let Some(t) = &v.ticket {
                if t.poll_due > now {
                    continue;
                }
                return Some(if let Some(task) = &t.id {
                    make(
                        v,
                        Kind::Poll,
                        "session.exec.poll",
                        json!({"taskId":task,"stdoutOffset":t.a,"stderrOffset":t.b}),
                    )
                } else {
                    make(v, Kind::Start, "session.exec.start", t.params.clone())
                });
            }
            if v.connected && (!slot || v.paused || v.collection_due(now).is_none_or(|at| at > now))
            {
                if let Some(job) = v.publisher.next() {
                    let (kind, method) = if job.revision.is_none() {
                        (Kind::SharedGet, "state.get")
                    } else if job.value.is_some() {
                        (Kind::SharedPut, "state.put")
                    } else {
                        (Kind::SharedRemove, "state.remove")
                    };
                    let params = json!({"viewId":id,"expectedContext":v.context,"topic":job.key.0,"key":job.key.1,"expectedRevision":job.revision,"value":job.value});
                    return Some(make(v, kind, method, params));
                }
            }
            if !v.connected || (v.paused && !v.manual) {
                continue;
            }
            if !slot {
                continue;
            }
            let v = self.views.get_mut(&id).unwrap();
            let group = if v.family.is_none() {
                if v.probe >= 3 {
                    continue;
                }
                5
            } else {
                let next = v
                    .groups
                    .iter()
                    .enumerate()
                    .filter(|(_, g)| {
                        !g.quarantined
                            && (g.manual_pending || (!v.paused && g.due.is_some_and(|t| t <= now)))
                    })
                    .min_by_key(|(_, g)| if g.manual_pending { Some(now) } else { g.due })
                    .map(|(i, _)| i);
                let Some(i) = next else {
                    v.manual = false;
                    continue;
                };
                i
            };
            if v.family == Some(Family::Unix) && matches!(group, 1 | 3) {
                v.groups[group].due = None;
                v.groups[group].manual_pending = false;
                v.groups[group].error = Some(
                    crate::localization::in_language(
                        language,
                        "backend.no.reliable.data.source.is.available.for.this.system",
                        json!({}),
                        "此系统暂未提供可靠的数据源",
                    )
                    .into(),
                );
                v.changed();
                continue;
            }
            v.sequence += 1;
            if group < GROUPS.len() {
                v.groups[group].manual_pending = false;
            }
            let nonce = format!("n{}e{}", v.sequence, v.epoch);
            let all = v.data.mounts.targets();
            let targets: Vec<_> = if v.family == Some(Family::Linux) {
                all.iter().skip(v.capacity_page).take(16).cloned().collect()
            } else {
                all.clone()
            };
            let paths: Vec<_> = targets.iter().map(|t| t.path.clone()).collect();
            if group == 3 {
                v.capacity_page = if v.capacity_page + 16 >= all.len() {
                    0
                } else {
                    v.capacity_page + 16
                };
            }
            let command = if group == 5 {
                match v.probe {
                    0 => "uname -s".into(),
                    1 => collectors::windows_probe().into(),
                    _ => "sh -c 'printf SODECK_UNIX_1; uname -s'".into(),
                }
            } else {
                collectors::command(v.family.unwrap(), GROUPS[group], &nonce, &paths)
            };
            let params = json!({"viewId":id,"expectedContext":v.context,"operationId":nonce,"sequence":v.sequence.to_string(),"command":command,"timeoutMs":if group==3 {20000}else if group==5 || group==4 {5000}else{10000},"maxOutputBytes":262144});
            v.ticket = Some(Ticket {
                epoch: v.epoch,
                id: None,
                params: params.clone(),
                nonce,
                group,
                stdout: vec![],
                stderr: 0,
                a: "0".into(),
                b: "0".into(),
                paths,
                targets,
                poll_due: now,
            });
            // A short collection should publish one result, not two reads
            // just to flash a busy indicator. Completion expedites the job.
            v.publish(Duration::from_secs(1));
            return Some(make(v, Kind::Start, "session.exec.start", params));
        }
        None
    }
    // Recreation can reuse both the View id and the control epoch. Only the
    // dispatched request can relinquish its slot, including on queue rejection.
    fn finish_pending(&mut self, work: &Work) -> Option<&mut View> {
        let request = work.request?;
        let v = self
            .views
            .get_mut(&work.view)
            .filter(|v| v.pending == Some(request))?;
        v.pending = None;
        Some(v)
    }

    fn complete(&mut self, result: Result, cleanup: &mut VecDeque<Work>) {
        let language = self.language;
        let interval = self.interval;
        let Result { work, result } = result;
        if matches!(work.kind, Kind::Release) {
            return;
        }
        let Some(v) = self.finish_pending(&work) else {
            let task = match work.kind {
                Kind::Start => result.as_ref().ok().and_then(|r| r["taskId"].as_str()),
                Kind::Poll => work.params["taskId"].as_str(),
                _ => None,
            };
            if let Some(task) = task {
                cleanup.push_back(release(&work.view, work.epoch, task));
            }
            return;
        };
        if matches!(work.kind, Kind::Cancel) {
            return;
        }
        if work.epoch != v.epoch {
            if matches!(work.kind, Kind::Start) {
                if let Some(id) = result.as_ref().ok().and_then(|r| r["taskId"].as_str()) {
                    cleanup.push_back(release(&work.view, work.epoch, id));
                }
            }
            // Resolve an ambiguous start with its original ticket before releasing it.
            if v.ticket.as_ref().is_some_and(|t| t.id.is_some())
                || (matches!(work.kind, Kind::Start) && result.is_ok())
                || result.as_ref().is_err_and(|e| {
                    matches!(
                        e.data["code"].as_str(),
                        Some(
                            "staleContext"
                                | "taskExpired"
                                | "operationExpired"
                                | "workspaceClosing"
                        )
                    )
                })
            {
                if let Some(t) = v.cancel_ticket() {
                    if let Some(id) = t.id {
                        cleanup.push_back(release(&work.view, t.epoch, &id));
                    }
                }
            } else if matches!(work.kind, Kind::Start) {
                // A lost reply may represent an accepted task. Leave this
                // exact operation pending until the next reconciliation.
                if let Some(t) = &mut v.ticket {
                    t.poll_due = Instant::now() + Duration::from_secs(1);
                }
            }
            return;
        }
        match work.kind {
            Kind::SharedGet | Kind::SharedPut | Kind::SharedRemove => {
                let p = &work.params;
                v.publisher.complete(
                    crate::shared_state::Job {
                        key: (
                            p["topic"].as_str().unwrap().into(),
                            p["key"].as_str().unwrap().into(),
                        ),
                        revision: p["expectedRevision"].as_str().map(str::to_string),
                        value: if matches!(work.kind, Kind::SharedRemove) {
                            None
                        } else {
                            Some(p["value"].clone())
                        },
                    },
                    result,
                );
            }
            Kind::Release | Kind::Cancel => {}
            Kind::State => {
                if let Ok(r) = result {
                    let connected = r["state"] == "connected" && r["closing"] != true;
                    // Only ui.createView may rebind. A target reply describes the requested Context.
                    if r["context"] != v.context {
                        return;
                    }
                    if connected != v.connected {
                        v.connected = connected;
                        v.baseline.clear();
                        v.changed();
                        if !connected {
                            if let Some(t) = v.ticket.take() {
                                if let Some(id) = t.id {
                                    cleanup.push_back(release(&work.view, v.epoch, &id));
                                }
                            }
                        }
                    }
                }
            }
            Kind::Start => match result {
                Ok(r) => {
                    if let Some(t) = &mut v.ticket {
                        t.id = r["taskId"].as_str().map(str::to_string);
                        t.poll_due = Instant::now() + Duration::from_millis(100);
                    }
                }
                Err(e) => {
                    let code = e.data["code"].as_str().unwrap_or("");
                    if ["staleContext", "workspaceClosing"].contains(&code) {
                        v.ticket = None;
                        v.connected = false;
                        v.changed();
                        v.state_due = Instant::now();
                    } else if ["resourceBusy", ""].contains(&code) {
                        if let Some(t) = &mut v.ticket {
                            t.poll_due = Instant::now() + Duration::from_secs(1);
                        }
                    } else {
                        fail_ticket(v, &e.message, code == "operationExpired");
                    }
                }
            },
            Kind::Poll => match result {
                Err(e) => {
                    if e.data["code"] == "taskExpired" {
                        fail_ticket(
                            v,
                            &crate::localization::in_language(
                                language,
                                "backend.collection.task.was.released.refresh.to.retry",
                                json!({}),
                                "采集任务已回收，刷新可重试",
                            ),
                            true,
                        );
                    } else if let Some(t) = &mut v.ticket {
                        t.poll_due = Instant::now() + Duration::from_millis(500);
                    }
                }
                Ok(r) => {
                    let Some(t) = &mut v.ticket else { return };
                    let bytes = sodeck_plugin_client::encoding::unbase64(
                        r["stdout"]["dataBase64"].as_str().unwrap_or(""),
                    );
                    if let Ok(bytes) = bytes {
                        if t.stdout.len() + bytes.len() > 262144 {
                            fail_ticket(
                                v,
                                &crate::localization::in_language(
                                    language,
                                    "backend.collection.output.exceeds.the.limit",
                                    json!({}),
                                    "采集输出超过限制",
                                ),
                                true,
                            );
                            return;
                        }
                        t.stdout.extend(bytes);
                    } else {
                        fail_ticket(
                            v,
                            &crate::localization::in_language(
                                language,
                                "backend.invalid.collection.output.encoding",
                                json!({}),
                                "采集输出编码无效",
                            ),
                            true,
                        );
                        return;
                    }
                    t.stderr += r["stderr"]["nextOffset"]
                        .as_str()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0)
                        .saturating_sub(t.b.parse::<usize>().unwrap_or(0));
                    t.a = r["stdout"]["nextOffset"].as_str().unwrap_or("0").into();
                    t.b = r["stderr"]["nextOffset"].as_str().unwrap_or("0").into();
                    t.poll_due = Instant::now() + Duration::from_millis(250);
                    if r["outputComplete"] != true {
                        return;
                    }
                    let t = v.ticket.take().unwrap();
                    if let Some(id) = &t.id {
                        cleanup.push_back(release(&work.view, v.epoch, id));
                    }
                    let text = String::from_utf8(t.stdout).map_err(|_| {
                        crate::localization::in_language(
                            language,
                            "backend.collection.output.is.not.utf.8",
                            json!({}),
                            "采集输出不是 UTF-8",
                        )
                        .to_string()
                    });
                    if t.group == 5 {
                        let family = text
                            .as_ref()
                            .ok()
                            .and_then(|s| collectors::detect(s))
                            .or_else(|| {
                                text.as_ref()
                                    .ok()
                                    .filter(|s| s.lines().any(|l| l == "SODECK_WINDOWS_1"))
                                    .map(|_| Family::Windows)
                            })
                            .or_else(|| {
                                text.as_ref()
                                    .ok()
                                    .filter(|s| s.contains("SODECK_UNIX_1"))
                                    .map(|_| Family::Unix)
                            });
                        if let Some(family) = family {
                            v.family = Some(family);
                            v.data.family = Some(family);
                            v.groups = groups();
                            if v.manual {
                                for g in &mut v.groups {
                                    g.manual_pending = true;
                                }
                            }
                            cleanup.push_back(Work{view:work.view.clone(),request:None,epoch:v.epoch,kind:Kind::Release,method:"logging.write",params:json!({"level":"info","message":crate::localization::in_language(language,"backend.collectionFamily",json!({"family":family.name()}),"系统状态采用 {family} 采集路径")})});
                        } else {
                            v.probe += 1;
                            if v.probe >= 3 {
                                v.data.collection_error =
                                    Some(crate::localization::in_language(language,"backend.read.only.command.collection.is.unsupported.in.this.login.environment.refresh.to.retry",json!({}),"此登录环境不支持只读命令采集，可刷新重试").into());
                            }
                        }
                        v.data_changed();
                        return;
                    }
                    let now = Instant::now();
                    let observed = timestamp();
                    let decoded = if r["state"] == "completed" {
                        text.and_then(|text| {
                            collectors::decode(
                                v.family.unwrap(),
                                GROUPS[t.group],
                                &text,
                                &t.nonce,
                                &collectors::DecodeContext {
                                    language,
                                    total: v.data.identity.value.as_ref().and_then(|v| v.total),
                                    interfaces: v.data.interfaces.value.as_deref().unwrap_or(&[]),
                                    paths: &t.paths,
                                },
                            )
                        })
                    } else {
                        Err(r["error"]["message"]
                            .as_str()
                            .unwrap_or(&crate::localization::in_language(
                                language,
                                "backend.collectionFailed",
                                serde_json::json!({}),
                                "采集失败",
                            ))
                            .into())
                    };
                    let (parsed, summary) = match decoded {
                        Ok(sample) => {
                            v.data.language = language;
                            let summary = metrics::apply(
                                &mut v.data,
                                &mut v.baseline,
                                sample,
                                &t.targets,
                                observed,
                                now,
                                interval,
                            );
                            let status = if summary.successes > 0 {
                                Ok(())
                            } else {
                                Err(summary.failures.first().cloned().unwrap_or(
                                    crate::localization::in_language(
                                        language,
                                        "backend.no.data.source.is.available.for.this.group",
                                        json!({}),
                                        "此数据组没有可用的数据源",
                                    )
                                    .into(),
                                ))
                            };
                            (status, summary)
                        }
                        Err(error) => {
                            let summary = metrics::failed(
                                &mut v.data,
                                &mut v.baseline,
                                GROUPS[t.group],
                                &error,
                                observed,
                            );
                            (Err(error), summary)
                        }
                    };
                    if t.group == 1 {
                        record_history(v, observed, &summary.points);
                    }
                    let g = &mut v.groups[t.group];
                    match parsed {
                        Ok(()) => {
                            g.success = Some(now);
                            g.observed = Some(observed);
                            g.error = None;
                            g.failures = 0;
                            g.due = next_due(g.due, period(t.group, interval), now);
                        }
                        Err(message) => {
                            g.failures = g.failures.saturating_add(1);
                            g.error = Some(metrics::limited(&message, 512));
                            g.quarantined =
                                r["execSent"] == true && r["remoteExitConfirmed"] != true;
                            g.due = if g.quarantined || (t.group == 0 && g.failures >= 3) {
                                None
                            } else {
                                Some(
                                    now + Duration::from_secs(
                                        period(t.group, interval)
                                            .unwrap_or(5)
                                            .max([5, 10, 30, 60][(g.failures as usize - 1).min(3)]),
                                    ),
                                )
                            };
                        }
                    }
                    if [2, 3].contains(&t.group) {
                        v.publisher.observe(
                            &v.data.mounts,
                            observed,
                            v.groups[2].error.as_deref(),
                            v.paused,
                        );
                    }
                    if matches!(t.group, 1..=3) {
                        v.data_changed();
                    } else {
                        v.changed();
                    }
                }
            },
        }
    }
}
fn release(view: &str, epoch: u64, id: &str) -> Work {
    Work {
        view: view.into(),
        request: None,
        epoch,
        kind: Kind::Release,
        method: "session.exec.release",
        params: json!({"taskId":id}),
    }
}
fn groups() -> Vec<Group> {
    GROUPS
        .iter()
        .map(|_| Group {
            due: Some(Instant::now()),
            manual_pending: false,
            observed: None,
            success: None,
            error: None,
            failures: 0,
            quarantined: false,
        })
        .collect()
}
pub fn period(group: usize, interval: u64) -> Option<u64> {
    match group {
        0 => None,
        1 => Some(interval),
        2 => Some(30),
        _ => Some(60),
    }
}
fn next_due(due: Option<Instant>, seconds: Option<u64>, now: Instant) -> Option<Instant> {
    let period = Duration::from_secs(seconds?);
    let due = due.unwrap_or(now);
    if due > now {
        return Some(due);
    }
    let cycles = now.duration_since(due).as_nanos() / period.as_nanos() + 1;
    Some(due + period * u32::try_from(cycles).unwrap_or(u32::MAX))
}
fn fail_ticket(v: &mut View, message: &str, quarantine: bool) {
    if let Some(t) = v.ticket.take() {
        if t.group < 5 {
            let at = timestamp();
            let outcome =
                metrics::failed(&mut v.data, &mut v.baseline, GROUPS[t.group], message, at);
            if t.group == 1 {
                record_history(v, at, &outcome.points);
            }
            let g = &mut v.groups[t.group];
            g.error = Some(metrics::limited(message, 512));
            g.quarantined = quarantine;
            g.due = (!quarantine).then(|| Instant::now() + Duration::from_secs(5));
        } else {
            v.probe = 3;
            v.data.collection_error = Some(message.into());
        }
    }
    v.data_changed();
}
fn record_history(v: &mut View, at: u64, points: &BTreeMap<String, Option<f64>>) {
    let selected = v.navigation["interfaceId"]
        .as_str()
        .map(|id| format!("net:{id}:"));
    let mut points: Vec<_> = points.iter().collect();
    points.sort_by_key(|(key, _)| {
        (
            if key.as_str() == "cpu" || key.as_str() == "memory" {
                0
            } else if selected.as_ref().is_some_and(|s| key.starts_with(s)) {
                1
            } else {
                2
            },
            key.as_str(),
        )
    });
    points.truncate(130);
    for (key, value) in points {
        let history = v.history.entry(key.clone()).or_default();
        history.push_back(Point {
            at,
            value: value.filter(|v| v.is_finite()),
        });
        while history.len() > 100 || history.front().is_some_and(|v| v.at + 300000 < at) {
            history.pop_front();
        }
    }
    while v.history.len() > 130 {
        if let Some(key) = v
            .history
            .keys()
            .find(|k| *k != "cpu" && *k != "memory")
            .cloned()
        {
            v.history.remove(&key);
        }
    }
}
fn value_size(v: &Value) -> usize {
    std::mem::size_of::<Value>()
        + match v {
            Value::String(s) => s.capacity(),
            Value::Array(a) => {
                a.capacity() * std::mem::size_of::<Value>()
                    + a.iter().map(value_size).sum::<usize>()
            }
            Value::Object(o) => o
                .iter()
                .map(|(k, v)| 128 + k.capacity() + value_size(v))
                .sum(),
            _ => 0,
        }
}
fn cache_size(v: &View) -> usize {
    v.publisher.bytes()
        + v.data.bytes()
        + value_size(&v.navigation)
        + v.baseline.memory_usage()
        + v.history
            .iter()
            .map(|(key, h)| key.capacity() + 96 + h.capacity() * std::mem::size_of::<Point>())
            .sum::<usize>()
}
fn shrink(v: &mut View) -> bool {
    let mut changed = false;
    for h in v.history.values_mut() {
        if !h.is_empty() {
            let remove = h.len().div_ceil(2);
            h.drain(..remove);
            h.shrink_to_fit();
            changed = true;
        }
    }
    if !changed {
        changed = v.data.mounts.trim();
        for source in [
            &mut v.data.interfaces,
            &mut v.data.counter_interfaces,
            &mut v.data.disks,
        ] {
            if let Some(rows) = source.value.as_mut() {
                if !rows.is_empty() {
                    rows.truncate(rows.len() / 2);
                    changed = true;
                }
            }
        }
        if v.baseline.memory_usage() > 0 {
            v.baseline.clear();
            changed = true;
        }
    }
    if changed {
        v.data.cache_limited = true;
        v.data_changed();
    }
    changed
}
pub fn start(app: Arc<Mutex<App>>, client: Client) -> std::thread::JoinHandle<()> {
    const WORKERS: usize = 4;
    let (wake, changes) = mpsc::sync_channel(1);
    app.lock().unwrap().wake = Some(wake.clone());
    let stop = wake.clone();
    let close = client.on_close(move || {
        let _ = stop.try_send(());
    });
    let (tx, rx) = mpsc::sync_channel::<Work>(WORKERS);
    let rx = Arc::new(Mutex::new(rx));
    let (done, results) = mpsc::sync_channel(WORKERS);
    let mut workers = Vec::new();
    for _ in 0..WORKERS {
        let wake = wake.clone();
        let rx = rx.clone();
        let done = done.clone();
        let c = client.clone();
        workers.push(std::thread::spawn(move || loop {
            let Ok(work) = rx.lock().unwrap().recv() else {
                break;
            };
            if c.is_closed() {
                break;
            }
            let result = (|| {
                let invalid = |_| {
                    RpcError::invalid(crate::localization::t(
                        &c,
                        "backend.collectionParams",
                        json!({}),
                        "状态采集请求参数无效",
                    ))
                };
                let params = work.params.clone();
                match work.method {
                    "session.target.describe" => c
                        .request(api::call::Target(
                            serde_json::from_value(params).map_err(invalid)?,
                        ))
                        .map(|reply| json!(reply)),
                    "session.exec.start" => c
                        .request(api::call::ExecStart(
                            serde_json::from_value(params).map_err(invalid)?,
                        ))
                        .map(|reply| json!(reply)),
                    "session.exec.poll" => c
                        .request(api::call::ExecPoll(
                            serde_json::from_value(params).map_err(invalid)?,
                        ))
                        .map(|reply| json!(reply)),
                    "session.exec.release" => c.request(api::call::ExecRelease(
                        serde_json::from_value(params).map_err(invalid)?,
                    )),
                    "state.get" => c.request(api::call::StateGet(
                        serde_json::from_value(params).map_err(invalid)?,
                    )),
                    "state.put" => c.request(api::call::StatePut(
                        serde_json::from_value(params).map_err(invalid)?,
                    )),
                    "state.remove" => c.request(api::call::StateRemove(
                        serde_json::from_value(params).map_err(invalid)?,
                    )),
                    "logging.write" => c.request(api::call::Log(
                        serde_json::from_value(params).map_err(invalid)?,
                    )),
                    _ => unreachable!(),
                }
            })();
            if done.send(Result { work, result }).is_err() {
                break;
            }
            let _ = wake.try_send(());
        }));
    }
    std::thread::spawn(move || {
        let _close = close;
        let mut cleanup = VecDeque::new();
        let mut active = 0;
        'dispatch: while !client.is_closed() {
            let due = {
                let mut a = app.lock().unwrap();
                a.language = client.locale().language;
                while let Ok(r) = results.try_recv() {
                    active -= 1;
                    a.complete(r, &mut cleanup);
                }
                a.enforce_budget();
                // Reserve a real slot before taking a ticket. Only this thread
                // sends, so outstanding requests bound both queues and cleanup.
                while active < WORKERS && !client.is_closed() {
                    let Some(work) = cleanup.pop_front().or_else(|| a.take_work()) else {
                        break;
                    };
                    if tx.send(work).is_err() {
                        break 'dispatch;
                    }
                    active += 1;
                }
                a.scheduled = if active < WORKERS {
                    a.next_deadline(Instant::now())
                } else {
                    None
                };
                a.scheduled
            };
            if client.is_closed() {
                break;
            }
            match due {
                Some(at) => {
                    let _ = changes.recv_timeout(at.saturating_duration_since(Instant::now()));
                }
                None => {
                    let _ = changes.recv();
                }
            }
        }
        drop(tx);
        drop(results);
        for worker in workers {
            let _ = worker.join();
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduler_only_wakes_for_runnable_work_and_actual_deadlines() {
        let now = Instant::now();
        let mut app = App::new(5);
        assert!(app.next_deadline(now).is_none());
        app.mount("v", &json!({})).unwrap();
        let v = app.views.get_mut("v").unwrap();
        v.state_due = now + Duration::from_secs(5);
        v.connected = true;
        assert_eq!(v.deadline(now, false), Some(v.state_due));
        assert_eq!(v.deadline(now, true), Some(now));
        v.paused = true;
        assert_eq!(v.deadline(now, true), Some(v.state_due));
        v.pending = Some(1);
        assert_eq!(app.next_deadline(now), None);
        app.scheduled = Some(now - Duration::from_secs(4));
        let revision = app.views["v"].revision;
        app.take_work();
        assert!(app.views["v"].revision > revision);
    }
    #[test]
    fn a_normal_five_second_wait_does_not_reset_the_rates() {
        let mut app = App::new(5);
        app.mount("v", &json!({})).unwrap();
        let v = app.views.get_mut("v").unwrap();
        v.state_due = Instant::now() + Duration::from_secs(1);
        let revision = v.revision;
        app.last_tick -= Duration::from_secs(5);
        app.last_wall -= Duration::from_secs(5);
        assert!(app.take_work().is_none());
        assert_eq!(app.views["v"].revision, revision);
    }
    #[test]
    fn rejected_work_only_relinquishes_its_own_slot() {
        let mut app = App::new(5);
        app.mount("v", &json!({})).unwrap();
        let old = app.take_work().unwrap();
        app.views.remove("v");
        app.mount("v", &json!({})).unwrap();
        let new = app.take_work().unwrap();
        assert!(app.finish_pending(&old).is_none());
        assert!(app
            .finish_pending(&release("v", old.epoch, "old"))
            .is_none());
        assert_eq!(app.views["v"].pending, new.request);
        assert!(app.finish_pending(&new).is_some());
        assert!(app.views["v"].pending.is_none());
    }

    #[test]
    fn late_collection_after_view_recreation_only_releases_the_original_task() {
        fn start(app: &mut App, generation: u64) -> Work {
            app.mount("v", &json!({"workspaceId":"w","serverId":"s","connectionId":format!("c{generation}"),"generation":generation})).unwrap();
            let v = app.views.get_mut("v").unwrap();
            v.connected = true;
            v.family = Some(Family::Linux);
            v.state_due = Instant::now() + Duration::from_secs(60);
            let work = app.take_work().unwrap();
            assert!(matches!(work.kind, Kind::Start));
            work
        }
        for poll in [false, true] {
            let mut app = App::new(5);
            let mut cleanup = VecDeque::new();
            let mut old = start(&mut app, 1);
            let receipt = json!({"taskId":"old"});
            let late = if poll {
                app.complete(
                    Result {
                        work: old,
                        result: Ok(receipt),
                    },
                    &mut cleanup,
                );
                app.views
                    .get_mut("v")
                    .unwrap()
                    .ticket
                    .as_mut()
                    .unwrap()
                    .poll_due = Instant::now();
                old = app.take_work().unwrap();
                assert!(matches!(old.kind, Kind::Poll));
                json!({"outputComplete":true,"state":"failed"})
            } else {
                receipt
            };
            app.views.remove("v");
            let new = start(&mut app, 2);
            assert_eq!(old.epoch, new.epoch);
            let before = app.snapshot("v", None).unwrap();
            app.complete(
                Result {
                    work: old,
                    result: Ok(late),
                },
                &mut cleanup,
            );
            assert!(app.views["v"]
                .ticket
                .as_ref()
                .is_some_and(|t| t.id.is_none()));
            assert_eq!(app.snapshot("v", None).unwrap(), before);
            assert!(app.take_work().is_none());
            assert_eq!(cleanup.len(), 1);
            assert_eq!(cleanup[0].method, "session.exec.release");
            assert_eq!(cleanup[0].params["taskId"], "old");
            app.complete(
                Result {
                    work: new,
                    result: Ok(json!({"taskId":"new"})),
                },
                &mut cleanup,
            );
            assert_eq!(
                app.views["v"].ticket.as_ref().unwrap().id.as_deref(),
                Some("new")
            );
        }
    }

    #[test]
    fn collecting_and_navigation_use_the_right_revision() {
        let mut app = App::new(5);
        app.mount("v", &json!({})).unwrap();
        let v = app.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Linux);
        v.state_due = Instant::now() + Duration::from_secs(60);
        let initial = app.snapshot("v", None).unwrap();
        let known = |v: &Value| v["revision"].as_str().map(|s| s.parse().unwrap());
        app.control(
            "v",
            "navigation",
            &json!({"state":{"scrollTop":12,"expandedGroups":["device"]}}),
        )
        .unwrap();
        assert_eq!(
            app.snapshot("v", known(&initial)).unwrap()["unchanged"],
            true
        );
        assert_eq!(
            app.snapshot("v", None).unwrap()["navigation"]["scrollTop"],
            12.0
        );
        let start = app.take_work().unwrap();
        let active = app.snapshot("v", known(&initial)).unwrap();
        assert_eq!(active["collecting"], true);
        app.complete(
            Result {
                work: start,
                result: Ok(json!({"taskId":"task"})),
            },
            &mut VecDeque::new(),
        );
        app.control("v", "pause", &json!({})).unwrap();
        let paused = app.snapshot("v", None).unwrap();
        assert!(matches!(app.take_work().unwrap().kind, Kind::Cancel));
        let idle = app.snapshot("v", known(&paused)).unwrap();
        assert_eq!(idle["collecting"], false);
        app.control("v", "navigation", &json!({"state":{"interfaceId":"eth0"}}))
            .unwrap();
        let selected = app.snapshot("v", known(&idle)).unwrap();
        assert_eq!(selected["network"]["device"]["id"], "eth0");
        assert!(app
            .control(
                "v",
                "navigation",
                &json!({
                    "state":{"interfaceId":"eth1","diskId":"x".repeat(257)}
                })
            )
            .is_err());
        assert_eq!(app.snapshot("v", None).unwrap(), selected);
        assert!(initial["dataRevision"].is_string());
        for sample in [active, paused, idle, selected] {
            assert_eq!(sample["dataRevision"], initial["dataRevision"]);
        }
    }

    #[test]
    fn reconnect_rebinds_existing_view_before_exact_target_queries_and_clears_old_samples() {
        let mut a = App::new(5);
        let first = json!({"workspaceId":"w","connectionId":"c","generation":1});
        let next = json!({"workspaceId":"w","connectionId":"c2","generation":2});
        a.mount("v", &first).unwrap();
        let v = a.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Darwin);
        v.data.cpu.apply(
            crate::model::Read::Value(crate::model::Gauge {
                value: 20.0,
                source: "old".into(),
                window_ms: None,
            }),
            1,
        );
        v.history.insert(
            "cpu".into(),
            VecDeque::from([Point {
                at: 1,
                value: Some(20.0),
            }]),
        );
        a.mount("v", &next).unwrap();
        assert_eq!(
            a.mount("v", &first).unwrap_err().data["code"],
            "staleContext"
        );
        assert!(a.views["v"].data.cpu.value.is_none());
        assert!(a.views["v"].history.is_empty());
        assert_eq!(a.views.len(), 1);
        let work = a.take_work().unwrap();
        assert_eq!(work.method, "session.target.describe");
        assert_eq!(work.params["expectedContext"], next);
        a.complete(
            Result {
                work,
                result: Ok(json!({"context":first,"state":"connected"})),
            },
            &mut VecDeque::new(),
        );
        assert_eq!(a.views["v"].context, next);
        assert!(!a.views["v"].connected);
    }
    #[test]
    fn dynamic_setting_does_not_speed_up_slow_groups() {
        assert_eq!(period(1, 3), Some(3));
        assert_eq!(period(2, 3), Some(30));
        assert_eq!(period(3, 3), Some(60));
        assert_eq!(period(0, 3), None);
    }
    #[test]
    fn repeated_mount_pause_and_bounded_history() {
        let mut a = App::new(5);
        a.mount("v", &json!({})).unwrap();
        a.mount("v", &json!({})).unwrap();
        assert_eq!(a.views.len(), 1);
        a.control("v", "pause", &json!({})).unwrap();
        assert!(a.views["v"].paused);
        for i in 0..4000 {
            record_history(
                a.views.get_mut("v").unwrap(),
                i * 5000,
                &BTreeMap::from([("cpu".into(), None), ("memory".into(), None)]),
            );
        }
        assert!(a.views["v"].history["cpu"].len() <= 61);
        a.control("v", "refresh", &json!({})).unwrap();
        assert!(a.views["v"].paused);
    }
    #[test]
    fn sampling_keeps_its_phase_and_skips_missed_cycles() {
        let phase = Instant::now();
        assert_eq!(
            next_due(Some(phase), Some(30), phase + Duration::from_secs(37)),
            Some(phase + Duration::from_secs(60))
        );
        assert_eq!(
            next_due(
                Some(phase + Duration::from_secs(60)),
                Some(30),
                phase + Duration::from_secs(40)
            ),
            Some(phase + Duration::from_secs(60))
        );
        assert_eq!(next_due(Some(phase), None, phase), None);
    }
    #[test]
    fn rebind_defers_uncertain_start_retries_and_keeps_the_original_ticket() {
        let mut app = App::new(5);
        let mut cleanup = VecDeque::new();
        let original =
            json!({"workspaceId":"w","serverId":"s","connectionId":"old","generation":1});
        let current =
            json!({"workspaceId":"w","serverId":"s","connectionId":"current","generation":2});
        app.mount("v", &original).unwrap();
        let v = app.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Linux);
        v.state_due = Instant::now() + Duration::from_secs(60);
        let mut start = app.take_work().unwrap();
        assert!(matches!(start.kind, Kind::Start));
        let original_epoch = start.epoch;
        let original_params = start.params.clone();
        app.mount("v", &current).unwrap();
        for _ in 0..2 {
            let before = Instant::now();
            app.complete(
                Result {
                    work: start,
                    result: Err(RpcError {
                        code: -32003,
                        message: "reply lost".into(),
                        data: json!({"dispatch":"unknown"}),
                    }),
                },
                &mut cleanup,
            );
            let due = app.next_deadline(before).unwrap();
            assert!(
                due >= before + Duration::from_secs(1),
                "stale Start must not spin"
            );
            assert!(app.take_work().is_none());
            app.views
                .get_mut("v")
                .unwrap()
                .ticket
                .as_mut()
                .unwrap()
                .poll_due = Instant::now();
            start = app.take_work().unwrap();
            assert_eq!(start.epoch, original_epoch);
            assert_eq!(start.params, original_params);
        }
        app.complete(
            Result {
                work: start,
                result: Ok(json!({"taskId":"old-task"})),
            },
            &mut cleanup,
        );
        assert!(app.views["v"].ticket.is_none());
        assert_eq!(cleanup.len(), 1);
        assert_eq!(cleanup[0].params["taskId"], "old-task");
        assert_eq!(cleanup[0].epoch, original_epoch);
        let current_status = app.take_work().unwrap();
        assert!(matches!(current_status.kind, Kind::State));
        assert_eq!(current_status.params["expectedContext"], current);
    }

    #[test]
    fn pause_resolves_an_ambiguous_start_before_releasing_it() {
        let mut a = App::new(5);
        a.mount("v", &json!({})).unwrap();
        let v = a.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Linux);
        v.state_due = Instant::now() + Duration::from_secs(60);
        let start = a.take_work().unwrap();
        let params = start.params.clone();
        a.control("v", "pause", &json!({})).unwrap();
        let mut cleanup = VecDeque::new();
        a.complete(
            Result {
                work: start,
                result: Err(RpcError {
                    code: -32003,
                    message: "timeout".into(),
                    data: Value::Null,
                }),
            },
            &mut cleanup,
        );
        assert!(a.take_work().is_none());
        a.views
            .get_mut("v")
            .unwrap()
            .ticket
            .as_mut()
            .unwrap()
            .poll_due = Instant::now();
        let retry = a.take_work().unwrap();
        assert_eq!(retry.params, params);
        a.complete(
            Result {
                work: retry,
                result: Ok(json!({"taskId":"task"})),
            },
            &mut cleanup,
        );
        assert_eq!(cleanup.len(), 1);
        assert_eq!(cleanup[0].params["taskId"], "task");
        assert!(a.views["v"].ticket.is_none());
    }
    #[test]
    fn pause_during_running_task_resumes_after_cancel_reply() {
        let mut a = App::new(5);
        a.mount("v", &json!({})).unwrap();
        let v = a.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Linux);
        v.state_due = Instant::now() + Duration::from_secs(60);
        let start = a.take_work().unwrap();
        let mut cleanup = VecDeque::new();
        a.complete(
            Result {
                work: start,
                result: Ok(json!({"taskId":"task"})),
            },
            &mut cleanup,
        );
        a.control("v", "pause", &json!({})).unwrap();
        let cancel = a.take_work().unwrap();
        assert!(matches!(cancel.kind, Kind::Cancel));
        a.complete(
            Result {
                work: cancel,
                result: Ok(json!({})),
            },
            &mut cleanup,
        );
        assert!(a.views["v"].pending.is_none());
        a.control("v", "resume", &json!({})).unwrap();
        assert!(matches!(a.take_work().unwrap().kind, Kind::Start));
    }
    #[test]
    fn manual_refresh_merges_and_preserves_slow_periods() {
        let mut a = App::new(5);
        a.mount("v", &json!({})).unwrap();
        let v = a.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Linux);
        v.state_due = Instant::now() + Duration::from_secs(60);
        let start = a.take_work().unwrap();
        let due = a.views["v"].groups[2].due;
        for _ in 0..10 {
            a.control("v", "refresh", &json!({})).unwrap();
        }
        assert_eq!(a.views["v"].groups[2].due, due);
        assert!(!a.views["v"].groups[0].manual_pending);
        assert_eq!(
            a.views["v"]
                .groups
                .iter()
                .filter(|g| g.manual_pending)
                .count(),
            4
        );
        assert!(matches!(start.kind, Kind::Start));
        a.control("v", "pause", &json!({})).unwrap();
        assert!(a.views["v"].groups.iter().all(|g| !g.manual_pending));
    }
    #[test]
    fn refresh_while_paused_collects_each_group_once_even_when_overdue() {
        let mut a = App::new(3);
        a.mount("v", &json!({})).unwrap();
        let v = a.views.get_mut("v").unwrap();
        v.connected = true;
        v.family = Some(Family::Linux);
        v.paused = true;
        v.state_due = Instant::now() + Duration::from_secs(60);
        a.control("v", "refresh", &json!({})).unwrap();
        let mut collected = Vec::new();
        for _ in 0..5 {
            let work = a.take_work().unwrap();
            assert!(matches!(work.kind, Kind::Start));
            let v = a.views.get_mut("v").unwrap();
            collected.push(v.ticket.take().unwrap().group);
            v.pending = None;
        }
        assert_eq!(collected, vec![0, 1, 2, 3, 4]);
        assert!(a.take_work().is_none());
        assert!(a.views["v"].paused && !a.views["v"].manual);
    }
    #[test]
    fn many_workspaces_trim_the_cache_budget_and_keep_current_values() {
        let mut app = App::new(5);
        for i in 0..40 {
            let id = i.to_string();
            app.mount(&id, &json!({})).unwrap();
            let v = app.views.get_mut(&id).unwrap();
            v.data = crate::model::StatusState::fixture(
                &json!({"filesystems":(0..32).map(|i|json!({"path":format!("/{i}{}","x".repeat(65500))})).collect::<Vec<_>>(),"cpu":{"value":23.0}}),
            );
        }
        app.enforce_budget();
        assert!(app.views.values().map(cache_size).sum::<usize>() <= 64 * 1024 * 1024);
        assert!(app.views.values().all(|v| cache_size(v) <= 2 * 1024 * 1024
            && v.data.cpu.value.as_ref().is_some_and(|g| g.value == 23.0)));
    }
}
