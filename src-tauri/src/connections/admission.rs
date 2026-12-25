//! Short, ordered commit of a verified transport into the existing workspace identity.
use super::*;
use crate::workspaces::{Layout, Workspace};

impl AppCore {
    pub(super) fn adopt_connection(
        &self,
        a: &Arc<Attempt>,
        profile: &Profile,
        authenticated: &Profile,
        session: Arc<route::Session>,
    ) -> Result<Context, Error> {
        let mut servers = self.servers.lock().unwrap();
        if !servers
            .connection_snapshot_localized(self.locale().language, &profile.server_id)
            .is_ok_and(|p| p.matches(profile))
        {
            return Err(Error::source(
                "profileChanged",
                "profileChanged",
                serde_json::json!({}),
                "连接资料已修改，请重新连接",
            ));
        }
        let mut registry = self.connections.registry.lock().unwrap();
        if self.is_closing()
            || a.cancel.is_cancelled()
            || !registry
                .attempt(&profile.server_id)
                .is_some_and(|current| Arc::ptr_eq(current, a))
        {
            return Err(Error::cancelled());
        }
        let mut _workbench = self.workbench_state();
        let crate::workbench::State {
            workspaces,
            ui,
            commands,
        } = &mut *_workbench;

        if session.is_closed()
            || a.cancel.is_cancelled()
            || ui.lifecycle.window_closing(&a.source_window)
        {
            return Err(Error::cancelled());
        }
        if ui.lifecycle.connection_reserved(
            &profile.server_id,
            &profile.record_ids(),
            a.apply_operation.as_deref(),
        ) {
            return Err(Error::new("configurationChanging", "连接配置正在应用"));
        }
        let existing = workspaces.by_server(&profile.server_id).cloned();
        if existing.as_ref().map(|w| &w.context) != a.expected_context.as_ref() {
            return Err(Error::source(
                "workspaceChanged",
                "workspaceChanged",
                serde_json::json!({}),
                "工作区已关闭或会话已改变",
            ));
        }
        if existing
            .as_ref()
            .is_some_and(|w| ui.frozen(&w.context.workspace_id) && a.apply_operation.is_none())
        {
            return Err(Error::source(
                "workspaceClosing",
                "workspaceClosing",
                serde_json::json!({}),
                "工作区正在关闭",
            ));
        }
        workspaces
            .projection(&a.source_window)
            .map_err(|_| Error::cancelled())?;
        let saved = servers
            .save_connection_credentials_localized(self.locale().language, authenticated)
            .map_err(|message| {
                Error::source(
                    "credentialsSave",
                    "credentialsSave",
                    serde_json::json!({"message":message}),
                    "认证已成功，但保存连接凭据失败：{message}。请重试连接。",
                )
            })?;
        let identity = servers
            .connection_snapshot_localized(self.locale().language, &profile.server_id)
            .map_err(|message| Error::new("profileChanged", message))?
            .identity;
        let target = session.target.clone();
        let endpoint = target.workspace_endpoint();
        let next_context = if let Some(w) = &existing {
            workspaces
                .reconnect_context(&w.context, a.view().attempt_id)
                .map_err(|message| Error::new("workspaceChanged", message))?
        } else {
            Context {
                workspace_id: self.next_id(),
                server_id: profile.server_id.clone(),
                connection_id: a.view().attempt_id,
                generation: 1,
            }
        };
        let name = servers
            .workspace_names()
            .remove(&profile.server_id)
            .ok_or_else(|| {
                Error::source(
                    "profileChanged",
                    "serverDeleted",
                    serde_json::json!({}),
                    "服务器资料已删除",
                )
            })?;
        // Reserve the fallible shared scope before committing the workspace/session identity.
        self.shared_state
            .adopt_scope(next_context.clone(), Instant::now())
            .map_err(|e| Error::new(e.code, e.message))?;
        let context = if let Some(w) = existing {
            let context = workspaces
                .reconnect(
                    &w.context,
                    a.view().attempt_id,
                    endpoint,
                    Some(target.clone()),
                )
                .expect("reconnect identity validated under the workbench lock");
            workspaces.set_target_identity(&context.workspace_id, identity);
            commands.invalidate_context(
                &w.context,
                &localization::text(
                    self.locale().language,
                    "generationChanged",
                    &serde_json::json!({}),
                    "连接代次已改变",
                ),
            );
            commands.retain_contexts(&workspaces.contexts());
            ui.rebind_context(&context);
            a.state.lock().unwrap().view.window_id = w.window_id;
            context
        } else {
            let (left_width, right_width) = ui.widths();
            let context = next_context;
            workspaces.adopt(Workspace {
                context: context.clone(),
                name,
                endpoint,
                connected: true,
                target_identity: Some(identity),
                connection_target: Some(target),
                window_id: a.source_window.clone(),
                layout: Layout {
                    left_width,
                    right_width,
                    ..Layout::default()
                },
                view_ids: vec![],
                active_view_id: None,
            });
            a.state.lock().unwrap().view.window_id = a.source_window.clone();
            context
        };
        *a.session.lock().unwrap() = Some(session);
        self.sync_shared_ui_locked(&ui);
        {
            let mut s = a.state.lock().unwrap();
            s.view.context = Some(context.clone());
            s.view.state = "connected".into();
            s.view.stage = "connected".into();
        }
        registry.freeze(&a.view(), self.locale().language);
        registry
            .current
            .get_mut(&profile.server_id)
            .unwrap()
            .last_disconnection = None;
        drop(_workbench);
        drop(registry);
        drop(servers);
        if saved {
            self.event("server-catalog-changed", serde_json::Value::Null);
        }
        self.workspace_changed();
        self.log(None,"info",&localization::text(self.locale().language,"authenticated",&serde_json::json!({}),"远程连接已通过认证"),Some(serde_json::json!({"serverId":profile.server_id,"connectionId":context.connection_id,"nodeCount":profile.nodes.len()})));
        Ok(context)
    }
}
