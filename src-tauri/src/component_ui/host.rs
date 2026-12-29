//! Native plugin resources, RPC requests and mounted UI surfaces.
use super::*;

#[derive(PartialEq)]
enum MountRole {
    Active,
    Candidate(String, Option<crate::workbench_move::Phase>),
}

impl crate::workbench::State {
    fn mount_role(&self, window: &str, view: &View) -> Option<MountRole> {
        let ui = &self.ui;
        let workspace = &view.context.workspace_id;
        let w = ui.workspaces.get(workspace)?;
        let definition = ui.definitions.get(&view.definition_key)?;
        if !definition.available
            || definition.plugin_instance_id != view.plugin_instance_id
            || !ui.view(&view.id).is_ok_and(|v| v.same_binding(view))
            || (view.ended_target.is_none()
                && self.workspaces.validate_identity(&view.context).is_err())
        {
            return None;
        }
        if self.workspaces.contains(window, workspace)
            && w.hosts
                .get(window)
                .is_some_and(|host| host.contains(&view.id))
        {
            if ui
                .surfaces
                .values()
                .any(|s| s.window == window && s.view == view.id && s.phase == SurfacePhase::Frozen)
            {
                return None;
            }
            return Some(MountRole::Active);
        }
        if let Some(t) = ui
            .transfers
            .values()
            .find(|t| t.movement.target == window && t.views.contains(&view.id))
        {
            return Some(MountRole::Candidate(
                t.movement.token.clone(),
                Some(t.phase),
            ));
        }
        let m = self.workspaces.pending_for_workspace(window, workspace)?;
        (!ui.transfers.contains_key(&m.token) && w.host(&m.source).ok()?.contains(&view.id))
            .then_some(MountRole::Candidate(m.token, None))
    }
}

impl AppCore {
    pub(crate) fn surface_write_admission(
        &self,
        window: &str,
        token: &str,
    ) -> Result<std::sync::MutexGuard<'_, crate::workbench::State>, String> {
        let state = self.workbench_state();
        let s = state
            .ui
            .surfaces
            .get(token)
            .filter(|s| s.window == window && s.ready && s.phase == SurfacePhase::Active)
            .ok_or_else(|| {
                self.text(
                    "component.feedback.ui.input.ownership.changed",
                    &json!({}),
                    "界面输入权已改变",
                )
            })?;
        let v = state.ui.resource_view(&s.view)?;
        if v.ended_target.is_none() {
            state.workspaces.validate_identity(&v.context)?;
        }
        if state.ui.workspaces[&v.context.workspace_id]
            .view_window(&v.id)
            .as_deref()
            != Some(window)
            || !state.workspaces.contains(window, &v.context.workspace_id)
            || state.ui.lifecycle.view_frozen(&v.id)
                && !state.ui.lifecycle.view_input_allowed(&v.id, window)
        {
            return Err(self
                .text(
                    "component.feedback.the.page.moved.or.is.closing",
                    &json!({}),
                    "页面已移动或正在关闭",
                )
                .into());
        }
        Ok(state)
    }
    pub(crate) fn surface_call_admission(
        &self,
        window: &str,
        token: &str,
    ) -> Result<(View, crate::resource_tasks::Task), String> {
        let state = self.surface_write_admission(window, token)?;
        let surface = &state.ui.surfaces[token];
        let view = state.ui.resource_view(&surface.view)?.clone();
        let task = view.calls.enter_localized(self.locale().language)?;
        Ok((view, task))
    }
    pub fn ui_detach(&self, window: &str, token: &str) {
        let mut ui = self.ui_state();
        if ui.surfaces.get(token).is_some_and(|s| s.window == window) {
            ui.surfaces.remove(token);
            self.shared_state
                .remove_surface(window, token, std::time::Instant::now());
        }
    }
    pub(crate) fn ui_ready_surface(&self, view: &str) -> Option<(String, String)> {
        self.ui_state()
            .surfaces
            .iter()
            .find(|(_, s)| s.view == view && s.ready)
            .map(|(token, s)| (s.window.clone(), token.clone()))
    }
    pub(crate) fn ui_data_surface_ids(&self) -> HashSet<String> {
        self.ui_state().surfaces.keys().cloned().collect()
    }
    pub(crate) fn surface_end(
        &self,
        window: &str,
        token: &str,
    ) -> Result<tokio_util::sync::CancellationToken, String> {
        self.ui_state()
            .surfaces
            .get(token)
            .filter(|s| s.window == window)
            .map(|s| s.lifetime.0.clone())
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.ui.mount.expired",
                    &json!({}),
                    "界面挂载已失效",
                )
            })
    }
    pub(crate) fn ui_data_view(&self, window: &str, token: &str) -> Result<View, String> {
        let ui = self.ui_state();
        let s = ui
            .surfaces
            .get(token)
            .filter(|s| s.window == window)
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.ui.mount.expired",
                    &json!({}),
                    "界面挂载已失效",
                )
            })?;
        Ok(ui.view(&s.view)?.clone())
    }
    pub(crate) fn ui_data_writable(&self, window: &str, token: &str) -> Result<View, String> {
        let state = self.surface_write_admission(window, token)?;
        Ok(state
            .ui
            .resource_view(&state.ui.surfaces[token].view)?
            .clone())
    }
    pub fn ui_process_update(
        &self,
        plugin: &str,
        instance: &str,
        params: &Value,
    ) -> Result<Value, String> {
        let id = params["viewId"].as_str().ok_or_else(|| {
            self.text(
                "component.feedback.viewid.is.missing",
                &json!({}),
                "缺少 viewId",
            )
        })?;
        let mut ui = self.ui_state();
        let v = ui.view(id)?;
        if v.plugin_id != plugin || v.plugin_instance_id != instance {
            return Err(self
                .text(
                    "component.feedback.the.component.does.not.belong.to.this.plugin.instance",
                    &json!({}),
                    "组件不属于此插件实例",
                )
                .into());
        }
        let changed = ui.apply_metadata(id, &params["metadata"], MetadataSource::Push)?;
        drop(ui);
        if changed {
            self.workspace_changed();
        }
        Ok(json!({"accepted":true}))
    }
    pub(crate) fn ui_plugin_call(
        &self,
        view: &View,
        method: &str,
        data: Value,
    ) -> Result<Value, sodeck_plugin_protocol::ApiError> {
        self.ui_plugin_call_observed(view, method, data, None, std::time::Duration::from_secs(5))
    }
    /// Each save or close recheck supersedes only pushes received before that call.
    pub(crate) fn ui_close_call(
        &self,
        view: &View,
        method: &str,
        data: Value,
        timeout: std::time::Duration,
    ) -> Result<Value, sodeck_plugin_protocol::ApiError> {
        let revision = self
            .ui_state()
            .resource_view(&view.id)?
            .busy_updates
            .revision;
        let reply = self.ui_plugin_call_observed(view, method, data, None, timeout)?;
        self.ui_state().apply_metadata(
            &view.id,
            &reply["metadata"],
            MetadataSource::Close(view, revision),
        )?;
        Ok(reply)
    }
    pub(crate) fn ui_create_view(
        &self,
        view: &View,
    ) -> Result<(), sodeck_plugin_protocol::ApiError> {
        let mut creation = view.creation.lock().unwrap();
        if let Some(result) = &*creation {
            return result.clone();
        }
        let result = self
            .ui_plugin_call(view, "ui.createView", Value::Null)
            .map(|_| ());
        *creation = Some(result.clone());
        drop(creation);
        self.notify_connection_change(&view.context.server_id);
        result
    }
    pub(crate) fn validate_background_view(
        &self,
        plugin: &str,
        instance: &str,
        view_type: &str,
    ) -> Result<(), String> {
        self.ui_state()
            .definitions
            .get(&format!("{plugin}:{view_type}"))
            .filter(|d| {
                d.available
                    && d.plugin_instance_id == instance
                    && d.definition.background_on_workspace
            })
            .map(|_| ())
            .ok_or(self.text(
                "component.feedback.the.ui.v2.background.view.declaration.does.not.exist",
                &json!({}),
                "UI v2 后台视图声明不存在",
            ))
    }
    pub(crate) fn background_creation(
        &self,
        plugin: &str,
        instance: &str,
        view_type: &str,
        context: &Context,
    ) -> Result<Value, String> {
        let view = {
            let state = self.workbench_state();
            if let Err(error) = state.workspaces.validate_identity(context) {
                return Ok(json!({"state":"stale","viewId":null,"error":error}));
            }
            let key = format!("{plugin}:{view_type}");
            let definition = state
                .ui
                .definitions
                .get(&key)
                .filter(|d| {
                    d.available
                        && d.plugin_instance_id == instance
                        && d.definition.background_on_workspace
                })
                .ok_or_else(|| {
                    self.text(
                        "component.feedback.the.background.view.declaration.does.not.exist",
                        &json!({}),
                        "后台视图声明不存在",
                    )
                })?;
            state
                .ui
                .workspaces
                .get(&context.workspace_id)
                .and_then(|w| {
                    w.views.iter().find(|v| {
                        v.definition_key == definition.key
                            && v.plugin_instance_id == instance
                            && v.context == *context
                    })
                })
                .cloned()
        };
        let Some(view) = view else {
            return Ok(json!({"state":"waiting","viewId":null}));
        };
        let value = match view.creation.try_lock() {
            Ok(c) => match &*c {
                None => json!({"state":"waiting"}),
                Some(Ok(())) => json!({"state":"created"}),
                Some(Err(error)) => json!({"state":"failed","error":error}),
            },
            Err(std::sync::TryLockError::WouldBlock) => json!({"state":"running"}),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(self
                    .text(
                        "component.feedback.background.creation.state.is.corrupted",
                        &json!({}),
                        "后台创建状态损坏",
                    )
                    .into())
            }
        };
        let state = self.workbench_state();
        let current = state.ui.resource_view(&view.id).ok();
        if state.workspaces.validate_identity(context).is_err()
            || !current.is_some_and(|v| {
                v.context == *context
                    && v.plugin_instance_id == instance
                    && std::sync::Arc::ptr_eq(&v.creation, &view.creation)
            })
        {
            return Ok(json!({"state":"stale","viewId":null}));
        }
        let mut value = value;
        value["viewId"] = json!(view.id);
        Ok(value)
    }
    pub(crate) fn ui_plugin_call_observed(
        &self,
        view: &View,
        method: &str,
        data: Value,
        receipt: Option<crate::plugins::Receipt>,
        timeout: std::time::Duration,
    ) -> Result<Value, sodeck_plugin_protocol::ApiError> {
        let (instance, task) = self.admit_plugin_call(view, method).inspect_err(|error| {
            // No Observation exists before admission. Once handed off, only
            // the plugin transport owns the actual completion, even on timeout.
            if let Some(receipt) = &receipt {
                *receipt.lock().unwrap() = Some(Err(error.clone()));
            }
        })?;
        instance.request_observed(method, json!({"viewId":view.id,"viewType":view.definition_key.split(':').nth(1),"context":view.context,"resourceKey":view.resource_key,"params":view.params,"data":data}),Some(task),receipt, timeout)
    }
    fn admit_plugin_call(
        &self,
        view: &View,
        method: &str,
    ) -> Result<
        (
            std::sync::Arc<crate::plugins::Instance>,
            crate::resource_tasks::Task,
        ),
        sodeck_plugin_protocol::ApiError,
    > {
        let instance = self
            .instances
            .lock()
            .unwrap()
            .get(&view.plugin_id)
            .cloned()
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.plugin.is.not.running",
                    &json!({}),
                    "插件未运行",
                )
            })?;
        if instance.view().instance_id.as_ref() != Some(&view.plugin_instance_id) {
            return Err(self
                .text(
                    "component.feedback.the.plugin.instance.changed.reopen.the.component",
                    &json!({}),
                    "插件实例已更换，请重新打开组件",
                )
                .into());
        }
        let task = {
            let ui = self.ui_state();
            let current = ui.resource_view(&view.id)?;
            if !current.same_binding(view) {
                return Err(self
                    .text(
                        "component.feedback.the.component.context.changed",
                        &json!({}),
                        "组件上下文已改变",
                    )
                    .into());
            }
            if method == "ui.event"
                && ui
                    .surfaces
                    .values()
                    .filter(|s| s.view == view.id)
                    .all(|s| s.phase != SurfacePhase::Active)
            {
                return Err(self
                    .text(
                        "component.feedback.ui.input.ownership.changed",
                        &json!({}),
                        "界面输入权已改变",
                    )
                    .into());
            }
            if method == "ui.event" && ui.lifecycle.view_frozen(&view.id) {
                let input = method == "ui.event"
                    && ui.surfaces.values().any(|s| {
                        s.view == view.id && ui.lifecycle.view_input_allowed(&view.id, &s.window)
                    });
                if !input {
                    return Err(self
                        .text(
                            "component.feedback.the.component.is.closing",
                            &json!({}),
                            "组件正在关闭",
                        )
                        .into());
                }
            }
            view.calls.enter_localized(self.locale().language)?
        };
        Ok((instance, task))
    }
    pub fn ui_attach(
        &self,
        window: &str,
        id: &str,
    ) -> Result<Value, sodeck_plugin_protocol::ApiError> {
        let (view, role) = {
            let state = self.workbench_state();
            let view = state.ui.view(id)?.clone();
            let Some(role) = state.mount_role(window, &view) else {
                return Err(self
                    .text(
                        "component.feedback.the.component.does.not.belong.to.this.window",
                        &json!({}),
                        "组件不属于此窗口",
                    )
                    .into());
            };
            (view, role)
        };
        // Serialize the default getView + token commit for this binding only.
        // Never wait for another mount or plugin while holding workbench state.
        let _mount = view.attaching.lock().unwrap();
        let candidate = role != MountRole::Active;
        let token = self.next_id();
        if !candidate {
            self.ui_create_view(&view)?;
        }
        let data = self.ui_plugin_call(&view, "ui.getView", Value::Null)?;
        let mut state = self.workbench_state();
        if state.mount_role(window, &view).as_ref() != Some(&role) {
            return Err(self
                .text(
                    "component.feedback.the.workspace.moved.or.closed.while.mounting",
                    &json!({}),
                    "挂载期间工作区已移动或关闭",
                )
                .into());
        }

        let ui = &mut state.ui;
        if self.is_closing()
            || ui.lifecycle.window_closing(window)
            || (!candidate && ui.lifecycle.view_frozen(&view.id))
        {
            return Err(self
                .text(
                    "component.feedback.the.component.closed.or.its.context.changed",
                    &json!({}),
                    "组件已关闭或上下文已改变",
                )
                .into());
        }
        if !candidate {
            ui.apply_metadata(id, &data["metadata"], MetadataSource::Reply(&view))?;
        }
        ui.surfaces.retain(|previous, surface| {
            if surface.window != window || surface.view != id {
                return true;
            }
            // A remount replaces the token before the old surface can detach.
            self.shared_state
                .remove_surface(window, previous, std::time::Instant::now());
            false
        });
        ui.surfaces.insert(
            token.clone(),
            Surface {
                lifetime: SurfaceLifetime::default(),
                window: window.into(),
                view: id.into(),
                ready: false,
                changes: changes::Delivery::new(&self.view_deadlines, &token),
                phase: if candidate {
                    SurfacePhase::Candidate
                } else {
                    SurfacePhase::Active
                },
            },
        );
        let view = ui.resource_view(id)?;
        let mut capabilities = json!({"viewRead":true});
        if ui.definitions[&view.definition_key].view_changes {
            capabilities["viewChanged"] = json!(true);
        }
        Ok(
            json!({"inputEpoch":token,"surfaceId":token,"view":view,"data":data["data"],"readOnly":candidate,"connectionEnded":view.ended_target.is_some(),"capabilities":capabilities}),
        )
    }
    pub fn ui_surface_ready(&self, window: &str, token: &str) -> Result<(), String> {
        let mut ui = self.ui_state();
        let s = ui
            .surfaces
            .get_mut(token)
            .filter(|s| s.window == window)
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.ui.mount.expired",
                    &json!({}),
                    "界面挂载已失效",
                )
            })?;
        s.ready = true;
        Ok(())
    }
    /// Read local plugin view data without granting input or changing host metadata.
    pub fn ui_read(
        &self,
        window: &str,
        token: &str,
        query: Value,
    ) -> Result<Value, sodeck_plugin_protocol::ApiError> {
        if !query.is_object()
            || serde_json::to_vec(&query).map_err(|e| e.to_string())?.len() > 24 * 1024
        {
            return Err(self
                .text(
                    "component.feedback.read.only.page.queries.must.be.objects.of.at.most.24.kib",
                    &json!({}),
                    "只读页面查询必须为不超过 24 KiB 的对象",
                )
                .into());
        }
        let (view, _call, observe) = {
            let state = self.workbench_state();
            let ui = &state.ui;
            let surface = ui
                .surfaces
                .get(token)
                .filter(|s| s.window == window)
                .ok_or_else(|| {
                    self.text(
                        "component.feedback.the.ui.mount.expired",
                        &json!({}),
                        "界面挂载已失效",
                    )
                })?;
            let view = ui.resource_view(&surface.view)?.clone();
            // Preparation still permits non-observing reads, including
            // handoff candidates. Do not admit new reads after drain starts.
            if ui.lifecycle.view_disposing(&view.id) {
                return Err(self
                    .text(
                        "component.feedback.the.component.is.closing",
                        &json!({}),
                        "组件正在关闭",
                    )
                    .into());
            }
            if view.calls.active() >= 16 {
                return Err(self.text("component.feedback.the.limit.for.concurrent.read.only.page.queries.has.been.reached",&json!({}),"只读页面查询达到在途上限").into());
            }
            let call = view.calls.enter_localized(self.locale().language)?;
            let observe = state.observation_token(&view) == Some(token);
            (view, call, observe)
        };
        let mut data = json!({"read":query});
        if observe {
            data["observe"] = json!(true);
        }
        let response = self.ui_plugin_call(&view, "ui.getView", data)?;
        let ui = self.ui_state();
        let current = ui
            .surfaces
            .get(token)
            .filter(|s| s.window == window && s.view == view.id)
            .and_then(|s| ui.resource_view(&s.view).ok())
            .filter(|v| v.same_binding(&view));
        if current.is_none() {
            return Err(self.text("component.feedback.the.original.ui.or.context.expired.before.the.read.only.query.returned",&json!({}),"只读查询返回时原界面或上下文已失效").into());
        }
        let data = response["data"].clone();
        if serde_json::to_vec(&data).map_err(|e| e.to_string())?.len() > 24 * 1024 {
            return Err(self.text(
                "component.feedback.the.read.only.page.response.exceeds.24.kib.read.it.in.chunks",
                &json!({}),
                "只读页面回复超过 24 KiB，请分块读取",
            ).into());
        }
        Ok(data)
    }
    pub fn ui_event(
        &self,
        window: &str,
        token: &str,
        event: Value,
    ) -> Result<Value, sodeck_plugin_protocol::ApiError> {
        if serde_json::to_vec(&event).map_err(|e| e.to_string())?.len() > 24 * 1024 {
            return Err(self.text("component.feedback.ui.events.exceed.24.kib.this.interface.does.not.carry.file.or.terminal.streams",&json!({}),"UI 事件超过 24 KiB；该接口不用于文件或终端数据流").into());
        }
        let (view, _call) = self.surface_call_admission(window, token)?;
        let response = self.ui_plugin_call(&view, "ui.event", event)?;
        let changed = self.ui_state().apply_metadata(
            &view.id,
            &response["metadata"],
            MetadataSource::Reply(&view),
        )?;
        if changed {
            self.workspace_changed();
        }
        Ok(response["data"].clone())
    }
    pub fn ui_resource(
        &self,
        plugin: &str,
        relative: &str,
    ) -> Result<(Vec<u8>, &'static str), String> {
        let instance = self
            .instances
            .lock()
            .unwrap()
            .get(plugin)
            .cloned()
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.plugin.is.not.running",
                    &json!({}),
                    "插件未运行",
                )
            })?;
        let p = instance.view();
        if p.status != PluginStatus::Running || p.manifest.ui.is_none() {
            return Err(self
                .text(
                    "component.feedback.the.plugin.ui.is.unavailable",
                    &json!({}),
                    "插件界面不可用",
                )
                .into());
        }
        let path = resource_localized(self.locale().language, &p.directory, relative)?;
        if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 16 * 1024 * 1024 {
            return Err(self
                .text(
                    "component.feedback.a.single.ui.resource.exceeds.16.mib",
                    &json!({}),
                    "单个界面资源超过 16 MiB",
                )
                .into());
        }
        let mime = match path.extension().and_then(|s| s.to_str()).unwrap_or("") {
            "html" => "text/html; charset=utf-8",
            "js" | "mjs" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "woff2" => "font/woff2",
            "json" => "application/json",
            _ => "application/octet-stream",
        };
        Ok((fs::read(path).map_err(|e| e.to_string())?, mime))
    }
}
