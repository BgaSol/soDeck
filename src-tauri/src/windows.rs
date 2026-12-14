//! Native window coordination and physical screen-coordinate tab hit testing.
use crate::workbench_layout::DockLocation;
use crate::{desktop_shell::DesktopShell, workspaces::Projection, AppCore};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager, State, WebviewWindow};
mod drag;
use drag::{Drag, DragEvent, DragState, Position};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabRect {
    pub id: String,
    pub center: f64,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Surface {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub tabs: Vec<TabRect>,
    pub blocked: bool,
    #[serde(default)]
    pub groups: Vec<GroupRect>,
    #[serde(default)]
    pub docks: Vec<DockRect>,
}
impl Surface {
    fn matches_workspaces(&self, ids: &[String]) -> bool {
        !self.blocked
            && self.width > 0.
            && self.height > 0.
            && self.tabs.len() == ids.len()
            && self.tabs.iter().zip(ids).all(|(tab, id)| tab.id == *id)
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn package_geometry_waits_for_the_committed_tab_order_and_usable_surface() {
        let mut surface = Surface {
            x: 86.,
            y: 0.,
            width: 500.,
            height: 44.,
            tabs: vec![TabRect {
                id: "A".into(),
                center: 150.,
            }],
            blocked: false,
            groups: vec![],
            docks: vec![],
        };
        let expected = vec!["B".into(), "A".into()];
        assert!(!surface.matches_workspaces(&expected));
        surface.tabs.insert(
            0,
            TabRect {
                id: "B".into(),
                center: 100.,
            },
        );
        assert!(surface.matches_workspaces(&expected));
        surface.tabs.reverse();
        assert!(!surface.matches_workspaces(&expected));
        surface.tabs.reverse();
        surface.blocked = true;
        assert!(!surface.matches_workspaces(&expected));
        surface.blocked = false;
        surface.width = 0.;
        assert!(!surface.matches_workspaces(&expected));
        surface.width = 500.;
        surface.height = 0.;
        assert!(!surface.matches_workspaces(&expected));
    }
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockRect {
    pub workspace_id: String,
    pub side: String,
    pub zone: String,
    pub host_id: String,
    pub revision: u64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub tools: Vec<ToolRect>,
}
#[derive(Clone, Deserialize)]
pub struct ToolRect {
    pub key: String,
    pub center: f64,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRect {
    pub workspace_id: String,
    pub group_id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub tabs: Vec<TabRect>,
    #[serde(default)]
    pub workspace_width: f64,
    #[serde(default)]
    pub workspace_height: f64,
    #[serde(default)]
    pub tab_viewport: Option<ViewportRect>,
}
#[derive(Clone, Deserialize)]
pub struct ViewportRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct LocalPoint {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DropTarget {
    #[serde(rename_all = "camelCase")]
    Strip {
        window_id: String,
        index: usize,
    },
    Outside {
        x: f64,
        y: f64,
    },
    Invalid,
    #[serde(rename_all = "camelCase")]
    Group {
        window_id: String,
        group_id: String,
        edge: String,
        index: usize,
    },
    #[serde(rename_all = "camelCase")]
    Dock {
        window_id: String,
        workspace_id: String,
        side: String,
        zone: String,
        host_id: String,
        revision: u64,
        before_tool_key: Option<String>,
    },
}
pub struct DesktopWindows {
    pub core: Arc<AppCore>,
    surfaces: Mutex<HashMap<String, Surface>>,
    focus: Mutex<Vec<String>>,
    drag: Mutex<DragState>,
    settling: Mutex<HashMap<String, (String, tokio::sync::oneshot::Sender<()>)>>,
    native_moves: Mutex<std::collections::HashSet<String>>,
}
impl DesktopWindows {
    fn estimate_bounds(
        &self,
        handle: &tauri::AppHandle,
        source: &str,
        workspace: &str,
        scope: &crate::workbench_move::Scope,
    ) -> Option<crate::workbench_memory::Bounds> {
        let window = handle.get_webview_window(source)?;
        let scale = window.scale_factor().ok()?;
        let size = window.inner_size().ok()?.to_logical::<f64>(scale);
        let origin = window.outer_position().ok()?;
        let mut width = size.width;
        let mut height = size.height;
        if !matches!(scope, crate::workbench_move::Scope::Host) {
            let ui = self.core.ui_state();
            let host = ui.workspaces.get(workspace)?.host(source).ok()?;
            let group = match scope {
                crate::workbench_move::Scope::Group { id } => Some(id.clone()),
                crate::workbench_move::Scope::View { id } => host.group_of(id),
                _ => None,
            };
            drop(ui);
            let surfaces = self.surfaces.lock().unwrap();
            if let Some(rect) = surfaces
                .get(source)?
                .groups
                .iter()
                .find(|g| g.workspace_id == workspace && Some(&g.group_id) == group.as_ref())
            {
                width = rect.width + 84.;
                height = rect.height + 72.;
            }
        }
        Some(crate::workbench_memory::Bounds {
            x: origin.x + (40. * scale) as i32,
            y: origin.y + (40. * scale) as i32,
            width: width.max(720.),
            height: height.max(480.),
        })
    }
    fn create_display(
        &self,
        handle: &tauri::AppHandle,
        target: &str,
        bounds: Option<&crate::workbench_memory::Bounds>,
        position: Option<(f64, f64)>,
    ) -> Result<WebviewWindow, String> {
        let builder = tauri::WebviewWindowBuilder::new(
            handle,
            target,
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title("SoDeck")
        .inner_size(
            bounds.map_or(1100., |b| b.width),
            bounds.map_or(720., |b| b.height),
        )
        .min_inner_size(720., 480.)
        .decorations(false)
        .devtools(false)
        .visible(false);
        #[cfg(target_os = "macos")]
        let builder = builder
            .decorations(true)
            .hidden_title(true)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .traffic_light_position({
                let p = handle.config().app.windows[0]
                    .traffic_light_position
                    .as_ref()
                    .ok_or_else(|| {
                        self.core.text(
                            "window.macButtons",
                            &serde_json::json!({}),
                            "macOS 窗口按钮位置尚未配置",
                        )
                    })?;
                tauri::LogicalPosition::new(p.x, p.y)
            });
        let window = builder.build().map_err(|e| {
            self.core.text(
                "window.createFailed",
                &serde_json::json!({"error":e.to_string()}),
                "无法建立窗口：{error}",
            )
        })?;
        if let Some((mut x, mut y)) = position.or_else(|| bounds.map(|b| (b.x as f64, b.y as f64)))
        {
            if bounds.is_some() {
                let monitors = window.available_monitors().map_err(|e| e.to_string())?;
                let monitor = monitors
                    .iter()
                    .find(|m| {
                        x >= m.position().x as f64
                            && x < (m.position().x as f64 + m.size().width as f64)
                            && y >= m.position().y as f64
                            && y < (m.position().y as f64 + m.size().height as f64)
                    })
                    .or_else(|| monitors.first());
                if let Some(m) = monitor {
                    let b = bounds.unwrap();
                    let area = m.work_area();
                    let left = area.position.x as f64;
                    let top = area.position.y as f64;
                    window
                        .set_size(tauri::LogicalSize::new(
                            b.width.min(area.size.width as f64 / m.scale_factor()),
                            b.height.min(area.size.height as f64 / m.scale_factor()),
                        ))
                        .map_err(|e| e.to_string())?;
                    x = x.clamp(
                        left,
                        left + (area.size.width as f64 - b.width * m.scale_factor()).max(0.),
                    );
                    y = y.clamp(
                        top,
                        top + (area.size.height as f64 - b.height * m.scale_factor()).max(0.),
                    );
                }
            }
            window
                .set_position(tauri::PhysicalPosition::new(
                    x.round() as i32,
                    y.round() as i32,
                ))
                .map_err(|e| e.to_string())?;
        }
        Ok(window)
    }
    pub fn record_bounds(&self, window: &WebviewWindow) {
        if window.is_minimized().unwrap_or(true)
            || window.is_maximized().unwrap_or(true)
            || window.is_fullscreen().unwrap_or(true)
        {
            return;
        }
        let (Ok(position), Ok(size), Ok(scale)) = (
            window.outer_position(),
            window.inner_size(),
            window.scale_factor(),
        ) else {
            return;
        };
        let logical = size.to_logical::<f64>(scale);
        if logical.width < 720. || logical.height < 480. {
            return;
        }
        let mut state = self.core.workbench_state();
        if state.ui.restoring_layout {
            return;
        }
        for w in state.ui.workspaces.values_mut() {
            if let Some(h) = w.hosts.get_mut(window.label()) {
                h.bounds = Some(crate::workbench_memory::Bounds {
                    x: position.x,
                    y: position.y,
                    width: logical.width,
                    height: logical.height,
                });
            }
        }
        drop(state);
        self.core.remember_workbench_layout();
    }
    fn restore_layout(
        &self,
        handle: &tauri::AppHandle,
        source: &str,
        context: &crate::workspaces::Context,
    ) -> Result<(), String> {
        let containers =
            crate::workbench_memory::declared_containers(&self.core.snapshot().plugins);
        let saved = {
            let mut state = self.core.workbench_state();
            state.workspaces.validate_owned(source, context)?;
            if state.ui.restoring_layout
                || state
                    .ui
                    .lifecycle
                    .host_closing(&context.workspace_id, source)
                || !state.ui.transfers.is_empty()
            {
                return Err(self.core.text(
                    "window.handoffBusy",
                    &serde_json::json!({}),
                    "工作台正在交接或关闭，请稍后恢复布局",
                ));
            }
            let hosts = state.ui.memory.hosts(&context.server_id);
            state.ui.restoring_layout = true;
            hosts
        };
        let result = (|| {
            for saved in saved {
                let target = {
                    let mut state = self.core.workbench_state();
                    state.workspaces.validate_owned(source, context)?;
                    let w = state
                        .ui
                        .workspaces
                        .get(&context.workspace_id)
                        .ok_or_else(|| {
                            self.core
                                .text("window.closed", &serde_json::json!({}), "工作台已关闭")
                        })?;
                    if w.hosts.values().any(|h| h.layout_slot == saved.slot) {
                        continue;
                    }
                    let target = format!("workspace-{}", self.core.next_id());
                    let saved = saved.clone().compatible(&containers);
                    let mut host = saved.seed(format!("{}@{target}", context.workspace_id))?;
                    saved.seed_order(&mut host, &w.preferences);
                    for (_, tools) in host.sidebars.groups_mut() {
                        tools.entries.retain(|e| {
                            !w.hosts
                                .values()
                                .any(|h| h.tool_location(&e.definition_key).is_some())
                                && !w.views.iter().any(|v| {
                                    v.definition_key == e.definition_key
                                        && w.view_window(&v.id).is_some()
                                })
                        });
                    }
                    state.workspaces.register(&target)?;
                    state
                        .workspaces
                        .add_host(&target, &context.workspace_id, usize::MAX)?;
                    state
                        .ui
                        .workspaces
                        .get_mut(&context.workspace_id)
                        .unwrap()
                        .hosts
                        .insert(target.clone(), host);
                    target
                };
                let display = (|| {
                    self.create_display(handle, &target, saved.bounds.as_ref(), None)?;
                    self.core.workspace_changed();
                    let deadline = Instant::now() + Duration::from_secs(8);
                    while !self.core.workspace_state().is_ready(&target) {
                        if Instant::now() > deadline {
                            return Err(self.core.text(
                                "window.restoreNotReady",
                                &serde_json::json!({}),
                                "恢复窗口未就绪，已有页面继续留在原位置",
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    handle
                        .state::<DesktopShell>()
                        .present(handle, &target, false)?;
                    Ok(())
                })();
                if let Err(error) = display {
                    let mut state = self.core.workbench_state();
                    state.workspaces.remove_host(&target, &context.workspace_id);
                    if let Some(w) = state.ui.workspaces.get_mut(&context.workspace_id) {
                        w.hosts.remove(&target);
                    }
                    drop(state);
                    self.cleanup_empty(handle, &target);
                    return Err(error);
                }
                for (key, tool) in &saved.tools {
                    if !tool.visible {
                        continue;
                    }
                    let view = {
                        let ui = self.core.ui_state();
                        let w = &ui.workspaces[&context.workspace_id];
                        if !ui
                            .definitions
                            .get(key)
                            .is_some_and(|d| d.available && d.definition.container == "sidebar")
                            || w.views.iter().any(|v| {
                                v.definition_key == *key
                                    && w.view_window(&v.id).is_some_and(|window| window != target)
                            })
                            || w.hosts.iter().any(|(window, h)| {
                                window != &target && h.tool_location(key).is_some()
                            })
                        {
                            continue;
                        }
                        w.views
                            .iter()
                            .find(|v| v.definition_key == *key && v.ui_requested)
                            .map(|v| v.id.clone())
                    };
                    let view = match view {
                        Some(view) => view,
                        None => self.core.ui_action(&target,context,serde_json::json!({"op":"open","key":key,"requestId":self.core.next_id()}))?["viewId"].as_str().ok_or_else(||self.core.text("window.toolMissing",&serde_json::json!({}),"恢复工具未返回页面"))?.to_owned(),
                    };
                    {
                        let mut ui = self.core.ui_state();
                        saved.apply_tools(
                            ui.workspaces
                                .get_mut(&context.workspace_id)
                                .unwrap()
                                .host_mut(&target)?,
                            &[(view, key.clone())],
                        )?;
                    }
                }
            }
            Ok(())
        })();
        self.core.ui_state().restoring_layout = false;
        self.core.workspace_changed();
        handle.state::<DesktopShell>().reconcile(handle);
        result
    }
    pub fn accept_session(
        &self,
        handle: &tauri::AppHandle,
        session: crate::workspaces::ConnectedSession,
    ) -> Result<crate::workspaces::Workspace, String> {
        let workspace = self.core.accept_connected(session)?;
        handle
            .state::<DesktopShell>()
            .present(handle, &workspace.window_id, true)?;
        Ok(workspace)
    }
    pub fn new(core: Arc<AppCore>) -> Self {
        Self {
            core,
            surfaces: Mutex::new(HashMap::new()),
            focus: Mutex::new(vec!["main".into()]),
            drag: Mutex::new(DragState::default()),
            settling: Mutex::new(HashMap::new()),
            native_moves: Mutex::new(Default::default()),
        }
    }
    pub fn ensure_main_display(&self, handle: &tauri::AppHandle) -> Result<(), String> {
        if handle.get_webview_window("main").is_some() || self.core.is_closing() {
            return Ok(());
        }
        let config = handle.config().app.windows.first().ok_or_else(|| {
            self.core.text(
                "window.mainConfig",
                &serde_json::json!({}),
                "主窗口配置缺失",
            )
        })?;
        let result = tauri::WebviewWindowBuilder::from_config(handle, config)
            .and_then(|builder| builder.visible(false).focused(false).build());
        if let Err(error) = result {
            self.core.log(
                None,
                "error",
                "主窗口显示恢复失败",
                Some(serde_json::json!({"error":error.to_string()})),
            );
            return Err(error.to_string());
        }
        Ok(())
    }
    pub fn focused(&self, window: &str) {
        let mut focus = self.focus.lock().unwrap();
        focus.retain(|w| w != window);
        focus.push(window.into());
    }
    pub fn remove_surface(&self, handle: &tauri::AppHandle, window: &str) {
        self.surfaces.lock().unwrap().remove(window);
        self.focus.lock().unwrap().retain(|w| w != window);
        let end = self.drag.lock().unwrap().cancel_source(window);
        if let Some(end) = end {
            let _ = handle.emit("workspace-drop-preview", end);
        }
    }
    pub fn close_secondary(&self, handle: &tauri::AppHandle, window: &str) -> Result<(), String> {
        let op = self.core.close_native_prepare(
            window,
            crate::lifecycle::Target::Window { id: window.into() },
        )?;
        self.core.close_unhosted(&op.id);
        handle
            .state::<DesktopShell>()
            .present(handle, window, true)?;
        Ok(())
    }
    pub fn finish_window(&self, handle: &tauri::AppHandle, window: &str) -> Result<(), String> {
        self.remove_surface(handle, window);
        if let Some(w) = handle.get_webview_window(window) {
            w.destroy().map_err(|e| e.to_string())?;
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while handle.get_webview_window(window).is_some() {
            if Instant::now() >= deadline {
                return Err(self.core.text(
                    "window.destroyPending",
                    &serde_json::json!({}),
                    "原生窗口尚未确认销毁，请继续完成关闭",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.core.workspace_changed();
        handle.state::<DesktopShell>().reconcile(handle);
        Ok(())
    }
    fn cleanup_empty(&self, handle: &tauri::AppHandle, window: &str) {
        let empty = self.core.workspace_state().empty_secondary(window);
        if empty {
            let _ = self.close_secondary(handle, window);
        }
    }
    pub fn move_to(
        &self,
        handle: &tauri::AppHandle,
        source: &str,
        id: &str,
        target: Option<String>,
        index: usize,
        position: Option<(f64, f64)>,
    ) -> Result<(), String> {
        self.move_scope_to(
            handle,
            source,
            id,
            target,
            index,
            position,
            crate::workbench_move::Scope::Host,
            Default::default(),
        )
    }
    pub fn move_scope_to(
        &self,
        handle: &tauri::AppHandle,
        source: &str,
        id: &str,
        target: Option<String>,
        index: usize,
        position: Option<(f64, f64)>,
        scope: crate::workbench_move::Scope,
        destination: crate::workbench_move::Destination,
    ) -> Result<(), String> {
        self.move_scope_request(
            handle,
            source,
            id,
            target,
            index,
            position,
            scope,
            destination,
            None,
        )
    }
    fn move_scope_request(
        &self,
        handle: &tauri::AppHandle,
        source: &str,
        id: &str,
        target: Option<String>,
        index: usize,
        position: Option<(f64, f64)>,
        scope: crate::workbench_move::Scope,
        destination: crate::workbench_move::Destination,
        request_id: Option<String>,
    ) -> Result<(), String> {
        let (target, destination) = if destination.return_to_source {
            if let Some(result) = request_id
                .as_ref()
                .and_then(|token| self.core.existing_return_move(token, source, id, &scope))
            {
                return result;
            }
            let (target, destination) = self.core.resolve_workbench_return(source, id, &scope)?;
            (Some(target), destination)
        } else {
            (target, destination)
        };
        if target.as_deref() == Some(source) && !matches!(scope, crate::workbench_move::Scope::Host)
        {
            let context = destination.source_context.clone().unwrap_or(
                self.core
                    .workspace_projection(source)?
                    .workspaces
                    .iter()
                    .find(|w| w.context.workspace_id == id)
                    .ok_or_else(|| {
                        self.core
                            .text("window.closed", &serde_json::json!({}), "工作台已关闭")
                    })?
                    .context
                    .clone(),
            );
            if destination.target_host_id.is_some() || destination.target_revision.is_some() {
                let ui = self.core.ui_state();
                let h = ui
                    .workspaces
                    .get(&context.workspace_id)
                    .ok_or("工作台已关闭")?
                    .host(source)?;
                if destination
                    .target_host_id
                    .as_ref()
                    .is_some_and(|id| &h.id != id)
                    || destination.target_revision.is_some_and(|r| h.revision != r)
                {
                    return Err("目标工具区域已改变".into());
                }
            }
            let mut action = match scope {
                crate::workbench_move::Scope::View { id } => {
                    let edge = destination.edge.as_deref().unwrap_or("center");
                    if let Some(side) = destination.side.as_deref() {
                        let ui = self.core.ui_state();
                        let w = &ui.workspaces[&context.workspace_id];
                        let host = w.host(source)?;
                        let key = ui.resource_view(&id)?.definition_key.clone();
                        if host.tool_location(&key).is_some() {
                            serde_json::json!({"op":"moveTool","requestId":request_id.as_ref().cloned().unwrap_or_else(||self.core.next_id()),"key":key,"side":side,"zone":destination.zone,"hostId":host.id,"beforeKey":destination.before_tool_key,"revision":destination.source_revision.unwrap_or(host.revision)})
                        } else {
                            serde_json::json!({"op":"dock","viewId":id,"side":side,"beforeKey":destination.before_tool_key,"revision":destination.source_revision.unwrap_or(host.revision)})
                        }
                    } else if ["left", "right", "top", "bottom"].contains(&edge) {
                        serde_json::json!({"op":"split","groupId":destination.group_id,"viewId":id,"axis":if ["left","right"].contains(&edge){"x"}else{"y"},"before":(["left","top"].contains(&edge))})
                    } else {
                        serde_json::json!({"op":"moveView","groupId":destination.group_id,"viewId":id,"index":destination.index})
                    }
                }
                crate::workbench_move::Scope::Group { id } => {
                    serde_json::json!({"op":"moveGroup","sourceGroupId":id,"groupId":destination.group_id,"edge":destination.edge})
                }
                _ => unreachable!(),
            };
            if let Some(revision) = destination.source_revision {
                action["revision"] = serde_json::json!(revision);
            }
            let result = self.core.ui_action(source, &context, action)?;
            if result["status"] == "failed" || result["status"] == "expired" {
                return Err(result["error"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        self.core.text(
                            "window.toolMoveExpired",
                            &serde_json::json!({}),
                            "工具移动结果已失效，请重新读取",
                        )
                    }));
            }
            return Ok(());
        }
        let new_window = target.is_none();
        let token = request_id.unwrap_or_else(|| self.core.next_id());
        let target = target.unwrap_or_else(|| {
            use sha2::{Digest, Sha256};
            let hash: String = Sha256::digest(token.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            format!("workspace-{hash}")[..30].to_owned()
        });
        if let Some(result) = self.core.existing_workbench_move(
            &token,
            source,
            id,
            &target,
            index,
            &scope,
            &destination,
        ) {
            return result;
        }
        if self.core.is_closing() {
            return Err(self.core.text(
                "window.appQuitting",
                &serde_json::json!({}),
                "应用正在退出",
            ));
        }
        if self.core.ui_state().frozen(id) {
            return Err(self.core.text(
                "window.workspaceConfirming",
                &serde_json::json!({}),
                "工作区正在确认关闭",
            ));
        }
        let full = source != target;
        let initial_bounds = new_window
            .then(|| self.estimate_bounds(handle, source, id, &scope))
            .flatten();
        let m = if full {
            self.core.prepare_workbench_move(
                source,
                id,
                &target,
                index,
                token.clone(),
                new_window,
                scope,
                destination,
            )?
        } else {
            self.core.prepare_workspace_move(
                source,
                id,
                &target,
                index,
                self.core.next_id(),
                new_window,
            )?
        };
        let fields = serde_json::json!({"workspaceId":id,"sourceWindowId":source,"targetWindowId":target,"operationId":m.token});
        self.core
            .log(None, "info", "工作台迁移准备", Some(fields.clone()));
        self.core.workspace_changed();
        let mut presented = None;
        let result = (|| {
            if new_window {
                self.create_display(handle, &target, initial_bounds.as_ref(), position)?;
            }
            let started = Instant::now();
            loop {
                let state = self.core.workbench_state();
                if state.workspaces.is_ready(&target)
                    && (if full {
                        state.ui.transfers.get(&m.token).is_some_and(|t| {
                            t.views.iter().all(|v| {
                                state
                                    .ui
                                    .surfaces
                                    .values()
                                    .any(|s| s.window == target && s.view == *v && s.ready)
                            })
                        })
                    } else {
                        state.ui.target_ready(id, &target)
                    })
                {
                    break;
                }
                if !state.workspaces.windows.contains_key(&target) || self.core.is_closing() {
                    return Err(self.core.text(
                        "window.targetClosed",
                        &serde_json::json!({}),
                        "目标窗口已关闭",
                    ));
                }
                if started.elapsed() > Duration::from_secs(8) {
                    return Err(self.core.text(
                        "window.targetNotReady",
                        &serde_json::json!({}),
                        "目标窗口未就绪，工作区保留在原窗口",
                    ));
                }
                drop(state);
                std::thread::sleep(Duration::from_millis(20));
            }
            if full {
                self.core
                    .log(None, "info", "工作台迁移排空", Some(fields.clone()));
                self.core.begin_transfer_drain(&m)?;
                let started = Instant::now();
                while !self.core.transfer_can_commit(&m) {
                    if started.elapsed() > Duration::from_secs(45)
                        || self
                            .core
                            .workspace_state()
                            .pending_move(id, source)
                            .is_none()
                    {
                        return Err(self.core.text(
                            "window.handoffUnconfirmed",
                            &serde_json::json!({}),
                            "页面交接尚未确认，保留在原窗口",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            let window = handle.get_webview_window(&target).ok_or_else(|| {
                self.core.text(
                    "window.targetClosed",
                    &serde_json::json!({}),
                    "目标窗口已关闭",
                )
            })?;
            presented = Some(
                handle
                    .state::<DesktopShell>()
                    .show_for_commit(handle, &target)?,
            );
            if full {
                self.core.commit_workbench_move(&m)?;
            } else {
                self.core.commit_workspace_move(&m)?;
            }
            self.record_bounds(&window);
            self.core
                .log(None, "info", "工作台迁移提交", Some(fields.clone()));
            self.core.workspace_changed();
            if let Some(receipt) = presented.take() {
                handle
                    .state::<DesktopShell>()
                    .finish_staged(handle, receipt, true);
            }
            Ok(())
        })();
        if result.is_err() {
            self.core.log(None, "warn", "工作台迁移取消", Some(fields));
            self.core.cancel_workbench_move(&m);
            if let Some(receipt) = presented.take() {
                handle
                    .state::<DesktopShell>()
                    .finish_staged(handle, receipt, false);
            }
            if new_window {
                self.cleanup_empty(handle, &target);
            }
            self.core.workspace_changed();
        } else if source != target {
            self.cleanup_empty(handle, source);
        }
        result
    }
    fn return_window(
        &self,
        handle: &tauri::AppHandle,
        source: &str,
        token: String,
    ) -> Result<(), String> {
        if let Some(result) = self.core.existing_window_return(source, &token) {
            return result;
        }
        let movements = self.core.prepare_window_return(source, token)?;
        self.core.workspace_changed();
        let mut presented = None;
        let result = (|| {
            let started = Instant::now();
            while !movements.iter().all(|m| self.core.transfer_prepared(m)) {
                if started.elapsed() > Duration::from_secs(8) || self.core.is_closing() {
                    return Err(self.core.text(
                        "window.someNotReady",
                        &serde_json::json!({}),
                        "部分页面未就绪，全部工作台保留在原窗口",
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            for m in &movements {
                self.core.begin_transfer_drain(m)?;
            }
            let started = Instant::now();
            while !movements.iter().all(|m| self.core.transfer_can_commit(m)) {
                if started.elapsed() > Duration::from_secs(45) || self.core.is_closing() {
                    return Err(self.core.text(
                        "window.someUnconfirmed",
                        &serde_json::json!({}),
                        "部分页面交接未确认，全部工作台保留在原窗口",
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            handle.get_webview_window("main").ok_or_else(|| {
                self.core
                    .text("window.mainClosed", &serde_json::json!({}), "主窗口已关闭")
            })?;
            presented = Some(
                handle
                    .state::<DesktopShell>()
                    .show_for_commit(handle, "main")?,
            );
            self.core.commit_workbench_moves(&movements)?;
            self.core.workspace_changed();
            if let Some(receipt) = presented.take() {
                handle
                    .state::<DesktopShell>()
                    .finish_staged(handle, receipt, true);
            }
            Ok(())
        })();
        if result.is_err() {
            for m in &movements {
                self.core.cancel_workbench_move(m);
            }
            if let Some(receipt) = presented.take() {
                handle
                    .state::<DesktopShell>()
                    .finish_staged(handle, receipt, false);
            }
        } else {
            self.cleanup_empty(handle, source);
        }
        self.core.log(None, if result.is_ok(){"info"}else{"warn"}, "窗口全部返回主窗口", Some(serde_json::json!({"sourceWindowId":source,"count":movements.len(),"error":result.as_ref().err()})));
        self.core.workspace_changed();
        result
    }
    fn hit(
        &self,
        handle: &tauri::AppHandle,
        drag: &Drag,
        local: Option<&LocalPoint>,
    ) -> Result<DropTarget, String> {
        let source = handle.get_webview_window(&drag.source).ok_or_else(|| {
            self.core.text(
                "window.sourceClosed",
                &serde_json::json!({}),
                "源窗口已关闭",
            )
        })?;
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && std::env::var("GDK_BACKEND").as_deref() != Ok("x11")
        {
            if let Some(point) = local.filter(|p| p.x.is_finite() && p.y.is_finite()) {
                let size = source
                    .inner_size()
                    .map_err(|e| e.to_string())?
                    .to_logical::<f64>(source.scale_factor().map_err(|e| e.to_string())?);
                if point.x >= 0. && point.y >= 0. && point.x < size.width && point.y < size.height {
                    let surfaces = self.surfaces.lock().unwrap();
                    let s = surfaces.get(&drag.source).ok_or_else(|| {
                        self.core.text(
                            "window.dropNotReady",
                            &serde_json::json!({}),
                            "工作台落点尚未就绪",
                        )
                    })?;
                    let strip = hit_surface(&drag.source, s, point.x, point.y, &drag.workspace);
                    return Ok(
                        if strip != DropTarget::Invalid
                            || s.blocked
                            || matches!(drag.scope, crate::workbench_move::Scope::Host)
                        {
                            strip
                        } else {
                            self.hit_content(
                                &drag.source,
                                s,
                                point.x,
                                point.y,
                                &drag.workspace,
                                &drag.scope,
                            )
                        },
                    );
                }
            }
            return Err(self.core.text(
                "window.waylandDrag",
                &serde_json::json!({}),
                "Wayland 不支持跨窗口拖动，请使用菜单移窗；同窗拖动仍可用",
            ));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = local;
        let p = source.cursor_position().map_err(|_| {
            self.core.text(
                "window.pointerUnavailable",
                &serde_json::json!({}),
                "当前桌面无法提供全局指针坐标，请使用 Tab 菜单移窗",
            )
        })?;
        // Wayland cannot reliably supply global window coordinates. Never detach on a guessed position.
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && std::env::var("GDK_BACKEND").as_deref() != Ok("x11")
        {
            return Err(self.core.text(
                "window.waylandDrop",
                &serde_json::json!({}),
                "Wayland 不支持此跨窗口拖动，请使用 Tab 菜单移至新窗口或返回主窗口",
            ));
        }
        self.hit_scoped(handle, p.x, p.y, &drag.workspace, drag.offset, &drag.scope)
    }
    fn hit_released(
        &self,
        handle: &tauri::AppHandle,
        drag: &Drag,
        position: &Position,
    ) -> Result<DropTarget, String> {
        match position {
            Position::Global { x, y } => {
                self.hit_scoped(handle, *x, *y, &drag.workspace, drag.offset, &drag.scope)
            }
            #[cfg(target_os = "linux")]
            Position::Local(point) => self.hit(handle, drag, Some(point)),
        }
    }
    fn hit_scoped(
        &self,
        handle: &tauri::AppHandle,
        px: f64,
        py: f64,
        workspace: &str,
        offset: (f64, f64),
        scope: &crate::workbench_move::Scope,
    ) -> Result<DropTarget, String> {
        // Native queries may synchronously use the event loop. Never keep a
        // registry lock while querying a window whose callbacks update it.
        let surfaces = self.surfaces.lock().unwrap().clone();
        let focus = self.focus.lock().unwrap().clone();
        #[cfg(target_os = "windows")]
        let front = {
            use windows_sys::Win32::Foundation::POINT;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetAncestor, WindowFromPoint, GA_ROOT,
            };
            let hwnd = unsafe {
                GetAncestor(
                    WindowFromPoint(POINT {
                        x: px.round() as i32,
                        y: py.round() as i32,
                    }),
                    GA_ROOT,
                )
            };
            if hwnd.is_null() {
                return Ok(DropTarget::Invalid);
            }
            hwnd as isize
        };
        for label in focus.iter().rev() {
            let Some(w) = handle.get_webview_window(label) else {
                continue;
            };
            #[cfg(target_os = "windows")]
            if w.hwnd().map(|h| h.0 as isize).ok() != Some(front) {
                continue;
            }
            if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) {
                continue;
            }
            let (Ok(origin), Ok(size), Ok(scale)) =
                (w.inner_position(), w.inner_size(), w.scale_factor())
            else {
                continue;
            };
            let x = (px - origin.x as f64) / scale;
            let y = (py - origin.y as f64) / scale;
            if x < 0. || y < 0. || x >= size.width as f64 / scale || y >= size.height as f64 / scale
            {
                continue;
            }
            let Some(surface) = surfaces.get(label) else {
                return Ok(DropTarget::Invalid);
            };
            let strip = hit_surface(label, surface, x, y, workspace);
            if strip != DropTarget::Invalid
                || matches!(scope, crate::workbench_move::Scope::Host)
                || surface.blocked
            {
                return Ok(strip);
            }
            return Ok(self.hit_content(label, surface, x, y, workspace, scope));
        }
        Ok(DropTarget::Outside {
            x: px - offset.0,
            y: py - offset.1,
        })
    }
    fn hit_content(
        &self,
        label: &str,
        surface: &Surface,
        x: f64,
        y: f64,
        workspace: &str,
        scope: &crate::workbench_move::Scope,
    ) -> DropTarget {
        let exclude = match scope {
            crate::workbench_move::Scope::View { id } => Some(id.as_str()),
            _ => None,
        };
        let is_tool = exclude.is_some_and(|id| {
            let ui = self.core.ui_state();
            ui.resource_view(id).is_ok_and(|v| {
                ui.definitions
                    .get(&v.definition_key)
                    .is_some_and(|d| d.definition.container == "sidebar")
            })
        });
        if is_tool {
            let dock = hit_dock(label, &surface.docks, x, y, workspace);
            if dock != DropTarget::Invalid {
                return dock;
            }
        }
        let hit = hit_group(label, &surface.groups, x, y, workspace, exclude);
        if let DropTarget::Group { group_id, edge, .. } = &hit {
            if ["left", "right", "top", "bottom"].contains(&edge.as_str()) {
                let ui = self.core.ui_state();
                let Some(host) = ui
                    .workspaces
                    .get(workspace)
                    .and_then(|w| w.host(label).ok())
                else {
                    return DropTarget::Invalid;
                };
                let mut preview = host.clone();
                match scope {
                    crate::workbench_move::Scope::View { id } if preview.contains(id) => {
                        if preview.group_of(id).as_deref() == Some(group_id)
                            && preview.groups[group_id].view_ids.len() == 1
                        {
                            return DropTarget::Invalid;
                        }
                        preview.remove(id);
                    }
                    crate::workbench_move::Scope::Group { id }
                        if preview.groups.contains_key(id) =>
                    {
                        if id == group_id {
                            return DropTarget::Invalid;
                        }
                        if preview.remove_group(id).is_err() {
                            return DropTarget::Invalid;
                        }
                    }
                    _ => {}
                }
                if preview
                    .split(
                        group_id,
                        if ["left", "right"].contains(&edge.as_str()) {
                            "x"
                        } else {
                            "y"
                        },
                        "native-preview-group".into(),
                        "native-preview-split".into(),
                        false,
                    )
                    .is_err()
                {
                    return DropTarget::Invalid;
                }
                let (width, height) = preview.center.minimum();
                let Some(rect) = surface.groups.iter().find(|g| &g.group_id == group_id) else {
                    return DropTarget::Invalid;
                };
                if width > rect.workspace_width || height > rect.workspace_height {
                    return DropTarget::Invalid;
                }
            }
        }
        hit
    }
    /// Window-scoped package geometry check; OS occlusion is covered by the native pointer driver.
    pub fn verify_native_geometry(
        &self,
        handle: &tauri::AppHandle,
        label: &str,
        workspace: &str,
    ) -> Result<(), String> {
        let window = handle.get_webview_window(label).ok_or("原生窗口不存在")?;
        let expected = self.core.workspace_projection(label)?.window.workspace_ids;
        let deadline = Instant::now() + Duration::from_secs(5);
        // Move commit precedes the webview's debounced geometry report.
        let surface = loop {
            let candidate = self.surfaces.lock().unwrap().get(label).cloned();
            if let Some(surface) = candidate.filter(|s| s.matches_workspaces(&expected)) {
                break surface;
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{label}: 移窗后的 Tab 区域未就绪，期望标签 {expected:?}"
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let origin = window.inner_position().map_err(|e| e.to_string())?;
        let size = window.inner_size().map_err(|e| e.to_string())?;
        let scale = window.scale_factor().map_err(|e| e.to_string())?;
        let hit = |px: f64, py: f64| -> Result<DropTarget, String> {
            #[cfg(target_os = "windows")]
            let (x, y) = {
                use windows_sys::Win32::Foundation::{HWND, POINT};
                use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
                let mut point = POINT {
                    x: px.round() as i32,
                    y: py.round() as i32,
                };
                let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as HWND;
                if unsafe { ScreenToClient(hwnd, &mut point) } == 0 {
                    return Err("无法转换原生窗口坐标".into());
                }
                (point.x as f64 / scale, point.y as f64 / scale)
            };
            #[cfg(not(target_os = "windows"))]
            let (x, y) = (
                (px - origin.x as f64) / scale,
                (py - origin.y as f64) / scale,
            );
            Ok(hit_surface(label, &surface, x, y, workspace))
        };
        let x = origin.x as f64 + (surface.x + surface.width / 2.) * scale;
        let y = origin.y as f64 + (surface.y + surface.height / 2.) * scale;
        if !matches!(hit(x, y)?, DropTarget::Strip { window_id, .. } if window_id == label) {
            return Err("原生屏幕坐标没有命中目标 Tab 条".into());
        }
        // macOS traffic lights are on the left; its right title-bar blank is a valid drop zone.
        let controls_x = if cfg!(target_os = "macos") {
            origin.x as f64 + 20. * scale
        } else {
            origin.x as f64 + size.width as f64 - 5.
        };
        for (region, px, py) in [
            (
                "内容区",
                origin.x as f64 + 200. * scale,
                origin.y as f64 + 100. * scale,
            ),
            ("窗口按钮", controls_x, y),
        ] {
            if hit(px, py)? != DropTarget::Invalid {
                return Err(format!("{label}: {region}错误地接受了 Tab 拖放，屏幕坐标 ({px}, {py})，Tab 区域 ({}, {}, {}, {})，缩放 {scale}", surface.x, surface.y, surface.width, surface.height));
            }
        }
        eprintln!("Package smoke checked window-scoped native geometry; foreground occlusion requires the interactive native pointer test.");
        Ok(())
    }
}

#[tauri::command]
pub fn workbench_locate_view(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    context: crate::workspaces::Context,
    view_id: String,
) -> Result<(), String> {
    let target = {
        let state = desktop.core.workbench_state();
        state.workspaces.validate_owned(window.label(), &context)?;
        let view = state.ui.resource_view(&view_id)?;
        if view.context != context {
            return Err(desktop.core.text(
                "window.contextChanged",
                &serde_json::json!({}),
                "页面 Context 已改变",
            ));
        }
        state.ui.workspaces[&context.workspace_id]
            .view_window(&view_id)
            .ok_or_else(|| {
                desktop.core.text(
                    "window.viewLocationMissing",
                    &serde_json::json!({}),
                    "页面没有显示位置",
                )
            })?
    };
    desktop.core.ui_action(
        &target,
        &context,
        serde_json::json!({"op":"focus","viewId":view_id}),
    )?;
    desktop
        .core
        .workspace_state()
        .activate(&target, Some(&context.workspace_id))?;
    desktop.core.workspace_changed();
    let target_window = handle.get_webview_window(&target).ok_or_else(|| {
        desktop.core.text(
            "window.targetGone",
            &serde_json::json!({}),
            "目标窗口已消失",
        )
    })?;
    handle
        .state::<DesktopShell>()
        .present(&handle, &target, true)?;
    target_window
        .emit(
            "workbench-locate-view",
            serde_json::json!({"workspaceId":context.workspace_id,"viewId":view_id}),
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
pub async fn workbench_move(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    id: String,
    request_id: String,
    context: Option<crate::workspaces::Context>,
    target: Option<String>,
    scope: crate::workbench_move::Scope,
    destination: Option<crate::workbench_move::Destination>,
) -> Result<(), String> {
    let source = window.label().to_owned();
    let task_handle = handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = task_handle.state::<DesktopWindows>();
        if !desktop
            .native_moves
            .lock()
            .unwrap()
            .insert(request_id.clone())
        {
            return Err(desktop.core.text(
                "window.movePending",
                &serde_json::json!({}),
                "移动正在进行，请查询原 requestId",
            ));
        }
        let result = (|| {
            if let Some(context) = context {
                if desktop
                    .core
                    .workbench_move_status(&source, &request_id)
                    .is_err()
                {
                    desktop
                        .core
                        .workspace_state()
                        .validate_owned(&source, &context)?;
                }
            }
            desktop.move_scope_request(
                &task_handle,
                &source,
                &id,
                target,
                usize::MAX,
                None,
                scope,
                destination.unwrap_or_default(),
                Some(request_id.clone()),
            )
        })();
        desktop.native_moves.lock().unwrap().remove(&request_id);
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn workbench_return_window(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    request_id: String,
) -> Result<(), String> {
    let source = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = handle.state::<DesktopWindows>();
        if !desktop
            .native_moves
            .lock()
            .unwrap()
            .insert(request_id.clone())
        {
            return Err(desktop.core.text(
                "window.returnPending",
                &serde_json::json!({}),
                "返回正在进行，请查询原 requestId",
            ));
        }
        let result = desktop.return_window(&handle, &source, request_id.clone());
        desktop.native_moves.lock().unwrap().remove(&request_id);
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn workbench_restore_layout(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    context: crate::workspaces::Context,
) -> Result<(), String> {
    let source = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        handle
            .state::<DesktopWindows>()
            .restore_layout(&handle, &source, &context)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn hit_surface(label: &str, surface: &Surface, x: f64, y: f64, workspace: &str) -> DropTarget {
    if surface.blocked
        || !x.is_finite()
        || !y.is_finite()
        || x < surface.x
        || y < surface.y
        || x >= surface.x + surface.width
        || y >= surface.y + surface.height
    {
        return DropTarget::Invalid;
    }
    let index = surface
        .tabs
        .iter()
        .filter(|t| t.id != workspace && t.center < x)
        .count();
    DropTarget::Strip {
        window_id: label.into(),
        index,
    }
}
pub fn hit_group(
    label: &str,
    groups: &[GroupRect],
    x: f64,
    y: f64,
    workspace: &str,
    exclude: Option<&str>,
) -> DropTarget {
    for g in groups {
        if g.workspace_id != workspace
            || !x.is_finite()
            || !y.is_finite()
            || x < g.x
            || y < g.y
            || x >= g.x + g.width
            || y >= g.y + g.height
        {
            continue;
        }
        let edge = if y - g.y < 36. {
            if g.tab_viewport.as_ref().is_some_and(|r| {
                ![r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
                    || x < r.x
                    || x >= r.x + r.width
                    || y < r.y
                    || y >= r.y + r.height
            }) {
                return DropTarget::Invalid;
            }
            "tab"
        } else if x - g.x < g.width.min(240.) * 0.2 {
            "left"
        } else if g.x + g.width - x < g.width.min(240.) * 0.2 {
            "right"
        } else if y - g.y < g.height.min(180.) * 0.2 {
            "top"
        } else if g.y + g.height - y < g.height.min(180.) * 0.2 {
            "bottom"
        } else {
            "center"
        };
        return DropTarget::Group {
            window_id: label.into(),
            group_id: g.group_id.clone(),
            edge: edge.into(),
            index: g
                .tabs
                .iter()
                .filter(|t| Some(t.id.as_str()) != exclude && t.center < x)
                .count(),
        };
    }
    DropTarget::Invalid
}
pub fn hit_dock(label: &str, docks: &[DockRect], x: f64, y: f64, workspace: &str) -> DropTarget {
    for dock in docks {
        if dock.workspace_id == workspace
            && DockLocation::parse(&dock.side, &dock.zone).is_ok()
            && x.is_finite()
            && y.is_finite()
            && x >= dock.x
            && y >= dock.y
            && x < dock.x + dock.width
            && y < dock.y + dock.height
        {
            return DropTarget::Dock {
                window_id: label.into(),
                workspace_id: workspace.into(),
                side: dock.side.clone(),
                zone: dock.zone.clone(),
                host_id: dock.host_id.clone(),
                revision: dock.revision,
                before_tool_key: dock
                    .tools
                    .iter()
                    .find(|t| t.center.is_finite() && t.center > y)
                    .map(|t| t.key.clone()),
            };
        }
    }
    DropTarget::Invalid
}

#[tauri::command]
pub fn workspace_snapshot(
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
) -> Result<Projection, String> {
    desktop.core.workspace_projection(window.label())
}
#[tauri::command]
pub fn workspace_ready(
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
) -> Result<(), String> {
    let end = desktop.drag.lock().unwrap().cancel_source(window.label());
    if let Some(end) = end {
        let _ = window.emit("workspace-drop-preview", end);
    }
    desktop.core.workspace_state().ready(window.label())?;
    desktop.focused(window.label());
    Ok(())
}
#[tauri::command]
pub fn workspace_surface(
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    surface: Surface,
    drag_token: Option<String>,
) -> Result<(), String> {
    if ![surface.x, surface.y, surface.width, surface.height]
        .iter()
        .all(|v| v.is_finite())
        || surface.width < 0.
        || surface.height < 0.
    {
        return Err(desktop.core.text(
            "window.invalidTabs",
            &serde_json::json!({}),
            "无效 Tab 区域",
        ));
    }
    desktop
        .surfaces
        .lock()
        .unwrap()
        .insert(window.label().into(), surface);
    if let Some(token) = drag_token {
        let mut settling = desktop.settling.lock().unwrap();
        if settling
            .get(&token)
            .is_some_and(|(label, _)| label == window.label())
        {
            if let Some((_, sender)) = settling.remove(&token) {
                let _ = sender.send(());
            }
        }
    }
    Ok(())
}
#[tauri::command]
pub fn workspace_activate(
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    id: Option<String>,
    expected_context: Option<crate::workspaces::Context>,
) -> Result<(), String> {
    if let Some(context) = expected_context {
        if id.as_deref() != Some(context.workspace_id.as_str()) {
            return Err(desktop.core.text(
                "window.tabMismatch",
                &serde_json::json!({}),
                "服务器标签目标不匹配",
            ));
        }
        return desktop.core.select_workspace_tab(window.label(), &context);
    }
    desktop
        .core
        .workspace_state()
        .activate(window.label(), id.as_deref())?;
    desktop.core.workspace_changed();
    Ok(())
}
#[tauri::command]
pub async fn workspace_move(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<'_, DesktopWindows>,
    id: String,
    target: Option<String>,
    index: usize,
) -> Result<(), String> {
    let source = window.label().to_owned();
    let _ = desktop; // Release borrowed command state before blocking native setup.
    let task_handle = handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        task_handle.state::<DesktopWindows>().move_to(
            &task_handle,
            &source,
            &id,
            target,
            index,
            None,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn workspace_cancel_move(window: WebviewWindow, desktop: State<DesktopWindows>, id: String) {
    let movement = desktop
        .core
        .workspace_state()
        .pending_move(&id, window.label());
    if let Some(m) = movement {
        desktop.core.cancel_workbench_move(&m);
    }
    desktop.core.workspace_changed();
}
#[tauri::command]
pub fn workspace_close(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    id: String,
) -> Result<(), String> {
    desktop
        .core
        .close_native_prepare(window.label(), crate::lifecycle::Target::Host { id })?;
    let _ = handle;
    Ok(())
}
#[tauri::command]
pub fn workspace_close_window(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
) -> Result<(), String> {
    if window.label() == "main" {
        return Err(desktop.core.text(
            "window.quitEntry",
            &serde_json::json!({}),
            "请通过应用关闭入口退出",
        ));
    }
    desktop.close_secondary(&handle, window.label())
}
fn drag_origin(window: &WebviewWindow) -> Result<(i32, i32), String> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("GDK_BACKEND").as_deref() != Ok("x11")
    {
        return Ok((0, 0));
    }
    let origin = window.inner_position().map_err(|e| e.to_string())?;
    Ok((origin.x, origin.y))
}
#[tauri::command]
pub fn workspace_drag_start(
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    id: String,
    token: String,
    offset_x: f64,
    offset_y: f64,
    scope: Option<crate::workbench_move::Scope>,
) -> Result<(), String> {
    if token.len() > 128 || token.is_empty() || !offset_x.is_finite() || !offset_y.is_finite() {
        return Err(desktop.core.text(
            "window.invalidDrag",
            &serde_json::json!({}),
            "无效拖动参数",
        ));
    }
    let state = desktop.core.workspace_projection(window.label())?;
    let context = state
        .workspaces
        .iter()
        .find(|w| w.context.workspace_id == id)
        .ok_or_else(|| {
            desktop.core.text(
                "window.workspaceMoved",
                &serde_json::json!({}),
                "工作区已移动或关闭",
            )
        })?
        .context
        .clone();
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let origin = drag_origin(&window)?;
    let revision = desktop
        .core
        .ui_state()
        .workspaces
        .get(&id)
        .ok_or_else(|| {
            desktop.core.text(
                "window.workbenchNotReady",
                &serde_json::json!({}),
                "工作台尚未就绪",
            )
        })?
        .host(window.label())?
        .revision;
    desktop.drag.lock().unwrap().start(Drag {
        token,
        source: window.label().into(),
        workspace: id,
        offset: (offset_x * scale, offset_y * scale),
        scope: scope.unwrap_or(crate::workbench_move::Scope::Host),
        revision,
        context,
        origin,
        scale,
        released: None,
    })
}
#[tauri::command]
pub fn workspace_drag_sample(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    token: String,
    local_point: Option<LocalPoint>,
) -> Result<(), String> {
    let drag = desktop
        .drag
        .lock()
        .unwrap()
        .get(&token, window.label())
        .cloned()
        .ok_or_else(|| {
            desktop
                .core
                .text("window.dragCancelled", &serde_json::json!({}), "拖动已取消")
        })?;
    if drag.released.is_some() {
        return Ok(());
    }
    let target = desktop.hit(&handle, &drag, local_point.as_ref())?;
    let label = match &target {
        DropTarget::Strip { window_id, .. } | DropTarget::Group { window_id, .. } => {
            Some(window_id)
        }
        _ => None,
    };
    let point = label.and_then(|label| {
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && std::env::var("GDK_BACKEND").as_deref() != Ok("x11")
        {
            return (label == window.label())
                .then(|| local_point.clone())
                .flatten();
        }
        let target_window = handle.get_webview_window(label)?;
        let cursor = window.cursor_position().ok()?;
        let origin = target_window.inner_position().ok()?;
        let scale = target_window.scale_factor().ok()?;
        Some(LocalPoint {
            x: (cursor.x - origin.x as f64) / scale,
            y: (cursor.y - origin.y as f64) / scale,
        })
    });
    let event = desktop
        .drag
        .lock()
        .unwrap()
        .update(&token, window.label(), target, point);
    if let Some(event) = event {
        let _ = handle.emit("workspace-drop-preview", event);
    }
    Ok(())
}
#[tauri::command]
pub fn workspace_drag_release(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<DesktopWindows>,
    token: String,
    local_point: LocalPoint,
) -> Result<DragEvent, String> {
    let drag = desktop
        .drag
        .lock()
        .unwrap()
        .get(&token, window.label())
        .cloned()
        .ok_or_else(|| {
            desktop
                .core
                .text("window.dragCancelled", &serde_json::json!({}), "拖动已取消")
        })?;
    if let Some(released) = &drag.released {
        return Ok(released.end.clone());
    }
    if !local_point.x.is_finite() || !local_point.y.is_finite() {
        return Err(desktop.core.text(
            "window.invalidRelease",
            &serde_json::json!({}),
            "无效松手坐标",
        ));
    }
    let origin = drag_origin(&window)?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    if drag.origin != origin || drag.scale != scale {
        return Err(desktop.core.text(
            "window.geometryChanged",
            &serde_json::json!({}),
            "拖动期间窗口位置或缩放已改变，请重试",
        ));
    }
    let position = Position::Global {
        x: origin.0 as f64 + local_point.x * scale,
        y: origin.1 as f64 + local_point.y * scale,
    };
    #[cfg(target_os = "linux")]
    let position = if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("GDK_BACKEND").as_deref() != Ok("x11")
    {
        Position::Local(local_point)
    } else {
        position
    };
    let target = desktop.hit_released(&handle, &drag, &position)?;
    let end = desktop
        .drag
        .lock()
        .unwrap()
        .release(&token, window.label(), position, target)?;
    let _ = handle.emit("workspace-drop-preview", &end);
    Ok(end)
}
#[tauri::command]
pub async fn workspace_drag_finish(
    handle: tauri::AppHandle,
    window: WebviewWindow,
    desktop: State<'_, DesktopWindows>,
    token: String,
    cancel: bool,
) -> Result<Option<DragEvent>, String> {
    let (drag, end) = desktop
        .drag
        .lock()
        .unwrap()
        .take(&token, window.label(), cancel)?;
    if let Some(end) = &end {
        let _ = handle.emit("workspace-drop-preview", end);
    }
    let Some(drag) = drag else {
        return Ok(end);
    };
    if cancel {
        return Ok(end);
    }
    let released = drag.released.as_ref().ok_or_else(|| {
        desktop.core.text(
            "window.dragNotReleased",
            &serde_json::json!({}),
            "尚未释放拖动",
        )
    })?;
    let mut target = desktop.hit_released(&handle, &drag, &released.position)?;
    if !drag::same_destination(&released.target, &target) {
        return Err(desktop.core.text(
            "window.dropExpired",
            &serde_json::json!({}),
            "标签落点已失效，已取消拖动，请重试",
        ));
    }
    if let DropTarget::Strip { window_id, .. }
    | DropTarget::Group { window_id, .. }
    | DropTarget::Dock { window_id, .. } = &target
    {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        desktop
            .settling
            .lock()
            .unwrap()
            .insert(token.clone(), (window_id.clone(), sender));
        let sent = handle
            .emit_to(window_id, "workspace-drop-settle", &released.end)
            .is_ok();
        let confirmed = sent
            && matches!(
                tokio::time::timeout(Duration::from_millis(500), receiver).await,
                Ok(Ok(()))
            );
        desktop.settling.lock().unwrap().remove(&token);
        if !confirmed {
            return Err(desktop.core.text(
                "window.dropUnconfirmed",
                &serde_json::json!({}),
                "标签落点未确认，已取消拖动，请重试",
            ));
        }
        let latest = desktop.hit_released(&handle, &drag, &released.position)?;
        if !drag::same_destination(&target, &latest) {
            return Err(desktop.core.text(
                "window.dropExpired",
                &serde_json::json!({}),
                "标签落点已失效，已取消拖动，请重试",
            ));
        }
        target = latest;
    }
    let source = drag.source;
    let id = drag.workspace;
    let scope = drag.scope;
    let revision = drag.revision;
    let context = drag.context;
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = handle.state::<DesktopWindows>();
        let destination = crate::workbench_move::Destination {
            source_revision: Some(revision),
            source_context: Some(context),
            ..Default::default()
        };
        match target {
            DropTarget::Strip { window_id, index } => desktop.move_scope_request(
                &handle,
                &source,
                &id,
                Some(window_id),
                index,
                None,
                scope,
                destination,
                Some(token),
            ),
            DropTarget::Outside { x, y } => desktop.move_scope_request(
                &handle,
                &source,
                &id,
                None,
                0,
                Some((x, y)),
                scope,
                destination,
                Some(token),
            ),
            DropTarget::Group {
                window_id,
                group_id,
                edge,
                index,
            } => desktop.move_scope_request(
                &handle,
                &source,
                &id,
                Some(window_id),
                usize::MAX,
                None,
                scope,
                crate::workbench_move::Destination {
                    group_id: Some(group_id),
                    edge: Some(edge),
                    index: Some(index),
                    side: None,
                    zone: None,
                    ..destination
                },
                Some(token),
            ),
            DropTarget::Dock {
                window_id,
                side,
                zone,
                host_id,
                revision,
                before_tool_key,
                ..
            } => desktop.move_scope_request(
                &handle,
                &source,
                &id,
                Some(window_id),
                usize::MAX,
                None,
                scope,
                crate::workbench_move::Destination {
                    side: Some(side),
                    zone: Some(zone),
                    target_host_id: Some(host_id),
                    target_revision: Some(revision),
                    before_tool_key,
                    ..destination
                },
                Some(token),
            ),
            DropTarget::Invalid => Ok(()),
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(end)
}
