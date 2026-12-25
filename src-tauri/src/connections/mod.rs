//! Core-owned connection attempts. Registry locks never span network or user waits.
mod admission;
pub mod apply;
mod runtime;
mod termination;
pub use termination::{DisconnectionRecord, DisconnectionSummary};
use termination::{EndTracker, Failure, RouteSnapshot, StopIntent};
mod localization;
pub(crate) mod private_key;
pub(crate) mod registry;
pub(crate) mod rpc;
use registry::{Binding, OpenInput, OpenRequest, RequestKey};
pub mod desktop;
mod host_keys;
pub(crate) mod io;
mod route;
pub(crate) use route::Session;
mod socks5;
mod ssh;
mod validation;

use crate::{
    servers::connection_profile::{Auth, Node, Profile},
    workspaces::Context,
    AppCore,
};
use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Error {
    pub code: String,
    pub stage: String,
    pub message: String,
    #[serde(skip)]
    source: Option<(&'static str, serde_json::Value)>,
    #[serde(skip)]
    transport_failure: Option<Failure>,
}
impl Error {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            stage: String::new(),
            message: message.into(),
            source: None,
            transport_failure: None,
        }
    }
    fn source(code: &str, key: &'static str, args: serde_json::Value, fallback: &str) -> Self {
        let message = localization::text(crate::localization::Language::ZhCn, key, &args, fallback);
        Self {
            source: Some((key, args)),
            ..Self::new(code, message)
        }
    }
    pub(crate) fn localized(mut self, language: crate::localization::Language) -> Self {
        if let Some((key, args)) = self.source.take() {
            self.message = localization::text(language, key, &args, &self.message);
        }
        self
    }
    fn cancelled() -> Self {
        Self::source(
            "cancelled",
            "cancelled",
            serde_json::json!({}),
            "连接已取消",
        )
    }
    fn io(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::ConnectionRefused => Self::source(
                "connectionRefused",
                "connectionRefused",
                serde_json::json!({}),
                "连接被拒绝，请检查地址、端口和服务",
            ),
            std::io::ErrorKind::TimedOut => {
                Self::source("timeout", "timeout", serde_json::json!({}), "网络连接超时")
            }
            _ => Self::source(
                "network",
                "network",
                serde_json::json!({}),
                "网络连接已中断或地址无法访问",
            ),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}
impl From<russh::Error> for Error {
    fn from(error: russh::Error) -> Self {
        let transport_failure = Failure::ssh(&error);
        let mut result = Self::source(
            "sshProtocol",
            "sshProtocol",
            serde_json::json!({}),
            "SSH 握手、算法协商或传输失败",
        );
        result.transport_failure = transport_failure;
        result
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Question {
    #[serde(rename_all = "camelCase")]
    TargetChange {
        id: String,
        previous_endpoint: String,
        endpoint: String,
    },
    #[serde(rename_all = "camelCase")]
    Credentials {
        id: String,
        node_index: usize,
        name: String,
        endpoint: String,
        authentication: String,
        username: String,
        private_key_path: Option<String>,
        message: Option<String>,
        remember: bool,
    },
    #[serde(rename_all = "camelCase")]
    HostKey {
        id: String,
        node_index: usize,
        name: String,
        endpoint: String,
        algorithm: String,
        fingerprint: String,
        previous_fingerprint: Option<String>,
    },
}
impl Question {
    fn id(&self) -> &str {
        match self {
            Self::Credentials { id, .. }
            | Self::HostKey { id, .. }
            | Self::TargetChange { id, .. } => id,
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Answer {
    #[serde(rename_all = "camelCase")]
    Credentials {
        secret: String,
        private_key_path: Option<String>,
        #[serde(default)]
        remember: bool,
    },
    HostKey {
        accept: bool,
    },
    TargetChange {
        accept: bool,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub attempt_id: String,
    pub server_id: String,
    pub window_id: String,
    pub state: String,
    pub stage: String,
    pub node_index: usize,
    pub node_count: usize,
    pub endpoint: String,
    pub question: Option<Question>,
    pub context: Option<Context>,
    pub error: Option<Error>,
    /// Physical socket bytes including handshakes and encapsulation. Decimal u64 strings.
    pub sent_bytes: String,
    pub received_bytes: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConnectionView {
    #[serde(flatten)]
    pub attempt: View,
    pub last_disconnection: Option<DisconnectionSummary>,
    pub configuration_operation_id: Option<String>,
}
struct State {
    view: View,
    desktop_requested: bool,
    reply: Option<oneshot::Sender<Answer>>,
    question_clock: Option<Instant>,
    paused: Duration,
    question_sequence: u64,
}
pub(crate) struct Attempt {
    state: Mutex<State>,
    identity: String,
    record_ids: Vec<String>,
    apply_operation: Option<String>,
    pub(crate) route_identity: String,
    source_window: String,
    expected_context: Option<Context>,
    previous_endpoint: Option<String>,
    cancel: CancellationToken,
    done: CancellationToken,
    progress: tokio::sync::Notify,
    counters: Arc<io::Counters>,
    core: Weak<AppCore>,
    session: Mutex<Option<Arc<route::Session>>>,
    end: Arc<EndTracker>,
    route_snapshot: RouteSnapshot,
}
impl Attempt {
    fn keepalive_interval(&self) -> Duration {
        #[cfg(feature = "test-fixtures")]
        if let Some(interval) = self
            .core
            .upgrade()
            .and_then(|core| *core.connections.test_keepalive.lock().unwrap())
        {
            return interval;
        }
        Duration::from_secs(30)
    }
    fn request_stop(&self, intent: StopIntent) {
        self.end.request_stop(intent);
        self.cancel.cancel();
    }
    fn language(&self) -> crate::localization::Language {
        self.core
            .upgrade()
            .map(|core| core.locale().language)
            .unwrap_or(crate::localization::Language::En)
    }
    fn text(&self, key: &str, args: &serde_json::Value, fallback: &str) -> String {
        localization::text(self.language(), key, args, fallback)
    }
    pub(crate) fn session_for(&self, context: &Context) -> Option<Arc<Session>> {
        if self.state.lock().unwrap().view.context.as_ref() != Some(context) {
            return None;
        }
        self.session
            .lock()
            .unwrap()
            .clone()
            .filter(|s| !s.is_closed())
    }
    fn awaiting_reply(&self, state: &State) -> bool {
        !self.cancel.is_cancelled() && state.view.state == "connecting" && state.reply.is_some()
    }
    pub(crate) fn view(&self) -> View {
        let mut v = {
            let state = self.state.lock().unwrap();
            let mut view = state.view.clone();
            // ask() may still be waiting to resume after the one-shot reply was taken.
            if !self.awaiting_reply(&state) {
                view.question = None;
            }
            view
        };
        (v.sent_bytes, v.received_bytes) = self.counters.totals();
        v
    }
    fn changed(&self) {
        self.progress.notify_waiters();
        if let Some(core) = self.core.upgrade() {
            core.event("connections-changed", serde_json::Value::Null);
            core.notify_connection_change(&self.view().server_id);
        }
    }
    fn stage(&self, stage: &str, index: usize) {
        let view = {
            let mut state = self.state.lock().unwrap();
            state.view.stage = stage.into();
            state.view.node_index = index;
            state.view.clone()
        };
        if let Some(core) = self.core.upgrade() {
            core.log(None, "debug", &self.text("stageChanged",&serde_json::json!({}),"连接阶段已更新"), Some(serde_json::json!({"attemptId":view.attempt_id,"serverId":view.server_id,"stage":stage,"nodeIndex":index})));
        }
        self.changed();
    }
    fn paused(&self) -> Duration {
        let s = self.state.lock().unwrap();
        s.paused + s.question_clock.map(|t| t.elapsed()).unwrap_or_default()
    }
    async fn wait<T>(
        &self,
        stage: &str,
        index: usize,
        future: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        self.stage(stage, index);
        let start = Instant::now();
        let paused = self.paused();
        tokio::pin!(future);
        let budget = Duration::from_secs(30);
        loop {
            let progress = self.progress.notified();
            let question = self.state.lock().unwrap().question_clock.is_some();
            let used = start
                .elapsed()
                .saturating_sub(self.paused().saturating_sub(paused));
            let remaining = budget.saturating_sub(used);
            tokio::select! { biased;
                _=self.cancel.cancelled()=>return Err(Error::cancelled()),
                result=&mut future=>{
                    // Cancellation may arrive while the IO future is being polled on
                    // another runtime worker. Socket abort must retain cancelled status.
                    if self.cancel.is_cancelled(){return Err(Error::cancelled());}
                    return result.map_err(|mut e|{if e.stage.is_empty(){e.stage=stage.into();}e.localized(self.language())});
                },
                _=progress=>continue,
                _=tokio::time::sleep(remaining), if !question=>if start.elapsed().saturating_sub(self.paused().saturating_sub(paused))>=budget{return Err(Error {stage:stage.into(),..Error::source("timeout", "stageTimeout", serde_json::json!({}), "当前连接阶段超过 30 秒，请检查路径或服务")});}
            }
        }
    }
    async fn ask(&self, make: impl FnOnce(String) -> Question) -> Result<Answer, Error> {
        let (tx, rx) = oneshot::channel();
        {
            let mut s = self.state.lock().unwrap();
            if self.cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            s.question_sequence += 1;
            let id = format!("{}-q{}", s.view.attempt_id, s.question_sequence);
            s.view.question = Some(make(id));
            s.reply = Some(tx);
            s.question_clock = Some(Instant::now());
        }
        self.changed();
        if let Some(core) = self.core.upgrade() {
            let view = self.view();
            if let Some(question) = &view.question {
                core.event("connection-input-required", serde_json::json!({"windowId":view.window_id,"attemptId":view.attempt_id,"questionId":question.id()}));
            }
        }
        let result = tokio::select! {biased;_=self.cancel.cancelled()=>Err(Error::cancelled()),v=rx=>v.map_err(|_|Error::cancelled())};
        {
            let mut s = self.state.lock().unwrap();
            s.view.question = None;
            s.reply = None;
            if let Some(t) = s.question_clock.take() {
                s.paused += t.elapsed();
            }
        }
        self.changed();
        result
    }
    async fn credentials(&self, node: &mut Node, index: usize) -> Result<(), Error> {
        let auth = match &node.auth {
            Auth::Password(None) => Some("password"),
            Auth::Key { path: None, .. } => Some("privateKey"),
            Auth::Socks {
                username: Some(_),
                password: None,
            } => Some("usernamePassword"),
            _ => None,
        };
        if let Some(auth) = auth {
            self.fill_credentials(node, index, auth, None).await?;
        }
        Ok(())
    }
    async fn fill_credentials(
        &self,
        node: &mut Node,
        index: usize,
        authentication: &str,
        message: Option<&str>,
    ) -> Result<(), Error> {
        self.stage("credentials", index);
        let answer = self
            .ask(|id| Question::Credentials {
                id,
                node_index: index,
                name: node.name.clone(),
                endpoint: node.endpoint(),
                authentication: authentication.into(),
                username: match &node.auth {
                    Auth::Socks { username, .. } => username.clone().unwrap_or_default(),
                    _ => node.username.clone(),
                },
                private_key_path: match &node.auth {
                    Auth::Key { path, .. } => path.clone(),
                    _ => None,
                },
                message: message.map(str::to_string),
                remember: node.save_credentials.unwrap_or(true),
            })
            .await?;
        match answer {
            Answer::Credentials {
                secret,
                private_key_path,
                remember,
            } => {
                node.save_credentials = Some(remember);
                match &mut node.auth {
                    Auth::Password(p) => *p = Some(secret),
                    Auth::Socks { password, .. } => *password = Some(secret),
                    Auth::Key { path, passphrase } => {
                        if let Some(p) = private_key_path.filter(|s| !s.trim().is_empty()) {
                            *path = Some(p);
                        }
                        *passphrase = Some(secret);
                    }
                }
            }
            _ => {
                return Err(Error::source(
                    "invalidAnswer",
                    "invalidAnswer",
                    serde_json::json!({}),
                    "连接问题的回复类型不匹配",
                ))
            }
        }
        Ok(())
    }
}

pub(crate) struct Connections {
    pub(crate) configuration_changed: Arc<tokio::sync::Notify>,
    pub(crate) registry: Mutex<registry::Registry>,
    host_keys: Arc<host_keys::HostKeys>,
    #[cfg(feature = "test-fixtures")]
    test_keepalive: Mutex<Option<Duration>>,
}
impl Connections {
    pub fn open(root: &std::path::Path) -> Self {
        Self {
            configuration_changed: Arc::default(),
            registry: Mutex::new(registry::Registry::default()),
            host_keys: Arc::new(host_keys::HostKeys::open(root)),
            #[cfg(feature = "test-fixtures")]
            test_keepalive: Mutex::new(None),
        }
    }
    pub fn views(&self) -> Vec<View> {
        let mut v = self
            .registry
            .lock()
            .unwrap()
            .attempts()
            .map(|a| a.view())
            .collect::<Vec<_>>();
        v.sort_by(|a, b| a.server_id.cmp(&b.server_id));
        v
    }
    pub fn cancel_stale(&self, store: &crate::servers::ServerStore) {
        for (id, slot) in self.registry.lock().unwrap().current.iter() {
            let a = &slot.attempt;
            if a.view().state == "connecting"
                && !store
                    .connection_snapshot(id)
                    .is_ok_and(|p| p.identity == a.identity)
            {
                a.request_stop(StopIntent::Attempt);
            }
        }
    }
    pub(crate) fn target_pending(&self, server: &str) -> bool {
        self.registry
            .lock()
            .unwrap()
            .attempt(server)
            .is_some_and(|attempt| {
                !attempt.done.is_cancelled() && attempt.view().state != "connected"
            })
    }
    pub fn cancel_window(&self, window: &str) {
        for a in self.registry.lock().unwrap().attempts() {
            if a.source_window == window && a.view().state == "connecting" {
                a.request_stop(StopIntent::Attempt);
            }
        }
    }
    pub fn cancel_workspace(&self, id: &str) {
        for a in self.registry.lock().unwrap().attempts() {
            if a.view().context.is_some_and(|c| c.workspace_id == id)
                || a.expected_context
                    .as_ref()
                    .is_some_and(|c| c.workspace_id == id)
            {
                a.request_stop(StopIntent::Lifecycle);
            }
        }
    }
    pub fn stop_all(&self) -> Vec<CancellationToken> {
        self.registry
            .lock()
            .unwrap()
            .attempts()
            .map(|a| {
                a.request_stop(StopIntent::Lifecycle);
                a.done.clone()
            })
            .collect()
    }
    pub(crate) fn pending_close(&self, workspaces: &[String], window: Option<&str>) -> usize {
        self.registry
            .lock()
            .unwrap()
            .attempts()
            .filter(|a| {
                !a.done.is_cancelled()
                    && (a
                        .view()
                        .context
                        .is_some_and(|c| workspaces.contains(&c.workspace_id))
                        || a.expected_context
                            .as_ref()
                            .is_some_and(|c| workspaces.contains(&c.workspace_id))
                        || window
                            .is_some_and(|w| w == a.source_window && a.view().context.is_none()))
            })
            .count()
    }
}
impl Drop for Connections {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[derive(Clone, Copy)]
enum Expected<'a> {
    Workspace(&'a Context),
    Attempt(&'a str),
}

impl AppCore {
    pub fn connection_question_current(&self, window: &str, attempt: &str, question: &str) -> bool {
        self.connection_views().iter().any(|v| {
            v.window_id == window
                && v.attempt_id == attempt
                && v.state == "connecting"
                && v.question.as_ref().is_some_and(|q| q.id() == question)
        })
    }

    pub(crate) fn connection_session(
        &self,
        context: &Context,
    ) -> Result<Arc<route::Session>, String> {
        let registry = self.connections.registry.lock().unwrap();
        {
            let state = self.workbench_state();
            state.workspaces.validate_context(context)?;
            if state.ui.lifecycle.context_retiring(context) {
                return Err("连接配置已保存，原连接正在结束".into());
            }
        }
        registry
            .attempt(&context.server_id)
            .filter(|a| a.view().context.as_ref() == Some(context))
            .and_then(|a| a.session.lock().unwrap().clone())
            .filter(|s| !s.is_closed())
            .ok_or_else(|| {
                localization::text(
                    self.locale().language,
                    "disconnected",
                    &serde_json::json!({}),
                    "服务器连接已断开",
                )
            })
    }
    #[cfg(feature = "test-fixtures")]
    pub async fn connection_probe(
        &self,
        context: &Context,
        command: &str,
    ) -> Result<(Vec<u8>, u32), String> {
        self.connection_validation_exec(context, command).await
    }
    pub fn cancel_workspace_connection(&self, id: &str) {
        self.connections.cancel_workspace(id);
    }
    pub fn cancel_window_connections(&self, window: &str) {
        self.connections.cancel_window(window);
    }
    pub fn connection_views(&self) -> Vec<View> {
        self.connections.views()
    }
    pub fn desktop_connection_views(&self) -> Vec<DesktopConnectionView> {
        let registry = self.connections.registry.lock().unwrap();
        let mut views: Vec<_> = registry
            .current
            .values()
            .map(|slot| DesktopConnectionView {
                attempt: slot.attempt.view(),
                configuration_operation_id: slot.attempt.apply_operation.clone(),
                last_disconnection: slot
                    .last_disconnection
                    .as_ref()
                    .map(|record| record.summary()),
            })
            .collect();
        views.sort_by(|a, b| a.attempt.server_id.cmp(&b.attempt.server_id));
        views
    }
    pub fn connection_disconnection(
        &self,
        context: &Context,
    ) -> Result<DisconnectionRecord, String> {
        self.connections
            .registry
            .lock()
            .unwrap()
            .current
            .get(&context.server_id)
            .and_then(|slot| slot.last_disconnection.as_ref())
            .filter(|r| r.context == *context)
            .map(|r| r.as_ref().clone())
            .ok_or_else(|| {
                localization::text(
                    self.locale().language,
                    "end.expired",
                    &serde_json::json!({}),
                    "这次断线记录已过期，请查看当前连接状态",
                )
            })
    }
    pub(crate) fn prune_connection_records(&self) {
        let mut registry = self.connections.registry.lock().unwrap();
        let workbench = self.workbench_state();
        let mut changed = false;
        for slot in registry.current.values_mut() {
            if slot
                .last_disconnection
                .as_ref()
                .is_some_and(|r| workbench.workspaces.validate_identity(&r.context).is_err())
            {
                slot.last_disconnection = None;
                changed = true;
            }
        }
        let stale: Vec<_> = registry
            .current
            .iter()
            .filter(|(server, slot)| {
                slot.attempt.done.is_cancelled() && workbench.workspaces.by_server(server).is_none()
            })
            .map(|(server, _)| server.clone())
            .collect();
        for server in stale.iter().take(stale.len().saturating_sub(64)) {
            registry.current.remove(server);
            changed = true;
        }
        drop(workbench);
        drop(registry);
        if changed {
            self.event("connections-changed", serde_json::Value::Null);
        }
    }
    pub fn start_connection(self: &Arc<Self>, window: &str, server: &str) -> Result<View, String> {
        self.select_connection(window, server, None, None, None)
            .map_err(|e| e.localized(self.locale().language).message)
    }
    pub fn join_connection(
        self: &Arc<Self>,
        window: &str,
        server: &str,
        attempt: &str,
    ) -> Result<(), String> {
        self.select_connection(window, server, None, Some(Expected::Attempt(attempt)), None)
            .map(|_| ())
            .map_err(|e| e.localized(self.locale().language).message)
    }
    pub fn reconnect_connection(
        self: &Arc<Self>,
        window: &str,
        context: &Context,
    ) -> Result<View, String> {
        self.select_connection(
            window,
            &context.server_id,
            None,
            Some(Expected::Workspace(context)),
            None,
        )
        .map_err(|e| e.localized(self.locale().language).message)
    }
    fn select_connection(
        self: &Arc<Self>,
        window: &str,
        server: &str,
        external: Option<(RequestKey, OpenInput, Arc<crate::plugins::Instance>)>,
        expected: Option<Expected<'_>>,
        apply_operation: Option<&str>,
    ) -> Result<View, Error> {
        if self.is_closing() {
            return Err(Error::source(
                "workspaceClosing",
                "appClosing",
                serde_json::json!({}),
                "应用正在退出",
            ));
        }
        // Same order as catalog edits and admission: servers -> connections -> workspaces -> UI.
        let servers = self.servers.lock().unwrap();
        if servers.error.is_some() {
            return Err(Error::source(
                "catalogUnavailable",
                "catalogUnavailable",
                serde_json::json!({}),
                "请先恢复服务器目录",
            ));
        }
        let profile = servers
            .connection_snapshot_localized(self.locale().language, server)
            .map_err(|e| Error::new("serverNotFound", e))?;
        let mut registry = self.connections.registry.lock().unwrap();
        if self.ui_state().lifecycle.connection_reserved(
            server,
            &profile.record_ids(),
            apply_operation,
        ) {
            return Err(Error::source(
                "resourceBusy",
                "configurationChanging",
                serde_json::json!({}),
                "连接配置正在应用，请等待原操作完成",
            ));
        }
        if let Some(Expected::Workspace(context)) = expected {
            let state = self.workspace_state();
            let valid = if apply_operation.is_some() {
                state.validate_identity(context)
            } else {
                state.validate_owned(window, context)
            };
            valid.map_err(|message| Error::new("workspaceChanged", message))?;
        }
        if let Some((key, input, caller)) = &external {
            if caller.view().status != crate::model::PluginStatus::Running {
                return Err(Error::source(
                    "staleInstance",
                    "pluginStopping",
                    serde_json::json!({}),
                    "插件正在停止",
                ));
            }
            if let Some(request) = registry.opens.get(key) {
                if request.input.as_ref().is_some_and(|old| old != input) {
                    return Err(Error::source(
                        "requestConflict",
                        "requestConflict",
                        serde_json::json!({}),
                        "同一 requestId 的连接参数不同",
                    ));
                }
                return match &request.binding {
                    Binding::Attached { attempt_id } => registry
                        .attempts()
                        .find(|a| a.view().attempt_id == *attempt_id)
                        .map(|a| a.view())
                        .ok_or_else(|| {
                            Error::source(
                                "connectionRequestNotFound",
                                "attemptEnded",
                                serde_json::json!({}),
                                "原连接尝试已结束",
                            )
                        }),
                    _ => Err(Error::source(
                        "requestRecorded",
                        "requestRecorded",
                        serde_json::json!({}),
                        "原请求已有结果",
                    )),
                };
            }
            registry.check_capacity(key)?;
            if profile.identity != input.profile {
                return Err(Error::source(
                    "profileChanged",
                    "savedProfileChanged",
                    serde_json::json!({}),
                    "保存的连接资料已变化，请重新查询",
                ));
            }
        }
        if self.is_closing() {
            return Err(Error::source(
                "workspaceClosing",
                "appClosing",
                serde_json::json!({}),
                "应用正在退出",
            ));
        }
        if self.ui_state().lifecycle.window_closing(window) {
            return Err(Error::source(
                "workspaceClosing",
                "windowClosing",
                serde_json::json!({}),
                "窗口正在关闭",
            ));
        }
        let active = registry
            .attempt(server)
            .filter(|a| !a.done.is_cancelled())
            .cloned();
        // A late desktop join may only retain the exact attempt selected by the user.
        if let Some(Expected::Attempt(id)) = expected {
            if active
                .as_ref()
                .is_none_or(|a| a.state.lock().unwrap().view.attempt_id != id)
            {
                return Err(Error::source(
                    "attemptExpired",
                    "attemptExpired",
                    serde_json::json!({}),
                    "连接尝试已失效",
                ));
            }
        }
        if let Some(a) = active {
            if a.cancel.is_cancelled() {
                return Err(Error::source(
                    "resourceBusy",
                    "resourceBusy",
                    serde_json::json!({}),
                    "原连接正在收尾",
                ));
            }
            let view = a.view();
            if let Some((key, input, _)) = external {
                if view.state == "connected" && a.route_identity != profile.route_identity() {
                    return Err(Error::source(
                        "existingSessionMismatch",
                        "existingSessionMismatch",
                        serde_json::json!({}),
                        "在用会话的地址、账号或路线与保存资料不同",
                    ));
                }
                registry.opens.insert(
                    key,
                    OpenRequest {
                        input: Some(input),
                        binding: if let Some(context) = view.context.clone() {
                            Binding::Accepted { context }
                        } else {
                            Binding::Attached {
                                attempt_id: view.attempt_id.clone(),
                            }
                        },
                    },
                );
            } else {
                a.state.lock().unwrap().desktop_requested = true;
            }
            return Ok(view);
        }
        if registry
            .attempts()
            .filter(|a| !a.done.is_cancelled())
            .count()
            >= 32
        {
            return Err(Error::source(
                "resourceBusy",
                "connectionLimit",
                serde_json::json!({}),
                "同时连接数量已达上限（32）",
            ));
        }
        // Keep at most 64 last outcomes; sessions/attempts in progress are never evicted.
        if registry.current.len() >= 64 {
            if let Some(id) = registry
                .current
                .iter()
                .find(|(_, slot)| {
                    slot.attempt.done.is_cancelled() && slot.last_disconnection.is_none()
                })
                .map(|(id, _)| id.clone())
            {
                registry.current.remove(&id);
            }
        }
        let workbench = self.workbench_state();
        let w = &workbench.workspaces;
        // Keep the expected identity check in the same critical section as the retry snapshot.
        // A workspace can close between the earlier duplicate-attempt check and this lock.
        if let Some(Expected::Workspace(context)) = expected {
            let valid = if apply_operation.is_some() {
                w.validate_identity(context)
            } else {
                w.validate_owned(window, context)
            };
            valid.map_err(|message| Error::new("workspaceChanged", message))?;
        }
        w.projection(window)
            .map_err(|e| Error::new("noWindow", e))?;
        if let Some(existing) = w.by_server(server) {
            if existing.connected {
                return Err(Error::source(
                    "existingSessionMismatch",
                    "existingWorkspace",
                    serde_json::json!({}),
                    "此服务器已有连接，请前往工作台",
                ));
            }
            if workbench.ui.frozen(&existing.context.workspace_id) && apply_operation.is_none() {
                return Err(Error::source(
                    "workspaceClosing",
                    "workspaceConfirming",
                    serde_json::json!({}),
                    "工作区正在确认关闭",
                ));
            }
        }
        let expected_context = w.by_server(server).map(|w| w.context.clone());
        let previous_endpoint = w
            .by_server(server)
            .filter(|w| {
                apply_operation.is_none()
                    && !registry.attempt(server).is_some_and(|previous| {
                        previous.apply_operation.is_some()
                            && previous.identity == profile.identity
                            && previous.record_ids == profile.record_ids()
                    })
                    && w.target_identity
                        .as_ref()
                        .is_some_and(|i| i != &profile.identity)
            })
            .map(|w| w.endpoint.clone());
        drop(workbench);
        let id = self.next_id();
        let a = Arc::new(Attempt {
            state: Mutex::new(State {
                view: View {
                    attempt_id: id,
                    server_id: server.into(),
                    window_id: window.into(),
                    state: "connecting".into(),
                    stage: "preparing".into(),
                    node_index: 0,
                    node_count: profile.nodes.len(),
                    endpoint: profile.nodes.last().unwrap().endpoint(),
                    question: None,
                    context: None,
                    error: None,
                    sent_bytes: "0".into(),
                    received_bytes: "0".into(),
                },
                desktop_requested: external.is_none(),
                reply: None,
                paused: Duration::ZERO,
                question_clock: None,
                question_sequence: 0,
            }),
            identity: profile.identity.clone(),
            record_ids: profile.record_ids(),
            apply_operation: apply_operation.map(str::to_owned),
            route_identity: profile.route_identity().into(),
            source_window: window.into(),
            expected_context,
            previous_endpoint,
            cancel: CancellationToken::new(),
            done: CancellationToken::new(),
            progress: tokio::sync::Notify::new(),
            counters: Arc::new(io::Counters::default()),
            core: Arc::downgrade(self),
            session: Mutex::new(None),
            end: Arc::new(EndTracker::default()),
            route_snapshot: RouteSnapshot::from_profile(&profile),
        });
        registry.replace_attempt(server, a.clone());
        if let Some((key, input, _)) = external {
            registry.opens.insert(
                key,
                OpenRequest {
                    input: Some(input),
                    binding: Binding::Attached {
                        attempt_id: a.view().attempt_id,
                    },
                },
            );
        }
        self.network_metrics
            .register_transport(server, a.counters.clone());
        drop(registry);
        drop(servers);
        let view = a.view();
        let keys = self.connections.host_keys.clone();
        self.log(None, "info", &localization::text(self.locale().language,"started",&serde_json::json!({}),"开始连接远程服务器"), Some(serde_json::json!({"attemptId":view.attempt_id,"serverId":view.server_id,"nodeCount":view.node_count})));
        tauri::async_runtime::spawn(runtime::run(a, profile, keys));
        self.event("connections-changed", serde_json::Value::Null);
        self.notify_connection_change(server);
        Ok(view)
    }
    pub fn answer_connection(
        &self,
        window: &str,
        attempt: &str,
        question: &str,
        answer: Answer,
    ) -> Result<(), String> {
        let registry = self.connections.registry.lock().unwrap();
        let a = registry
            .attempts()
            .find(|a| a.view().attempt_id == attempt)
            .ok_or_else(|| {
                localization::text(
                    self.locale().language,
                    "attemptExpired",
                    &serde_json::json!({}),
                    "连接尝试已失效",
                )
            })?;
        let mut s = a.state.lock().unwrap();
        let expired = || {
            localization::text(
                self.locale().language,
                "questionExpired",
                &serde_json::json!({}),
                "连接问题已失效",
            )
        };
        if !a.awaiting_reply(&s)
            || a.source_window != window
            || s.view.question.as_ref().is_none_or(|q| q.id() != question)
        {
            return Err(expired());
        }
        let matches = matches!(
            (&s.view.question, &answer),
            (
                Some(Question::Credentials { .. }),
                Answer::Credentials { .. }
            ) | (Some(Question::HostKey { .. }), Answer::HostKey { .. })
                | (
                    Some(Question::TargetChange { .. }),
                    Answer::TargetChange { .. }
                )
        );
        if !matches {
            return Err(localization::text(
                self.locale().language,
                "answerMismatch",
                &serde_json::json!({}),
                "回复类型不匹配",
            ));
        }
        if let Answer::Credentials {
            secret,
            private_key_path,
            ..
        } = &answer
        {
            if secret.len() > 4096 || private_key_path.as_ref().is_some_and(|p| p.len() > 4096) {
                return Err(localization::text(
                    self.locale().language,
                    "credentialsLimit",
                    &serde_json::json!({}),
                    "认证输入过长",
                ));
            }
        }
        s.reply
            .take()
            .ok_or_else(expired)?
            .send(answer)
            .map_err(|_| expired())
    }
    pub fn cancel_connection(&self, window: &str, attempt: &str) -> Result<(), String> {
        let registry = self.connections.registry.lock().unwrap();
        let a = registry
            .attempts()
            .find(|a| a.view().attempt_id == attempt)
            .ok_or_else(|| {
                localization::text(
                    self.locale().language,
                    "attemptExpired",
                    &serde_json::json!({}),
                    "连接尝试已失效",
                )
            })?;
        if a.source_window != window || a.view().state != "connecting" {
            return Err(localization::text(
                self.locale().language,
                "attemptExpired",
                &serde_json::json!({}),
                "连接尝试已失效",
            ));
        }
        a.request_stop(StopIntent::Attempt);
        Ok(())
    }
    pub fn disconnect_connection(&self, window: &str, context: &Context) -> Result<(), String> {
        let registry = self.connections.registry.lock().unwrap();
        self.workspace_state().validate_owned(window, context)?;
        let a = registry
            .attempt(&context.server_id)
            .filter(|a| a.view().context.as_ref() == Some(context))
            .ok_or_else(|| {
                localization::text(
                    self.locale().language,
                    "connectionExpired",
                    &serde_json::json!({}),
                    "连接已失效",
                )
            })?;
        a.request_stop(StopIntent::Manual);
        Ok(())
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    fn attempt() -> Attempt {
        Attempt {
            record_ids: vec![],
            apply_operation: None,
            state: Mutex::new(State {
                view: View {
                    attempt_id: "test".into(),
                    server_id: "server".into(),
                    window_id: "main".into(),
                    state: "connecting".into(),
                    stage: "".into(),
                    node_index: 0,
                    node_count: 1,
                    endpoint: "test".into(),
                    question: None,
                    context: None,
                    error: None,
                    sent_bytes: "0".into(),
                    received_bytes: "0".into(),
                },
                desktop_requested: true,
                reply: None,
                question_clock: None,
                paused: Duration::ZERO,
                question_sequence: 0,
            }),
            identity: "test".into(),
            route_identity: "test".into(),
            source_window: "main".into(),
            expected_context: None,
            previous_endpoint: None,
            cancel: CancellationToken::new(),
            done: CancellationToken::new(),
            progress: tokio::sync::Notify::new(),
            counters: Arc::new(io::Counters::default()),
            core: Weak::new(),
            session: Mutex::new(None),
            end: Arc::new(EndTracker::default()),
            route_snapshot: RouteSnapshot {
                target: termination::RouteNode {
                    index: 0,
                    name: "test".into(),
                    protocol: "ssh".into(),
                    endpoint: "test:22".into(),
                    username: None,
                },
                nodes: vec![],
                omitted_nodes: 0,
            },
        }
    }

    #[tokio::test]
    async fn snapshots_stop_offering_a_question_before_its_waiter_resumes() {
        for cancel in [false, true] {
            let a = attempt();
            let mut waiting = std::pin::pin!(a.ask(|id| Question::TargetChange {
                id,
                previous_endpoint: "old".into(),
                endpoint: "new".into(),
            }));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(waiting.as_mut().poll(&mut cx).is_pending());
            assert!(a.view().question.is_some());
            if cancel {
                a.request_stop(StopIntent::Attempt);
            } else {
                let reply = a.state.lock().unwrap().reply.take().unwrap();
                assert!(reply.send(Answer::TargetChange { accept: true }).is_ok());
            }
            assert!(a.view().question.is_none());
            assert_eq!(waiting.await.is_err(), cancel);
            assert!(a.state.lock().unwrap().question_clock.is_none());
        }
    }

    #[tokio::test]
    async fn cancelled_socket_error_in_same_poll_keeps_cancelled_outcome() {
        let a = attempt();
        let result = a
            .wait("sshHandshake", 0, async {
                // Models the socket waking with ConnectionAborted while its enclosing
                // select has already polled the cancellation branch for this turn.
                a.request_stop(StopIntent::Attempt);
                Err::<(), _>(Error::io(std::io::Error::new(
                    std::io::ErrorKind::ConnectionAborted,
                    "cancelled socket",
                )))
            })
            .await;
        assert_eq!(result.unwrap_err().code, "cancelled");
    }
}
