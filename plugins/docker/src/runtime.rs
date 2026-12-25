use crate::{
    browser::{self, BrowserState, Work},
    cli,
    collaboration::{self, Intent, Kind as CommandKind, Work as CommandWork},
    commands,
    connection::{self, Config, EngineOs, Snapshot, Target},
    object::ObjectInfo,
    refresh::RefreshState,
    resources::{self, Kind, ResourceRef},
};
use serde_json::{json, Value};
use sodeck_plugin_client::protocol::requests as api;
use sodeck_plugin_client::Client;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub type Shared = Arc<Mutex<App>>;
pub struct App {
    pub language: sodeck_plugin_client::protocol::localization::Language,
    pub views: BTreeMap<String, View>,
    pub configs: BTreeMap<String, Config>,
    bindings: BTreeMap<String, Snapshot>,
    binding_revision: u64,
    pub exec_dispatch: Arc<Mutex<()>>,
    pub directory: PathBuf,
    refresh_seconds: u64,
    pub settings_revision: u64,
    jobs: VecDeque<Job>,
    wake: Option<mpsc::SyncSender<()>>,
}
pub struct View {
    pub stream_dispatch: Arc<Mutex<()>>,
    pub browser: Option<BrowserState>,
    pub epoch: u64,
    pub pull: Value,
    pub tasks: VecDeque<Value>,
    pub terminal: Intent,
    pub tunnel: Intent,
    pub kind: String,
    pub context: Value,
    pub container: String,
    pub expected_engine: String,
    pub endpoint: String,
    pub target: Option<Snapshot>,
    connection_test: Value,
    pub revision: u64,
    pub observer: sodeck_plugin_client::ViewObserver,
    reported_busy: bool,
    pub data: Value,
    pub navigation: Value,
    pub busy: bool,
    pub frozen: bool,
    pub paused: bool,
    pub cancelled: bool,
    pub refresh: RefreshState,
    sequence: u64,
    intent: u64,
    receipts: VecDeque<(String, u64, Value)>,
    due: Instant,
    receipt_due: Instant,
}
#[derive(Clone)]
enum ConnectionAction {
    Test,
    Save,
    Identify,
    SetEndpoint,
}
#[derive(Clone)]
enum ContainerAction {
    Start,
    Stop,
    Restart,
    Pause,
    Unpause,
    Remove,
}
#[derive(Clone)]
enum JobAction {
    Refresh,
    Stats,
    Logs,
    Connection(ConnectionAction),
    Container(ContainerAction),
    Browser(Work),
    ResourceRemove {
        observation: Value,
        scan: Option<DeleteScan>,
    },
    Collaboration(CommandWork),
    Directory(Value),
}
impl JobAction {
    fn parse(
        language: sodeck_plugin_client::protocol::localization::Language,
        name: &str,
        view: &View,
    ) -> Result<Self, String> {
        Ok(match name {
            "refresh" => Self::Refresh,
            "stats" => Self::Stats,
            "connection.test" => Self::Connection(ConnectionAction::Test),
            "connection.save" => Self::Connection(ConnectionAction::Save),
            "connection.identify" => Self::Connection(ConnectionAction::Identify),
            "setEndpoint" => Self::Connection(ConnectionAction::SetEndpoint),
            "start" => Self::Container(ContainerAction::Start),
            "stop" => Self::Container(ContainerAction::Stop),
            "restart" => Self::Container(ContainerAction::Restart),
            "pause" => Self::Container(ContainerAction::Pause),
            "unpause" => Self::Container(ContainerAction::Unpause),
            "remove" => Self::Container(ContainerAction::Remove),
            "resource.remove" => Self::ResourceRemove {
                observation: Value::Null,
                scan: None,
            },
            "terminal" | "terminalStatus" => Self::Collaboration(CommandWork {
                kind: CommandKind::Terminal,
                intent: view.terminal.clone(),
                submit: name == "terminal",
            }),
            "tunnel" | "tunnelStatus" => Self::Collaboration(CommandWork {
                kind: CommandKind::Tunnel,
                intent: view.tunnel.clone(),
                submit: name == "tunnel",
            }),
            _ => {
                return Err(crate::localization::in_language(
                    language,
                    "runtime.unknownJob",
                    serde_json::json!({}),
                    "未知 Docker 后台任务",
                ))
            }
        })
    }
    fn as_str(&self) -> &'static str {
        match self {
            Self::Directory(_) => "compose.follow",
            Self::Refresh => "refresh",
            Self::Stats => "stats",
            Self::Logs => "logs",
            Self::Browser(_) => "browser.read",
            Self::ResourceRemove { .. } => "resource.remove",
            Self::Connection(kind) => match kind {
                ConnectionAction::Test => "connection.test",
                ConnectionAction::Save => "connection.save",
                ConnectionAction::Identify => "connection.identify",
                ConnectionAction::SetEndpoint => "setEndpoint",
            },
            Self::Container(kind) => match kind {
                ContainerAction::Start => "start",
                ContainerAction::Stop => "stop",
                ContainerAction::Restart => "restart",
                ContainerAction::Pause => "pause",
                ContainerAction::Unpause => "unpause",
                ContainerAction::Remove => "remove",
            },
            Self::Collaboration(work) => match (work.kind, work.submit) {
                (CommandKind::Terminal, true) => "terminal",
                (CommandKind::Terminal, false) => "terminalStatus",
                (CommandKind::Tunnel, true) => "tunnel",
                (CommandKind::Tunnel, false) => "tunnelStatus",
            },
        }
    }
    fn browser(&self) -> Option<&Work> {
        if let Self::Browser(work) = self {
            Some(work)
        } else {
            None
        }
    }
    fn command(&self) -> Option<&CommandWork> {
        if let Self::Collaboration(work) = self {
            Some(work)
        } else {
            None
        }
    }
}
impl serde::Serialize for JobAction {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}
#[derive(Clone)]
struct Job {
    epoch: u64,
    resource: Option<ResourceRef>,
    view: String,
    context: Value,
    endpoint: String,
    container: String,
    engine: String,
    action: JobAction,
    target: Option<Snapshot>,
    config: Config,
    deadline: Option<Instant>,
    refresh_generation: Option<u64>,
}
struct Exec {
    bytes: Vec<u8>,
    stderr: Vec<u8>,
    response: Value,
}
#[derive(Clone)]
struct DeleteScan {
    current: Value,
    ids: Vec<String>,
    offset: usize,
    refs: Vec<Value>,
}
impl View {
    pub fn changed(&mut self) {
        self.progress(Duration::ZERO);
    }
    pub fn progress(&mut self, delay: Duration) {
        self.revision += 1;
        self.observer.changed(self.revision, delay);
    }
    fn owns_read(&self, job: &Job) -> bool {
        if let Some(generation) = job.refresh_generation {
            return self.refresh.generation == generation && self.refresh.engine_pending;
        }
        job.action
            .browser()
            .is_none_or(|work| self.browser.as_ref().is_some_and(|b| b.owns(work)))
    }
    fn finish_job(&mut self, job: &Job) {
        if job.refresh_generation.is_none() {
            self.busy = false;
        }
    }
    pub fn intent_receipt(&self, request: &str) -> Option<&(String, u64, Value)> {
        self.receipts.iter().find(|(r, _, _)| r == request)
    }
    pub fn sequence_for_stream(&mut self) {
        self.sequence += 1;
    }
    pub fn command_sequence(&self) -> u64 {
        self.sequence
    }
    pub fn container_rows(&self) -> &[Value] {
        self.browser
            .as_ref()
            .map(|b| b.indexes[&Kind::Container].rows.as_slice())
            .unwrap_or_else(|| {
                self.data["rows"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
            })
    }
    pub fn cache_bytes(&self) -> usize {
        browser::bytes(&self.data)
            + self.browser.as_ref().map_or(0, BrowserState::bytes)
            + browser::bytes(&self.navigation)
            + browser::bytes(&self.pull)
            + browser::bytes(&json!([
                self.tasks,
                self.receipts,
                self.terminal.input,
                self.terminal.receipt,
                self.tunnel.input,
                self.tunnel.receipt
            ]))
            + self
                .terminal
                .ticket
                .as_ref()
                .map_or(0, |t| browser::bytes(&t.payload))
            + self
                .tunnel
                .ticket
                .as_ref()
                .map_or(0, |t| browser::bytes(&t.payload))
    }
    pub fn command_mut(&mut self, kind: CommandKind) -> &mut Intent {
        match kind {
            CommandKind::Terminal => &mut self.terminal,
            CommandKind::Tunnel => &mut self.tunnel,
        }
    }
    pub fn clear_commands(&mut self) {
        self.terminal.clear();
        self.tunnel.clear();
    }
    pub fn clear_terminal(&mut self) {
        self.terminal.clear();
    }
}
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
impl App {
    pub fn set_refresh_seconds(&mut self, seconds: u64) {
        if self.refresh_seconds == seconds {
            return;
        }
        self.refresh_seconds = seconds;
        let due = Instant::now() + Duration::from_secs(seconds);
        for view in self.views.values_mut().filter(|v| v.browser.is_some()) {
            view.due = due;
        }
        self.wake();
    }

    pub fn wake(&self) {
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
    }

    // Called while the projection and the target are locked. Child pages and
    // candidate mounts must never consume the active surface's registration.
    pub fn read_result(
        &mut self,
        client: &Client,
        id: &str,
        mut data: Value,
        root: bool,
        observe: bool,
    ) -> Result<Value, String> {
        let v = self.views.get_mut(id).ok_or("view closed")?;
        if root {
            data["changeRevision"] = json!(v.revision.to_string());
        }
        if browser::bytes(&data) > 24 * 1024
            || data["nextOffset"].is_number() && data["rows"].as_array().is_some_and(Vec::is_empty)
        {
            return Err(crate::localization::in_language(
                self.language,
                "runtime.display.data.exceeds.the.response.limit",
                json!({}),
                "展示数据超过单次大小限制",
            ));
        }
        if root && observe {
            v.observer
                .observe(client, id, &v.context, v.revision)
                .map_err(|e| e.message)?;
        }
        Ok(data)
    }

    pub fn new(
        language: sodeck_plugin_client::protocol::localization::Language,
        directory: PathBuf,
    ) -> Result<Self, String> {
        let configs = connection::load(language, &directory)?;
        Ok(Self {
            views: BTreeMap::new(),
            language,
            configs,
            bindings: BTreeMap::new(),
            binding_revision: 0,
            exec_dispatch: Arc::new(Mutex::new(())),
            directory,
            refresh_seconds: 5,
            settings_revision: 0,
            jobs: VecDeque::new(),
            wake: None,
        })
    }
    pub fn create(&mut self, p: &Value) -> Result<(), String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        self.prune_bindings();
        let id = p["viewId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .ok_or(tr("runtime.invalid.view.id", "视图 ID 无效"))?;
        let kind = p["viewType"]
            .as_str()
            .ok_or(tr("runtime.missing.view.type", "缺少视图类型"))?;
        if !["browser", "logs"].contains(&kind) {
            return Err(tr("runtime.unknown.docker.view", "未知 Docker 视图").into());
        }
        if self.views.contains_key(id) {
            return Ok(());
        }
        if self.views.len() >= 64 {
            return Err(tr("runtime.docker.page.limit.reached", "Docker 页面已达上限").into());
        }
        let context = p["context"].clone();
        if !context["serverId"].is_string()
            || !context["workspaceId"].is_string()
            || !context["connectionId"].is_string()
            || !context["generation"].is_u64()
        {
            return Err(tr("runtime.invalid.connection.context", "连接上下文无效").into());
        }
        if p["resourceKey"].as_str().is_some_and(|s| s.len() > 2048) {
            return Err(tr(
                "runtime.resource.identifier.exceeds.2.kib",
                "资源标识超过 2 KiB",
            )
            .into());
        }
        let resource: Value = p["resourceKey"]
            .as_str()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| tr("runtime.invalid.resource.identifier", "资源标识无效"))?
            .unwrap_or(Value::Null);
        let container = resource["id"].as_str().unwrap_or("").to_string();
        if kind == "logs" {
            commands::id(language, &container)?;
        }
        let target = self.bindings.get(&context.to_string()).cloned();
        let endpoint = target
            .as_ref()
            .map(|t| t.endpoint.uri())
            .unwrap_or_else(|| resource["endpoint"].as_str().unwrap_or("").into());
        if !endpoint.is_empty() {
            connection::Endpoint::parse(language, &endpoint)?;
        }
        if let Some(t) = &target {
            if resource["engineId"]
                .as_str()
                .is_some_and(|id| id != t.engine_id)
                || resource["endpoint"]
                    .as_str()
                    .is_some_and(|e| e != t.endpoint.uri())
            {
                return Err(tr(
                    "runtime.original.resource.connection.changed.reopen.it.from.the.list",
                    "原资源连接身份已改变，请从列表重新打开",
                )
                .into());
            }
        }
        let view = View {
            stream_dispatch: Arc::new(Mutex::new(())),
            browser: if kind == "browser" {
                Some(BrowserState::default())
            } else {
                None
            },
            epoch: 1,
            pull: Value::Null,
            tasks: VecDeque::new(),
            terminal: Intent::default(),
            tunnel: Intent::default(),
            kind: kind.into(),
            context,
            container,
            expected_engine: resource["engineId"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| {
                    target
                        .as_ref()
                        .map(|t| t.engine_id.clone())
                        .unwrap_or_default()
                }),
            endpoint,
            target,
            connection_test: Value::Null,
            revision: 1,
            observer: Default::default(),
            reported_busy: false,
            data: json!({"state":"loading","error":null,"engine":null,"rows":[],"stats":null,"operation":null}),
            navigation: if kind == "browser" {
                browser::navigation(language, &json!({}), &Value::Null)?
            } else {
                json!({})
            },
            busy: false,
            frozen: false,
            paused: false,
            cancelled: false,
            refresh: RefreshState::default(),
            sequence: 0,
            intent: 0,
            receipts: VecDeque::new(),
            due: Instant::now() + Duration::from_secs(self.refresh_seconds),
            receipt_due: Instant::now(),
        };
        self.views.insert(id.into(), view);
        self.enqueue(id, "refresh")
    }
    pub fn prune_bindings(&mut self) {
        self.bindings
            .retain(|_, t| self.views.values().any(|v| v.context == t.context));
    }
    fn version_target(&mut self, target: Snapshot) -> Result<Snapshot, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        self.binding_revision = self.binding_revision.checked_add(1).ok_or(tr(
            "runtime.docker.connection.revision.exhausted",
            "Docker 连接版本已耗尽",
        ))?;
        let mut target = (*target).clone();
        target.revision = self.binding_revision;
        Ok(Arc::new(target))
    }
    pub fn snapshot(&self, id: &str) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        let mut data = json!({"terminal":v.terminal.receipt,"tunnel":v.tunnel.receipt,"kind":v.kind,"context":v.context,"containerId":v.container,"endpoint":v.endpoint,"revision":v.revision.to_string(),
            "busy":v.busy,"paused":v.paused,"nextIntent":(v.intent+1).to_string(),"navigation":v.navigation,
            "state":v.data["state"],"error":v.data["error"],"engine":v.data["engine"],"name":v.data["name"],"status":v.data["status"],
            "health":v.data["health"],"observedAt":v.data["observedAt"],"partial":v.data["partial"],"operation":v.data["operation"],
            "tty":v.data["tty"],"stats":v.data["stats"],"count":v.data["rows"].as_array().map_or(0,Vec::len)});
        data["connection"] = json!({"config":self.configs.get(v.context["serverId"].as_str().unwrap()).cloned().unwrap_or_default(),"target":v.target.as_ref().map(|t|t.info()),"test":v.connection_test});
        data["defaultShell"] = v
            .target
            .as_ref()
            .and_then(|t| t.os.shell())
            .map_or(Value::Null, |s| json!(s));
        data["scopeEpoch"] = json!(v.epoch.to_string());
        data["pull"] = v.pull.clone();
        data["directoryPublication"] = v.data["directoryPublication"].clone();
        data["refresh"] = v.refresh.snapshot();
        if let Some(b) = &v.browser {
            data["indexes"] = b.metadata();
            data["tree"] = b.last_page.clone();
            data["count"] = json!(b.indexes[&Kind::Container].rows.len());
            data["detail"] = ResourceRef::read(language, &v.navigation["inline"]["resource"])
                .map(|resource| b.detail_marker(&resource))
                .unwrap_or(Value::Null);
        }
        if browser::bytes(&data) > 24 * 1024 {
            data["tree"] = json!({"nodes":[],"total":v.browser.as_ref().map_or(0,|b|b.last_page["total"].as_u64().unwrap_or(0)),"reloadPage":true});
        }
        Ok(data)
    }
    pub fn response(&mut self, id: &str, data: Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        if serde_json::to_vec(&data).unwrap().len() > 24 * 1024 {
            return Err(tr(
                "runtime.display.data.exceeds.the.response.limit",
                "展示数据超过单次大小限制",
            )
            .into());
        }
        let v = self
            .views
            .get_mut(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        v.reported_busy = v.busy;
        let name = v.data["name"].as_str().unwrap_or("Docker");
        Ok(
            json!({"metadata":{"title":match v.kind.as_str() {"browser"=>"Docker".into(),"logs"=>format!("{} · 日志",commands::text(name,100)),_=>commands::text(name,100)},"titleMessage":if v.kind=="logs"{json!({"key":"titles.logs","args":{"name":commands::text(name,100)}})}else{Value::Null},"dirty":false,"busy":v.busy},"data":data}),
        )
    }
    pub fn enqueue(&mut self, id: &str, action: &str) -> Result<(), String> {
        self.enqueue_target(id, action, None)
    }
    fn enqueue_target(
        &mut self,
        id: &str,
        action: &str,
        target: Option<&Value>,
    ) -> Result<(), String> {
        if action == "refresh" && self.views.get(id).is_some_and(|v| v.kind == "browser") {
            return self.request_refresh(id, false);
        }
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        if self.jobs.len() >= 16 {
            return Err(tr(
                "runtime.docker.request.queue.is.full.retry.later",
                "Docker 请求队列已满，请稍后重试",
            )
            .into());
        }
        let v = self
            .views
            .get_mut(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.frozen {
            return Err(tr(
                "runtime.page.closure.is.being.confirmed",
                "页面正在确认关闭",
            )
            .into());
        }
        if v.busy {
            return Err(tr(
                "runtime.a.request.is.running.on.this.page.wait.or.cancel.it",
                "当前页面仍有请求运行，请等待或取消",
            )
            .into());
        }
        let job_action = JobAction::parse(language, action, v)?;
        v.busy = true;
        v.cancelled = false;
        v.changed();
        v.due = Instant::now()
            + Duration::from_secs(if v.terminal.receipt["status"] == "pending" {
                1
            } else {
                self.refresh_seconds
            });
        self.jobs.push_back(Job {
            epoch: v.epoch,
            resource: None,
            view: id.into(),
            context: v.context.clone(),
            endpoint: v.endpoint.clone(),
            container: target
                .and_then(|t| t["id"].as_str())
                .unwrap_or(&v.container)
                .into(),
            engine: if let Some(target) = target {
                target["engineId"].as_str().unwrap().into()
            } else {
                v.expected_engine.clone()
            },
            action: job_action,
            target: v.target.clone(),
            config: self
                .configs
                .get(v.context["serverId"].as_str().unwrap())
                .cloned()
                .unwrap_or_default(),
            deadline: None,
            refresh_generation: None,
        });
        Ok(())
    }
    fn request_refresh(&mut self, id: &str, manual: bool) -> Result<(), String> {
        let language = self.language;
        let v = self.views.get_mut(id).ok_or_else(|| {
            crate::localization::in_language(
                language,
                "runtime.view.is.closed",
                json!({}),
                "视图已关闭",
            )
        })?;
        if v.frozen {
            return Err(crate::localization::in_language(
                self.language,
                "runtime.page.is.closing",
                json!({}),
                "页面正在关闭",
            ));
        }
        if v.refresh.active() && v.refresh.engine_started {
            v.refresh.manual |= manual;
            v.changed();
            return Ok(());
        }
        if self.jobs.len() >= 15 {
            return Err(crate::localization::in_language(
                self.language,
                "runtime.docker.request.queue.is.full",
                json!({}),
                "Docker 请求队列已满",
            ));
        }
        v.refresh.start(manual);
        if !v.busy {
            v.cancelled = false;
        }
        v.changed();
        self.jobs.push_back(Job {
            epoch: v.epoch,
            resource: None,
            view: id.into(),
            context: v.context.clone(),
            endpoint: v.endpoint.clone(),
            container: String::new(),
            engine: v.expected_engine.clone(),
            action: JobAction::Refresh,
            target: v.target.clone(),
            config: self
                .configs
                .get(v.context["serverId"].as_str().unwrap())
                .cloned()
                .unwrap_or_default(),
            deadline: v.refresh.deadline(),
            refresh_generation: Some(v.refresh.generation),
        });
        Ok(())
    }
    fn target_input(&self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.kind != "browser" {
            return Err(tr(
                "runtime.this.page.cannot.operate.containers",
                "当前页面不能操作容器",
            )
            .into());
        }
        let container = d["id"]
            .as_str()
            .ok_or(tr("runtime.missing.full.container.id", "缺少完整容器 ID"))?;
        commands::id(language, container)?;
        Ok(
            json!({"id":container,"engineId":d["engineId"],"endpoint":d["endpoint"],"expectedContext":d["expectedContext"],"scopeEpoch":d["scopeEpoch"]}),
        )
    }

    fn target(&self, id: &str, input: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.data["state"] != "ready"
            || v.expected_engine.is_empty()
            || input["engineId"] != v.expected_engine
            || input["endpoint"] != v.endpoint
            || input["expectedContext"] != v.context
            || input["scopeEpoch"] != v.epoch.to_string()
            || v.browser.as_ref().is_some_and(|b| {
                matches!(
                    b.indexes[&Kind::Container].phase.as_str(),
                    "failed" | "stale"
                ) || b.indexes[&Kind::Container].error.is_some()
            })
        {
            return Err(tr(
                "runtime.container.connection.changed.or.data.is.stale.select.it.again",
                "容器连接身份已改变或数据待刷新，请重新选择",
            )
            .into());
        }
        let row = v
            .container_rows()
            .iter()
            .find(|row| row["id"] == input["id"])
            .ok_or(tr(
                "runtime.container.is.no.longer.listed.refresh.and.select.again",
                "容器已不在列表中，请刷新后重新选择",
            ))?;
        Ok(json!({"name":row["name"],"status":row["status"]}))
    }
    pub fn check_scope(&self, id: &str, d: &Value) -> Result<(), String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.frozen
            || v.data["state"] != "ready"
            || v.expected_engine.is_empty()
            || d["expectedContext"] != v.context
            || d["endpoint"] != v.endpoint
            || d["engineId"] != v.expected_engine
            || d["scopeEpoch"] != v.epoch.to_string()
        {
            return Err(tr(
                "runtime.resource.connection.changed.or.is.stale.select.it.again",
                "资源连接身份已改变或待刷新，请重新选择",
            )
            .into());
        }
        Ok(())
    }
    fn check_connection_change(&self, id: &str) -> Result<(), String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let view = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if self.jobs.len() >= 16
            || self.views.iter().any(|(other_id, other)| {
                other.context["serverId"] == view.context["serverId"]
                    && (other.frozen
                        || (other_id != id && other.busy)
                        || other.kind != "browser"
                        || other.terminal.unresolved()
                        || other.tunnel.unresolved()
                        || matches!(other.pull["state"].as_str(), Some("opening" | "running")))
            })
        {
            return Err(
                tr("runtime.close.this.server.s.resource.details.and.logs.wait.for.requests.terminals.and.image.pulls.to.finish","请先关闭该服务器的资源详情和日志页，并等待请求、终端和镜像拉取结束").into(),
            );
        }
        Ok(())
    }
    pub fn record_intent(&mut self, id: &str, d: &Value, input: Value) -> Result<bool, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let request = d["requestId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .ok_or(tr("runtime.invalid.request.id", "请求 ID 无效"))?;
        let seq = d["intentSequence"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|n| *n > 0 && *n < u64::MAX)
            .ok_or(tr("runtime.invalid.operation.sequence", "操作序号无效"))?;
        let v = self
            .views
            .get_mut(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if let Some((_, old_seq, old_input)) = v.receipts.iter().find(|(r, _, _)| r == request) {
            if *old_seq != seq || *old_input != input {
                return Err(tr(
                    "runtime.parameters.differ.for.the.same.request",
                    "相同请求参数不同",
                )
                .into());
            }
            return Ok(false);
        }
        if seq <= v.intent {
            return Err(tr(
                "runtime.original.operation.receipt.expired.it.cannot.be.resent",
                "旧操作回执已过期，不能重发",
            )
            .into());
        }
        v.intent = seq;
        v.receipts.push_back((request.into(), seq, input));
        if v.receipts.len() > 64 {
            v.receipts.pop_front();
        }
        Ok(true)
    }
    fn enqueue_browser(&mut self, id: &str, work: Work) -> Result<(), String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        if self.jobs.len() >= 15 {
            let error = tr(
                "runtime.docker.request.queue.is.full",
                "Docker 请求队列已满",
            );
            if let Some(v) = self.views.get_mut(id) {
                v.refresh.track(&work);
                v.browser.as_mut().unwrap().fail(&work, error.clone());
                v.refresh.finish(&work, Some(error.clone()));
            }
            return Err(error);
        }
        let v = self
            .views
            .get_mut(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.frozen {
            let error = tr("runtime.page.is.closing", "页面正在关闭");
            v.browser.as_mut().unwrap().fail(&work, error.clone());
            v.refresh.finish(&work, Some(error));
            return Err(tr("runtime.page.is.closing", "页面正在关闭").into());
        }
        v.refresh.track(&work);
        v.progress(Duration::from_millis(150));
        let deadline = v.refresh.deadline();
        self.jobs.push_back(Job {
            epoch: v.epoch,
            resource: None,
            view: id.into(),
            context: v.context.clone(),
            endpoint: v.endpoint.clone(),
            container: String::new(),
            engine: v.expected_engine.clone(),
            action: JobAction::Browser(work),
            target: v.target.clone(),
            config: self
                .configs
                .get(v.context["serverId"].as_str().unwrap())
                .cloned()
                .unwrap_or_default(),
            deadline,
            refresh_generation: None,
        });
        Ok(())
    }
    fn repage(&mut self, id: &str) {
        let language = self.language;
        let base = self.snapshot(id).unwrap_or(Value::Null);
        let mut base = base;
        base.as_object_mut().map(|m| m.remove("tree"));
        let budget = (24 * 1024usize)
            .saturating_sub(browser::bytes(&base) + 1024)
            .min(16 * 1024);
        if let Some(v) = self.views.get_mut(id) {
            if let Some(b) = &mut v.browser {
                let mut engine = v.data["engine"].clone();
                engine["locationEnvironment"] = v
                    .target
                    .as_ref()
                    .map_or(Value::Null, |t| json!({"kind":t.environment["kind"]}));
                let mut navigation = v.navigation.clone();
                if v.data["operation"]["state"] == "succeeded"
                    && matches!(
                        v.data["operation"]["action"].as_str(),
                        Some("remove" | "resource.remove")
                    )
                    && (v.data["operation"]["resource"] == navigation["inline"]["resource"]
                        || v.data["operation"]["containerId"]
                            == navigation["inline"]["resource"]["id"])
                {
                    navigation["inline"] = Value::Null;
                }
                b.page(language, &engine, &navigation, budget);
            }
        }
    }
    pub fn refresh_loaded(&mut self, id: &str) {
        self.refresh_resources(id, true);
    }
    fn refresh_resources(&mut self, id: &str, include_image: bool) {
        if !self
            .views
            .get(id)
            .is_some_and(|v| !v.frozen && v.browser.is_some())
        {
            return;
        }
        let kinds = self
            .views
            .get(id)
            .and_then(|v| v.browser.as_ref())
            .map(|b| {
                Kind::ALL
                    .into_iter()
                    .filter(|k| {
                        *k == Kind::Container
                            || include_image && *k == Kind::Image
                            || b.indexes[k].phase != "unloaded"
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for kind in kinds {
            let work = self
                .views
                .get_mut(id)
                .and_then(|v| v.browser.as_mut())
                .and_then(|b| b.load(kind));
            if let Some(work) = work {
                let _ = self.enqueue_browser(id, work);
            }
        }
        let resource = self
            .views
            .get(id)
            .filter(|v| v.browser.as_ref().is_some_and(|b| b.visible))
            .and_then(|v| {
                ResourceRef::read(self.language, &v.navigation["inline"]["resource"]).ok()
            });
        if let Some(resource) = resource {
            let b = self.views.get_mut(id).unwrap().browser.as_mut().unwrap();
            if b.row(&resource).is_some() {
                if let Ok(Some(work)) = b.load_object(self.language, resource) {
                    let _ = self.enqueue_browser(id, work);
                }
            }
        }
        self.repage(id);
    }
    pub fn browser_read(&self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let action = d["action"]
            .as_str()
            .ok_or_else(|| tr("runtime.missing.action", "缺少操作"))?;
        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.browser.is_none() {
            return Err(tr(
                "runtime.this.is.not.a.docker.resource.tree.page",
                "不是 Docker 资源树页面",
            )
            .into());
        }
        if d.get("scopeEpoch")
            .is_some_and(|e| *e != v.epoch.to_string())
        {
            return Err(tr(
                "runtime.tree.connection.generation.changed",
                "树连接代次已改变",
            )
            .into());
        }
        if action == "snapshot" {
            return self.snapshot(id);
        }
        if action == "browser.tasks" {
            if d.get("expectedRevision")
                .is_some_and(|r| *r != v.revision.to_string())
            {
                return Err("revisionExpired".into());
            }
            return Ok(page(
                &json!(v.tasks),
                d["offset"].as_u64().unwrap_or(0) as usize,
                10,
            ));
        }
        if action == "browser.locate" {
            let resource = ResourceRef::read(language, &d["resource"])?;
            let mut engine = v.data["engine"].clone();
            engine["locationEnvironment"] = v
                .target
                .as_ref()
                .map_or(Value::Null, |t| json!({"kind":t.environment["kind"]}));
            return Ok(v
                .browser
                .as_ref()
                .unwrap()
                .locate(language, &engine, &resource));
        }
        if action == "browser.object" {
            let resource = ResourceRef::read(language, &d["resource"])?;
            let b = v.browser.as_ref().unwrap();
            let row = b.row(&resource).unwrap_or(&Value::Null);
            let aliases = row["tags"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let mut shown = vec![];
            let mut size = 0;
            for alias in aliases {
                let alias = commands::text(alias.as_str().unwrap_or(""), 512);
                if size + alias.len() > 8192 {
                    break;
                }
                size += alias.len();
                shown.push(alias);
            }
            let relation = b.objects.get(&resource.key());
            let mut missing_port_keys = Vec::new();
            if let Some(keys) = d.get("portKeys") {
                let keys = keys.as_array().filter(|a| a.len() <= 100).ok_or_else(|| {
                    tr("runtime.invalid.port.binding.identity", "端口绑定身份无效")
                })?;
                if serde_json::to_vec(keys).map_err(|e| e.to_string())?.len() > 8192 {
                    return Err(tr(
                        "runtime.invalid.port.binding.identity",
                        "端口绑定身份无效",
                    ));
                }
                if let Some(info) = relation
                    .filter(|o| o.usable())
                    .and_then(|o| o.info.as_ref())
                    .filter(|o| o.summary()["collectionPartial"]["ports"] != true)
                {
                    if let Ok(groups) = info.collection(language, "ports") {
                        for key in keys {
                            let key = key.as_str().filter(|v| v.len() <= 512).ok_or_else(|| {
                                tr("runtime.invalid.port.binding.identity", "端口绑定身份无效")
                            })?;
                            if !groups.iter().any(|g| g["key"] == key) {
                                missing_port_keys.push(key.to_string());
                            }
                        }
                    }
                }
            }

            return Ok(
                json!({"resource":resource,"missingPortKeys":missing_port_keys,"revision":b.indexes[&resource.kind].revision.to_string(),"complete":b.indexes[&resource.kind].complete,"aliases":shown,"aliasesTotal":aliases.len(),"aliasesTruncated":shown.len()<aliases.len(),"relation":relation.map(|r|json!({"phase":r.phase,"complete":r.complete,"count":r.items.len()})),"scopeEpoch":v.epoch.to_string(),"observationRevision":relation.filter(|r|r.revision>0).map(|r|r.revision.to_string()),"info":relation.and_then(|r|r.info.as_ref()).map(ObjectInfo::summary),"stats":relation.map(|r|&r.stats),"error":relation.and_then(|r|r.error.as_ref())}),
            );
        }
        if action == "browser.collection" {
            let resource = ResourceRef::read(language, &d["resource"])?;
            let object = v
                .browser
                .as_ref()
                .unwrap()
                .objects
                .get(&resource.key())
                .ok_or(tr("runtime.object.has.not.been.read", "对象尚未读取"))?;
            if d["observationRevision"] != object.revision.to_string() {
                return Ok(
                    json!({"stale":true,"currentRevision":object.revision.to_string(),"resource":resource,"scopeEpoch":v.epoch.to_string()}),
                );
            }
            let name = d["collection"]
                .as_str()
                .ok_or(tr("runtime.missing.collection.name", "缺少集合名称"))?;
            let rows = if name == "references" {
                object.items.clone()
            } else {
                object
                    .info
                    .as_ref()
                    .ok_or(tr("runtime.object.has.not.been.read", "对象尚未读取"))?
                    .collection(language, name)?
            };
            let mut result = page(&json!(rows), d["offset"].as_u64().unwrap_or(0) as usize, 5);
            result["partial"] = object
                .info
                .as_ref()
                .map(|info| info.summary()["collectionPartial"][name] == true)
                .unwrap_or(false)
                .into();
            result["resource"] = json!(resource);
            result["scopeEpoch"] = json!(v.epoch.to_string());
            result["observationRevision"] = json!(object.revision.to_string());
            return Ok(result);
        }
        if action == "browser.page" {
            let state = browser::navigation(language, d, &v.navigation)?;
            let mut base = self.snapshot(id)?;
            base.as_object_mut().unwrap().remove("tree");
            let budget = (24 * 1024usize)
                .saturating_sub(browser::bytes(&base) + 1024)
                .min(16 * 1024);
            let mut engine = v.data["engine"].clone();
            engine["locationEnvironment"] = v
                .target
                .as_ref()
                .map_or(Value::Null, |t| json!({"kind":t.environment["kind"]}));
            return Ok(v
                .browser
                .as_ref()
                .unwrap()
                .read_page(language, &engine, &state, budget));
        }
        Err(tr("runtime.unknown.resource.tree.action", "未知资源树动作").into())
    }
    fn browser_event(&mut self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let action = d["action"].as_str().unwrap();
        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.browser.is_none() {
            return Err(tr(
                "runtime.this.is.not.a.docker.resource.tree.page",
                "不是 Docker 资源树页面",
            )
            .into());
        }
        if d.get("scopeEpoch")
            .is_some_and(|e| *e != v.epoch.to_string())
        {
            return Err(tr(
                "runtime.tree.connection.generation.changed",
                "树连接代次已改变",
            )
            .into());
        }
        if matches!(
            action,
            "browser.tasks"
                | "browser.locate"
                | "browser.collection"
                | "browser.object"
                | "browser.page"
        ) {
            return self.browser_read(id, d);
        }
        if action == "browser.stats" {
            self.check_scope(id, d)?;
            let resource = ResourceRef::read(language, &d["resource"])?;
            if resource.kind != Kind::Container {
                return Err(tr(
                    "runtime.metrics.are.only.available.for.containers",
                    "只有容器支持指标",
                )
                .into());
            }
            let mut input = d.clone();
            input["id"] = json!(resource.id);
            self.target(id, &self.target_input(id, &input)?)?;
            self.enqueue_target(id, "stats", Some(&input))?;
            return self.snapshot(id);
        }
        if v.frozen {
            return Err(tr("runtime.page.is.closing", "页面正在关闭").into());
        }
        if action == "browser.navigation" || action == "navigation" {
            let nav = browser::navigation(language, &d["state"], &v.navigation)?;
            self.views.get_mut(id).unwrap().navigation = nav;
            self.repage(id);
            return self.snapshot(id);
        }
        if action == "browser.visibility" {
            self.views
                .get_mut(id)
                .unwrap()
                .browser
                .as_mut()
                .unwrap()
                .visible = d["visible"]
                .as_bool()
                .ok_or(tr("runtime.missing.visibility.state", "缺少可见状态"))?;
            return self.snapshot(id);
        }
        if action != "browser.load" {
            return Err(tr("runtime.unknown.resource.tree.action", "未知资源树动作").into());
        }
        if self.jobs.len() >= 16 {
            return Err(tr(
                "runtime.docker.request.queue.is.full",
                "Docker 请求队列已满",
            )
            .into());
        }
        if v.data["state"] != "ready" || v.expected_engine.is_empty() {
            return Err(tr(
                "runtime.refresh.the.engine.connection.first",
                "请先刷新 Engine 连接",
            )
            .into());
        }
        let b = self.views.get_mut(id).unwrap().browser.as_mut().unwrap();
        let work = if d["resource"].is_null() {
            b.load(Kind::parse(
                language,
                d["branchKind"]
                    .as_str()
                    .ok_or(tr("runtime.missing.category", "缺少分类"))?,
            )?)
        } else {
            b.load_object(language, ResourceRef::read(language, &d["resource"])?)?
        };
        if let Some(work) = work {
            self.enqueue_browser(id, work)?;
        }
        self.repage(id);
        self.snapshot(id)
    }
    fn resource_operation(&mut self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let resource = ResourceRef::read(language, &d["resource"])?;
        if d["operation"] != "remove" || resource.kind == Kind::Container {
            return Err(tr(
                "runtime.unknown.resource.maintenance.action",
                "未知资源维护动作",
            )
            .into());
        }
        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if let Some((_, _, input)) = v.receipts.iter().find(|(r, _, _)| d["requestId"] == *r) {
            let old = input.clone();
            if old != *d {
                return Err(tr(
                    "runtime.parameters.differ.for.the.same.request",
                    "相同请求参数不同",
                )
                .into());
            }
            return self.snapshot(id);
        }
        self.check_scope(id, d)?;
        let v = self.views.get(id).unwrap();
        let b = v.browser.as_ref().ok_or(tr(
            "runtime.run.maintenance.from.the.resource.tree",
            "请从资源树执行维护",
        ))?;
        let index = &b.indexes[&resource.kind];
        if !index.usable() || d["observationRevision"] != index.revision.to_string() {
            return Err(tr("runtime.resource.index.is.incomplete.or.its.observation.changed.read.and.confirm.again","资源索引不完整或观察版本已改变，请重新读取和确认").into());
        }
        let row = b.row(&resource).ok_or(tr(
            "runtime.resource.is.not.in.the.current.index",
            "资源不在当前索引中",
        ))?;
        let observation = row["observation"].clone();
        let name = row["name"].clone();
        let proof = b
            .objects
            .get(&resource.key())
            .filter(|r| r.complete && r.usable())
            .ok_or(tr(
                "runtime.expand.the.resource.and.read.all.references.first",
                "请先展开资源并完整读取引用",
            ))?;
        if !proof.items.is_empty() {
            return Err(tr(
                "runtime.container.references.remain.cannot.delete",
                "仍有容器引用，不能删除",
            )
            .into());
        }
        if self.jobs.len() >= 16 || v.busy {
            return Err(tr(
                "runtime.wait.for.the.current.maintenance.request.to.finish",
                "请等待当前维护请求完成",
            )
            .into());
        }
        self.record_intent(id, d, d.clone())?;
        self.enqueue(id, "resource.remove")?;
        let job = self.jobs.back_mut().unwrap();
        job.resource = Some(resource.clone());
        if let JobAction::ResourceRemove {
            observation: fixed, ..
        } = &mut job.action
        {
            *fixed = observation;
        }
        let v = self.views.get_mut(id).unwrap();
        v.browser.as_mut().unwrap().invalidate();
        v.refresh.cancel();
        v.data["operation"] = json!({"action":"resource.remove","resource":resource,"name":name,"state":"checking","message":tr("runtime.checking.identity.and.all.references.again","重新检查身份和完整引用"),"submittedAt":now()});
        self.snapshot(id)
    }
    fn tunnel_event(&mut self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        if d["action"] == "tunnel.status" {
            if self
                .views
                .get(id)
                .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?
                .tunnel
                .ticket
                .is_some()
            {
                self.enqueue(id, "tunnelStatus")?;
            }
            return self.snapshot(id);
        }
        let request = d["requestId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .ok_or(tr("runtime.invalid.request.id", "请求 ID 无效"))?;
        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
        if v.kind != "browser" || v.frozen {
            return Err(tr(
                "runtime.this.page.cannot.create.port.tunnels",
                "当前页面不能创建端口隧道",
            )
            .into());
        }
        if v.tunnel.input["requestId"] == request {
            if v.tunnel.input != *d {
                return Err(tr(
                    "runtime.parameters.differ.for.the.same.request",
                    "相同请求参数不同",
                )
                .into());
            }
            return self.snapshot(id);
        }
        if v.tunnel.unresolved() {
            return Err(tr(
                "runtime.a.tunnel.request.is.unconfirmed.query.the.original.request",
                "已有隧道请求待确认，请查询原请求",
            )
            .into());
        }
        if d["action"] == "tunnel.create" {
            let input = self.target_input(id, d)?;
            let target = self.target(id, &input)?;
            if target["status"] != "running" {
                return Err(tr(
                    "runtime.refresh.and.select.a.running.container.first",
                    "请先刷新并选择运行中的容器",
                )
                .into());
            }
            if !v
                .browser
                .as_ref()
                .and_then(|b| {
                    b.objects
                        .get(&format!("container:{}", input["id"].as_str().unwrap()))
                })
                .filter(|o| o.usable() && d["observationRevision"] == o.revision.to_string())
                .and_then(|o| o.info.as_ref())
                .and_then(|info| info.collection(language, "ports").ok())
                .is_some_and(|rows| rows.iter().any(|row| crate::port_tunnels::matches(row, d)))
            {
                return Err(tr(
                    "runtime.port.binding.changed.refresh.to.retry",
                    "端口绑定已变化，请刷新",
                )
                .into());
            }
        } else if !(d["action"] == "tunnel.reveal" && d["revealRule"].is_string()
            || d["action"] == "tunnel.check" && d["checkRule"].is_object())
        {
            return Err(tr("runtime.unknown.port.tunnel.action", "未知端口隧道操作").into());
        }
        self.check_scope(id, d)?;
        let v = self.views.get_mut(id).unwrap();
        v.tunnel.input = d.clone();
        v.tunnel.receipt = json!({"status":"pending","containerId":d["id"],"groupKey":d["groupKey"],"message":tr("runtime.checking.ports.and.requesting.a.network.tunnel","核对端口并请求网络隧道")});
        if let Err(error) = self.enqueue_target(id, "tunnel", Some(d)) {
            self.views.get_mut(id).unwrap().tunnel.clear();
            return Err(error);
        }
        Ok(self.snapshot(id)?)
    }
    fn follow_directory(&mut self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        self.check_scope(id, d)?;
        let project = crate::compose::label(&d["project"])
            .ok_or(tr("runtime.invalid.project.identity", "项目身份无效"))?;
        let publication = d["publicationId"]
            .as_str()
            .filter(|s| s.len() == 36 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
            .ok_or(tr(
                "runtime.invalid.directory.publication.id",
                "目录发布编号无效",
            ))?;
        let v = self
            .views
            .get(id)
            .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
        if v.data["directoryPublication"]["publicationId"] == publication {
            if v.data["directoryPublication"]["project"] != d["project"]
                || v.data["directoryPublication"]["observationRevision"] != d["observationRevision"]
            {
                return Err(tr(
                    "runtime.targets.differ.for.the.same.directory.publication.id",
                    "相同目录发布编号的目标不同",
                )
                .into());
            }
            return self.snapshot(id);
        }
        let index = &v
            .browser
            .as_ref()
            .ok_or(tr(
                "runtime.select.a.project.in.the.resource.tree",
                "请从资源树选择项目",
            ))?
            .indexes[&Kind::Container];
        if d["observationRevision"] != index.revision.to_string() {
            return Err(tr(
                "runtime.project.information.changed.select.it.again",
                "项目信息已改变，请重新选择",
            )
            .into());
        }
        let mut location = crate::compose::directory(
            language,
            index,
            project,
            &v.target
                .as_ref()
                .ok_or(tr("runtime.connection.detection.pending", "连接待识别"))?
                .environment,
        )?;
        location["version"] = json!(1);
        location["publicationId"] = json!(publication);
        let job = Job {
            epoch: v.epoch,
            resource: None,
            view: id.into(),
            context: v.context.clone(),
            endpoint: v.endpoint.clone(),
            container: String::new(),
            engine: v.expected_engine.clone(),
            action: JobAction::Directory(
                json!({"location":location,"project":project,"indexRevision":index.revision.to_string()}),
            ),
            target: v.target.clone(),
            config: Config::default(),
            deadline: None,
            refresh_generation: None,
        };
        self.jobs
            .retain(|j| j.view != id || !matches!(j.action, JobAction::Directory(_)));
        if self.jobs.len() >= 16 {
            return Err(tr(
                "runtime.docker.request.queue.is.full",
                "Docker 请求队列已满",
            )
            .into());
        }
        self.jobs.push_back(job);
        let v = self.views.get_mut(id).unwrap();
        v.data["directoryPublication"] = json!({"publicationId":publication,"project":project,"observationRevision":d["observationRevision"],"state":"pending","message":tr("runtime.publishing.directory.location","正在发布目录位置")});
        v.changed();
        self.snapshot(id)
    }
    pub fn event(&mut self, id: &str, d: &Value) -> Result<Value, String> {
        let language = self.language;
        let tr = |key: &str, fallback: &str| {
            crate::localization::in_language(language, key, json!({}), fallback)
        };

        let action = d["action"]
            .as_str()
            .ok_or(tr("runtime.missing.action", "缺少操作"))?;
        if action == "compose.follow" {
            return self.follow_directory(id, d);
        }
        if action == "snapshot" {
            return self.snapshot(id);
        }
        if action.starts_with("tunnel.") {
            return self.tunnel_event(id, d);
        }
        if action.starts_with("browser.") {
            return self.browser_event(id, d);
        }
        if action == "resource.operate" {
            return self.resource_operation(id, d);
        }
        if action == "openTerminal" {
            let request = d["requestId"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or(tr("runtime.invalid.request.id", "请求 ID 无效"))?;
            let shell = d["shell"]
                .as_str()
                .or_else(|| {
                    self.views
                        .get(id)
                        .and_then(|v| v.target.as_ref())
                        .and_then(|t| t.os.shell())
                })
                .ok_or(tr(
                    "runtime.unknown.engine.system.specify.the.container.program",
                    "未知 Engine 系统，请指定容器程序",
                ))?;
            let mut input = self.target_input(id, d)?;
            input["requestId"] = json!(request);
            input["shell"] = json!(shell);
            let v = self.views.get(id).unwrap();
            if v.terminal.input["requestId"] == request {
                if v.terminal.input != input {
                    return Err(tr(
                        "runtime.parameters.differ.for.the.same.terminal.request",
                        "相同终端请求参数不同",
                    )
                    .into());
                }
                return self.snapshot(id);
            }
            if v.terminal.receipt["status"] == "pending" {
                return Err(tr(
                    "runtime.a.terminal.request.is.unconfirmed.wait.for.its.original.result",
                    "已有终端请求待确认，请等待原请求结果",
                )
                .into());
            }
            let target = self.target(id, &input)?;
            if target["status"] != "running" {
                return Err(tr(
                    "runtime.refresh.and.select.a.running.container.first",
                    "请先刷新并选择运行中的容器",
                )
                .into());
            }
            cli::terminal_args(
                language,
                v.target.as_ref().ok_or(tr(
                    "runtime.docker.connection.has.not.been.detected",
                    "Docker 连接尚未识别",
                ))?,
                input["id"].as_str().unwrap(),
                shell,
            )?;
            let v = self.views.get_mut(id).unwrap();
            v.terminal.input = input.clone();
            v.terminal.receipt = json!({"status":"pending","containerId":input["id"],"name":target["name"],"message":tr("runtime.checking.the.container.and.requesting.a.terminal.page","检查容器并请求终端页面")});
            if let Err(error) = self.enqueue_target(id, "terminal", Some(&input)) {
                self.views.get_mut(id).unwrap().clear_terminal();
                return Err(error);
            }
            self.views.get_mut(id).unwrap().terminal.input = input;
        } else if action == "navigation" {
            if serde_json::to_vec(&d["state"]).unwrap().len() > 4096 {
                return Err(tr("runtime.page.state.is.too.large", "页面状态过大").into());
            }
            if self.views.get(id).is_some_and(|v| v.kind == "browser") {
                let mut input = d.clone();
                input["action"] = json!("browser.navigation");
                return self.browser_event(id, &input);
            }
            self.views
                .get_mut(id)
                .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?
                .navigation = d["state"].clone();
        } else if action == "refresh" {
            if self.views.get(id).is_some_and(|v| v.kind == "browser") {
                self.request_refresh(id, true)?;
            } else {
                self.enqueue(id, action)?;
            }
        } else if action == "stats" {
            self.enqueue(id, action)?;
        } else if action == "cancel" {
            let v = self
                .views
                .get_mut(id)
                .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
            v.cancelled = true;
            v.refresh.cancel();
            if let Some(b) = &mut v.browser {
                b.invalidate();
            }
            v.changed();
        } else if action == "pauseRefresh" {
            let v = self
                .views
                .get_mut(id)
                .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
            v.paused = d["paused"]
                .as_bool()
                .ok_or(tr("runtime.missing.pause.state", "缺少暂停状态"))?;
            v.changed();
        } else if action == "resumeInput" {
            let v = self
                .views
                .get_mut(id)
                .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
            let refresh = v.frozen && v.browser.as_ref().is_some_and(|b| b.visible);
            v.frozen = false;
            if refresh {
                self.request_refresh(id, false)?;
            }
        } else if matches!(
            action,
            "setEndpoint" | "connection.test" | "connection.save" | "connection.identify"
        ) {
            let v = self
                .views
                .get(id)
                .ok_or(tr("runtime.view.is.closed", "视图已关闭"))?;
            if v.kind != "browser" {
                return Err(tr(
                    "runtime.change.the.connection.from.the.docker.resource.tree",
                    "请从 Docker 资源树调整连接",
                )
                .into());
            }
            let config = if action == "setEndpoint" {
                Config {
                    mode: connection::Mode::Manual,
                    endpoint: Some(
                        d["endpoint"]
                            .as_str()
                            .ok_or(tr("runtime.missing.endpoint", "缺少端点"))?
                            .into(),
                    ),
                    cli_path: None,
                }
            } else if action == "connection.identify" {
                self.configs
                    .get(v.context["serverId"].as_str().unwrap())
                    .cloned()
                    .unwrap_or_default()
            } else {
                serde_json::from_value(d["config"].clone()).map_err(|_| {
                    tr(
                        "runtime.invalid.connection.configuration",
                        "连接配置格式无效",
                    )
                })?
            };
            config.validate(language)?;
            if action != "connection.test" {
                self.check_connection_change(id)?;
            }
            self.enqueue(id, action)?;
            let job = self.jobs.back_mut().unwrap();
            job.config = config;
            self.views.get_mut(id).unwrap().connection_test =
                json!({"state":"checking","config":job.config});
        } else if action == "operate" {
            let request = d["requestId"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or(tr("runtime.invalid.request.id", "请求 ID 无效"))?;
            let seq = d["intentSequence"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0 && *n < u64::MAX)
                .ok_or(tr("runtime.invalid.operation.sequence", "操作序号无效"))?;
            let op = d["operation"]
                .as_str()
                .ok_or(tr("runtime.missing.container.action", "缺少容器操作"))?;
            if !["start", "stop", "restart", "pause", "unpause", "remove"].contains(&op) {
                return Err(tr("runtime.unknown.container.action", "未知容器操作").into());
            }
            let mut input = self.target_input(id, d)?;
            input["operation"] = json!(op);
            let v = self.views.get(id).unwrap();
            if let Some((_, old_seq, old_input)) = v.receipts.iter().find(|(r, _, _)| r == request)
            {
                if *old_seq != seq || old_input != &input {
                    return Err(tr(
                        "runtime.parameters.differ.for.the.same.request",
                        "相同请求参数不同",
                    )
                    .into());
                }
                return self.snapshot(id);
            }
            if seq <= v.intent {
                return Err(tr(
                    "runtime.original.operation.receipt.expired.it.cannot.be.resent",
                    "旧操作回执已过期，不能重发",
                )
                .into());
            }
            let target = self.target(id, &input)?;
            self.enqueue_target(id, op, Some(&input))?;
            let v = self.views.get_mut(id).unwrap();
            if let Some(b) = &mut v.browser {
                b.invalidate();
            }
            v.refresh.cancel();
            v.intent = seq;
            v.receipts.push_back((request.into(), seq, input.clone()));
            if v.receipts.len() > 64 {
                v.receipts.pop_front();
            }
            v.data["operation"] = json!({"action":op,"containerId":input["id"],"name":target["name"],"state":"checking","submittedAt":now(),"message":tr("runtime.checking.the.current.object","检查当前对象")});
        } else {
            return Err(tr("runtime.unknown.docker.action", "未知 Docker 操作").into());
        }
        self.snapshot(id)
    }
}
pub fn page(items: &Value, offset: usize, limit: usize) -> Value {
    let values = items.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut rows = vec![];
    let mut bytes = 0;
    for v in values.iter().skip(offset).take(limit.max(1)) {
        let size = serde_json::to_vec(v).unwrap().len();
        if bytes + size > 16 * 1024 {
            break;
        }
        rows.push(v.clone());
        bytes += size;
    }
    json!({"rows":rows,"offset":offset,"nextOffset":if offset+rows.len()<values.len(){Some(offset+rows.len())}else{None},"total":values.len()})
}
fn alive(app: &Shared, job: &Job, client: &Client) -> bool {
    !client.is_closed()
        && app.lock().unwrap().views.get(&job.view).is_some_and(|v| {
            v.context == job.context
                && v.epoch == job.epoch
                && v.endpoint == job.endpoint
                && job
                    .target
                    .as_ref()
                    .is_none_or(|t| v.target.as_ref().is_some_and(|current| current.same(t)))
                && !v.cancelled
                && v.owns_read(job)
        })
}
fn execute(
    app: &Shared,
    job: &Job,
    client: &Client,
    args: &[&str],
    budget: usize,
) -> Result<Exec, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let target = job.target.as_ref().ok_or(tr(
        "runtime.docker.connection.has.not.been.detected",
        "Docker 连接尚未识别",
    ))?;
    let container =
        if !job.container.is_empty() && !matches!(args.first(), Some(&"info") | Some(&"version")) {
            Some(job.container.as_str())
        } else {
            None
        };
    let prepared =
        cli::prepare(client, &job.view, target, args, container, false).map_err(|e| e.message)?;
    execute_prepared(app, job, client, prepared, budget)
}
fn execute_prepared(
    app: &Shared,
    job: &Job,
    client: &Client,
    prepared: sodeck_plugin_client::program::PreparedProgram,
    budget: usize,
) -> Result<Exec, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let dispatch = app.lock().unwrap().exec_dispatch.clone();
    let dispatch_guard = dispatch.lock().unwrap();
    let mut params = {
        let mut a = app.lock().unwrap();
        if a.views.values().map(View::cache_bytes).sum::<usize>() + budget * 2 > 16 * 1024 * 1024 {
            return Err(tr(
                "runtime.docker.cache.and.temporary.output.exceed.16.mib.close.other.pages",
                "Docker 缓存与临时输出超过 16 MiB，请关闭其它页面",
            )
            .into());
        }
        let v = a
            .views
            .get_mut(&job.view)
            .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
        if v.context != job.context
            || v.epoch != job.epoch
            || v.endpoint != job.endpoint
            || job
                .target
                .as_ref()
                .is_some_and(|t| !v.target.as_ref().is_some_and(|current| current.same(t)))
            || v.frozen
            || v.cancelled
            || !v.owns_read(job)
        {
            return Err(tr(
                "runtime.request.cancelled.or.context.changed",
                "请求已取消或上下文已改变",
            )
            .into());
        }
        v.sequence += 1;
        json!({"viewId":job.view,"expectedContext":job.context,"operationId":format!("docker-{}-{}",job.view,v.sequence),"sequence":v.sequence.to_string(),
            "timeoutMs":remaining(client,job)?,"maxOutputBytes":budget})
    };
    prepared.apply(&mut params)?;
    let mut task = None;
    for _ in 0..3 {
        match serde_json::from_value::<api::ExecStart>(params.clone())
            .map_err(|_| {
                sodeck_plugin_client::RpcError::invalid(tr(
                    "runtime.invalid.core.request.parameters",
                    "核心请求参数无效",
                ))
            })
            .and_then(|params| client.request(api::call::ExecStart(params)))
        {
            Ok(result) => {
                task = Some(result.task_id);
                break;
            }
            Err(error) if error.code == -32003 => continue,
            Err(error) => return Err(error.message),
        }
    }
    drop(dispatch_guard);
    let task = task.ok_or(tr("runtime.command.launch.receipt.is.unconfirmed.result.may.be.unknown.refresh.without.automatically.resending","命令启动回执未确认；结果可能未知，请刷新，禁止自动重发"))?;
    wait_exec(app, job, client, &task, budget)
}
fn wait_exec(
    app: &Shared,
    job: &Job,
    client: &Client,
    task: &str,
    budget: usize,
) -> Result<Exec, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let result = (|| {
        let mut stdout = vec![];
        let mut stderr = vec![];
        let mut a = "0".to_string();
        let mut b = "0".to_string();
        let end = job
            .deadline
            .unwrap_or_else(|| Instant::now() + Duration::from_secs(35));
        loop {
            if !alive(app, job, client) || Instant::now() > end {
                return Err(tr("runtime.local.wait.cancelled.or.timed.out.result.of.the.submitted.operation.is.unconfirmed","本地等待已取消或超时；已发送操作的结果未确认").into());
            }
            let r = match client.request(api::call::ExecPoll(api::ExecPoll {
                task_id: task.to_string(),
                stdout_offset: a.to_string(),
                stderr_offset: b.to_string(),
            })) {
                Ok(r) => r,
                Err(e) if e.code == -32003 => continue,
                Err(e) => return Err(e.message),
            };
            let out = sodeck_plugin_client::encoding::unbase64(&r.stdout.data_base64)
                .map_err(|_| tr("runtime.invalid.core.output.encoding", "核心输出编码无效"))?;
            let err = sodeck_plugin_client::encoding::unbase64(&r.stderr.data_base64)
                .map_err(|_| tr("runtime.invalid.core.output.encoding", "核心输出编码无效"))?;
            if stdout.len() + stderr.len() + out.len() + err.len() > budget {
                return Err(tr(
                    "runtime.command.output.exceeds.the.local.budget",
                    "命令输出超过本地预算",
                )
                .into());
            }
            stdout.extend(out);
            stderr.extend(err);
            a = r.stdout.next_offset.clone();
            b = r.stderr.next_offset.clone();
            if r.output_complete {
                return Ok(Exec {
                    bytes: stdout,
                    stderr,
                    response: json!(r),
                });
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    })();
    let _ = client
        .request(api::call::ExecRelease(api::Task {
            task_id: task.to_string(),
        }))
        .map_err(|e| e.message);
    result
}
fn remaining(client: &Client, job: &Job) -> Result<u64, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let ms = job.deadline.map_or(30000, |end| {
        end.saturating_duration_since(Instant::now())
            .as_millis()
            .min(30000) as u64
    });
    if ms < 1000 {
        Err(tr("runtime.docker.connection.detection.exceeded.30.seconds.check.the.remote.program.and.engine","Docker 连接识别超过 30 秒，请检查远端程序与 Engine").into())
    } else {
        Ok(ms)
    }
}
fn discover_target(app: &Shared, job: &Job, client: &Client) -> Result<Snapshot, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let state = serde_json::from_value::<api::ViewContext>(
        json!({"viewId":job.view,"expectedContext":job.context}),
    )
    .map_err(|_| {
        sodeck_plugin_client::RpcError::invalid(tr(
            "runtime.invalid.core.request.parameters",
            "核心请求参数无效",
        ))
    })
    .and_then(|params| client.request(api::call::Target(params)))
    .map_err(|e| e.message)?;
    if state.state != sodeck_plugin_client::protocol::replies::ConnectionState::Connected
        || json!(state.context) != job.context
        || state.closing
    {
        return Err(tr(
            "runtime.server.disconnected.or.connection.generation.changed.reconnect.and.refresh",
            "服务器已断开或连接代次改变，请重新连接并刷新",
        )
        .into());
    }
    let mut probe = job.clone();
    probe.deadline = Some(Instant::now() + Duration::from_secs(30));
    let dispatch = app.lock().unwrap().exec_dispatch.clone();
    let guard = dispatch.lock().unwrap();
    let (operation, sequence) = {
        let mut a = app.lock().unwrap();
        let v = a
            .views
            .get_mut(&job.view)
            .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
        if v.context != job.context || v.epoch != job.epoch || v.cancelled || v.frozen {
            return Err(tr("runtime.connection.request.expired", "连接请求已失效").into());
        }
        v.sequence += 1;
        (
            format!("environment-{}-{}", job.view, v.sequence),
            v.sequence,
        )
    };
    let reply = sodeck_plugin_client::program::environment_start(
        client,
        &job.view,
        &job.context,
        &operation,
        sequence,
        remaining(client, &probe)?,
        &["DOCKER_HOST", "DOCKER_CONTEXT", "DOCKER_CONFIG"],
    )
    .map_err(|e| e.message)?;
    drop(guard);
    let environment_result = wait_exec(app, &probe, client, &reply.task_id, 16 * 1024)?;
    if environment_result.response["state"] != "completed"
        || environment_result.response["remoteExitConfirmed"] != true
    {
        return Err(crate::localization::in_language(
            language,
            "runtime.environmentFailed",
            json!({"detail":environment_result.response["error"]["message"].as_str().map(str::to_owned).unwrap_or_else(||tr("runtime.environmentUnconfirmed","无法确认远端执行环境"))}),
            "环境识别失败：{detail}",
        ));
    }
    let env = commands::object(language, &environment_result.bytes)?;
    let environment = &env["environment"];
    let cli = job.config.cli_path.clone().unwrap_or_else(|| {
        if environment["kind"] == "windows" {
            "docker.exe".into()
        } else {
            "docker".into()
        }
    });
    if let Some(path) = &job.config.cli_path {
        let windows = environment["kind"] == "windows";
        if windows == path.starts_with('/') {
            return Err(tr(
                "runtime.docker.cli.path.is.incompatible.with.the.remote.execution.environment",
                "Docker CLI 路径与远端执行环境不兼容",
            )
            .into());
        }
    }
    let (endpoint, source, version, info) = connection::discover(
        client.locale().language,
        &job.config,
        environment,
        &env["values"],
        |endpoint, args| {
            let prepared = cli::raw(
                client,
                &job.view,
                &job.context,
                environment,
                &cli,
                endpoint,
                args,
                vec![],
                false,
            )
            .map_err(|e| e.message)?;
            checked(
                client,
                execute_prepared(app, &probe, client, prepared, 256 * 1024)?,
            )
        },
    )?;
    let os = EngineOs::parse(version["Server"]["Os"].as_str().unwrap_or(""));
    Ok(Arc::new(Target {
        context: job.context.clone(),
        revision: 0,
        environment: environment.clone(),
        cli,
        endpoint,
        engine_id: info["ID"].as_str().unwrap().into(),
        os,
        source,
    }))
}
fn connection_request(app: &Shared, job: &Job, client: &Client) {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let result = discover_target(app, job, client);
    let mut a = app.lock().unwrap();
    if !a
        .views
        .get(&job.view)
        .is_some_and(|v| v.context == job.context && v.epoch == job.epoch)
    {
        return;
    }
    if a.views[&job.view].cancelled {
        let v = a.views.get_mut(&job.view).unwrap();
        v.busy = false;
        v.connection_test = json!({"state":"failed","config":job.config,"message":tr("runtime.connection.test.cancelled.original.configuration.kept","连接测试已取消，原配置保留")});
        v.changed();
        return;
    }
    let test = job.action.as_str() == "connection.test";
    let result = result.and_then(|target| {
        if !test {
            a.check_connection_change(&job.view)?;
            let target = a.version_target(target)?;
            let server = job.context["serverId"].as_str().unwrap();
            let mut configs = a.configs.clone();
            configs.insert(server.into(), job.config.clone());
            if job.action.as_str() != "connection.identify" {
                connection::save(client.locale().language, &a.directory, &configs)?;
                a.configs = configs;
            }
            a.bindings.retain(|_, t| t.context["serverId"] != server);
            a.bindings.insert(job.context.to_string(), target.clone());
            for v in a
                .views
                .values_mut()
                .filter(|v| v.context["serverId"] == server)
            {
                v.epoch += 1;
                v.refresh = RefreshState::default();
                v.target = if v.context == job.context {
                    Some(target.clone())
                } else {
                    None
                };
                v.endpoint = v
                    .target
                    .as_ref()
                    .map(|t| t.endpoint.uri())
                    .unwrap_or_default();
                v.expected_engine = v
                    .target
                    .as_ref()
                    .map(|t| t.engine_id.clone())
                    .unwrap_or_default();
                v.clear_terminal();
                let visible = v.browser.as_ref().is_some_and(|b| b.visible);
                v.browser = Some(BrowserState::default());
                v.browser.as_mut().unwrap().visible = visible;
                v.navigation = browser::navigation(language, &json!({}), &Value::Null)?;
                v.data = json!({"state":"loading","rows":[]});
                v.busy = false;
                v.changed();
            }
            a.enqueue(&job.view, "refresh")?;
            return Ok(target);
        }
        Ok(target)
    });
    let v = a.views.get_mut(&job.view).unwrap();
    if test || result.is_err() {
        v.busy = false;
    }
    v.connection_test = match result {
        Ok(target) => json!({"state":"succeeded","config":job.config,"target":target.info()}),
        Err(error) => {
            json!({"state":"failed","config":job.config,"message":commands::text(&error,2048)})
        }
    };
    v.changed();
}
fn checked(client: &Client, result: Exec) -> Result<Vec<u8>, String> {
    if let Some(message) = cli::startup_error(client.locale().language, &result.response) {
        return Err(message);
    }
    if result.response["state"] != "completed"
        || result.response["outputLimitExceeded"] == true
        || result.response["remoteExitConfirmed"] != true
        || result.response["exitCode"] != 0
    {
        return Err(crate::localization::t(
            client,
            "runtime.commandFailed",
            json!({"detail":result.response["error"]["message"].as_str().map(str::to_owned).unwrap_or_else(||crate::localization::t(client,"runtime.checkEngine",json!({}),"请检查 Engine 和当前用户的访问能力")),"stderr":commands::text(&String::from_utf8_lossy(&result.stderr),2048)}),
            "命令未成功：{detail} {stderr}",
        ));
    }
    Ok(result.bytes)
}
pub fn log_target(
    app: &Shared,
    client: &Client,
    view: &str,
    expected: &Value,
) -> Result<Value, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let job = {
        let a = app.lock().unwrap();
        let v = a
            .views
            .get(view)
            .ok_or(tr("runtime.log.page.is.closed", "日志页面已关闭"))?;
        if v.context != expected["context"] || v.frozen || v.cancelled {
            return Err(tr(
                "runtime.log.target.context.changed.refresh.and.read.again",
                "日志目标上下文已改变，请刷新后重新读取",
            )
            .into());
        }
        Job {
            epoch: v.epoch,
            resource: None,
            view: view.into(),
            context: v.context.clone(),
            endpoint: v.endpoint.clone(),
            container: v.container.clone(),
            engine: v.expected_engine.clone(),
            action: JobAction::Logs,
            target: v.target.clone(),
            config: a
                .configs
                .get(v.context["serverId"].as_str().unwrap())
                .cloned()
                .unwrap_or_default(),
            deadline: None,
            refresh_generation: None,
        }
    };
    let info: Value = serde_json::from_slice(&checked(
        client,
        execute(
            app,
            &job,
            client,
            &["info", "--format", "{{json .}}"],
            256 * 1024,
        )?,
    )?)
    .map_err(|_| {
        tr(
            "runtime.invalid.engine.identity.output",
            "Engine身份输出无效",
        )
    })?;
    if info["ID"] != job.engine {
        return Err(tr(
            "runtime.docker.engine.changed.reopen.the.container",
            "Docker Engine已改变，请重新打开容器",
        )
        .into());
    }
    let container = inspect(app, &job, client)?;
    if container["Id"] != job.container {
        return Err(tr(
            "runtime.docker.container.identity.changed",
            "Docker容器身份已改变",
        )
        .into());
    }
    let mut target = expected.clone();
    target["engine"]["systemTime"] = info["SystemTime"].clone();
    target["status"] = container["State"]["Status"].clone();
    target["name"] = json!(container["Name"]
        .as_str()
        .unwrap_or("Docker")
        .trim_start_matches('/'));
    target["tty"] = container["Config"]["Tty"].clone();
    target["startedAt"] = container["State"]["StartedAt"].clone();
    target["finishedAt"] = container["State"]["FinishedAt"].clone();
    Ok(target)
}
pub fn bound_target(app: &Shared, view: &str, expected: &Value) -> Result<Snapshot, String> {
    let language = app.lock().unwrap().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let a = app.lock().unwrap();
    let v = a
        .views
        .get(view)
        .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
    let target = v.target.as_ref().ok_or(tr(
        "runtime.detect.the.docker.connection.first",
        "请先识别 Docker 连接",
    ))?;
    if v.context != expected["context"]
        || v.endpoint != expected["endpoint"]
        || json!(target.engine_id) != expected["engine"]["id"]
        || v.data["state"] != "ready"
        || v.frozen
        || v.cancelled
    {
        return Err(tr(
            "runtime.docker.connection.identity.changed.or.state.needs.refresh",
            "Docker 连接身份已改变或状态待刷新",
        )
        .into());
    }
    Ok(target.clone())
}
pub fn open_stream(
    app: &Shared,
    client: &Client,
    view: &str,
    target: &Snapshot,
    prefix: &str,
    prepared: sodeck_plugin_client::program::PreparedProgram,
    budget: usize,
    fixed: bool,
) -> Result<(Value, Option<Value>), String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let dispatch = app
        .lock()
        .unwrap()
        .views
        .get(view)
        .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?
        .stream_dispatch
        .clone();
    let _guard = dispatch.lock().unwrap();
    let mut params = {
        let mut a = app.lock().unwrap();
        let v = a
            .views
            .get_mut(view)
            .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
        if !v
            .target
            .as_ref()
            .is_some_and(|current| current.same(target))
            || v.frozen
            || v.cancelled
        {
            return Err(tr(
                "runtime.stream.request.cancelled.or.target.changed",
                "流式请求已取消或目标改变",
            )
            .into());
        }
        v.sequence_for_stream();
        json!({"viewId":view,"expectedContext":target.context,"sequence":v.command_sequence().to_string(),"operationId":format!("{prefix}-{}-{}",v.epoch,v.command_sequence()),"maxOutputBytes":budget,"retention":if fixed{"fixed"}else{"rolling"}})
    };
    prepared.apply(&mut params)?;
    let request: sodeck_plugin_client::protocol::session::ProcessStart =
        serde_json::from_value(params.clone()).map_err(|_| {
            tr(
                "runtime.invalid.process.launch.parameters",
                "进程启动参数无效",
            )
        })?;
    match client.request(api::call::ProcessStart(request)) {
        Ok(response) => Ok((params, Some(json!(response)))),
        Err(error) if error.data["dispatch"] == "unknown" => Ok((params, None)),
        Err(error) => Err(error.message),
    }
}
fn inspect(app: &Shared, job: &Job, client: &Client) -> Result<Value, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let out = checked(
        client,
        execute(
            app,
            job,
            client,
            &[
                "container",
                "inspect",
                "--format",
                "{{json .}}",
                &job.container,
            ],
            1024 * 1024,
        )?,
    )?;
    let v = commands::object(language, &out)?;
    if v["Id"] != job.container {
        return Err(tr("runtime.container.identity.changed", "容器身份已改变").into());
    }
    Ok(v)
}
fn collaboration_request(app: &Shared, job: &Job, client: &Client) -> Result<Value, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let work = job.action.command().ok_or(tr(
        "runtime.collaboration.task.has.no.payload",
        "协作任务缺少载荷",
    ))?;
    let ticket = if let Some(ticket) = &work.intent.ticket {
        ticket.clone()
    } else {
        if !work.submit {
            return Err(tr("runtime.collaboration.ticket.expired", "协作票据已失效").into());
        }
        let ticket = if work.kind == CommandKind::Tunnel
            && (work.intent.input["revealRule"].is_string()
                || work.intent.input["checkRule"].is_object())
        {
            sodeck_plugin_client::commands::Ticket::new(
                job.context.clone(),
                &job.view,
                work.intent.input["requestId"]
                    .as_str()
                    .ok_or(tr("runtime.missing.request.id", "缺少请求 ID"))?,
                if work.intent.input["checkRule"].is_object() {
                    "network.rule.check.v1"
                } else {
                    "network.rule.reveal.v1"
                },
                if work.intent.input["checkRule"].is_object() {
                    let mut payload = work.intent.input["checkRule"].clone();
                    payload["version"] = json!(1);
                    payload
                } else {
                    json!({"version":1,"ruleId":work.intent.input["revealRule"]})
                },
            )
        } else {
            let info = commands::object(
                language,
                &checked(
                    client,
                    execute(
                        app,
                        job,
                        client,
                        &["info", "--format", "{{json .}}"],
                        256 * 1024,
                    )?,
                )?,
            )?;
            if info["ID"] != job.engine {
                return Err(tr(
                    "runtime.engine.changed.select.the.container.again.in.the.resource.tree",
                    "Engine 已改变，请从资源树重新选择容器",
                )
                .into());
            }
            let container = inspect(app, job, client)?;
            collaboration::prepare(
                client,
                &job.view,
                &job.context,
                job.target.as_ref().ok_or(tr(
                    "runtime.docker.connection.has.not.been.detected",
                    "Docker 连接尚未识别",
                ))?,
                &container,
                work.kind,
                &work.intent.input,
            )?
        };
        let mut a = app.lock().unwrap();
        let v = a
            .views
            .get_mut(&job.view)
            .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
        if v.context != job.context || v.epoch != job.epoch || v.cancelled || v.frozen {
            return Err(tr(
                "runtime.collaboration.request.cancelled.or.connection.changed",
                "协作请求已取消或连接改变",
            )
            .into());
        }
        v.command_mut(work.kind).ticket = Some(ticket.clone());
        ticket
    };
    collaboration::dispatch(client, &ticket, work.submit)
}
fn collect(app: &Shared, job: &Job, client: &Client) -> Result<Value, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let session = serde_json::from_value::<api::ViewContext>(
        json!({"viewId":job.view,"expectedContext":job.context}),
    )
    .map_err(|_| {
        sodeck_plugin_client::RpcError::invalid(tr(
            "runtime.invalid.core.request.parameters",
            "核心请求参数无效",
        ))
    })
    .and_then(|params| client.request(api::call::Target(params)))
    .map_err(|e| e.message)?;
    if session.state != sodeck_plugin_client::protocol::replies::ConnectionState::Connected
        || json!(session.context) != job.context
    {
        return Err(tr(
            "runtime.server.disconnected.or.its.generation.changed.reconnect.and.refresh",
            "服务器连接已断开或代次改变，请重新连接并刷新",
        )
        .into());
    }
    let version = commands::object(
        language,
        &checked(
            client,
            execute(
                app,
                job,
                client,
                &["version", "--format", "{{json .}}"],
                256 * 1024,
            )?,
        )?,
    )?;
    let info = commands::object(
        language,
        &checked(
            client,
            execute(
                app,
                job,
                client,
                &["info", "--format", "{{json .}}"],
                256 * 1024,
            )?,
        )?,
    )?;
    let engine_id = info["ID"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
        .ok_or(tr("runtime.engine.id.unavailable", "Engine ID 不可用"))?;
    if job
        .target
        .as_ref()
        .is_some_and(|t| t.os != EngineOs::parse(version["Server"]["Os"].as_str().unwrap_or("")))
    {
        return Err(tr(
            "runtime.engine.system.changed.detect.the.connection.again",
            "Engine 系统已改变，请重新识别连接",
        )
        .into());
    }
    if !job.engine.is_empty() && job.engine != engine_id {
        return Err(tr(
            "runtime.engine.changed.the.original.container.page.expired.reopen.it.from.the.list",
            "Engine 已改变，原容器页面失效，请从列表重新打开",
        )
        .into());
    }
    let engine = json!({"id":engine_id,"name":commands::text(info["Name"].as_str().unwrap_or("Docker"),256),"version":commands::text(version["Server"]["Version"].as_str().unwrap_or(""),64),
        "os":version["Server"]["Os"],"clientOs":version["Client"]["Os"],"clientVersion":version["Client"]["Version"],"defaultShell":job.target.as_ref().and_then(|t|t.os.shell()),"arch":commands::text(version["Server"]["Arch"].as_str().unwrap_or(""),64),"containers":info["Containers"].as_u64(),"images":info["Images"].as_u64(),"systemTime":commands::text(info["SystemTime"].as_str().unwrap_or(""),128),"dockerRootDir":resources::root(&info["DockerRootDir"])});
    let kind = app
        .lock()
        .unwrap()
        .views
        .get(&job.view)
        .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?
        .kind
        .clone();
    if kind == "browser" && job.container.is_empty() {
        return Ok(
            json!({"engine":engine,"rows":[],"partial":false,"observedAt":now(),"state":"ready","error":null}),
        );
    }
    let container = inspect(app, job, client)?;
    let name = commands::text(
        container["Name"]
            .as_str()
            .unwrap_or("Docker")
            .trim_start_matches('/'),
        256,
    );
    let mut data = json!({"engine":engine,"name":name,"status":container["State"]["Status"],"health":container["State"]["Health"]["Status"],
        "observedAt":now(),"state":"ready","error":null,"partial":false});
    if kind == "logs" {
        data["tty"] = container["Config"]["Tty"].clone();
        data["startedAt"] = container["State"]["StartedAt"].clone();
        data["finishedAt"] = container["State"]["FinishedAt"].clone();
    } else if job.action.as_str() == "stats" {
        if container["State"]["Running"] != true {
            data["stats"] =
                json!({"unavailable":tr("runtime.container.is.not.running","容器未运行")});
        } else {
            let result = checked(
                client,
                execute(
                    app,
                    job,
                    client,
                    &[
                        "container",
                        "stats",
                        "--no-stream",
                        "--no-trunc",
                        "--format",
                        "{{json .}}",
                        &job.container,
                    ],
                    256 * 1024,
                )?,
            )?;
            let sample = commands::object(language, &result)?;
            let mut stats = json!({"observedAt":now()});
            for field in ["CPUPerc", "MemUsage", "MemPerc", "NetIO", "BlockIO", "PIDs"] {
                stats[field] = json!(commands::text(sample[field].as_str().unwrap_or("—"), 128));
            }
            data["stats"] = stats;
        }
    } else if job.action.as_str() != "refresh" {
        data["stats"] = json!({"unavailable":tr("runtime.read.the.resource.snapshot.again.after.the.container.action","容器操作后，请重新读取资源快照")});
        if job
            .target
            .as_ref()
            .is_some_and(|t| t.os == EngineOs::Windows)
            && matches!(job.action.as_str(), "pause" | "unpause")
        {
            return Err(tr(
                "runtime.windows.engine.does.not.support.pausing.or.resuming.containers",
                "Windows Engine 不支持暂停与恢复容器",
            )
            .into());
        }
        let args = commands::action(client.locale().language, job.action.as_str(), &container)?;
        if let Some(args) = args {
            {
                let mut a = app.lock().unwrap();
                if let Some(v) = a.views.get_mut(&job.view) {
                    v.data["operation"]["state"] = json!("running");
                    v.data["operation"]["message"] = json!(tr(
                        "runtime.waiting.for.the.docker.command.result",
                        "等待 Docker 命令结果"
                    ));
                    v.changed();
                }
            }
            let r = execute(
                app,
                job,
                client,
                &args.iter().map(String::as_str).collect::<Vec<_>>(),
                256 * 1024,
            )?;
            let (state, message) = cli::outcome(client.locale().language, &r.response, &r.stderr);
            let success = state == "succeeded";
            data["operation"] =
                json!({"action":job.action,"state":state,"message":message,"finishedAt":now()});
            if success {
                match inspect(app, job, client) {
                    Ok(after) => {
                        data["status"] = after["State"]["Status"].clone();
                        data["health"] = after["State"]["Health"]["Status"].clone();
                        data["operation"]["message"] = json!(tr(
                            "runtime.command.succeeded.current.observed.state.refreshed",
                            "命令成功；已刷新当前观测状态"
                        ));
                    }
                    Err(_) if job.action.as_str() == "remove" => {
                        data["state"] = json!("gone");
                        data["operation"]["message"] = json!(tr(
                            "runtime.delete.command.succeeded.original.container.page.kept",
                            "删除命令成功；原容器页面保留"
                        ));
                    }
                    Err(error) => {
                        data["operation"]["message"] = json!(crate::localization::in_language(
                            language,
                            "runtime.verificationIncomplete",
                            json!({"detail":error}),
                            "命令成功；状态验证未完成：{detail}"
                        ));
                    }
                }
            }
        } else {
            data["operation"] = json!({"action":job.action,"state":"skipped","message":tr("runtime.already.in.the.target.state.no.repeated.action.needed","已经处于目标状态，无需重复操作")});
        }
    }
    Ok(data)
}
fn read(
    app: &Shared,
    job: &Job,
    client: &Client,
    args: &[&str],
    budget: usize,
) -> Result<Vec<u8>, String> {
    checked(client, execute(app, job, client, args, budget)?)
}
fn engine_check(app: &Shared, job: &Job, client: &Client) -> Result<(), String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let info = commands::object(
        language,
        &read(
            app,
            job,
            client,
            &["info", "--format", "{{json .}}"],
            256 * 1024,
        )?,
    )?;
    if info["ID"] != job.engine {
        return Err(tr(
            "runtime.docker.engine.changed.refresh.the.connection",
            "Docker Engine 已改变，请刷新连接",
        )
        .into());
    }
    Ok(())
}
fn enumerated(
    app: &Shared,
    job: &Job,
    client: &Client,
    kind: Kind,
) -> Result<(Vec<String>, bool), String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let out = read(app, job, client, &kind.list(), 256 * 1024)?;
    let ids = std::str::from_utf8(&out)
        .map_err(|_| tr("runtime.invalid.resource.id.format", "资源 ID 格式无效"))?
        .lines()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>();
    for id in &ids {
        kind.validate(language, id)?;
    }
    let partial = ids.len() > 1000;
    Ok((ids.iter().take(1000).cloned().collect(), partial))
}
fn batch(
    app: &Shared,
    job: &Job,
    client: &Client,
    kind: Kind,
    format: &str,
    ids: &[String],
    offset: usize,
) -> Result<(Vec<Value>, usize), String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let mut end = (offset + 16).min(ids.len());
    loop {
        let mut args = vec![kind.name(), "inspect", "--format", format];
        args.extend(ids[offset..end].iter().map(String::as_str));
        let prepared = cli::prepare(
            client,
            &job.view,
            job.target.as_ref().ok_or(tr(
                "runtime.docker.connection.has.not.been.detected",
                "Docker 连接尚未识别",
            ))?,
            &args,
            None,
            false,
        );
        match prepared {
            Ok(prepared) => {
                let out = checked(
                    client,
                    execute_prepared(app, job, client, prepared, 1024 * 1024)?,
                )?;
                let rows = commands::lines(language, &out)?;
                let seen = rows
                    .iter()
                    .filter_map(|r| r["id"].as_str())
                    .collect::<std::collections::BTreeSet<_>>();
                if seen.len() != end - offset
                    || ids[offset..end]
                        .iter()
                        .any(|id| !seen.contains(id.as_str()))
                {
                    return Err(tr("runtime.batch.summary.is.missing.or.identities.differ.reading.is.incomplete","批量摘要缺失或身份不符，读取不完整").into());
                }
                return Ok((rows, end));
            }
            Err(error) if error.data["code"] == "commandTooLong" => {
                if end <= offset + 1 {
                    return Err(error.message);
                }
            }
            Err(error) => return Err(error.message),
        }
        end -= 1;
    }
}
fn browser_read(app: &Shared, job: &Job, client: &Client) -> Result<Option<Work>, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let work = job
        .action
        .browser()
        .ok_or(tr("runtime.missing.tree.read.task", "缺少树读取任务"))?;
    let owned = || {
        app.lock().unwrap().views.get(&job.view).is_some_and(|v| {
            v.epoch == job.epoch
                && v.context == job.context
                && v.endpoint == job.endpoint
                && v.browser.as_ref().is_some_and(|b| b.owns(work))
        })
    };
    if !owned() {
        return Ok(None);
    }
    match work {
        Work::Index {
            kind,
            generation,
            ids,
            offset,
        } => {
            if ids.is_none() {
                engine_check(app, job, client)?;
                let (ids, partial) = enumerated(app, job, client, *kind)?;
                let mut a = app.lock().unwrap();
                let v = a
                    .views
                    .get_mut(&job.view)
                    .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
                if v.epoch != job.epoch || v.context != job.context || v.endpoint != job.endpoint {
                    return Ok(None);
                }
                let b = v.browser.as_mut().unwrap();
                if !b.owns(work) {
                    return Ok(None);
                }
                b.indexes.get_mut(kind).unwrap().staged_partial = partial;
                return Ok(Some(Work::Index {
                    kind: *kind,
                    generation: *generation,
                    ids: Some(ids),
                    offset: 0,
                }));
            }
            let ids = ids.as_ref().unwrap();
            let (rows, end) = if *offset < ids.len() {
                batch(app, job, client, *kind, kind.summary(), ids, *offset)?
            } else {
                (vec![], *offset)
            };
            let rows = rows
                .into_iter()
                .map(|r| resources::normalize(language, *kind, r))
                .collect::<Result<Vec<_>, _>>()?;
            let complete = end >= ids.len();
            if complete {
                engine_check(app, job, client)?;
            }
            let mut a = app.lock().unwrap();
            let used = a.views.values().map(View::cache_bytes).sum::<usize>();
            if used + browser::bytes(&json!(rows)) + 1024 * 1024 > 16 * 1024 * 1024 {
                return Err(tr(
                    "runtime.docker.total.cache.reached.16.mib.close.other.pages",
                    "Docker 总缓存达到 16 MiB 上限，请关闭其它页面",
                )
                .into());
            }
            let v = a
                .views
                .get_mut(&job.view)
                .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
            if v.epoch != job.epoch || v.context != job.context || v.endpoint != job.endpoint {
                return Ok(None);
            }
            let b = v.browser.as_mut().unwrap();
            if !b.owns(work) {
                return Ok(None);
            }
            let index = b.indexes.get_mut(kind).unwrap();
            let mut cap = false;
            for row in rows {
                if browser::bytes(&json!(index.staged)) + browser::bytes(&row)
                    > browser::INDEX_LIMIT
                {
                    cap = true;
                    index.staged_partial = true;
                    break;
                }
                index.staged.push(row);
            }
            if complete || cap {
                b.commit_index(*kind, now());
            } else {
                return Ok(Some(Work::Index {
                    kind: *kind,
                    generation: *generation,
                    ids: Some(ids.clone()),
                    offset: end,
                }));
            }
            Ok(None)
        }
        Work::Object {
            resource,
            generation,
            ids,
            offset,
        } => {
            if ids.is_none() {
                engine_check(app, job, client)?;
                let format = if resource.kind == Kind::Container {
                    crate::object::CONTAINER
                } else {
                    "{{json .}}"
                };
                let current = commands::object(
                    language,
                    &read(
                        app,
                        job,
                        client,
                        &[
                            resource.kind.name(),
                            "inspect",
                            "--format",
                            format,
                            &resource.id,
                        ],
                        256 * 1024,
                    )?,
                )?;
                if current[if resource.kind == Kind::Volume {
                    "Name"
                } else {
                    "Id"
                }] != resource.id
                {
                    return Err(tr(
                        "runtime.related.object.identity.changed",
                        "关系对象身份已改变",
                    )
                    .into());
                }
                let direct = [Kind::Container, Kind::Network].contains(&resource.kind);
                let (scan, partial) = if direct {
                    (vec![], false)
                } else {
                    enumerated(app, job, client, Kind::Container)?
                };
                let mut a = app.lock().unwrap();
                let used = a.views.values().map(View::cache_bytes).sum::<usize>();
                if used + browser::bytes(&current) + 1024 * 1024 > 16 * 1024 * 1024 {
                    return Err(tr(
                        "runtime.docker.total.cache.limit.reached",
                        "Docker 总缓存已达上限",
                    )
                    .into());
                }
                let v = a
                    .views
                    .get_mut(&job.view)
                    .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
                if v.epoch != job.epoch || v.context != job.context || v.endpoint != job.endpoint {
                    return Ok(None);
                }
                let b = v.browser.as_mut().unwrap();
                if !b.owns(work) {
                    return Ok(None);
                }
                let stats_bytes = browser::bytes(&b.objects[&resource.key()].stats);
                let r = b
                    .objects
                    .get_mut(&resource.key())
                    .unwrap()
                    .pending
                    .as_mut()
                    .unwrap();
                r.observation = if resource.kind == Kind::Volume {
                    resources::volume_observation(&current)
                } else {
                    json!({"id":resource.id})
                };
                r.info = Some(ObjectInfo::read(language, resource.kind, &current));
                r.complete = !partial;
                if direct {
                    r.items = resources::relation(language, resource.kind, &current)
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    if stats_bytes + browser::bytes(&json!([r.items, r.observation, r.info]))
                        > browser::RELATION_LIMIT
                    {
                        return Err(tr(
                            "runtime.object.relationships.exceed.256.kib.references.are.incomplete",
                            "此对象关系超过 256 KiB，引用不完整",
                        )
                        .into());
                    }
                    b.trim_objects(language, &resource.key())?;
                    b.commit_object(resource, now());
                    return Ok(None);
                }
                return Ok(Some(Work::Object {
                    resource: resource.clone(),
                    generation: *generation,
                    ids: Some(scan),
                    offset: 0,
                }));
            }
            let ids = ids.as_ref().unwrap();
            let (rows, end) = if *offset < ids.len() {
                batch(
                    app,
                    job,
                    client,
                    Kind::Container,
                    resources::MOUNTS,
                    ids,
                    *offset,
                )?
            } else {
                (vec![], *offset)
            };
            let refs = references(resource, &rows);
            if end >= ids.len() {
                engine_check(app, job, client)?;
            }
            let mut a = app.lock().unwrap();
            let used = a.views.values().map(View::cache_bytes).sum::<usize>();
            if used + browser::bytes(&json!(refs)) + 1024 * 1024 > 16 * 1024 * 1024 {
                return Err(tr(
                    "runtime.docker.total.cache.limit.reached",
                    "Docker 总缓存已达上限",
                )
                .into());
            }
            let v = a
                .views
                .get_mut(&job.view)
                .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
            if v.epoch != job.epoch || v.context != job.context || v.endpoint != job.endpoint {
                return Ok(None);
            }
            let b = v.browser.as_mut().unwrap();
            if !b.owns(work) {
                return Ok(None);
            }
            let stats_bytes = browser::bytes(&b.objects[&resource.key()].stats);
            let r = b
                .objects
                .get_mut(&resource.key())
                .unwrap()
                .pending
                .as_mut()
                .unwrap();
            r.items.extend(refs);
            if stats_bytes + browser::bytes(&json!([r.items, r.observation, r.info]))
                > browser::RELATION_LIMIT
            {
                return Err(tr(
                    "runtime.object.relationships.exceed.256.kib.references.are.incomplete",
                    "此对象关系超过 256 KiB，引用不完整",
                )
                .into());
            }
            b.trim_objects(language, &resource.key())?;
            if end >= ids.len() {
                b.commit_object(resource, now());
                Ok(None)
            } else {
                Ok(Some(Work::Object {
                    resource: resource.clone(),
                    generation: *generation,
                    ids: Some(ids.clone()),
                    offset: end,
                }))
            }
        }
    }
}
fn references(resource: &ResourceRef, rows: &[Value]) -> Vec<Value> {
    rows.iter().filter(|row|if resource.kind==Kind::Image {row["imageId"]==resource.id}else{row["mounts"].as_array().is_some_and(|m|m.iter().any(|m|m["Type"]=="volume" && m["Name"]==resource.id))}).map(|row|json!({"label":commands::text(row["name"].as_str().unwrap_or("Docker").trim_start_matches('/'),256),"resource":{"kind":"container","id":row["id"]}})).collect()
}
enum DeleteResult {
    More(DeleteScan),
    Done(Value),
}
fn resource_remove(app: &Shared, job: &Job, client: &Client) -> Result<DeleteResult, String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let resource = job
        .resource
        .as_ref()
        .ok_or(tr("runtime.missing.resource.identity", "资源身份缺失"))?;
    let inspect_resource = || {
        commands::object(
            language,
            &read(
                app,
                job,
                client,
                &[
                    resource.kind.name(),
                    "inspect",
                    "--format",
                    "{{json .}}",
                    &resource.id,
                ],
                256 * 1024,
            )?,
        )
    };
    let (observation, previous) = match &job.action {
        JobAction::ResourceRemove { observation, scan } => (observation, scan),
        _ => return Err(tr("runtime.missing.deletion.task", "缺少删除任务").into()),
    };
    let mut scan = if let Some(scan) = previous {
        scan.clone()
    } else {
        engine_check(app, job, client)?;
        let current = inspect_resource()?;
        let (ids, partial) = if resource.kind == Kind::Network {
            (vec![], false)
        } else {
            enumerated(app, job, client, Kind::Container)?
        };
        if partial {
            return Err(tr(
                "runtime.more.than.1000.containers.reference.checks.are.incomplete.cannot.delete",
                "容器集合超过 1000 个，引用检查不完整，不能删除",
            )
            .into());
        }
        DeleteScan {
            current,
            ids,
            offset: 0,
            refs: vec![],
        }
    };
    if scan.offset < scan.ids.len() {
        let (rows, end) = batch(
            app,
            job,
            client,
            Kind::Container,
            resources::MOUNTS,
            &scan.ids,
            scan.offset,
        )?;
        scan.refs.extend(references(resource, &rows));
        scan.offset = end;
        if !scan.refs.is_empty() {
            return Err(crate::localization::in_language(
                language,
                "resources.referencesRemain",
                json!({"count":scan.refs.len()}),
                "仍被 {count} 个容器引用，不能删除",
            ));
        }
        return Ok(DeleteResult::More(scan));
    }
    engine_check(app, job, client)?;
    let current = inspect_resource()?;
    if resource.kind == Kind::Volume
        && resources::volume_observation(&current) != resources::volume_observation(&scan.current)
    {
        return Err(tr(
            "runtime.volume.identity.changed.during.checks.confirm.again",
            "检查期间卷身份改变，请重新确认",
        )
        .into());
    }
    let refs = if resource.kind == Kind::Network {
        resources::relation(language, Kind::Network, &current)
            .as_array()
            .cloned()
            .unwrap_or_default()
    } else {
        scan.refs
    };
    let args = resources::verify_delete(language, resource, &current, observation, &refs, true)?;
    {
        let mut a = app.lock().unwrap();
        let v = a
            .views
            .get_mut(&job.view)
            .ok_or(tr("runtime.page.is.closed", "页面已关闭"))?;
        v.data["operation"]["state"] = json!("running");
        v.data["operation"]["message"] = json!(tr(
            "runtime.waiting.for.the.docker.deletion.result",
            "等待 Docker 删除结果"
        ));
        v.changed();
    }
    let output = execute(
        app,
        job,
        client,
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
        256 * 1024,
    )?;
    let (state, message) = cli::outcome(client.locale().language, &output.response, &output.stderr);
    Ok(DeleteResult::Done(
        json!({"state":"ready","operation":{"action":"resource.remove","resource":resource,"state":state,"message":message,"finishedAt":now()}}),
    ))
}
fn publish_directory(app: &Shared, job: &Job, client: &Client, work: &Value) -> Result<(), String> {
    let language = client.locale().language;
    let tr = |key: &str, fallback: &str| {
        crate::localization::in_language(language, key, json!({}), fallback)
    };

    let location = &work["location"];
    let owned = || {
        app.lock().unwrap().views.get(&job.view).is_some_and(|v| {
            !v.frozen
                && v.epoch == job.epoch
                && v.context == job.context
                && v.endpoint == job.endpoint
                && v.expected_engine == job.engine
                && v.data["directoryPublication"]["publicationId"] == location["publicationId"]
                && v.browser.as_ref().is_some_and(|b| {
                    b.indexes[&Kind::Container].revision.to_string() == work["indexRevision"]
                        && b.indexes[&Kind::Container].usable()
                        && !b.indexes[&Kind::Container].partial
                })
        })
    };
    let mut baseline = None;
    for attempt in 0..3 {
        if !owned() {
            return Err(tr("runtime.directory.publication.cancelled", "目录发布已取消").into());
        }
        let result = (|| -> Result<(), String> {
            let r = sodeck_plugin_client::shared_state::request(
                client,
                &job.view,
                &job.context,
                "get",
                json!({"topic":"workspace.location.v1","key":"current"}),
            )
            .map_err(|e| e.message)?;
            if !owned() {
                return Err(tr("runtime.directory.publication.cancelled", "目录发布已取消").into());
            }
            let record = &r["record"];
            if record["value"] == *location {
                return Ok(());
            }
            if record["value"]["publicationId"] == location["publicationId"] {
                return Err(tr(
                    "runtime.contents.differ.for.the.same.directory.publication.id",
                    "相同目录发布编号的内容不同",
                )
                .into());
            }
            if baseline.as_ref().is_some_and(|b| *b != record["revision"]) {
                return Err(tr(
                    "runtime.directory.publication.superseded.by.a.newer.location",
                    "目录发布已被较新位置替代",
                )
                .into());
            }
            baseline = Some(record["revision"].clone());
            sodeck_plugin_client::shared_state::request(client,&job.view,&job.context,"put",json!({"topic":"workspace.location.v1","key":"current","expectedRevision":record["revision"],"value":location})).map_err(|e|e.message)?;
            Ok(())
        })();
        if result.is_ok() || attempt == 2 {
            return result;
        }
    }
    unreachable!()
}
impl App {
    fn failed_discovery(&mut self, job: &Job, reason: &str) {
        let Some(v) = self
            .views
            .get_mut(&job.view)
            .filter(|v| v.context == job.context && v.epoch == job.epoch && v.owns_read(job))
        else {
            return;
        };
        v.finish_job(job);
        let error = commands::text(reason, 2048);
        v.data["state"] = json!("stale");
        v.data["error"] = json!(error);
        if job.refresh_generation.is_some() {
            v.refresh.engine_finished(Some(error));
            v.refresh.settle(now());
        }
        v.due = Instant::now() + Duration::from_secs(self.refresh_seconds);
        v.changed();
    }

    fn next_job(&mut self, now: Instant, streak: &mut u8) -> (Option<Job>, Option<Instant>) {
        // Reclaim invalidated work before testing queue capacity. Otherwise
        // the last expired job can suppress a deadline and leave us asleep.
        self.jobs.retain(|job| {
            self.views.get(&job.view).is_some_and(|v| {
                v.epoch == job.epoch && v.context == job.context && v.owns_read(job)
            })
        });
        let mut deadline = None;
        let mut due = Vec::new();
        for (id, v) in &self.views {
            if v.busy || v.frozen {
                continue;
            }
            let (at, action) = if v.terminal.pending() {
                (v.receipt_due, "terminalStatus")
            } else if v.tunnel.pending() {
                (v.receipt_due, "tunnelStatus")
            } else if !v.paused
                && !v.refresh.active()
                && v.browser
                    .as_ref()
                    .is_some_and(|b| b.visible && !b.indexes.values().any(|i| i.phase == "loading"))
            {
                (v.due, "refresh")
            } else {
                continue;
            };
            if at <= now {
                due.push((id.clone(), action));
            } else {
                deadline = Some(deadline.map_or(at, |d: Instant| d.min(at)));
            }
        }
        for (id, action) in due {
            if self.enqueue(&id, action).is_err() && self.jobs.len() < 15 {
                // A malformed receipt cannot turn an elapsed deadline into a busy loop.
                self.views.get_mut(&id).unwrap().receipt_due = now + Duration::from_secs(1);
                deadline = Some(deadline.map_or(now + Duration::from_secs(1), |d| {
                    d.min(now + Duration::from_secs(1))
                }));
            }
        }
        let foreground = |j: &Job| j.action.browser().is_none() && j.refresh_generation.is_none();
        let index = (*streak < 3)
            .then(|| self.jobs.iter().position(foreground))
            .flatten()
            .or_else(|| {
                self.jobs
                    .iter()
                    .position(|job| foreground(job) || !self.views[&job.view].busy)
            });
        let job = index.and_then(|i| self.jobs.remove(i));
        if let Some(job) = &job {
            *streak = if foreground(job) {
                streak.saturating_add(1).min(3)
            } else {
                0
            };
        }
        (job, deadline)
    }
}

// Only the worker publishes asynchronous transitions. The host already
// receives busy in UI replies. Never replace its localized title here.
fn publish_busy(app: &Shared, client: &Client) {
    let changes = {
        let mut a = app.lock().unwrap();
        a.views
            .iter_mut()
            .filter_map(|(id, v)| {
                if v.reported_busy == v.busy {
                    return None;
                }
                v.reported_busy = v.busy;
                Some((id.clone(), v.context.clone(), v.busy))
            })
            .collect::<Vec<_>>()
    };
    for (view_id, context, busy) in changes {
        for attempt in 0..=2 {
            if client.is_closed()
                || !app
                    .lock()
                    .unwrap()
                    .views
                    .get(&view_id)
                    .is_some_and(|v| v.context == context && v.busy == busy)
            {
                break;
            }
            let request = api::UpdateView {
                view_id: view_id.clone(),
                metadata: api::ViewMetadata {
                    busy: Some(busy),
                    ..Default::default()
                },
            };
            match client.request(api::call::UpdateView(request)) {
                Ok(_) => break,
                Err(e) if attempt == 2 => {
                    let _ = client.request(api::call::Log(api::Log {
                        level: "warn".into(),
                        message: e.message,
                        fields: Some(json!({"viewId":view_id,"method":"ui.updateView"})),
                    }));
                }
                Err(_) => {}
            }
        }
    }
}

pub fn start(app: Shared, client: Client) -> std::thread::JoinHandle<()> {
    let (wake, rx) = mpsc::sync_channel(1);
    app.lock().unwrap().wake = Some(wake.clone());
    std::thread::spawn(move || {
        let _stop = client.on_close(move || {
            let _ = wake.try_send(());
        });
        let mut foreground_streak = 0u8;
        while !client.is_closed() {
            publish_busy(&app, &client);
            let language = client.locale().language;
            let tr = |key: &str, fallback: &str| {
                crate::localization::in_language(language, key, json!({}), fallback)
            };
            let (job, due) = {
                let mut a = app.lock().unwrap();
                a.language = language;
                a.next_job(Instant::now(), &mut foreground_streak)
            };
            if let Some(mut job) = job {
                if !app.lock().unwrap().views.get(&job.view).is_some_and(|v| {
                    v.epoch == job.epoch && v.context == job.context && v.owns_read(&job)
                }) {
                    continue;
                }
                if let JobAction::Directory(work) = &job.action {
                    let location = &work["location"];
                    let result = publish_directory(&app, &job, &client, work);
                    let mut a = app.lock().unwrap();
                    if let Some(v) = a.views.get_mut(&job.view).filter(|v| {
                        v.epoch == job.epoch
                            && v.context == job.context
                            && v.data["directoryPublication"]["publicationId"]
                                == location["publicationId"]
                    }) {
                        v.data["directoryPublication"]["state"] = json!(if result.is_ok() {
                            "succeeded"
                        } else {
                            "failed"
                        });
                        v.data["directoryPublication"]["message"] =
                            json!(result.err().unwrap_or_else(|| tr(
                                "runtime.directory.location.published",
                                "已发布目录位置"
                            )
                            .into()));
                        v.changed();
                    }
                    continue;
                }
                if job.action.as_str().starts_with("connection.")
                    || job.action.as_str() == "setEndpoint"
                {
                    connection_request(&app, &job, &client);
                    continue;
                }
                if job.target.is_none()
                    && !job
                        .action
                        .command()
                        .is_some_and(|w| w.intent.input["revealRule"].is_string())
                {
                    match discover_target(&app, &job, &client) {
                        Ok(target) => {
                            let mut a = app.lock().unwrap();
                            let target = match a.version_target(target) {
                                Ok(target) => target,
                                Err(error) => {
                                    a.failed_discovery(&job, &error);
                                    continue;
                                }
                            };
                            let valid = a.views.get(&job.view).is_some_and(|v| {
                                v.context == job.context && v.epoch == job.epoch && !v.cancelled
                            });
                            if !valid {
                                continue;
                            }
                            if (!job.engine.is_empty() && job.engine != target.engine_id)
                                || (!job.endpoint.is_empty()
                                    && job.endpoint != target.endpoint.uri())
                            {
                                a.failed_discovery(&job, &tr("runtime.original.resource.connection.changed.reopen.it.from.the.resource.tree","原资源连接身份已改变，请从资源树重新打开"));
                                continue;
                            }
                            a.bindings.insert(job.context.to_string(), target.clone());
                            for v in a.views.values_mut().filter(|v| {
                                v.context == job.context
                                    && v.target.is_none()
                                    && (v.expected_engine.is_empty()
                                        || v.expected_engine == target.engine_id)
                            }) {
                                v.target = Some(target.clone());
                                v.endpoint = target.endpoint.uri();
                                v.expected_engine = target.engine_id.clone();
                                v.changed();
                            }
                            job.endpoint = target.endpoint.uri();
                            job.engine = target.engine_id.clone();
                            job.target = Some(target);
                        }
                        Err(error) => {
                            app.lock().unwrap().failed_discovery(&job, &error);
                            continue;
                        }
                    }
                }
                if let Some(work) = job.action.browser() {
                    let result = browser_read(&app, &job, &client);
                    let read_error = result.as_ref().err().cloned();
                    let mut a = app.lock().unwrap();
                    let owns = a.views.get(&job.view).is_some_and(|v| {
                        v.context == job.context
                            && v.epoch == job.epoch
                            && v.browser.as_ref().is_some_and(|b| b.current(work))
                    });
                    if owns {
                        match result {
                            Ok(Some(next)) => {
                                if let Err(error) = a.enqueue_browser(&job.view, next.clone()) {
                                    let v = a.views.get_mut(&job.view).unwrap();
                                    v.browser.as_mut().unwrap().fail(&next, error);
                                    v.changed();
                                }
                            }
                            Err(error) => {
                                let v = a.views.get_mut(&job.view).unwrap();
                                v.browser.as_mut().unwrap().fail(work, error);
                                v.changed();
                            }
                            _ => {}
                        }
                        a.repage(&job.view);
                    }
                    let interval = a.refresh_seconds;
                    if let Some(v) = a
                        .views
                        .get_mut(&job.view)
                        .filter(|v| v.context == job.context && v.epoch == job.epoch)
                    {
                        if !v.browser.as_ref().unwrap().owns(work) {
                            v.refresh.finish(work, read_error);
                            v.refresh.settle(now());
                            v.progress(if v.refresh.active() {
                                Duration::from_millis(150)
                            } else {
                                Duration::ZERO
                            });
                        }
                        if v.browser
                            .as_ref()
                            .is_some_and(|b| !b.indexes.values().any(|i| i.phase == "loading"))
                        {
                            v.due = Instant::now() + Duration::from_secs(interval);
                        }
                    }
                    continue;
                }
                if let Some(work) = job.action.command() {
                    let result = collaboration_request(&app, &job, &client);
                    let mut a = app.lock().unwrap();
                    if let Some(v) = a.views.get_mut(&job.view).filter(|v| {
                        v.context == job.context
                            && v.epoch == job.epoch
                            && v.endpoint == job.endpoint
                            && v.owns_read(&job)
                    }) {
                        v.finish_job(&job);
                        v.receipt_due = Instant::now() + Duration::from_secs(1);
                        v.changed();
                        let intent = v.command_mut(work.kind);
                        let mut receipt = result.unwrap_or_else(
                            |message| json!({"status":"failed","error":{"message":message}}),
                        );
                        receipt["containerId"] = intent.input["id"].clone();
                        receipt["groupKey"] = intent.input["groupKey"].clone();
                        receipt["name"] = intent.receipt["name"].clone();
                        intent.receipt = receipt;
                        if !intent.unresolved() {
                            intent.ticket = None;
                        }
                        let receipt = intent.receipt.clone();
                        let request = intent.input["requestId"].clone();
                        let outcome = receipt["result"]["outcome"].as_str();
                        let state = match receipt["status"].as_str() {
                            Some("completed")
                                if matches!(
                                    outcome,
                                    Some("selectionRequired" | "savedNotStarted")
                                ) =>
                            {
                                "skipped"
                            }
                            Some("completed") => "succeeded",
                            Some("failed" | "invalidated") => "failed",
                            Some("unknown") => "unknown",
                            _ => "checking",
                        };
                        let message = match outcome {
                            Some("selectionRequired") => tr("runtime.multiple.rules.match.select.an.existing.tunnel.under.ports","存在多条匹配规则，请在端口中选择已有隧道"),
                            Some("savedNotStarted") => tr("runtime.rule.saved.but.not.started.check.it.in.network.tunnels","规则已保存，尚未启动；请在网络隧道中检查"),
                            _ => receipt["error"]["message"]
                                .as_str()
                                .or(receipt["message"].as_str())
                                .map(str::to_owned)
                                .unwrap_or_else(||if work.kind == CommandKind::Tunnel {
                                    tr("runtime.request.result.updated.see.ports.for.actual.listener.and.tcp.status","办理结果已更新；实际监听及 TCP 状态见端口")
                                } else {
                                    tr("runtime.terminal.page.request.result.updated","终端页面办理结果已更新")
                                }),
                        };
                        let task = json!({"action":if work.kind==CommandKind::Tunnel{"tunnel"}else{"terminal"},"requestId":request,"containerId":receipt["containerId"],"name":receipt["name"],"state":state,"message":message,"result":receipt["result"]});
                        if let Some(old) = v.tasks.iter_mut().find(|t| t["requestId"] == request) {
                            *old = task;
                        } else {
                            v.tasks.push_front(task);
                            if v.tasks.len() > 64 {
                                v.tasks.pop_back();
                            }
                        }
                    }
                    continue;
                }
                let mut result = if job.action.as_str() == "resource.remove" {
                    match resource_remove(&app, &job, &client) {
                        Ok(DeleteResult::More(scan)) => {
                            let mut next = job.clone();
                            if let JobAction::ResourceRemove {
                                scan: next_scan, ..
                            } = &mut next.action
                            {
                                *next_scan = Some(scan);
                            }
                            app.lock().unwrap().jobs.push_back(next);
                            continue;
                        }
                        Ok(DeleteResult::Done(data)) => Ok(data),
                        Err(e) => Err(e),
                    }
                } else {
                    collect(&app, &job, &client)
                };
                if let Ok(data) = &mut result {
                    if !data["operation"].is_null() && !job.container.is_empty() {
                        data["operation"]["containerId"] = json!(job.container);
                        data["operation"]["name"] = if data["name"].is_null() {
                            app.lock()
                                .unwrap()
                                .views
                                .get(&job.view)
                                .map(|v| v.data["operation"]["name"].clone())
                                .unwrap_or(Value::Null)
                        } else {
                            data["name"].clone()
                        };
                    }
                    let mut a = app.lock().unwrap();
                    if let Some(v) = a.views.get_mut(&job.view).filter(|v| {
                        v.epoch == job.epoch
                            && v.context == job.context
                            && v.endpoint == job.endpoint
                            && v.kind == "browser"
                            && (!job.container.is_empty() || job.resource.is_some())
                    }) {
                        if job.action.as_str() == "stats" {
                            if let Some(b) = v.browser.as_mut() {
                                b.set_stats(
                                    &ResourceRef {
                                        kind: Kind::Container,
                                        id: job.container.clone(),
                                    },
                                    data["stats"].clone(),
                                );
                            }
                        }
                        let mut rows = v.container_rows().to_vec();
                        if data["state"] == "gone" {
                            rows.retain(|row| row["id"] != job.container);
                        } else if let Some(row) =
                            rows.iter_mut().find(|row| row["id"] == job.container)
                        {
                            row["status"] = data["status"].clone();
                            row["health"] = data["health"].clone();
                        }
                        *data = json!({"engine":if data["engine"].is_null(){v.data["engine"].clone()}else{data["engine"].clone()},"rows":rows,"operation":data["operation"],
                            "observedAt":data["observedAt"],"state":"ready","partial":v.data["partial"],"error":null});
                    }
                }
                if !["refresh", "stats"].contains(&job.action.as_str()) {
                    let operation = match &result {
                        Ok(data) => data["operation"].clone(),
                        Err(_) => {
                            let a = app.lock().unwrap();
                            let running = a
                                .views
                                .get(&job.view)
                                .is_none_or(|v| v.data["operation"]["state"] == "running");
                            json!({"state":if running{"unknown"}else{"failed"}})
                        }
                    };
                    let state = operation["state"].as_str().unwrap_or("unknown");
                    let fields = json!({"viewId":job.view,"serverId":job.context["serverId"],"containerId":job.container,"resource":job.resource,"engineId":job.engine,"action":job.action,"result":state});
                    let _ = serde_json::from_value::<api::Log>(json!({"level":if ["failed","unknown"].contains(&state){"warn"}else{"info"},"message":tr("runtime.docker.resource.operation.completed","Docker 资源操作完成"),"fields":fields})).map_err(|_| sodeck_plugin_client::RpcError::invalid(tr("runtime.invalid.core.request.parameters","核心请求参数无效"))).and_then(|params| client.request(api::call::Log(params))).map_err(|e|e.message);
                    if ["failed", "unknown"].contains(&state) {
                        let _ = serde_json::from_value::<api::Message>(json!({"title":tr("runtime.docker.resource.operation.incomplete","Docker 资源操作未完成"),"body":crate::localization::in_language(language,"runtime.operationResultBody",json!({"action":commands::operation_name(language, job.action.as_str()),"container":job.container.get(..12).unwrap_or(&job.container)}),"{action} · {container}：请在 Docker 资源树查看结果并刷新状态"),"level":"warning","notify":false})).map_err(|_| sodeck_plugin_client::RpcError::invalid(tr("runtime.invalid.core.request.parameters","核心请求参数无效"))).and_then(|params| client.request(api::call::Message(params))).map_err(|e|e.message);
                    }
                }
                let removed = ["remove", "resource.remove"].contains(&job.action.as_str())
                    && result
                        .as_ref()
                        .is_ok_and(|data| data["operation"]["state"] == "succeeded");
                {
                    let mut a = app.lock().unwrap();
                    if removed {
                        for view in a.views.values_mut().filter(|v| {
                            v.context == job.context
                                && v.expected_engine == job.engine
                                && v.endpoint == job.endpoint
                                && if let Some(resource) = &job.resource {
                                    v.kind == "logs"
                                        && resource.kind == Kind::Container
                                        && v.container == resource.id
                                } else {
                                    v.kind == "logs" && v.container == job.container
                                }
                                && !v.busy
                        }) {
                            view.data["state"] = json!("gone");
                            view.changed();
                        }
                    }
                    let used = a.views.values().map(View::cache_bytes).sum::<usize>();
                    let interval = a.refresh_seconds;
                    if let Some(v) = a.views.get_mut(&job.view).filter(|v| {
                        v.context == job.context
                            && v.epoch == job.epoch
                            && v.endpoint == job.endpoint
                            && v.owns_read(&job)
                    }) {
                        v.finish_job(&job);
                        if job.refresh_generation.is_none() {
                            v.cancelled = false;
                        }
                        v.due = Instant::now() + Duration::from_secs(interval);
                        match result {
                            Ok(mut data)
                                if used
                                    .saturating_sub(serde_json::to_vec(&v.data).unwrap().len())
                                    + serde_json::to_vec(&data).unwrap().len()
                                    <= 16 * 1024 * 1024 =>
                            {
                                if data["operation"].is_null() {
                                    data["operation"] = v.data["operation"].clone();
                                }
                                if data["stats"].is_null() {
                                    data["stats"] = v.data["stats"].clone();
                                }
                                if let Some(engine) = data["engine"]["id"].as_str() {
                                    v.expected_engine = engine.into();
                                }
                                if let Some(b) = &mut v.browser {
                                    if !job.container.is_empty() && !data["rows"].is_null() {
                                        b.indexes.get_mut(&Kind::Container).unwrap().rows =
                                            data["rows"].as_array().cloned().unwrap_or_default();
                                    }
                                    data["rows"] = json!([]);
                                    if job.action.as_str() == "resource.remove"
                                        && data["operation"]["state"] == "succeeded"
                                    {
                                        if let Some(r) = &job.resource {
                                            b.indexes
                                                .get_mut(&r.kind)
                                                .unwrap()
                                                .rows
                                                .retain(|row| row["id"] != r.id);
                                        }
                                    }
                                }
                                data["directoryPublication"] =
                                    v.data["directoryPublication"].clone();
                                if job.refresh_generation.is_some() {
                                    for key in ["engine", "observedAt", "state", "error"] {
                                        v.data[key] = data[key].clone();
                                    }
                                } else {
                                    v.data = data;
                                }
                            }
                            Ok(_) => {
                                v.data["error"] = json!(tr(
                                    "runtime.docker.cache.reached.16.mib.close.other.pages",
                                    "Docker 缓存达到 16 MiB 上限，请关闭其它页面"
                                ));
                                v.data["state"] = json!("stale");
                            }
                            Err(error) => {
                                if !["refresh", "stats"].contains(&job.action.as_str()) {
                                    let state = if v.data["operation"]["state"] == "running" {
                                        "unknown"
                                    } else {
                                        "failed"
                                    };
                                    let name = v.data["operation"]["name"].clone();
                                    v.data["operation"] = json!({"action":job.action,"containerId":job.container,"resource":job.resource,"name":name,"state":state,"message":commands::text(&error,2048),"finishedAt":now()});
                                }
                                v.data["error"] = json!(commands::text(&error, 2048));
                                v.data["state"] = json!("stale");
                            }
                        }
                        if !["refresh", "stats"].contains(&job.action.as_str()) {
                            v.tasks.push_front(v.data["operation"].clone());
                            if v.tasks.len() > 64 {
                                v.tasks.pop_back();
                            }
                        }
                        // Readers must see a settled operation and its dependent
                        // refresh together, never an idle view with the old index.
                        if job.action.as_str() == "stats" {
                            v.changed();
                        } else {
                            if v.data["state"] == "ready" {
                                a.refresh_resources(&job.view, false);
                            }
                            let v = a.views.get_mut(&job.view).unwrap();
                            if job.refresh_generation.is_some() {
                                v.refresh
                                    .engine_finished(v.data["error"].as_str().map(str::to_string));
                            }
                            v.refresh.settle(now());
                            v.changed();
                        }
                    }
                }
            } else if let Some(deadline) = due {
                let _ = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            } else if rx.recv().is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod scheduler_tests {
    use super::*;
    use sodeck_plugin_client::protocol::localization::Language;

    fn browser() -> App {
        let mut app = App::new(
            Language::En,
            std::env::temp_dir().join(format!("docker-schedule-test-{}", std::process::id())),
        )
        .unwrap();
        app.create(&json!({"viewId":"tree","viewType":"browser","context":{
            "workspaceId":"w","serverId":"s","connectionId":"c","generation":1
        }}))
        .unwrap();
        app.views.get_mut("tree").unwrap().refresh.cancel();
        app
    }

    #[test]
    fn expired_jobs_cannot_fill_the_queue_before_a_due_refresh() {
        let mut app = browser();
        let obsolete = app.jobs.front().unwrap().clone();
        app.jobs.resize(15, obsolete);
        let due = app.views["tree"].due;
        let (job, _) = app.next_job(due, &mut 0);
        assert_eq!(job.unwrap().action.as_str(), "refresh");
        assert!(app.jobs.is_empty());
    }

    #[test]
    fn failed_discovery_cannot_reuse_the_expired_deadline() {
        let mut app = browser();
        let instant = Instant::now();
        app.views.get_mut("tree").unwrap().due = instant;
        let job = app.next_job(instant, &mut 0).0.unwrap();
        app.failed_discovery(&job, "offline");
        let (job, wait) = app.next_job(instant, &mut 0);
        assert!(job.is_none());
        assert!(wait.unwrap() >= instant + Duration::from_secs(app.refresh_seconds));
    }

    #[test]
    fn only_visible_executable_views_have_refresh_deadlines() {
        let mut app = browser();
        let now = Instant::now();
        crate::apply_settings(&mut app, &json!({"refreshSeconds":"30"})).unwrap();
        let due = app.views["tree"].due;
        assert!(due >= now + Duration::from_secs(30));
        assert_eq!(app.next_job(now, &mut 0).1, Some(due));
        for (busy, paused, frozen, visible) in [
            (true, false, false, true),
            (false, true, false, true),
            (false, false, true, true),
            (false, false, false, false),
        ] {
            let v = app.views.get_mut("tree").unwrap();
            v.busy = busy;
            v.paused = paused;
            v.frozen = frozen;
            v.browser.as_mut().unwrap().visible = visible;
            let (job, wait) = app.next_job(due, &mut 0);
            assert!(job.is_none() && wait.is_none());
        }
    }
}
