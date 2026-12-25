//! Core-owned view identities and layout. Plugin code and business state stay outside the core.
use crate::localization::{Language, SourceText};
use crate::workbench_layout::DockLocation;
use crate::{model::PluginStatus, storage, workspaces::Context, AppCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Declaration {
    pub entry: String,
    pub views: Vec<Definition>,
    #[serde(default)]
    pub actions: Vec<ActionDefinition>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionDefinition {
    pub command: String,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub default_create: bool,
    pub data_version: u32,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredAction {
    #[serde(flatten)]
    pub definition: ActionDefinition,
    pub key: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_instance_id: String,
    pub available: bool,
    pub reason: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create_action_id: Option<String>,
    pub id: String,
    pub title: String,
    pub icon: String,
    pub container: String,
    pub instance_policy: String,
    #[serde(default = "left")]
    pub default_side: String,
    #[serde(default)]
    pub default_pinned: bool,
    #[serde(default = "none")]
    pub open_on_workspace: String,
    #[serde(default)]
    pub startup_order: u32,
    #[serde(default)]
    pub background_on_workspace: bool,
    #[serde(default)]
    pub location_provider: Option<String>,
    #[serde(default)]
    pub connection_change: Option<String>,
}
fn left() -> String {
    "left".into()
}
fn none() -> String {
    "none".into()
}
pub fn resource(root: &Path, relative: &str) -> Result<PathBuf, String> {
    resource_localized(
        crate::localization::detected("system").language,
        root,
        relative,
    )
}
pub fn resource_localized(
    language: Language,
    root: &Path,
    relative: &str,
) -> Result<PathBuf, String> {
    let p = Path::new(relative);
    if relative.is_empty()
        || relative.contains(['\\', ':', '%'])
        || p.components().any(|v| !matches!(v, Component::Normal(_)))
    {
        return Err(crate::localization::text(
            language,
            "component.feedback.ui.resources.must.use.a.relative.path.within.the.plugin.directory",
            &json!({}),
            "界面资源必须是插件目录内的相对路径",
        ));
    }
    let path = root.join(p).canonicalize().map_err(|e| {
        crate::localization::text(
            language,
            "component.feedback.the.ui.resource.does.not.exist.value",
            &json!({"e":e.to_string()}),
            "界面资源不存在：{e}",
        )
    })?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(crate::localization::text(
            language,
            "component.feedback.ui.resources.must.remain.inside.the.plugin.package",
            &json!({}),
            "界面资源必须位于插件包内",
        ));
    }
    Ok(path)
}
impl Declaration {
    pub fn validate(&self, root: &Path) -> Result<(), String> {
        self.validate_localized(crate::localization::detected("system").language, root)
    }
    pub fn validate_localized(&self, language: Language, root: &Path) -> Result<(), String> {
        if self.views.is_empty() || self.views.len() > 64 {
            return Err(crate::localization::text(
                language,
                "component.feedback.invalid.plugin.ui.api.or.view.count",
                &json!({}),
                "插件 UI API 或视图数量无效",
            ));
        }
        resource_localized(language, root, &self.entry)?;
        let mut actions = HashSet::new();
        if self.actions.len() > 32
            || self.actions.iter().filter(|a| a.default_create).count() > 1
            || self.actions.iter().any(|a| {
                a.id.is_empty()
                    || a.id.len() > 80
                    || !a
                        .id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    || !actions.insert(&a.id)
                    || a.title.trim().is_empty()
                    || a.title.len() > 256
                    || a.data_version == 0
            })
        {
            return Err(crate::localization::text(
                language,
                "component.feedback.invalid.or.duplicate.plugin.ui.action.declaration",
                &json!({}),
                "插件 UI 行为声明无效或重复",
            ));
        }
        let mut ids = HashSet::new();
        for d in &self.views {
            if let Some(entry) = &d.entry {
                resource_localized(language, root, entry)?;
            }
            if d.connection_change
                .as_deref()
                .is_some_and(|policy| !matches!(policy, "retain" | "refresh"))
            {
                return Err("无效的连接切换行为声明".into());
            }
            if d.id.is_empty()
                || d.id.len() > 80
                || !d
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                || !ids.insert(&d.id)
                || d.title.trim().is_empty()
                || d.title.len() > 256
                || d.icon.len() > 80
                || !["sidebar", "editor", "dialog"].contains(&d.container.as_str())
                || !["perWorkspace", "perResource", "multiple"]
                    .contains(&d.instance_policy.as_str())
                || !["left", "right"].contains(&d.default_side.as_str())
                || !["none", "reveal", "createOne"].contains(&d.open_on_workspace.as_str())
                || (["sidebar", "dialog"].contains(&d.container.as_str())
                    && d.instance_policy != "perWorkspace")
                || (d.container == "dialog" && (d.open_on_workspace != "none" || d.default_pinned))
                || (d.instance_policy == "perResource" && d.open_on_workspace != "none")
                || (d.background_on_workspace
                    && (d.container != "sidebar" || d.instance_policy != "perWorkspace"))
            {
                return Err(crate::localization::text(
                    language,
                    "component.feedback.invalid.or.duplicate.plugin.ui.view.declaration",
                    &json!({}),
                    "插件 UI 视图声明无效或重复",
                ));
            }
        }
        Ok(())
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Registered {
    #[serde(flatten)]
    pub definition: Definition,
    pub key: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_instance_id: String,
    pub entry: String,
    pub available: bool,
    pub icon_url: Option<String>,
    #[serde(skip)]
    view_changes: bool,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preference {
    pub side: String,
    // Legacy global sides were cached defaults; per-server dock positions are separate.
    #[serde(default)]
    pub side_customized: bool,
    pub pinned: bool,
    pub startup: String,
    pub order: u32,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    schema_version: u32,
    definitions: BTreeMap<String, Preference>,
    #[serde(default)]
    default_create_action: Option<String>,
    #[serde(default = "default_width")]
    left_width: u16,
    #[serde(default = "default_width")]
    right_width: u16,
}
fn default_width() -> u16 {
    280
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            schema_version: 1,
            definitions: BTreeMap::new(),
            default_create_action: None,
            left_width: default_width(),
            right_width: default_width(),
        }
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    #[serde(skip)]
    pub(crate) calls: std::sync::Arc<crate::resource_tasks::Tasks>,
    #[serde(skip)]
    pub(crate) creation:
        std::sync::Arc<std::sync::Mutex<Option<Result<(), sodeck_plugin_protocol::ApiError>>>>,
    #[serde(skip)]
    busy_updates: BusyUpdates,
    #[serde(skip)]
    attaching: std::sync::Arc<std::sync::Mutex<()>>,
    pub definition_key: String,
    pub plugin_id: String,
    pub plugin_instance_id: String,
    pub context: Context,
    pub resource_key: Option<String>,
    pub parent_view_id: Option<String>,
    pub params: Value,
    pub title: String,
    pub dirty: bool,
    pub title_message: Option<Value>,
    pub busy: bool,
    pub error: Option<String>,
    pub last_used: u64,
    pub ui_requested: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_target: Option<crate::workspaces::ConnectionTarget>,
}
impl View {
    fn same_binding(&self, original: &Self) -> bool {
        self.id == original.id
            && self.context == original.context
            && self.plugin_instance_id == original.plugin_instance_id
            && std::sync::Arc::ptr_eq(&self.creation, &original.creation)
    }

    fn reset_binding(&mut self) {
        self.creation = Default::default();
        self.attaching = Default::default();
        self.busy_updates = Default::default();
        self.busy = false;
    }
}

#[derive(Clone, Default)]
struct BusyUpdates {
    // Counts pushes, including repeats. A reply already in flight can carry an older value.
    revision: u64,
    deferred: Option<bool>,
}

enum MetadataSource<'a> {
    Direct,
    Push,
    Reply(&'a View),
    Close(&'a View, u64),
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceUi {
    #[serde(skip)]
    pub(crate) language: Language,
    pub views: Vec<View>,
    pub preferences: BTreeMap<String, Preference>,
    pub hosts: BTreeMap<String, crate::workbench_layout::Host>,
    pub focused_view_id: Option<String>,
    pub focused_window_id: Option<String>,
    pub last_location_view_id: Option<String>,
    pub return_locations: BTreeMap<String, crate::workbench_move::ReturnLocation>,
    pub group_return_locations: BTreeMap<String, crate::workbench_move::ReturnLocation>,
}
impl WorkspaceUi {
    fn text(&self, key: &str, args: &Value, fallback: &str) -> String {
        crate::localization::text(self.language, key, args, fallback)
    }
    pub fn view_window(&self, view: &str) -> Option<String> {
        self.hosts
            .iter()
            .find(|(_, h)| h.contains(view))
            .map(|(window, _)| window.clone())
    }
    pub fn host(&self, window: &str) -> Result<&crate::workbench_layout::Host, String> {
        self.hosts.get(window).ok_or_else(|| {
            self.text(
                "component.feedback.the.workspace.moved.or.closed",
                &json!({}),
                "工作台已移动或关闭",
            )
        })
    }
    pub fn host_mut(&mut self, window: &str) -> Result<&mut crate::workbench_layout::Host, String> {
        let language = self.language;
        self.hosts.get_mut(window).ok_or_else(|| {
            crate::localization::text(
                language,
                "component.feedback.the.workspace.moved.or.closed",
                &json!({}),
                "工作台已移动或关闭",
            )
        })
    }
    pub fn projection(&self, window: &str) -> Value {
        let host = self.hosts.get(window);
        let ids = host.map(|h| h.view_ids()).unwrap_or_default();
        json!({"views":self.views.iter().filter(|v| ids.contains(&v.id) || !v.ui_requested).collect::<Vec<_>>(),
          "returnLocations":self.return_locations,"groupReturnLocations":self.group_return_locations,
          "preferences":self.preferences,"host":host,
          "editor":host.and_then(|h| h.active_view()),
          "otherViews":self.views.iter().filter_map(|v|self.view_window(&v.id).filter(|w|w!=window).map(|w|json!({"id":v.id,"definitionKey":v.definition_key,"title":v.title,"pluginId":v.plugin_id,"titleMessage":v.title_message,"windowId":w}))).collect::<Vec<_>>(),"focusedViewId":self.focused_view_id,"focusedWindowId":self.focused_window_id})
    }
}
// All paths that remove a Surface (including retain/clear and window loss)
// end its output readers. Cloning the token never prolongs the mount.
#[derive(Default)]
struct SurfaceLifetime(tokio_util::sync::CancellationToken);
impl Drop for SurfaceLifetime {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
pub(crate) struct Surface {
    lifetime: SurfaceLifetime,
    pub(crate) window: String,
    pub(crate) view: String,
    pub(crate) ready: bool,
    pub(crate) phase: SurfacePhase,
    changes: changes::Delivery,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SurfacePhase {
    Active,
    Candidate,
    Frozen,
}
pub struct Runtime {
    pub(crate) language: Language,
    error_source: Option<SourceText>,
    root: PathBuf,
    pub(crate) memory: crate::workbench_memory::Memory,
    pub(crate) restoring_layout: bool,
    preferences: Preferences,
    error: Option<String>,
    pub definitions: BTreeMap<String, Registered>,
    pub actions: BTreeMap<String, RegisteredAction>,
    open_requests: HashMap<String, actions::OpenRequest>,
    pub workspaces: HashMap<String, WorkspaceUi>,
    pub(crate) surfaces: HashMap<String, Surface>,
    pub(crate) lifecycle: crate::lifecycle::Lifecycle,
    requests: HashMap<String, String>,
    pub(crate) clock: u64,
    pub(crate) startup_loading: bool,
    pub(crate) move_receipts: HashMap<String, crate::workbench_move::MoveReceipt>,
    pub(crate) tool_receipts: HashMap<String, tools::ToolReceipt>,
    pub(crate) window_returns: HashMap<String, crate::workbench_move::WindowReturn>,
    pub(crate) transfers: HashMap<String, crate::workbench_move::Transfer>,
}
mod actions;
mod background;
mod changes;
mod close;
mod close_poll;
mod host;
mod layout;
mod tools;
pub(crate) use background::start_background;
pub(crate) use changes::ViewDeadlines;

#[tauri::command]
pub async fn component_ui(
    window: tauri::WebviewWindow,
    desktop: tauri::State<'_, crate::windows::DesktopWindows>,
    operation: String,
    args: Value,
) -> Result<Value, sodeck_plugin_protocol::ApiError> {
    let core = desktop.core.clone();
    let window = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || dispatch(&core, &window, &operation, args))
        .await
        .map_err(|e| sodeck_plugin_protocol::ApiError::execution(e.to_string()))?
}
pub fn dispatch(
    core: &std::sync::Arc<AppCore>,
    window: &str,
    operation: &str,
    args: Value,
) -> Result<Value, sodeck_plugin_protocol::ApiError> {
    let text = |key: &str| {
        args[key].as_str().ok_or_else(|| {
            core.text(
                "component.feedback.value.is.missing",
                &json!({"key":key}),
                "缺少 {key}",
            )
        })
    };
    match operation {
        "snapshot" => Ok(core.ui_snapshot(window)?),
        "command" => Ok(match core.command_host_request(window, &args) {
            Ok(result) => json!({"result":result}),
            Err(error) => json!({"error":error}),
        }),
        "action" => Ok(core.ui_action(
            window,
            &serde_json::from_value(args["context"].clone()).map_err(|e| e.to_string())?,
            args["action"].clone(),
        )?),
        "attach" => core.ui_attach(window, text("viewId")?),
        "ready" => core
            .ui_surface_ready(window, text("surfaceId")?)
            .map(|_| Value::Null)
            .map_err(Into::into),
        "moveStatus" => Ok(core.workbench_move_status(window, text("id")?)?),
        "retryLayoutSave" => core
            .save_workbench_layout()
            .map(|saved| json!({"persistence":if saved {"saved"} else {"pending"}}))
            .map_err(Into::into),
        "transferDrained" => core
            .transfer_drained(window, text("id")?)
            .map(|_| Value::Null)
            .map_err(Into::into),
        "detach" => {
            core.ui_detach(window, text("surfaceId")?);
            Ok(Value::Null)
        }
        "read" => core.ui_read(window, text("surfaceId")?, args["query"].clone()),
        "viewChangedAck" => {
            core.ui_view_changed_ack(window, text("surfaceId")?, text("viewId")?, &args)
        }
        "event" => core.ui_event(window, text("surfaceId")?, args["event"].clone()),
        "state" => core
            .state_surface_request(window, text("surfaceId")?, &args["input"])
            .map_err(|error| sodeck_plugin_protocol::ApiError {
                code: -32000,
                message: error.message,
                data: json!({"code":error.code,"details":error.data}),
            }),
        #[cfg(feature = "test-fixtures")]
        "prepareClose" => Ok(core.ui_close_prepare(
            window,
            serde_json::from_value(args["workspaceIds"].clone()).map_err(|e| e.to_string())?,
            args["viewId"].as_str().map(str::to_owned),
        )?),
        #[cfg(feature = "test-fixtures")]
        "pollClose" => Ok(core.ui_close_poll(window, text("token")?, args["save"] == true)?),
        #[cfg(feature = "test-fixtures")]
        "finishClose" => core
            .component_close_owner(window, text("token")?)
            .and_then(|_| {
                core.ui_close_finish(
                    text("token")?,
                    serde_json::from_value(args["views"].clone()).map_err(|e| e.to_string())?,
                    text("decision")?,
                )
            })
            .map(|_| Value::Null)
            .map_err(Into::into),
        #[cfg(feature = "test-fixtures")]
        "allWorkspaces" if window == "main" => {
            Ok(json!(core.ui_state().workspaces.keys().collect::<Vec<_>>()))
        }
        _ => Err(core
            .text(
                "component.feedback.unknown.component.ui.operation",
                &json!({}),
                "未知组件界面操作",
            )
            .into()),
    }
}
