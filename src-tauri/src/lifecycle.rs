//! Core-owned close operations. State shares the view admission mutex, so a
//! reservation and a view/resource commit cannot pass each other between locks.
use crate::{component_ui::View, AppCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

mod close;
mod host;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Views {
        ids: Vec<String>,
    },
    Connections {
        ids: Vec<String>,
    },
    Workspace {
        id: String,
    },
    Host {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    Group {
        id: String,
        workspace_id: String,
    },
    Window {
        id: String,
    },
    Application {
        action: Action,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ExpectedTab {
    Host {
        target: crate::tab_navigation::HostTarget,
    },
    Page {
        target: crate::tab_navigation::Target,
    },
}

impl ExpectedTab {
    fn validate(
        &self,
        state: &crate::workbench::State,
        window: &str,
        close: &Target,
    ) -> Result<(), String> {
        match (self, close) {
            (Self::Host { target }, Target::Host { id }) if id == &target.context.workspace_id => {
                crate::tab_navigation::validate_host(
                    state,
                    window,
                    &target.context,
                    &target.host_id,
                )?;
                state.ui.layout_admission(id, window, None, None, None)
            }
            (Self::Page { target }, Target::Views { ids }) if ids.len() == 1 => {
                crate::tab_navigation::validate(state, window, target, Some(&ids[0]))
            }
            _ => Err("标签操作目标无效".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_retries_only_missing_hosts_and_only_the_latest_revision() {
        let root = std::env::temp_dir().join(format!("sodeck-close-ack-{}", std::process::id()));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        core.workspace_state().register("secondary").unwrap();
        for host in ["main", "secondary"] {
            core.register_close_host(host).unwrap();
        }
        let (tx, rx) = std::sync::mpsc::channel();
        core.set_listener(Arc::new(move |name, payload| {
            if name == "core-close-redelivery" {
                tx.send(payload).unwrap();
            }
        }));
        let op = core
            .close_prepare(
                "main",
                "lost",
                Target::Application {
                    action: Action::Exit,
                },
            )
            .unwrap();
        core.close_ack("main", &op.id, op.revision);
        let now = Instant::now() + Duration::from_secs(1);
        core.redeliver_close_changes(now);
        let retry = rx.try_recv().unwrap();
        assert_eq!(retry["windows"], json!(["secondary"]));
        assert_eq!(retry["operation"]["revision"], op.revision);
        core.close_abort(&op.id);
        let receipt = core.close_status("main", &op.id).unwrap();
        assert_eq!(receipt.phase, Phase::Aborted);
        core.close_ack("main", &op.id, op.revision);
        core.close_ack("secondary", &op.id, receipt.revision);
        for attempt in 1..=3 {
            core.redeliver_close_changes(now + Duration::from_secs(attempt * 4));
            let retry = rx.try_recv().unwrap();
            assert_eq!(retry["windows"], json!(["main"]));
            assert_eq!(retry["operation"]["phase"], "aborted");
            assert_eq!(retry["operation"]["revision"], receipt.revision);
        }
        core.redeliver_close_changes(now + Duration::from_secs(20));
        assert!(rx.try_recv().is_err());
        assert!(core.ui_state().lifecycle.operations[&op.id]
            .delivery
            .deadline
            .is_none());
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn global_input_deadline_reports_unknown_and_keeps_resources_reserved_until_a_decision() {
        let root =
            std::env::temp_dir().join(format!("sodeck-close-deadline-{}", std::process::id()));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        core.register_close_host("main").unwrap();
        let op = core
            .close_prepare(
                "main",
                "deadline",
                Target::Application {
                    action: Action::Exit,
                },
            )
            .unwrap();
        core.expire_close_inputs(std::time::Instant::now() + std::time::Duration::from_secs(46));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let current = core.close_status("main", &op.id).unwrap();
            if current.phase == Phase::Deciding {
                assert_eq!(
                    current.inputs["main"].as_ref().unwrap()["unconfirmed"],
                    true
                );
                assert!(current.error.is_some());
                assert!(core.is_closing());
                core.close_decide("main", &op.id, current.decision_revision, "cancel")
                    .unwrap();
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        while core.close_status("main", &op.id).unwrap().phase != Phase::Aborted {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!core.is_closing());
        {
            let mut ui = core.ui_state();
            ui.lifecycle.lost_hosts.insert("main".into());
            ui.lifecycle.operations.get_mut(&op.id).unwrap().ended_at =
                Some(crate::core::now() - 60_001);
        }
        core.expire_close_inputs(std::time::Instant::now());
        {
            let ui = core.ui_state();
            assert!(!ui.lifecycle.operations.contains_key(&op.id));
            assert!(ui.lifecycle.lost_hosts.is_empty());
        }
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Exit,
    Restart,
    InstallAndRestart,
    ApplyUpdates,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Preparing,
    Deciding,
    Cleaning,
    Finalizing,
    Failed,
    Completed,
    Aborted,
}
impl Phase {
    pub(crate) fn terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Aborted)
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCloseSummary {
    pub prepared: Vec<String>,
    pub interrupted: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub configuration_apply: Option<crate::connections::apply::ConfigurationApply>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_summary: Option<UpdateCloseSummary>,
    pub id: String,
    pub window: String,
    pub target: Target,
    pub phase: Phase,
    pub revision: u64,
    pub input_round: u64,
    pub decision_revision: u64,
    pub workspaces: Vec<String>,
    pub ending_workspaces: Vec<String>,
    pub returning_tools: Vec<String>,
    pub return_moves: Vec<String>,
    pub views: Vec<String>,
    pub surfaces: HashMap<String, Vec<String>>,
    pub inputs: HashMap<String, Option<Value>>,
    pub decision: Option<String>,
    pub dirty: Vec<Value>,
    pub error: Option<String>,
    pub failed_stage: Option<Phase>,
    pub adopted_by: Option<String>,
    #[serde(skip)]
    pub(crate) request: String,
    #[serde(skip)]
    pub(crate) tab_request: Option<(Target, ExpectedTab)>,
    #[serde(skip)]
    pub(crate) working: bool,
    #[serde(skip)]
    pub(crate) cancel: bool,
    #[serde(skip)]
    pub(crate) saved: Vec<String>,
    #[serde(skip)]
    pub(crate) save_started: Vec<String>,
    #[serde(skip)]
    pub(crate) disposed: Vec<String>,
    #[serde(skip)]
    pub(crate) dispose_requests: HashMap<String, crate::plugins::Receipt>,
    #[serde(skip)]
    pub(crate) command_tasks: Vec<Arc<crate::resource_tasks::Tasks>>,
    #[serde(skip)]
    pub(crate) saving_view: Option<String>,
    #[serde(skip)]
    pub(crate) orphaned: bool,
    #[serde(skip)]
    pub(crate) unhosted: bool,
    #[serde(skip)]
    pub(crate) adopted: Vec<String>,
    #[serde(skip)]
    pub(crate) ended_at: Option<u64>,
    #[serde(skip)]
    pub(crate) input_deadline: Option<std::time::Instant>,
    #[serde(skip)]
    delivery: Delivery,
}

/// One snapshot per operation. Lost notifications or confirmations must
/// never repeat the native close action or any of the input collection.
#[derive(Clone, Default)]
struct Delivery {
    revision: u64,
    waiting: HashSet<String>,
    deadline: Option<Instant>,
    retries: usize,
}
impl Delivery {
    const DELAYS_MS: [u64; 3] = [250, 1_000, 3_000];
    fn schedule(&mut self, now: Instant) {
        self.deadline = Self::DELAYS_MS
            .get(self.retries)
            .filter(|_| !self.waiting.is_empty())
            .map(|ms| now + Duration::from_millis(*ms));
    }
    fn received(&mut self, window: &str) {
        self.waiting.remove(window);
        if self.waiting.is_empty() {
            self.deadline = None;
        }
    }
}
#[derive(Default)]
pub(crate) struct Lifecycle {
    pub(crate) hosts: std::collections::HashSet<String>,
    pub(crate) lost_hosts: std::collections::HashSet<String>,
    pub(crate) operations: HashMap<String, Operation>,
}
impl Lifecycle {
    /// A cancelled application close must restore the failed operations it
    /// took over, even if its decision window has disappeared.
    fn release_adopted(&mut self, id: &str) -> Vec<String> {
        let adopted = std::mem::take(&mut self.operations.get_mut(id).unwrap().adopted);
        for child in &adopted {
            if let Some(op) = self.operations.get_mut(child) {
                op.adopted_by = None;
                op.revision += 1;
            }
        }
        adopted
    }

    /// Returns the next point at which the background lifecycle monitor has
    /// real work to do. This keeps input deadlines and terminal receipt
    /// retention driven by their own deadlines instead of a fixed heartbeat.
    pub(crate) fn next_deadline(
        &self,
        now_wall: u64,
        now_mono: std::time::Instant,
    ) -> Option<std::time::Instant> {
        let mut next = self
            .operations
            .values()
            .filter_map(|op| op.delivery.deadline)
            .min();
        for operation in self.operations.values() {
            if operation.adopted_by.is_none()
                && matches!(operation.phase, Phase::Preparing | Phase::Deciding)
                && operation.inputs.values().any(Option::is_none)
            {
                if let Some(deadline) = operation.input_deadline {
                    next = Some(next.map_or(deadline, |current: std::time::Instant| {
                        current.min(deadline)
                    }));
                }
            }
            if let Some(ended_at) = operation.ended_at {
                let due = ended_at.saturating_add(60_000);
                // `ended_at` is persisted as a wall-clock millisecond value
                // for compatibility. Clamp conversion to one retention
                // window so a clock moving backwards cannot park cleanup for
                // an unbounded duration.
                let remaining = due.saturating_sub(now_wall).min(60_000);
                let deadline = if remaining == 0 {
                    now_mono
                } else {
                    now_mono + std::time::Duration::from_millis(remaining)
                };
                next = Some(next.map_or(deadline, |current: std::time::Instant| {
                    current.min(deadline)
                }));
            }
        }
        next
    }

    pub(crate) fn catalog_reserved(&self, records: &[String]) -> bool {
        self.operations.values().any(|op| {
            !op.phase.terminal()
                && op.adopted_by.is_none()
                && op
                    .configuration_apply
                    .as_ref()
                    .is_some_and(|apply| apply.records.iter().any(|r| records.contains(r)))
        })
    }
    pub(crate) fn context_retiring(&self, context: &crate::workspaces::Context) -> bool {
        self.operations.values().any(|op| {
            !op.phase.terminal()
                && op.adopted_by.is_none()
                && op.configuration_apply.as_ref().is_some_and(|apply| {
                    apply.saved
                        && apply
                            .targets
                            .iter()
                            .any(|t| t.context.as_ref() == Some(context))
                })
        })
    }
    pub(crate) fn connection_reserved(
        &self,
        server: &str,
        records: &[String],
        own: Option<&str>,
    ) -> bool {
        self.operations.values().any(|op| {
            !op.phase.terminal()
                && op.adopted_by.is_none()
                && Some(op.id.as_str()) != own
                && op.configuration_apply.as_ref().is_some_and(|apply| {
                    apply.targets.iter().any(|t| {
                        t.server_id == server
                            && !["connected", "failed", "cancelled"].contains(&t.state.as_str())
                    }) || !apply.saved && apply.records.iter().any(|r| records.contains(r))
                })
        })
    }
    pub(crate) fn view_frozen(&self, view: &str) -> bool {
        self.operations.values().any(|o| {
            !o.phase.terminal() && o.adopted_by.is_none() && o.views.iter().any(|id| id == view)
        })
    }
    pub(crate) fn host_closing(&self, workspace: &str, window: &str) -> bool {
        self.frozen(workspace)
            || self.window_closing(window)
            || self.operations.values().any(|o| {
                !o.phase.terminal()
                    && o.adopted_by.is_none()
                    && o.window == window
                    && matches!(&o.target,Target::Host{id} if id==workspace)
            })
    }
    pub(crate) fn view_input_allowed(&self, view: &str, window: &str) -> bool {
        self.operations
            .values()
            .filter(|o| {
                !o.phase.terminal() && o.adopted_by.is_none() && o.views.iter().any(|id| id == view)
            })
            .all(|o| {
                o.phase == Phase::Preparing && o.inputs.get(window).is_some_and(Option::is_none)
            })
    }
    pub(crate) fn view_disposing(&self, view: &str) -> bool {
        self.operations.values().any(|o| {
            o.adopted_by.is_none()
                && matches!(o.phase, Phase::Cleaning | Phase::Failed | Phase::Finalizing)
                && o.configuration_apply.is_none()
                && o.views.iter().any(|id| id == view)
                && !o.returning_tools.iter().any(|id| id == view)
        })
    }
    pub(crate) fn view_input_work_allowed(&self, view: &str) -> bool {
        self.operations
            .values()
            .filter(|o| {
                !o.phase.terminal() && o.adopted_by.is_none() && o.views.iter().any(|id| id == view)
            })
            .all(|o| matches!(o.phase, Phase::Preparing | Phase::Deciding))
    }
    pub(crate) fn frozen(&self, workspace: &str) -> bool {
        self.operations.values().any(|o| {
            !o.phase.terminal()
                && o.adopted_by.is_none()
                && o.ending_workspaces.iter().any(|w| w == workspace)
        })
    }
    pub(crate) fn window_closing(&self, window: &str) -> bool {
        self.operations.values().any(|o| {
            !o.phase.terminal()
                && o.adopted_by.is_none()
                && (matches!(&o.target, Target::Window {id} if id==window)
                    || matches!(o.target, Target::Application { .. }))
        })
    }
    fn reap(&mut self) {
        let now = crate::core::now();
        self.operations
            .retain(|_, o| o.ended_at.is_none_or(|at| now.saturating_sub(at) < 60_000));
        if self.operations.len() >= 160 {
            if let Some(id) = self
                .operations
                .values()
                .filter(|o| o.phase.terminal())
                .min_by_key(|o| o.ended_at)
                .map(|o| o.id.clone())
            {
                self.operations.remove(&id);
            }
        }
        self.lost_hosts.retain(|window| {
            self.operations
                .values()
                .any(|op| !op.phase.terminal() && op.inputs.contains_key(window))
        });
    }
}

impl AppCore {
    pub fn register_close_host(&self, window: &str) -> Result<(), String> {
        let mut _workbench = self.workbench_state();
        let crate::workbench::State { workspaces, ui, .. } = &mut *_workbench;
        workspaces.projection(window)?;

        if ui
            .lifecycle
            .operations
            .values()
            .any(|o| !o.phase.terminal() && o.unhosted && o.inputs.contains_key(window))
        {
            return Err(self.text(
                "close.startedBeforeUi",
                &json!({}),
                "应用已在界面启动前进入关闭流程",
            ));
        }
        ui.lifecycle.hosts.insert(window.into());
        ui.lifecycle.lost_hosts.remove(window);
        Ok(())
    }
    pub fn close_host_registered(&self, window: &str) -> bool {
        self.ui_state().lifecycle.hosts.contains(window)
    }
    pub fn close_operations(&self, window: &str) -> Vec<Operation> {
        self.ui_state()
            .lifecycle
            .operations
            .values()
            .filter(|o| {
                !o.phase.terminal() && (o.window == window || o.inputs.contains_key(window))
            })
            .cloned()
            .collect()
    }
    pub fn close_exit_after_failure(
        self: &Arc<Self>,
        window: &str,
        id: &str,
    ) -> Result<Operation, String> {
        {
            let mut ui = self.ui_state();
            let op = ui.lifecycle.operations.get_mut(id).ok_or_else(|| {
                sodeck_plugin_protocol::ApiError::session(
                    "closeOperationExpired",
                    self.text("close.operationExpired", &json!({}), "关闭操作已失效"),
                )
            })?;
            if op.window != window
                || op.phase != Phase::Failed
                || op.failed_stage != Some(Phase::Finalizing)
                || op.working
                || !matches!(op.target, Target::Application { .. })
            {
                return Err(self
                    .text(
                        "backend.lifecycle.only.a.completed.application.cleanup.failure.can.switch",
                        &serde_json::json!({}),
                        "只有已结束的应用收尾失败可以改为退出",
                    )
                    .into());
            }
            op.target = Target::Application {
                action: Action::Exit,
            };
        }
        self.close_retry(window, id)
    }
    pub fn close_prepare(
        self: &Arc<Self>,
        window: &str,
        request: &str,
        target: Target,
    ) -> Result<Operation, String> {
        self.close_prepare_internal(window, request, target, false, None, None, None)
    }
    pub fn close_prepare_tab(
        self: &Arc<Self>,
        window: &str,
        request: &str,
        target: Target,
        expected: ExpectedTab,
    ) -> Result<Operation, String> {
        self.close_prepare_internal(window, request, target, false, None, Some(expected), None)
    }
    pub(crate) fn close_prepare_with_core(
        self: &Arc<Self>,
        window: &str,
        request: &str,
        target: Target,
        version: Option<&str>,
        expected_tab: Option<ExpectedTab>,
    ) -> Result<Operation, String> {
        self.close_prepare_internal(window, request, target, false, version, expected_tab, None)
    }
    /// Native events are new user intents. Active targets still coalesce, but
    /// a later click must not inherit a previous event's cancelled receipt.
    pub fn close_native_prepare(
        self: &Arc<Self>,
        window: &str,
        target: Target,
    ) -> Result<Operation, String> {
        self.close_prepare(window, &self.next_id(), target)
    }
    pub(crate) fn prepare_connection_configuration(
        self: &Arc<Self>,
        window: &str,
        request: &str,
        apply: crate::connections::apply::ConfigurationApply,
    ) -> Result<Operation, String> {
        let target = Target::Connections {
            ids: apply.targets.iter().map(|t| t.server_id.clone()).collect(),
        };
        self.close_prepare_internal(window, request, target, false, None, None, Some(apply))
    }
    fn close_prepare_internal(
        self: &Arc<Self>,
        window: &str,
        request: &str,
        mut target: Target,
        interrupted: bool,
        core_version: Option<&str>,
        expected_tab: Option<ExpectedTab>,
        configuration_apply: Option<crate::connections::apply::ConfigurationApply>,
    ) -> Result<Operation, String> {
        if matches!(target, Target::Connections { .. }) && configuration_apply.is_none() {
            return Err("invalidConnectionChange".into());
        }
        if request.is_empty() || request.len() > 128 {
            return Err(self
                .text(
                    "backend.lifecycle.invalid.close.request.id",
                    &serde_json::json!({}),
                    "关闭请求 ID 无效",
                )
                .into());
        }
        if matches!(&target,Target::Window{id} if id=="main") {
            target = Target::Application {
                action: Action::Exit,
            };
        }
        if matches!(target, Target::Application { .. }) && window != "main" {
            return Err(self
                .text(
                    "backend.lifecycle.application.actions.must.start.from.the.main.window",
                    &serde_json::json!({}),
                    "应用操作须由主窗口发起",
                )
                .into());
        }
        self.interrupt_configuration_for_close(window, &target)?;
        let mutation = self.mutations.lock().unwrap();
        let mut update_snapshot =
            matches!(target, Target::Application { .. }).then(|| self.update_snapshot());
        if let (Some(snapshot), Some(version)) = (&mut update_snapshot, core_version) {
            if let Some(view) = snapshot.items.get_mut(crate::updates::CORE_ID) {
                view.ready_version = Some(version.into());
            }
        }
        if matches!(
            target,
            Target::Application {
                action: Action::Restart | Action::InstallAndRestart | Action::ApplyUpdates
            }
        ) && !interrupted
            && self.official_installing()
        {
            return Err(self
                .text(
                    "backend.lifecycle.wait.for.official.plugins.to.finish.installing.before",
                    &serde_json::json!({}),
                    "请等待官方插件安装完成后关闭或重启",
                )
                .into());
        }
        let server_guard = configuration_apply
            .as_ref()
            .map(|_| self.servers.lock().unwrap());
        let registry_guard = configuration_apply
            .as_ref()
            .map(|_| self.connections.registry.lock().unwrap());
        if let Some(apply) = &configuration_apply {
            let prepared = apply.prepared.as_ref().ok_or("connectionChangeMissing")?;
            if crate::connections::Connections::change_impact_locked(
                registry_guard.as_ref().unwrap(),
                server_guard.as_ref().unwrap(),
                prepared,
            ) != apply.targets
            {
                return Err(self.text(
                    "connectionChange.impactChanged",
                    &json!({}),
                    "连接状态已变化，请检查影响范围后再保存",
                ));
            }
        }
        let mut _workbench = self.workbench_state();
        _workbench.ui.lifecycle.reap();
        let tab_request = expected_tab.map(|expected| (target.clone(), expected));
        if let Some((original, expected)) = &tab_request {
            // Replays retain the original intent even after the Host becomes a Window or disappears.
            if let Some(op) = _workbench
                .ui
                .lifecycle
                .operations
                .values()
                .find(|o| o.window == window && o.request == request)
                .cloned()
            {
                if op.tab_request != tab_request {
                    return Err(self.text(
                        "backend.lifecycle.the.target.of.the.same.close.request.cannot",
                        &json!({}),
                        "相同关闭请求不能更改目标",
                    ));
                }
                return Ok(op);
            }
            if let Some(op) = _workbench
                .ui
                .lifecycle
                .operations
                .values()
                .find(|o| o.window == window && o.tab_request == tab_request && !o.phase.terminal())
                .cloned()
            {
                return Ok(op);
            }
            expected
                .validate(&_workbench, window, original)
                .map_err(|_| {
                    self.text(
                        "tabs.target.changed",
                        &json!({}),
                        "标签已变化，或正在关闭/交接，请重新操作",
                    )
                })?;
        }
        let crate::workbench::State {
            workspaces,
            ui,
            commands,
        } = &mut *_workbench;
        workspaces.projection(window)?;
        if let Target::Workspace { id } | Target::Host { id } = &target {
            if workspaces.closing_last_secondary(window, id)
                && (matches!(target, Target::Host { .. }) || workspaces.host_windows(id).len() == 1)
            {
                // Closing the last tab ends its native host too. Reserve the
                // whole window before collecting its settings and pending work.
                target = Target::Window { id: window.into() };
            }
        }
        let all: Vec<_> = workspaces
            .windows
            .keys()
            .flat_map(|id| workspaces.projection(id).unwrap().workspaces)
            .collect();

        if let Some(op) = ui
            .lifecycle
            .operations
            .values()
            .find(|o| o.window == window && o.request == request)
            .cloned()
        {
            if op.target != target
                || op.tab_request != tab_request
                || op.configuration_apply.as_ref().map(|a| &a.fingerprint)
                    != configuration_apply.as_ref().map(|a| &a.fingerprint)
            {
                return Err(self
                    .text(
                        "backend.lifecycle.the.target.of.the.same.close.request.cannot",
                        &serde_json::json!({}),
                        "相同关闭请求不能更改目标",
                    )
                    .into());
            }
            return Ok(op);
        }
        if let Some(op) = ui
            .lifecycle
            .operations
            .values()
            .find(|o| o.window == window && o.target == target && !o.phase.terminal())
            .cloned()
        {
            if configuration_apply.is_some() {
                return Err("connectionChangeBusy".into());
            }
            return Ok(op);
        }
        if ui
            .lifecycle
            .operations
            .values()
            .filter(|o| !o.phase.terminal() && o.adopted_by.is_none())
            .count()
            >= 31
            && !matches!(target, Target::Application { .. })
        {
            return Err(self
                .text(
                    "backend.lifecycle.too.many.close.operations.resolve.an.existing.one",
                    &serde_json::json!({}),
                    "关闭操作已满，请先处理已有操作",
                )
                .into());
        }
        let scope: Vec<String> = match &target {
            Target::Connections { ids } => {
                let mut scope: Vec<_> = all
                    .iter()
                    .filter(|w| ids.contains(&w.context.server_id))
                    .map(|w| w.context.workspace_id.clone())
                    .collect();
                scope.sort();
                scope.dedup();
                scope
            }
            Target::Application { .. } => {
                all.iter().map(|w| w.context.workspace_id.clone()).collect()
            }
            Target::Window { id } => {
                if id != window {
                    return Err(self
                        .text(
                            "backend.lifecycle.window.does.not.belong.to.this.close.request",
                            &serde_json::json!({}),
                            "窗口不属于此关闭请求",
                        )
                        .into());
                }
                workspaces.projection(id)?.window.workspace_ids
            }
            Target::Workspace { id } | Target::Host { id } => {
                if !all
                    .iter()
                    .any(|w| &w.context.workspace_id == id && workspaces.contains(window, id))
                {
                    return Err(self
                        .text(
                            "backend.lifecycle.workspace.was.moved.or.closed",
                            &serde_json::json!({}),
                            "工作区已移动或关闭",
                        )
                        .into());
                }
                vec![id.clone()]
            }
            Target::Group { id, workspace_id } => {
                if !workspaces.contains(window, workspace_id)
                    || ui.workspaces.get(workspace_id).is_none_or(|w| {
                        w.host(window).is_err() || !w.host(window).unwrap().groups.contains_key(id)
                    })
                {
                    return Err(self
                        .text(
                            "backend.lifecycle.tab.group.was.moved.or.closed",
                            &serde_json::json!({}),
                            "标签组已移动或关闭",
                        )
                        .into());
                }
                vec![workspace_id.clone()]
            }
            Target::Views { ids } => {
                if ids.is_empty() || ids.len() > 64 {
                    return Err(self
                        .text(
                            "backend.lifecycle.invalid.set.of.pages.to.close",
                            &serde_json::json!({}),
                            "关闭页面集合无效",
                        )
                        .into());
                }
                let mut scope = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for id in ids {
                    if !seen.insert(id) {
                        return Err(self
                            .text(
                                "backend.lifecycle.duplicate.pages.in.the.close.request",
                                &serde_json::json!({}),
                                "关闭页面集合重复",
                            )
                            .into());
                    }
                    let v = ui.resource_view(id)?;
                    if !all.iter().any(|w| {
                        w.context.workspace_id == v.context.workspace_id
                            && ui.workspaces[&v.context.workspace_id]
                                .view_window(&v.id)
                                .as_deref()
                                == Some(window)
                    }) {
                        return Err(self
                            .text(
                                "backend.lifecycle.page.does.not.belong.to.this.window",
                                &serde_json::json!({}),
                                "页面不属于此窗口",
                            )
                            .into());
                    }
                    if ui
                        .definitions
                        .get(&v.definition_key)
                        .is_some_and(|d| d.definition.background_on_workspace)
                    {
                        return Err(self.text("backend.lifecycle.close.the.workspace.to.stop.background.components.hiding",&serde_json::json!({}),"后台组件请关闭工作区；收起面板不会停止后台任务").into());
                    }
                    if !scope.contains(&v.context.workspace_id) {
                        scope.push(v.context.workspace_id.clone());
                    }
                }
                scope
            }
        };
        let ending_workspaces: Vec<String> = scope
            .iter()
            .filter(|id| match &target {
                Target::Application { .. }
                | Target::Workspace { .. }
                | Target::Connections { .. } => true,
                Target::Host { .. } | Target::Window { .. } => {
                    workspaces.host_windows(id).iter().all(|w| w == window)
                }
                Target::Views { .. } | Target::Group { .. } => false,
            })
            .cloned()
            .collect();
        let mut views: Vec<View> = scope
            .iter()
            .filter_map(|id| ui.workspaces.get(id))
            .flat_map(|w| &w.views)
            .filter(|v| !matches!(target, Target::Connections { .. }) || v.ended_target.is_none())
            .filter(|v| match &target {
                Target::Views { ids } => ids.contains(&v.id),
                Target::Group { id, workspace_id } => {
                    v.context.workspace_id == *workspace_id
                        && ui.workspaces[workspace_id].host(window).is_ok_and(|h| {
                            h.groups.get(id).is_some_and(|g| g.view_ids.contains(&v.id))
                        })
                }
                Target::Host { .. } | Target::Window { .. } => {
                    ui.workspaces[&v.context.workspace_id]
                        .view_window(&v.id)
                        .as_deref()
                        == Some(window)
                        || ending_workspaces.contains(&v.context.workspace_id) && !v.ui_requested
                }
                _ => true,
            })
            .cloned()
            .collect();
        loop {
            let children: Vec<_> = scope
                .iter()
                .filter_map(|id| ui.workspaces.get(id))
                .flat_map(|w| &w.views)
                .filter(|v| {
                    v.parent_view_id
                        .as_ref()
                        .is_some_and(|p| views.iter().any(|v| &v.id == p))
                        && !views.iter().any(|current| current.id == v.id)
                })
                .cloned()
                .collect();
            if children.is_empty() {
                break;
            }
            views.extend(children);
        }
        views.sort_by_key(|v| v.parent_view_id.is_none());
        let returning_tools: Vec<String> = views
            .iter()
            .filter(|v| {
                ui.definitions[&v.definition_key].definition.container == "sidebar"
                    && (matches!(target, Target::Group { .. })
                        || matches!(target, Target::Host { .. } | Target::Window { .. })
                            && !ending_workspaces.contains(&v.context.workspace_id))
            })
            .map(|v| v.id.clone())
            .collect();
        if configuration_apply
            .as_ref()
            .is_some_and(|apply| ui.lifecycle.catalog_reserved(&apply.records))
        {
            return Err("connectionChangeBusy".into());
        }
        if configuration_apply.is_some() {
            for view in &views {
                let policy = ui
                    .definitions
                    .get(&view.definition_key)
                    .and_then(|d| d.definition.connection_change.as_deref());
                if !matches!(policy, Some("retain" | "refresh")) {
                    return Err(self.text(
                        "connectionChange.closeUnsupported",
                        &json!({"title":view.title}),
                        "{title} 尚不支持连接切换，请先关闭该页面",
                    ));
                }
            }
        }
        let mut adopted = Vec::new();
        for op in ui
            .lifecycle
            .operations
            .values()
            .filter(|o| !o.phase.terminal() && o.adopted_by.is_none())
        {
            if matches!(target, Target::Application { .. })
                || matches!(op.target, Target::Application { .. })
                || ending_workspaces.iter().any(|w| op.workspaces.contains(w))
                || op.ending_workspaces.iter().any(|w| scope.contains(w))
                || views.iter().any(|v| op.views.contains(&v.id))
                || matches!(target, Target::Window { .. }) && op.inputs.contains_key(window)
            {
                if matches!(target, Target::Application { .. })
                    && op.phase == Phase::Failed
                    && !op.working
                {
                    adopted.push(op.id.clone());
                } else {
                    return Err(self
                        .text(
                            "backend.lifecycle.a.close.operation.is.already.active.resolve.it",
                            &serde_json::json!({}),
                            "已有关闭操作，请先处理当前操作",
                        )
                        .into());
                }
            }
        }
        let close_window = if let Target::Window { id } = &target {
            Some(id.as_str())
        } else {
            None
        };
        let cancelled: Vec<_> = ui
            .transfers
            .values()
            .filter(|t| {
                matches!(target, Target::Application { .. })
                    || ending_workspaces.contains(&t.movement.workspace_id)
                    || close_window
                        .is_some_and(|w| t.movement.source == w || t.movement.target == w)
                    || matches!(target, Target::Host { .. })
                        && t.movement.workspace_id == scope[0]
                        && (t.movement.source == window || t.movement.target == window)
                    || views.iter().any(|v| t.views.contains(&v.id))
                    || matches!(&target,Target::Group{id,..} if t.blocks(window,Some(id),None,None))
            })
            .map(|t| t.movement.clone())
            .collect();
        for m in cancelled {
            self.cancel_transfer_locked(workspaces, ui, &m);
        }
        for m in workspaces
            .pending_moves()
            .into_iter()
            .filter(|m| !ui.transfers.contains_key(&m.token))
        {
            if matches!(target, Target::Application { .. })
                || scope.contains(&m.workspace_id)
                || close_window.is_some_and(|w| m.source == w || m.target == w)
            {
                workspaces.cancel(&m);
            }
        }
        let surfaces = ui.close_surfaces(&views.iter().map(|v| v.id.clone()).collect::<Vec<_>>());
        // An empty group still needs a host report to advance the close operation.
        let mut inputs = HashMap::from([(window.to_owned(), None)]);
        for window in surfaces.keys() {
            inputs.insert(window.clone(), None);
        }
        for w in &all {
            if ending_workspaces.contains(&w.context.workspace_id) {
                inputs.insert(w.window_id.clone(), None);
            }
        }
        if matches!(target, Target::Application { .. }) {
            for host in &ui.lifecycle.hosts {
                inputs.insert(host.clone(), None);
            }
            for w in workspaces.windows.keys() {
                inputs.insert(w.clone(), None);
            }
        }
        let id = self.next_id();
        if let Target::Window { id } = &target {
            inputs.insert(id.clone(), None);
        }
        for old in &adopted {
            let operation = ui.lifecycle.operations.get_mut(old).unwrap();
            operation.adopted_by = Some(id.clone());
            // Adoption changes what the old operation's owner may do. Keep
            // that state observable to a window that is still waiting on it.
            operation.revision += 1;
        }
        let disposed = adopted
            .iter()
            .flat_map(|id| ui.lifecycle.operations[id].disposed.clone())
            .collect();
        let saved = adopted
            .iter()
            .flat_map(|id| ui.lifecycle.operations[id].saved.clone())
            .collect();
        let save_started = adopted
            .iter()
            .flat_map(|id| ui.lifecycle.operations[id].save_started.clone())
            .collect();
        let dispose_requests = adopted
            .iter()
            .flat_map(|id| ui.lifecycle.operations[id].dispose_requests.clone())
            .collect();
        let return_moves = if matches!(target, Target::Group { .. }) {
            vec![]
        } else {
            self.reserve_close_tools(workspaces, ui, window, &id, &returning_tools)?
        };
        let mut op = Operation {
            configuration_apply,
            tab_request,
            id: id.clone(),
            window: window.into(),
            request: request.into(),
            target: target.clone(),
            update_summary: update_snapshot.as_ref().map(|snapshot| UpdateCloseSummary {
                prepared: snapshot
                    .items
                    .values()
                    .filter_map(|v| {
                        v.ready_version
                            .as_ref()
                            .or_else(|| {
                                (v.phase == "ready").then_some(v.version.as_ref()).flatten()
                            })
                            .map(|version| format!("{} → {version}", v.id))
                    })
                    .collect(),
                interrupted: snapshot
                    .items
                    .values()
                    .filter(|v| {
                        ["checking", "waiting", "downloading", "preparing"]
                            .contains(&v.phase.as_str())
                    })
                    .map(|v| v.id.clone())
                    .collect(),
            }),
            phase: Phase::Preparing,
            revision: 1,
            input_round: 1,
            decision_revision: 1,
            workspaces: scope,
            ending_workspaces,
            returning_tools,
            return_moves,
            views: views.iter().map(|v| v.id.clone()).collect(),
            surfaces,
            inputs,
            decision: None,
            dirty: Vec::new(),
            error: None,
            failed_stage: None,
            adopted_by: None,
            working: false,
            cancel: false,
            saved,
            save_started,
            disposed,
            dispose_requests,
            command_tasks: adopted
                .iter()
                .flat_map(|id| ui.lifecycle.operations[id].command_tasks.clone())
                .collect(),
            saving_view: None,
            orphaned: false,
            unhosted: false,
            adopted,
            ended_at: None,
            input_deadline: None,
            delivery: Delivery::default(),
        };
        op.command_tasks.extend(commands.reserve_close(&op, ui));
        ui.lifecycle.operations.insert(id.clone(), op.clone());
        if matches!(target, Target::Application { .. }) {
            self.set_closing(true);
        }
        self.sync_shared_ui_locked(&ui);
        drop(_workbench);
        drop(registry_guard);
        drop(server_guard);
        drop(mutation);
        self.log(None,"info",&self.text("close.targetsReserved", &json!({}), "关闭操作已保留目标"),Some(json!({"operationId":id,"target":target,"workspaces":op.workspaces,"views":op.views})));
        self.close_changed(&id);
        for old in &op.adopted {
            self.close_changed(old);
        }
        self.close_input_timeout(&id, 1);
        Ok(op)
    }
    pub fn close_status(&self, window: &str, id: &str) -> Result<Operation, String> {
        self.close_status_result(window, id).map_err(Into::into)
    }
    pub fn close_status_result(
        &self,
        window: &str,
        id: &str,
    ) -> Result<Operation, sodeck_plugin_protocol::ApiError> {
        let ui = self.ui_state();
        let op = ui.lifecycle.operations.get(id).ok_or_else(|| {
            sodeck_plugin_protocol::ApiError::session(
                "closeOperationExpired",
                self.text("close.operationExpired", &json!({}), "关闭操作已失效"),
            )
        })?;
        if op.window != window && !op.inputs.contains_key(window) {
            return Err(self
                .text(
                    "backend.lifecycle.close.operation.does.not.belong.to.this.window",
                    &serde_json::json!({}),
                    "关闭操作不属于此窗口",
                )
                .into());
        }
        Ok(op.clone())
    }
    pub fn close_report_inputs(
        self: &Arc<Self>,
        window: &str,
        id: &str,
        round: u64,
        mut report: Value,
    ) -> Result<Operation, String> {
        if !report.is_object() {
            return Err(self
                .text(
                    "backend.lifecycle.close.input.state.must.be.an.object",
                    &serde_json::json!({}),
                    "关闭输入状态必须是对象",
                )
                .into());
        }
        if serde_json::to_vec(&report)
            .map_err(|e| e.to_string())?
            .len()
            > 24 * 1024
        {
            return Err(self
                .text(
                    "backend.lifecycle.close.input.state.exceeds.the.limit",
                    &serde_json::json!({}),
                    "关闭输入状态超过上限",
                )
                .into());
        }
        let start = {
            let mut ui = self.ui_state();
            let op =
                ui.lifecycle.operations.get_mut(id).ok_or_else(|| {
                    self.text("close.operationExpired", &json!({}), "关闭操作已失效")
                })?;
            if op.input_round != round {
                return Err(self
                    .text(
                        "backend.lifecycle.input.synchronization.round.expired",
                        &serde_json::json!({}),
                        "输入同步轮次已失效",
                    )
                    .into());
            }
            if op.phase != Phase::Preparing
                && !(op.phase == Phase::Deciding && op.decision.is_some())
            {
                return Ok(op.clone());
            }
            let slot = op.inputs.get_mut(window).ok_or_else(|| {
                self.text(
                    "backend.lifecycle.this.window.is.not.participating.in.input.synchronization",
                    &serde_json::json!({}),
                    "此窗口不是输入参与者",
                )
            })?;
            if round == 1
                && op.surfaces.get(window).is_some_and(|expected| {
                    expected.iter().any(|id| {
                        !report["surfaces"]
                            .as_array()
                            .is_some_and(|list| list.iter().any(|token| token.as_str() == Some(id)))
                    })
                })
            {
                report["error"] = json!(self.text(
                    "close.inputsUnconfirmed",
                    &json!({}),
                    "部分原有界面输入无法确认，请返回处理或明确放弃"
                ));
            }
            if slot.is_none() {
                *slot = Some(report);
                op.revision += 1;
            }
            if op.inputs.values().all(Option::is_some) && !op.working {
                op.input_deadline = None;
                op.working = true;
                true
            } else {
                false
            }
        };
        if start {
            let core = self.clone();
            let id = id.to_owned();
            std::thread::spawn(move || {
                let decision = core.ui_state().lifecycle.operations[&id].decision.clone();
                if let Some(decision) = decision {
                    core.close_execute(&id, &decision);
                } else {
                    core.close_check_views(&id);
                }
            });
        }
        self.close_changed(id);
        self.close_status(window, id)
    }
    pub fn close_decide(
        self: &Arc<Self>,
        window: &str,
        id: &str,
        revision: u64,
        decision: &str,
    ) -> Result<Operation, String> {
        let start = {
            let mut ui = self.ui_state();
            let lost_hosts = ui.lifecycle.lost_hosts.clone();
            let op =
                ui.lifecycle.operations.get_mut(id).ok_or_else(|| {
                    self.text("close.operationExpired", &json!({}), "关闭操作已失效")
                })?;
            if op.window != window || op.adopted_by.is_some() {
                return Err(self
                    .text(
                        "backend.lifecycle.close.operation.was.taken.over.or.does.not",
                        &serde_json::json!({}),
                        "关闭操作已被接管或不属于此窗口",
                    )
                    .into());
            }
            if op.phase.terminal() {
                return Ok(op.clone());
            }
            if decision == "cancel"
                && op
                    .configuration_apply
                    .as_ref()
                    .is_some_and(|apply| apply.saved)
            {
                op.cancel = true;
                op.revision += 1;
                let start = op.phase == Phase::Failed && !op.working;
                if start {
                    op.phase = Phase::Cleaning;
                    op.working = true;
                }
                start
            } else if decision == "cancel" && matches!(op.phase, Phase::Preparing | Phase::Deciding)
            {
                op.cancel = true;
                op.revision += 1;
                let start = !op.working
                    && !(op.decision.is_some() && op.inputs.values().any(Option::is_none));
                if start {
                    op.working = true;
                }
                start
            } else {
                if op.phase != Phase::Deciding || op.decision_revision != revision {
                    return Err(self
                        .text(
                            "backend.lifecycle.the.content.being.closed.changed.review.the.current",
                            &serde_json::json!({}),
                            "关闭内容已改变，请检查当前状态",
                        )
                        .into());
                }
                if !matches!(decision, "save" | "discard") {
                    return Err(self
                        .text(
                            "backend.lifecycle.invalid.close.decision",
                            &serde_json::json!({}),
                            "关闭决定无效",
                        )
                        .into());
                }
                if op.working {
                    return Ok(op.clone());
                }
                if op.decision.is_some() {
                    return Ok(op.clone());
                }
                if decision == "save" && op.error.is_some() {
                    return Err(self
                        .text(
                            "backend.lifecycle.some.state.cannot.be.confirmed.return.to.resolve",
                            &serde_json::json!({}),
                            "存在无法确认的状态，请返回处理或明确放弃",
                        )
                        .into());
                }
                if op.configuration_apply.is_some() && op.error.is_some() {
                    return Err(self.text(
                        "connectionChange.unconfirmedInputs",
                        &json!({}),
                        "部分输入或任务状态无法确认，请返回处理后再保存连接配置",
                    ));
                }
                op.decision = Some(decision.into());
                op.input_round += 1;
                for (w, v) in &mut op.inputs {
                    *v = lost_hosts
                        .contains(w)
                        .then(|| json!({"error":self.text("close.windowMissing", &json!({}), "窗口已消失，输入无法确认"),"unconfirmed":true}));
                }
                op.revision += 1;
                let start = op.inputs.values().all(Option::is_some);
                op.working = start;
                start
            }
        };
        self.close_changed(id);
        if start {
            let core = self.clone();
            let id = id.to_owned();
            let decision = decision.to_owned();
            std::thread::spawn(move || core.close_execute(&id, &decision));
        } else if decision != "cancel" {
            let round = self.close_status(window, id)?.input_round;
            self.close_input_timeout(id, round);
        }
        self.close_status(window, id)
    }
    pub fn close_retry(self: &Arc<Self>, window: &str, id: &str) -> Result<Operation, String> {
        {
            let mut ui = self.ui_state();
            let op =
                ui.lifecycle.operations.get_mut(id).ok_or_else(|| {
                    self.text("close.operationExpired", &json!({}), "关闭操作已失效")
                })?;
            if op.window != window
                || op.phase != Phase::Failed
                || op.working
                || op.adopted_by.is_some()
            {
                return Err(self
                    .text(
                        "backend.lifecycle.the.current.close.step.cannot.be.retried",
                        &serde_json::json!({}),
                        "当前关闭步骤不能重试",
                    )
                    .into());
            }
            op.phase = op.failed_stage.ok_or_else(|| {
                self.text(
                    "backend.lifecycle.close.step.is.missing",
                    &serde_json::json!({}),
                    "关闭步骤缺失",
                )
            })?;
            // Retry only confirmed failures. A missing reply is still the
            // original request, and must never produce another dispose.
            op.dispose_requests
                .retain(|_, receipt| !matches!(*receipt.lock().unwrap(), Some(Err(_))));
            op.working = true;
            op.error = None;
            op.revision += 1;
        }
        self.close_changed(id);
        let core = self.clone();
        let key = id.to_owned();
        std::thread::spawn(move || core.close_execute(&key, "discard"));
        self.close_status(window, id)
    }
    pub(crate) fn close_changed(&self, id: &str) {
        self.connections.configuration_changed.notify_waiters();
        let op = {
            let mut ui = self.ui_state();
            let Lifecycle {
                hosts, operations, ..
            } = &mut ui.lifecycle;
            let Some(op) = operations.get_mut(id) else {
                return;
            };
            if op.delivery.revision == op.revision {
                return;
            }
            op.delivery = Delivery {
                revision: op.revision,
                waiting: hosts
                    .iter()
                    .filter(|w| **w == op.window || op.inputs.contains_key(*w))
                    .cloned()
                    .collect(),
                ..Delivery::default()
            };
            op.delivery.schedule(Instant::now());
            op.clone()
        };
        self.event("core-close-changed", json!(op));
        if op.delivery.deadline.is_some() || op.ended_at.is_some() {
            self.wake_background();
        }
    }
    pub fn close_ack(&self, window: &str, id: &str, revision: u64) {
        if let Some(op) = self.ui_state().lifecycle.operations.get_mut(id) {
            if op.delivery.revision == revision {
                op.delivery.received(window);
            }
        }
    }
    fn redeliver_close_changes(&self, now: Instant) {
        let due = {
            let mut ui = self.ui_state();
            ui.lifecycle
                .operations
                .values_mut()
                .filter_map(|op| {
                    if !op.delivery.deadline.is_some_and(|due| due <= now) {
                        return None;
                    }
                    op.delivery.retries += 1;
                    op.delivery.schedule(now);
                    Some(op.clone())
                })
                .collect::<Vec<_>>()
        };
        for op in due {
            self.event(
                "core-close-redelivery",
                json!({"windows":op.delivery.waiting, "operation":op}),
            );
        }
    }
    fn close_input_timeout(self: &Arc<Self>, id: &str, round: u64) {
        let mut ui = self.ui_state();
        if let Some(op) = ui.lifecycle.operations.get_mut(id) {
            if op.input_round == round
                && matches!(op.phase, Phase::Preparing | Phase::Deciding)
                && op.inputs.values().any(Option::is_none)
            {
                op.input_deadline =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(45));
            }
        }
        drop(ui);
        self.wake_background();
    }
    pub(crate) fn expire_close_inputs(self: &Arc<Self>, now: std::time::Instant) {
        self.redeliver_close_changes(now);
        let expired = {
            let mut ui = self.ui_state();
            ui.lifecycle.reap();
            ui.lifecycle
                .operations
                .values_mut()
                .filter_map(|op| {
                    if op.adopted_by.is_some()
                        || !matches!(op.phase, Phase::Preparing | Phase::Deciding)
                        || !op.input_deadline.is_some_and(|deadline| deadline <= now)
                    {
                        return None;
                    }
                    op.input_deadline = None;
                    Some((
                        op.id.clone(),
                        op.input_round,
                        op.inputs
                            .iter()
                            .filter(|(_, v)| v.is_none())
                            .map(|(w, _)| w.clone())
                            .collect::<Vec<_>>(),
                    ))
                })
                .collect::<Vec<_>>()
        };
        for (id, round, windows) in expired {
            for window in windows {
                let _ = self.close_report_inputs(
                    &window,
                    &id,
                    round,
                    json!({"error":self.text("close.inputsIncomplete", &json!({}), "窗口输入同步未完成，请返回处理或明确放弃"),"unconfirmed":true}),
                );
            }
        }
    }
}
