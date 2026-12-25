//! Applying saved connection configuration uses the existing lifecycle reservation.
use super::*;
use crate::{
    lifecycle::Phase,
    servers::{change::PreparedCatalogChange, CatalogChange, ServerStore},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedConnection {
    pub server_id: String,
    pub attempt_id: String,
    pub context: Option<Context>,
    pub window_id: String,
    pub endpoint: String,
    pub state: String,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationApply {
    pub saved: bool,
    pub selected_id: Option<String>,
    pub targets: Vec<AffectedConnection>,
    #[serde(skip)]
    pub(crate) records: Vec<String>,
    #[serde(skip)]
    pub(crate) fingerprint: String,
    #[serde(skip)]
    pub(crate) prepared: Option<Arc<PreparedCatalogChange>>,
}

impl Connections {
    pub(crate) fn change_impact(
        &self,
        store: &ServerStore,
        prepared: &PreparedCatalogChange,
    ) -> Vec<AffectedConnection> {
        Self::change_impact_locked(&self.registry.lock().unwrap(), store, prepared)
    }
    pub(crate) fn change_impact_locked(
        registry: &registry::Registry,
        store: &ServerStore,
        prepared: &PreparedCatalogChange,
    ) -> Vec<AffectedConnection> {
        let mut affected = Vec::new();
        for a in registry.attempts().filter(|a| !a.done.is_cancelled()) {
            let view = a.view();
            if !matches!(view.state.as_str(), "connected" | "connecting") {
                continue;
            }
            let next = prepared.snapshot(store, &view.server_id);
            let same = next.as_ref().is_ok_and(|next| {
                next.identity == a.identity
                    && next.record_ids() == a.record_ids
                    && store
                        .connection_snapshot(&view.server_id)
                        .is_ok_and(|old| old.same_connection(next))
            });
            if !same {
                affected.push(AffectedConnection {
                    server_id: view.server_id,
                    attempt_id: view.attempt_id,
                    context: view.context.or_else(|| a.expected_context.clone()),
                    window_id: view.window_id,
                    endpoint: view.endpoint,
                    state: "pending".into(),
                    error: None,
                });
            }
        }
        affected.sort_by(|a, b| a.server_id.cmp(&b.server_id));
        affected
    }
}

impl AppCore {
    pub fn connection_configuration_request(
        &self,
        window: &str,
        request: &str,
    ) -> Option<crate::lifecycle::Operation> {
        self.ui_state()
            .lifecycle
            .operations
            .values()
            .find(|op| {
                op.window == window && op.request == request && op.configuration_apply.is_some()
            })
            .cloned()
    }

    pub(crate) fn interrupt_configuration_for_close(
        self: &Arc<Self>,
        window: &str,
        target: &crate::lifecycle::Target,
    ) -> Result<(), String> {
        use crate::lifecycle::Target;
        if matches!(target, Target::Connections { .. }) {
            return Ok(());
        }
        let affected: Vec<_> = self
            .ui_state()
            .lifecycle
            .operations
            .values()
            .filter(|op| {
                if op.configuration_apply.is_none()
                    || op.phase.terminal()
                    || op.adopted_by.is_some()
                {
                    return false;
                }
                match target {
                    Target::Application { .. } => true,
                    Target::Window { id } => op.inputs.contains_key(id),
                    Target::Workspace { id } | Target::Host { id } => op.workspaces.contains(id),
                    Target::Group { workspace_id, .. } => op.workspaces.contains(workspace_id),
                    Target::Views { ids } => op.views.iter().any(|id| ids.contains(id)),
                    Target::Connections { .. } => false,
                }
            })
            .cloned()
            .collect();
        if affected.is_empty() {
            return Ok(());
        }
        {
            let state = self.workbench_state();
            match target {
                Target::Workspace { id }
                | Target::Host { id }
                | Target::Group {
                    workspace_id: id, ..
                } if !state.workspaces.contains(window, id) => {
                    return Err("工作区不属于此窗口".into())
                }
                Target::Window { id } if id != window => return Err("窗口不属于此关闭请求".into()),
                Target::Views { ids }
                    if ids.iter().any(|id| {
                        state.ui.resource_view(id).is_err()
                            || state.ui.resource_view(id).ok().is_some_and(|v| {
                                state.ui.workspaces[&v.context.workspace_id]
                                    .view_window(id)
                                    .as_deref()
                                    != Some(window)
                            })
                    }) =>
                {
                    return Err("页面不属于此窗口".into())
                }
                _ => {}
            }
        }
        for op in affected {
            // One original worker finishes the resource cleanup; close never runs a second disposer.
            self.close_decide(&op.window, &op.id, op.decision_revision, "cancel")?;
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let current = self.operation(&op.id);
                if current.phase.terminal() {
                    break;
                }
                if !current.working || Instant::now() >= deadline {
                    return Err(self.text(
                        "connectionChange.finishBeforeClose",
                        &json!({}),
                        "连接配置切换仍在收尾，请先完成原操作的清理后再关闭",
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = window;
        Ok(())
    }
    pub fn preview_catalog_change(
        &self,
        revision: u64,
        change: CatalogChange,
    ) -> Result<Value, String> {
        let store = self.servers.lock().unwrap();
        let prepared = self
            .prepare_catalog_change(&store, revision, change)
            .map_err(|e| e.message)?;
        let targets = self.connections.change_impact(&store, &prepared);
        Ok(json!({"revision":revision,"unchanged":prepared.unchanged,"targets":targets}))
    }
    pub fn apply_connection_configuration(
        self: &Arc<Self>,
        window: &str,
        request: &str,
        revision: u64,
        change: CatalogChange,
        expected: Vec<AffectedConnection>,
    ) -> Result<Value, String> {
        let fingerprint: String = Sha256::digest(
            serde_json::to_vec(&json!([revision, change, expected])).map_err(|e| e.to_string())?,
        )
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
        if let Some(op) = self
            .ui_state()
            .lifecycle
            .operations
            .values()
            .find(|o| o.window == window && o.request == request)
            .cloned()
        {
            if op
                .configuration_apply
                .as_ref()
                .is_none_or(|apply| apply.fingerprint != fingerprint)
            {
                return Err("requestConflict".into());
            }
            return Ok(json!({"state":"accepted","operation":op}));
        }
        let store = self.servers.lock().unwrap();
        let prepared = self
            .prepare_catalog_change(&store, revision, change)
            .map_err(|e| e.message)?;
        let targets = self.connections.change_impact(&store, &prepared);
        if targets != expected {
            return Ok(
                json!({"state":"requiresReview","preview":{"revision":revision,"unchanged":prepared.unchanged,"targets":targets}}),
            );
        }
        let apply = ConfigurationApply {
            fingerprint,
            saved: false,
            selected_id: prepared.selected_id.clone(),
            records: prepared.changed_records(&store),
            targets,
            prepared: Some(Arc::new(prepared)),
        };
        drop(store);
        let operation = self.prepare_connection_configuration(window, request, apply)?;
        Ok(json!({"state":"accepted","operation":operation}))
    }

    pub(crate) fn commit_connection_configuration(&self, id: &str) -> Result<(), String> {
        let op = self.operation(id);
        let apply = op
            .configuration_apply
            .as_ref()
            .ok_or("connectionChangeMissing")?;
        if apply.saved {
            return Ok(());
        }
        let prepared = apply.prepared.as_ref().ok_or("connectionChangeMissing")?;
        self.commit_prepared_catalog(prepared)?;
        self.close_mutate(id, |op| {
            let apply = op.configuration_apply.as_mut().unwrap();
            apply.saved = true;
            apply.prepared = None;
        });
        self.publish_catalog_changed();
        Ok(())
    }

    fn configuration_target_result(
        &self,
        id: &str,
        server: &str,
        state: &str,
        error: Option<String>,
    ) {
        let finished_views: Vec<_> = self
            .close_views(id)
            .into_iter()
            .filter(|view| view.context.server_id == server)
            .map(|view| view.id)
            .collect();
        self.close_mutate(id, |op| {
            let target = op
                .configuration_apply
                .as_mut()
                .unwrap()
                .targets
                .iter_mut()
                .find(|t| t.server_id == server)
                .unwrap();
            target.state = state.into();
            target.error = error;
            if matches!(state, "connected" | "failed" | "cancelled") {
                if let Some(context) = &target.context {
                    op.ending_workspaces.retain(|w| *w != context.workspace_id);
                }
                op.views.retain(|view| !finished_views.contains(view));
            }
        });
        self.workspace_changed();
    }

    pub(crate) fn execute_connection_configuration(&self, id: &str) -> Result<(), String> {
        let op = self.operation(id);
        let targets = op
            .configuration_apply
            .as_ref()
            .ok_or("connectionChangeMissing")?
            .targets
            .clone();
        for target in targets {
            if matches!(target.state.as_str(), "connected" | "failed" | "cancelled") {
                continue;
            }
            let old = self
                .connections
                .registry
                .lock()
                .unwrap()
                .attempt(&target.server_id)
                .cloned()
                .ok_or("connectionAttemptMissing")?;
            let views: Vec<_> = self
                .close_views(id)
                .into_iter()
                .filter(|view| view.context.server_id == target.server_id)
                .collect();
            let policy = |view: &crate::component_ui::View| {
                self.ui_state()
                    .definitions
                    .get(&view.definition_key)
                    .and_then(|d| d.definition.connection_change.clone())
            };
            for view in &views {
                if self.operation(id).disposed.contains(&view.id) {
                    continue;
                }
                let receipt = self.operation(id).dispose_requests.get(&view.id).cloned();
                let result = receipt
                    .as_ref()
                    .and_then(|receipt| receipt.lock().unwrap().clone());
                match result {
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.to_string()),
                    None if receipt.is_some() => {
                        return Err(self.text(
                            "connectionChange.endUnknown",
                            &json!({"title":view.title}),
                            "{title} 的连接结束结果尚未确认，请继续核对原操作",
                        ))
                    }
                    None => {
                        let receipt = Arc::new(Mutex::new(None));
                        self.close_mutate(id, |op| {
                            op.dispose_requests.insert(view.id.clone(), receipt.clone());
                        });
                        self.ui_plugin_call_observed(
                            view,
                            "ui.endConnection",
                            json!({"operationId":id}),
                            Some(receipt),
                            Duration::from_secs(5),
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
                {
                    let mut ui = self.ui_state();
                    let _ = ui.update_metadata(&view.id, &json!({"dirty":false,"busy":false}));
                }
                self.close_mutate(id, |op| op.disposed.push(view.id.clone()));
            }
            // Retain display data in its original resource; execution never changes Owner.
            let retained: Vec<_> = views
                .iter()
                .filter(|view| policy(view).as_deref() == Some("retain"))
                .map(|view| view.id.clone())
                .collect();
            if let Some(context) = &target.context {
                let mut state = self.workbench_state();
                let original = state
                    .workspaces
                    .target_workspace(context)
                    .ok()
                    .and_then(|w| w.connection_target.clone());
                if let Some(original) = original {
                    if let Some(workspace) = state.ui.workspaces.get_mut(&context.workspace_id) {
                        for view in workspace
                            .views
                            .iter_mut()
                            .filter(|v| retained.contains(&v.id))
                        {
                            view.ended_target = Some(original.clone());
                        }
                    }
                }
            }
            self.terminals.retire(|o| retained.contains(&o.view));
            self.files.retire(|o| retained.contains(&o.view));
            let relevant = |owner: &crate::resource_owner::Owner| {
                target.context.as_ref() == Some(&owner.context)
            };
            self.terminals
                .cancel(|o| relevant(o) && !retained.contains(&o.view));
            self.files
                .cancel(|o| relevant(o) && !retained.contains(&o.view));
            self.executions.stop(relevant);
            self.command_processes.stop(relevant);
            self.network.cancel(relevant);
            old.request_stop(StopIntent::ConfigurationChanged);
            self.wait_resources(relevant, Duration::from_secs(6))?;
            self.wait_calls(id, &views, Duration::from_secs(6))?;
            tauri::async_runtime::block_on(async {
                tokio::time::timeout(Duration::from_secs(6), old.done.cancelled())
                    .await
                    .map_err(|_| {
                        self.text(
                            "connectionChange.cleanupPending",
                            &json!({}),
                            "旧连接仍在清理，请继续完成原操作",
                        )
                    })
            })?;
            if self.operation(id).cancel || self.is_closing() {
                self.configuration_target_result(id, &target.server_id, "cancelled", None);
                continue;
            }
            if target
                .context
                .as_ref()
                .is_some_and(|context| self.workspace_state().validate_identity(context).is_err())
            {
                self.configuration_target_result(id, &target.server_id, "cancelled", None);
                continue;
            }
            let core = old.core.upgrade().ok_or("coreUnavailable")?;
            self.close_mutate(id, |op| {
                op.configuration_apply
                    .as_mut()
                    .unwrap()
                    .targets
                    .iter_mut()
                    .find(|t| t.server_id == target.server_id)
                    .unwrap()
                    .state = "connecting".into();
            });
            let window = self.operation(id).window;
            let start = core.select_connection(
                &window,
                &target.server_id,
                None,
                target.context.as_ref().map(super::Expected::Workspace),
                Some(id),
            );
            let attempt = match start {
                Ok(start) => self
                    .connections
                    .registry
                    .lock()
                    .unwrap()
                    .attempt(&start.server_id)
                    .cloned()
                    .ok_or("connectionAttemptMissing")?,
                Err(error) => {
                    self.configuration_target_result(
                        id,
                        &target.server_id,
                        "failed",
                        Some(error.localized(self.locale().language).message),
                    );
                    continue;
                }
            };
            tauri::async_runtime::block_on(async {
                loop {
                    let changed = self.connections.configuration_changed.notified();
                    let progress = attempt.progress.notified();
                    if attempt.view().state != "connecting" || attempt.done.is_cancelled() {
                        break;
                    }
                    if self.operation(id).cancel || self.is_closing() {
                        attempt.request_stop(StopIntent::Attempt);
                    }
                    tokio::select! {_=attempt.done.cancelled()=>break, _=progress=>{}, _=changed=>{} }
                }
            });
            let result = attempt.view();
            let state = if result.state == "connected" {
                "connected"
            } else if result.state == "cancelled" {
                "cancelled"
            } else {
                "failed"
            };
            self.configuration_target_result(
                id,
                &target.server_id,
                state,
                result.error.map(|e| e.message),
            );
        }
        self.close_mutate(id, |op| {
            op.phase = Phase::Completed;
            op.working = false;
            op.ended_at = Some(crate::core::now());
        });
        self.workspace_changed();
        Ok(())
    }
}
