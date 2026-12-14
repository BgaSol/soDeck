//! Ephemeral workspace ownership. No transport, credentials or DOM lives here.
use crate::AppCore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub use sodeck_plugin_protocol::Context;

/// Non-sensitive identity of an authenticated connection, retained by its workspace.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConnectionTarget {
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
}
impl ConnectionTarget {
    pub fn endpoint(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("{host}:{}", self.port)
    }
    pub(crate) fn workspace_endpoint(&self) -> String {
        match &self.username {
            Some(username) => format!("{username}@{}", self.endpoint()),
            None => self.endpoint(),
        }
    }
}

/// Constructed by the connection service, never by a frontend command.
pub struct ConnectedSession {
    pub server_id: String,
    pub connection_id: String,
    pub endpoint: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub left_open: bool,
    pub right_open: bool,
    pub left_width: u16,
    pub right_width: u16,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            left_open: true,
            right_open: false,
            left_width: 280,
            right_width: 280,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub context: Context,
    pub name: String,
    pub endpoint: String,
    pub connected: bool,
    #[serde(skip)]
    pub(crate) target_identity: Option<String>,
    #[serde(skip)]
    pub(crate) connection_target: Option<ConnectionTarget>,
    pub window_id: String,
    pub layout: Layout,
    // These are reserved component slots, not running plugins.
    pub view_ids: Vec<String>,
    pub active_view_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceWindow {
    pub id: String,
    pub role: String,
    pub workspace_ids: Vec<String>,
    /// None selects the fixed catalog in main; secondary windows have no catalog.
    pub active_workspace: Option<String>,
    pub ready: bool,
    #[serde(skip)]
    created_order: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Projection {
    pub revision: u64,
    pub window: WorkspaceWindow,
    pub workspaces: Vec<Workspace>,
    pub incoming: Option<Workspace>,
    pub incoming_workspaces: Vec<Workspace>,
    pub windows: Vec<WorkspaceWindow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LayoutCommit {
    pub revision: u64,
    pub layout: Layout,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub token: String,
    pub workspace_id: String,
    pub source: String,
    pub target: String,
    pub index: usize,
}

#[derive(Clone)]
pub struct Runtime {
    language: crate::localization::Language,
    revision: u64,
    pub(crate) windows: HashMap<String, WorkspaceWindow>,
    workspaces: HashMap<String, Workspace>,
    pending: HashMap<String, Move>,
    host_order: HashMap<(String, String), u64>,
}
impl Default for Runtime {
    fn default() -> Self {
        let main = WorkspaceWindow {
            id: "main".into(),
            role: "main".into(),
            workspace_ids: vec![],
            active_workspace: None,
            ready: false,
            created_order: 0,
        };
        Self {
            language: crate::localization::Language::ZhCn,
            revision: 0,
            windows: HashMap::from([("main".into(), main)]),
            workspaces: HashMap::new(),
            pending: HashMap::new(),
            host_order: HashMap::new(),
        }
    }
}

impl Runtime {
    pub(crate) fn set_ui_language(&mut self, language: crate::localization::Language) {
        self.language = language;
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn has_pending_moves(&self) -> bool {
        !self.pending.is_empty()
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn desktop_entry_windows(&self) -> Vec<String> {
        self.windows
            .values()
            .filter(|w| {
                w.id != "main"
                    && (!w.workspace_ids.is_empty()
                        || !self.pending.values().any(|m| m.target == w.id))
            })
            .map(|w| w.id.clone())
            .collect()
    }
    pub fn ids(&self) -> Vec<String> {
        self.workspaces.keys().cloned().collect()
    }
    pub(crate) fn contexts(&self) -> Vec<Context> {
        self.workspaces
            .values()
            .map(|w| w.context.clone())
            .collect()
    }
    pub fn names(&self) -> HashMap<String, String> {
        self.workspaces
            .iter()
            .map(|(id, w)| (id.clone(), w.name.clone()))
            .collect()
    }
    pub fn validate_owned(&self, window: &str, context: &Context) -> Result<(), String> {
        self.validate_identity(context)?;
        self.owned(window, &context.workspace_id).map(|_| ())
    }
    pub(crate) fn by_server(&self, server: &str) -> Option<&Workspace> {
        self.workspaces
            .values()
            .find(|w| w.context.server_id == server)
    }
    pub(crate) fn set_target_identity(&mut self, id: &str, identity: String) {
        if let Some(w) = self.workspaces.get_mut(id) {
            w.target_identity = Some(identity);
        }
    }
    pub(crate) fn adopt(&mut self, workspace: Workspace) {
        let id = workspace.context.workspace_id.clone();
        self.host_order
            .insert((id.clone(), workspace.window_id.clone()), self.revision + 1);
        let owner = self.windows.get_mut(&workspace.window_id).unwrap();
        owner.workspace_ids.push(id.clone());
        self.workspaces.insert(id, workspace);
        self.revision += 1;
    }
    pub fn projection(&self, window: &str) -> Result<Projection, String> {
        let win = self
            .windows
            .get(window)
            .ok_or_else(|| {
                crate::localization::text(
                    self.language,
                    "workspace.windowClosed",
                    &serde_json::json!({}),
                    "窗口已关闭",
                )
            })?
            .clone();
        let mut moves: Vec<_> = self
            .pending
            .values()
            .filter(|m| m.target == window)
            .collect();
        moves.sort_by_key(|m| (m.index, &m.workspace_id));
        let mut incoming_workspaces = Vec::new();
        for m in moves {
            if !incoming_workspaces
                .iter()
                .any(|w: &Workspace| w.context.workspace_id == m.workspace_id)
            {
                if let Some(w) = self.workspaces.get(&m.workspace_id) {
                    incoming_workspaces.push(w.clone());
                }
            }
        }
        let mut windows: Vec<_> = self.windows.values().cloned().collect();
        windows.sort_by_key(|w| w.created_order);
        Ok(Projection {
            revision: self.revision,
            workspaces: win
                .workspace_ids
                .iter()
                .filter_map(|id| self.workspaces.get(id).cloned())
                .collect(),
            incoming: incoming_workspaces.first().cloned(),
            incoming_workspaces,
            windows,
            window: win,
        })
    }
    pub fn register(&mut self, id: &str) -> Result<(), String> {
        if self.windows.contains_key(id) {
            return Err(crate::localization::text(
                self.language,
                "workspace.windowExists",
                &serde_json::json!({}),
                "窗口已存在",
            ));
        }
        self.windows.insert(
            id.into(),
            WorkspaceWindow {
                id: id.into(),
                role: "workspace".into(),
                workspace_ids: vec![],
                active_workspace: None,
                ready: false,
                created_order: self.revision + 1,
            },
        );
        self.revision += 1;
        Ok(())
    }
    pub fn ready(&mut self, window: &str) -> Result<(), String> {
        self.windows
            .get_mut(window)
            .ok_or_else(|| {
                crate::localization::text(
                    self.language,
                    "workspace.windowClosed",
                    &serde_json::json!({}),
                    "窗口已关闭",
                )
            })?
            .ready = true;
        Ok(())
    }
    pub fn is_ready(&self, window: &str) -> bool {
        self.windows.get(window).is_some_and(|w| w.ready)
    }
    fn owned(&self, window: &str, id: &str) -> Result<&Workspace, String> {
        self.workspaces
            .get(id)
            .filter(|_| self.contains(window, id))
            .ok_or_else(|| {
                crate::localization::text(
                    self.language,
                    "workspace.workspaceMoved",
                    &serde_json::json!({}),
                    "工作区已移动或关闭，请重新读取",
                )
            })
    }
    fn movable(&self, window: &str, id: &str) -> Result<(), String> {
        self.owned(window, id)?;
        if self.pending.values().any(|m| m.workspace_id == id) {
            return Err(crate::localization::text(
                self.language,
                "workspace.workspaceMoving",
                &serde_json::json!({}),
                "工作区正在移动",
            ));
        }
        Ok(())
    }
    pub fn activate(&mut self, window: &str, id: Option<&str>) -> Result<(), String> {
        if let Some(id) = id {
            self.owned(window, id)?;
        } else if window != "main" {
            return Err(crate::localization::text(
                self.language,
                "workspace.noCatalog",
                &serde_json::json!({}),
                "此窗口没有服务器管理页",
            ));
        }
        self.windows
            .get_mut(window)
            .ok_or_else(|| {
                crate::localization::text(
                    self.language,
                    "workspace.windowClosed",
                    &serde_json::json!({}),
                    "窗口已关闭",
                )
            })?
            .active_workspace = id.map(str::to_owned);
        self.revision += 1;
        Ok(())
    }
    pub fn layout(&mut self, window: &str, id: &str, layout: Layout) -> Result<(), String> {
        self.movable(window, id)?;
        if !(160..=480).contains(&layout.left_width) || !(160..=480).contains(&layout.right_width) {
            return Err(crate::localization::text(
                self.language,
                "workspace.panelWidth",
                &serde_json::json!({}),
                "面板宽度超出范围",
            ));
        }
        self.workspaces.get_mut(id).unwrap().layout = layout;
        self.revision += 1;
        Ok(())
    }
    pub fn prepare(
        &mut self,
        source: &str,
        id: &str,
        target: &str,
        index: usize,
        token: String,
    ) -> Result<Move, String> {
        self.movable(source, id)?;
        if !self.windows.contains_key(target) {
            return Err(crate::localization::text(
                self.language,
                "workspace.targetClosed",
                &serde_json::json!({}),
                "目标窗口已关闭",
            ));
        }
        if self.pending.values().any(|m| m.target == target) {
            return Err(crate::localization::text(
                self.language,
                "workspace.targetBusy",
                &serde_json::json!({}),
                "目标窗口正在接收其他工作区",
            ));
        }
        let m = Move {
            token,
            workspace_id: id.into(),
            source: source.into(),
            target: target.into(),
            index,
        };
        self.pending.insert(m.token.clone(), m.clone());
        self.revision += 1;
        Ok(m)
    }
    pub(crate) fn reserve_transfer(&mut self, movement: Move) -> Result<(), String> {
        self.owned(&movement.source, &movement.workspace_id)?;
        if !self.windows.contains_key(&movement.target) {
            return Err(crate::localization::text(
                self.language,
                "workspace.targetClosed",
                &serde_json::json!({}),
                "目标窗口已关闭",
            ));
        }
        if self.pending.contains_key(&movement.token) {
            return Err(crate::localization::text(
                self.language,
                "workspace.moveExists",
                &serde_json::json!({}),
                "移动请求已存在",
            ));
        }
        self.pending.insert(movement.token.clone(), movement);
        self.revision += 1;
        Ok(())
    }
    pub(crate) fn has_move(&self, movement: &Move) -> bool {
        self.pending.get(&movement.token).is_some_and(|m| {
            m.source == movement.source
                && m.target == movement.target
                && m.workspace_id == movement.workspace_id
        })
    }
    pub(crate) fn pending_moves(&self) -> Vec<Move> {
        self.pending.values().cloned().collect()
    }
    pub fn cancel(&mut self, m: &Move) {
        if self
            .pending
            .get(&m.token)
            .is_some_and(|p| p.token == m.token)
        {
            self.pending.remove(&m.token);
            self.revision += 1;
        }
    }
    pub fn pending_move(&self, id: &str, source: &str) -> Option<Move> {
        self.pending
            .values()
            .find(|m| m.workspace_id == id && m.source == source)
            .cloned()
    }
    pub fn pending_for_target(&self, window: &str) -> Option<Move> {
        self.pending.values().find(|m| m.target == window).cloned()
    }
    pub(crate) fn pending_for_workspace(&self, window: &str, workspace: &str) -> Option<Move> {
        self.pending
            .values()
            .find(|m| m.target == window && m.workspace_id == workspace)
            .cloned()
    }
    pub fn contains(&self, window: &str, workspace: &str) -> bool {
        self.windows
            .get(window)
            .is_some_and(|w| w.workspace_ids.iter().any(|id| id == workspace))
    }
    pub fn host_windows(&self, workspace: &str) -> Vec<String> {
        let mut hosts: Vec<_> = self
            .windows
            .values()
            .filter(|w| w.workspace_ids.iter().any(|id| id == workspace))
            .collect();
        hosts.sort_by_key(|w| {
            self.host_order
                .get(&(workspace.into(), w.id.clone()))
                .copied()
                .unwrap_or(w.created_order)
        });
        hosts.into_iter().map(|w| w.id.clone()).collect()
    }
    pub fn add_host(&mut self, window: &str, workspace: &str, index: usize) -> Result<(), String> {
        if !self.workspaces.contains_key(workspace) {
            return Err(crate::localization::text(
                self.language,
                "workspace.workspaceClosed",
                &serde_json::json!({}),
                "工作区已关闭",
            ));
        }
        let w = self.windows.get_mut(window).ok_or_else(|| {
            crate::localization::text(
                self.language,
                "workspace.windowClosed",
                &serde_json::json!({}),
                "窗口已关闭",
            )
        })?;
        if !w.workspace_ids.iter().any(|id| id == workspace) {
            w.workspace_ids
                .insert(index.min(w.workspace_ids.len()), workspace.into());
            self.host_order
                .insert((workspace.into(), window.into()), self.revision + 1);
        }
        w.active_workspace = Some(workspace.into());
        self.revision += 1;
        Ok(())
    }
    pub fn remove_host(&mut self, window: &str, workspace: &str) {
        self.remove_from_window(window, workspace);
        let hosts = self.host_windows(workspace);
        if let Some(w) = self.workspaces.get_mut(workspace) {
            if w.window_id == window {
                if let Some(next) = hosts.first() {
                    w.window_id = next.clone();
                }
            }
        }
        self.revision += 1;
    }
    pub fn owner(&self, id: &str) -> Option<String> {
        self.workspaces.get(id).map(|w| w.window_id.clone())
    }
    pub fn commit(&mut self, m: &Move) -> Result<(), String> {
        if !self
            .pending
            .get(&m.token)
            .is_some_and(|p| p.token == m.token)
        {
            return Err(crate::localization::text(
                self.language,
                "workspace.moveCancelled",
                &serde_json::json!({}),
                "移动已取消",
            ));
        }
        self.owned(&m.source, &m.workspace_id)?;
        if !self.is_ready(&m.target) {
            return Err(crate::localization::text(
                self.language,
                "workspace.targetNotReady",
                &serde_json::json!({}),
                "目标窗口尚未就绪",
            ));
        }
        self.remove_from_window(&m.source, &m.workspace_id);
        self.add_host(&m.target, &m.workspace_id, m.index)?;
        if self.workspaces[&m.workspace_id].window_id == m.source {
            self.workspaces.get_mut(&m.workspace_id).unwrap().window_id = m.target.clone();
        }
        self.pending.remove(&m.token);
        self.revision += 1;
        Ok(())
    }
    fn remove_from_window(&mut self, window: &str, id: &str) {
        self.host_order.remove(&(id.into(), window.into()));
        if let Some(w) = self.windows.get_mut(window) {
            let index = w.workspace_ids.iter().position(|s| s == id).unwrap_or(0);
            w.workspace_ids.retain(|s| s != id);
            if w.active_workspace.as_deref() == Some(id) {
                w.active_workspace = w
                    .workspace_ids
                    .get(index.min(w.workspace_ids.len().saturating_sub(1)))
                    .cloned();
            }
        }
    }
    pub fn close(&mut self, window: &str, id: &str) -> Result<(), String> {
        self.movable(window, id)?;
        for host in self.host_windows(id) {
            self.remove_from_window(&host, id);
        }
        self.workspaces.remove(id);
        self.revision += 1;
        Ok(())
    }
    pub fn close_window(&mut self, window: &str) -> Result<(), String> {
        if window == "main" {
            return Err(crate::localization::text(
                self.language,
                "workspace.mainClose",
                &serde_json::json!({}),
                "主窗口应通过应用退出流程关闭",
            ));
        }
        // Reject an outgoing move; a destroyed target cancels incoming moves.
        if self.pending.values().any(|m| m.source == window) {
            return Err(crate::localization::text(
                self.language,
                "workspace.workspaceMovingInWindow",
                &serde_json::json!({}),
                "窗口中有工作区正在移动",
            ));
        }
        self.pending.retain(|_, m| m.target != window);
        if let Some(w) = self.windows.remove(window) {
            for id in w.workspace_ids {
                self.host_order.remove(&(id.clone(), window.into()));
                let remaining = self.host_windows(&id);
                if remaining.is_empty() {
                    self.workspaces.remove(&id);
                } else if self
                    .workspaces
                    .get(&id)
                    .is_some_and(|w| w.window_id == window)
                {
                    self.workspaces.get_mut(&id).unwrap().window_id = remaining[0].clone();
                }
            }
        }
        self.revision += 1;
        Ok(())
    }
    pub fn empty_secondary(&self, window: &str) -> bool {
        window != "main"
            && self
                .windows
                .get(window)
                .is_some_and(|w| w.workspace_ids.is_empty())
            && !self.pending.values().any(|m| m.target == window)
    }
    pub(crate) fn closing_last_secondary(&self, window: &str, id: &str) -> bool {
        window != "main"
            && self.windows.get(window).is_some_and(|w| {
                w.workspace_ids.len() == 1 && w.workspace_ids.first().is_some_and(|only| only == id)
            })
            && !self.pending.values().any(|m| m.target == window)
    }
    pub fn server_open(&self, server: &str) -> bool {
        self.workspaces
            .values()
            .any(|w| w.context.server_id == server)
    }
    pub fn rename(&mut self, names: &HashMap<String, String>) {
        for w in self.workspaces.values_mut() {
            if let Some(name) = names.get(&w.context.server_id) {
                w.name = name.clone();
            }
        }
        self.revision += 1;
    }
    pub fn validate_context(&self, context: &Context) -> Result<(), String> {
        self.validate_identity(context)?;
        if !self.workspaces[&context.workspace_id].connected {
            return Err(crate::localization::text(
                self.language,
                "workspace.staleConnection",
                &serde_json::json!({}),
                "连接已失效，请使用当前会话",
            ));
        }
        Ok(())
    }
    pub fn validate_identity(&self, context: &Context) -> Result<(), String> {
        let w = self.workspaces.get(&context.workspace_id).ok_or_else(|| {
            crate::localization::text(
                self.language,
                "workspace.workspaceClosed",
                &serde_json::json!({}),
                "工作区已关闭",
            )
        })?;
        if &w.context != context {
            return Err(crate::localization::text(
                self.language,
                "workspace.staleConnection",
                &serde_json::json!({}),
                "连接已失效，请使用当前会话",
            ));
        }
        Ok(())
    }
    pub fn disconnected(&mut self, context: &Context) -> Result<(), String> {
        self.validate_context(context)?;
        self.workspaces
            .get_mut(&context.workspace_id)
            .unwrap()
            .connected = false;
        self.revision += 1;
        Ok(())
    }
    pub(crate) fn target_workspace(&self, context: &Context) -> Result<&Workspace, String> {
        self.validate_identity(context)?;
        Ok(&self.workspaces[&context.workspace_id])
    }
    pub(crate) fn reconnect_context(
        &self,
        context: &Context,
        connection_id: String,
    ) -> Result<Context, String> {
        let w = self.workspaces.get(&context.workspace_id).ok_or_else(|| {
            crate::localization::text(
                self.language,
                "workspace.workspaceClosed",
                &serde_json::json!({}),
                "工作区已关闭",
            )
        })?;
        if &w.context != context || w.connected || connection_id.is_empty() {
            return Err(crate::localization::text(
                self.language,
                "workspace.staleReconnect",
                &serde_json::json!({}),
                "重连上下文已失效",
            ));
        }
        let generation = w.context.generation.checked_add(1).ok_or_else(|| {
            crate::localization::text(
                self.language,
                "workspace.generationLimit",
                &serde_json::json!({}),
                "连接代次已超出范围",
            )
        })?;
        Ok(Context {
            connection_id,
            generation,
            ..context.clone()
        })
    }
    pub fn reconnect(
        &mut self,
        context: &Context,
        connection_id: String,
        endpoint: String,
        connection_target: Option<ConnectionTarget>,
    ) -> Result<Context, String> {
        let next = self.reconnect_context(context, connection_id)?;
        let w = self.workspaces.get_mut(&context.workspace_id).unwrap();
        w.context = next;
        w.endpoint = endpoint;
        w.connection_target = connection_target;
        w.connected = true;
        self.revision += 1;
        Ok(w.context.clone())
    }
    pub fn lost_window(&mut self, window: &str) {
        if window == "main" {
            return;
        }
        self.pending
            .retain(|_, m| m.source != window && m.target != window);
        let _ = self.close_window(window);
    }
    pub fn clear(&mut self) {
        let language = self.language;
        *self = Self::default();
        self.language = language;
    }
}

impl AppCore {
    pub fn prepare_workspace_move(
        &self,
        source: &str,
        id: &str,
        target: &str,
        index: usize,
        token: String,
        register: bool,
    ) -> Result<Move, String> {
        let mut _workbench = self.workbench_state();
        let crate::workbench::State {
            workspaces: state,
            ui,
            ..
        } = &mut *_workbench;

        if self.is_closing()
            || ui.frozen(id)
            || ui.lifecycle.window_closing(source)
            || ui.lifecycle.window_closing(target)
        {
            return Err(crate::localization::text(
                self.locale().language,
                "workspace.targetClosing",
                &serde_json::json!({}),
                "目标正在关闭，不能移动工作区",
            ));
        }
        if register {
            state.register(target)?;
        }
        match state.prepare(source, id, target, index, token) {
            Ok(m) => Ok(m),
            Err(error) => {
                if register {
                    let _ = state.close_window(target);
                }
                Err(error)
            }
        }
    }
    pub fn commit_workspace_move(&self, m: &Move) -> Result<(), String> {
        let mut _workbench = self.workbench_state();
        let crate::workbench::State {
            workspaces: state,
            ui,
            ..
        } = &mut *_workbench;

        if self.is_closing()
            || ui.frozen(&m.workspace_id)
            || ui.lifecycle.window_closing(&m.source)
            || ui.lifecycle.window_closing(&m.target)
        {
            return Err(crate::localization::text(
                self.locale().language,
                "workspace.reserved",
                &serde_json::json!({}),
                "关闭操作已保留目标，移动不能提交",
            ));
        }
        state.commit(m)?;
        if m.source == m.target {
            return Ok(());
        }
        if let Some(w) = ui.workspaces.get_mut(&m.workspace_id) {
            if let Some(host) = w.hosts.remove(&m.source) {
                w.hosts.insert(m.target.clone(), host);
            }
        }
        let mut retired = Vec::new();
        for (token, surface) in &ui.surfaces {
            if ui
                .resource_view(&surface.view)
                .is_ok_and(|v| v.context.workspace_id == m.workspace_id)
                && surface.window == m.source
            {
                self.shared_state
                    .remove_surface(&surface.window, token, std::time::Instant::now());
                retired.push(token.clone());
            }
        }
        for token in retired {
            ui.surfaces.remove(&token);
        }
        for surface in ui.surfaces.values_mut().filter(|s| s.window == m.target) {
            surface.phase = crate::component_ui::SurfacePhase::Active;
        }
        Ok(())
    }
    pub fn workspace_projection(&self, window: &str) -> Result<Projection, String> {
        let state = self.workbench_state();
        Self::workspace_projection_locked(&state, window)
    }
    pub(crate) fn workspace_projection_locked(
        state: &crate::workbench::State,
        window: &str,
    ) -> Result<Projection, String> {
        let mut projection = state.workspaces.projection(window)?;
        for w in &mut projection.workspaces {
            w.window_id = window.into();
            if let Some(host) = state
                .ui
                .workspaces
                .get(&w.context.workspace_id)
                .and_then(|w| w.hosts.get(window))
            {
                w.layout = host.layout.clone();
                w.view_ids = host.view_ids();
                w.active_view_id = host.active_view();
            }
        }
        Ok(projection)
    }
    pub fn workspace_resize(
        &self,
        window: &str,
        id: &str,
        side: &str,
        width: u16,
    ) -> Result<LayoutCommit, String> {
        if !(160..=480).contains(&width) || !["left", "right"].contains(&side) {
            return Err(crate::localization::text(
                self.locale().language,
                "workspace.invalidPanel",
                &serde_json::json!({}),
                "面板宽度或方向无效",
            ));
        }
        let mut _workbench = self.workbench_state();
        let crate::workbench::State {
            workspaces: state,
            ui,
            ..
        } = &mut *_workbench;

        state.movable(window, id)?;
        if self.is_closing() || ui.frozen(id) || ui.lifecycle.window_closing(window) {
            return Err(crate::localization::text(
                self.locale().language,
                "workspace.workspaceClosing",
                &serde_json::json!({}),
                "工作区正在关闭",
            ));
        }
        let mut layout = ui
            .workspaces
            .get(id)
            .and_then(|w| w.hosts.get(window))
            .map(|h| h.layout.clone())
            .unwrap_or(state.owned(window, id)?.layout.clone());
        let (mut left, mut right) = ui.widths();
        if side == "left" {
            layout.left_width = width;
            left = width;
        } else {
            layout.right_width = width;
            right = width;
        }
        // Hold ownership through persistence; a rejected move/close cannot change defaults.
        ui.save_widths(left, right)?;
        state.workspaces.get_mut(id).unwrap().layout = layout.clone();
        if let Some(host) = ui
            .workspaces
            .get_mut(id)
            .and_then(|w| w.hosts.get_mut(window))
        {
            host.layout = layout.clone();
        }
        state.revision += 1;
        let result = LayoutCommit {
            revision: state.revision,
            layout,
        };
        drop(_workbench);
        self.workspace_changed();
        Ok(result)
    }
    pub fn workspace_changed(&self) {
        self.prune_connection_records();
        if let Err(error) = self.reconcile_ui() {
            self.log(
                None,
                "warn",
                "组件工作区初始化未完成",
                Some(serde_json::json!({"error":error})),
            );
        }
        self.remember_workbench_layout();
        self.wake_background();
        let ui = self.ui_state();
        let live: std::collections::HashMap<_, _> = ui
            .workspaces
            .values()
            .flat_map(|w| w.views.iter().map(|v| (v.id.clone(), v.context.clone())))
            .collect();
        self.terminals
            .cancel(|owner| live.get(&owner.view) != Some(&owner.context));
        self.executions
            .stop(|owner| live.get(&owner.view) != Some(&owner.context));
        self.executions
            .cancel(|owner| !live.contains_key(&owner.view));
        // Old command captures remain readable after reconnect; their SSH session cancels execution.
        self.command_processes
            .cancel(|owner| !live.contains_key(&owner.view));
        self.content_exports
            .cancel(|owner| !live.contains_key(&owner.view));
        self.files.cancel(|owner| !live.contains_key(&owner.view));
        self.network
            .cancel(|owner| live.get(&owner.view) != Some(&owner.context));
        drop(ui);
        self.event("workspaces-changed", serde_json::Value::Null);
    }
    pub(crate) fn remember_workbench_layout(&self) {
        let _ = self.save_workbench_layout();
    }
    pub(crate) fn save_workbench_layout(&self) -> Result<bool, String> {
        // Serialize snapshots in call order; disk IO never holds the workbench lock.
        let _io = self.layout_io.lock().unwrap();
        let snapshot = {
            let state = self.workbench_state();
            let contexts = state.workspaces.contexts();
            let owners = contexts
                .iter()
                .filter_map(|c| {
                    state
                        .workspaces
                        .owner(&c.workspace_id)
                        .map(|window| (c.workspace_id.clone(), window))
                })
                .collect();
            let ui = &state.ui;
            if ui.transfers.is_empty()
                && !ui.restoring_layout
                && !ui
                    .lifecycle
                    .operations
                    .values()
                    .any(|o| !o.phase.terminal())
            {
                Some((
                    ui.memory.clone(),
                    contexts,
                    ui.workspaces.clone(),
                    ui.definitions.clone(),
                    owners,
                ))
            } else {
                None
            }
        };
        let Some((mut memory, contexts, workspaces, definitions, owners)) = snapshot else {
            return Ok(false);
        };
        let previous = memory.error.clone();
        let result = memory.capture(&contexts, &workspaces, &definitions, &owners);
        let mut ui = self.ui_state();
        memory.set_ui_language(ui.language);
        let result = result.map_err(|error| memory.error_message(ui.language).unwrap_or(error));
        let memory_error = result
            .as_ref()
            .err()
            .filter(|e| Some(*e) != previous.as_ref())
            .cloned();
        ui.memory = memory;
        for receipt in ui
            .tool_receipts
            .values_mut()
            .filter(|r| !r.expired() && r.result["status"] == "completed")
        {
            if contexts.contains(&receipt.context)
                && workspaces
                    .get(&receipt.context.workspace_id)
                    .and_then(|w| w.hosts.get(&receipt.window))
                    .is_some_and(|h| h.id == receipt.host && h.revision >= receipt.revision)
            {
                receipt.result["persistence"] =
                    serde_json::json!(if result.is_ok() { "saved" } else { "failed" });
                receipt.result["saveError"] = serde_json::json!(result.as_ref().err());
            }
        }
        drop(ui);
        drop(_io);
        if let Some(error) = memory_error {
            self.log(
                None,
                "warn",
                "工作台布局保存失败",
                Some(serde_json::json!({"error":error})),
            );
        }
        result.map(|_| true)
    }

    /// Only the core connection service calls this after successful authentication.
    pub fn accept_connected(&self, session: ConnectedSession) -> Result<Workspace, String> {
        if self.is_closing() || session.connection_id.is_empty() {
            return Err(crate::localization::text(
                self.locale().language,
                "workspace.connectionUnavailable",
                &serde_json::json!({}),
                "连接不可用",
            ));
        }
        // Same lock order as catalog edits, including deletion checks.
        let servers = self.servers.lock().unwrap();
        let names = servers.workspace_names();
        let name = names
            .get(&session.server_id)
            .ok_or_else(|| {
                crate::localization::text(
                    self.locale().language,
                    "workspace.serverMissing",
                    &serde_json::json!({}),
                    "服务器档案已不存在",
                )
            })?
            .clone();
        let mut _workbench = self.workbench_state();
        let crate::workbench::State {
            workspaces: state,
            ui,
            ..
        } = &mut *_workbench;

        if self.is_closing() || ui.lifecycle.window_closing("main") {
            return Err(crate::localization::text(
                self.locale().language,
                "workspace.appClosing",
                &serde_json::json!({}),
                "应用正在关闭",
            ));
        }
        if let Some(w) = state
            .workspaces
            .values()
            .find(|w| w.context.server_id == session.server_id)
            .cloned()
        {
            if ui.frozen(&w.context.workspace_id) {
                return Err(crate::localization::text(
                    self.locale().language,
                    "workspace.workspaceClosing",
                    &serde_json::json!({}),
                    "工作区正在关闭",
                ));
            }
            state.activate(&w.window_id, Some(&w.context.workspace_id))?;
            drop(_workbench);
            drop(servers);
            self.workspace_changed();
            return Ok(w);
        }
        let id = self.next_id();
        let (left_width, right_width) = ui.widths();
        let workspace = Workspace {
            context: Context {
                workspace_id: id.clone(),
                server_id: session.server_id,
                connection_id: session.connection_id,
                generation: 1,
            },
            name,
            endpoint: session.endpoint,
            connected: true,
            target_identity: None,
            connection_target: None,
            window_id: "main".into(),
            layout: Layout {
                left_width,
                right_width,
                ..Layout::default()
            },
            view_ids: vec![],
            active_view_id: None,
        };
        state.workspaces.insert(id.clone(), workspace.clone());
        let main = state.windows.get_mut("main").unwrap();
        main.workspace_ids.push(id.clone());
        main.active_workspace = Some(id);
        state.revision += 1;
        self.shared_state
            .adopt_scope(workspace.context.clone(), std::time::Instant::now())
            .map_err(|e| e.to_string())?;
        self.sync_shared_ui_locked(&ui);
        drop(_workbench);
        drop(servers);
        self.workspace_changed();
        Ok(workspace)
    }
}
