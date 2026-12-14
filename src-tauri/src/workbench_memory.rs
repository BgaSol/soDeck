//! Persist container intent, never sessions, documents or runtime identities.
use crate::localization::{text, Language, SourceText};
use crate::{
    component_ui::{Preference, Registered, WorkspaceUi},
    storage,
    workbench_layout::{DockLocation, Host, Node},
    workspaces::{Context, Layout},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Placement {
    Sidebar {
        #[serde(flatten)]
        location: DockLocation,
        order: u32,
    },
    Center {
        group: String,
    },
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub placement: Placement,
    pub visible: bool,
}
impl Tool {
    pub fn group(&self) -> Option<&str> {
        match &self.placement {
            Placement::Center { group } => Some(group),
            _ => None,
        }
    }
    pub fn location(&self) -> Option<DockLocation> {
        match self.placement {
            Placement::Sidebar { location, .. } => Some(location),
            _ => None,
        }
    }
    pub fn order(&self) -> Option<u32> {
        match self.placement {
            Placement::Sidebar { order, .. } => Some(order),
            _ => None,
        }
    }
}
fn half() -> f64 {
    0.5
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedHost {
    pub slot: u32,
    #[serde(default, skip_serializing)]
    legacy_sides: Vec<String>,
    pub center: Node,
    pub layout: Layout,
    pub tools: BTreeMap<String, Tool>,
    #[serde(default = "half")]
    pub left_ratio: f64,
    #[serde(default = "half")]
    pub right_ratio: f64,
    pub bounds: Option<Bounds>,
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Server {
    primary: u32,
    hosts: BTreeMap<u32, SavedHost>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Document {
    schema_version: u32,
    servers: BTreeMap<String, Server>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            schema_version: 3,
            servers: BTreeMap::new(),
        }
    }
}
#[derive(Clone)]
pub struct Memory {
    language: Language,
    error_source: Option<MemoryError>,
    root: PathBuf,
    document: Document,
    pub error: Option<String>,
    blocked: bool,
    imported: bool,
}

#[derive(Clone)]
enum MemoryError {
    Restore(SourceText),
    Save(SourceText),
}
impl MemoryError {
    fn render(&self, language: Language) -> String {
        let (source, key, fallback) = match self {
            Self::Restore(source) => (
                source,
                "memory.restoreFailed",
                "工作台布局无法恢复，原文件已保留：{error}",
            ),
            Self::Save(source) => (
                source,
                "memory.saveFailed",
                "工作台布局未保存：{error}；当前布局继续可用",
            ),
        };
        text(
            language,
            key,
            &serde_json::json!({"error":source.render(language)}),
            fallback,
        )
    }
}
fn source(key: &'static str, fallback: &'static str) -> SourceText {
    SourceText::new(key, serde_json::json!({}), fallback)
}
fn raw(error: impl ToString) -> SourceText {
    SourceText::new(
        "raw.detail",
        serde_json::json!({"error":error.to_string()}),
        "{error}",
    )
}

pub(crate) fn declared_containers(
    plugins: &[crate::model::PluginView],
) -> BTreeMap<String, String> {
    plugins
        .iter()
        .flat_map(|plugin| {
            plugin.manifest.ui.iter().flat_map(move |ui| {
                ui.views.iter().map(move |view| {
                    (
                        format!("{}:{}", plugin.manifest.id, view.id),
                        view.container.clone(),
                    )
                })
            })
        })
        .collect()
}
impl SavedHost {
    pub fn seed_order(&self, host: &mut Host, preferences: &BTreeMap<String, Preference>) {
        for side in &self.legacy_sides {
            if let Ok(location) = DockLocation::top(side) {
                host.sidebars.group_mut(location).entries.sort_by_key(|e| {
                    (
                        preferences
                            .get(&e.definition_key)
                            .map(|p| p.order)
                            .unwrap_or(u32::MAX),
                        e.definition_key.clone(),
                    )
                });
            }
        }
    }
    pub fn compatible(mut self, containers: &BTreeMap<String, String>) -> Self {
        self.tools
            .retain(|key, _| containers.get(key).is_none_or(|kind| kind == "sidebar"));
        self
    }
    pub fn seed(&self, id: String) -> Result<Host, String> {
        let mut host = Host::new(id);
        host.layout_slot = self.slot;
        host.bounds = self.bounds.clone();
        host.layout = self.layout.clone();
        fn remap(node: &Node, prefix: &str) -> Node {
            match node {
                Node::Group { group_id } => Node::Group {
                    group_id: format!("{prefix}-{group_id}"),
                },
                Node::Split {
                    id,
                    axis,
                    ratio,
                    first,
                    second,
                } => Node::Split {
                    id: format!("{prefix}-{id}"),
                    axis: axis.clone(),
                    ratio: *ratio,
                    first: Box::new(remap(first, prefix)),
                    second: Box::new(remap(second, prefix)),
                },
            }
        }
        host.center = remap(&self.center, &host.id);
        host.groups.clear();
        for group in host.ordered_groups() {
            host.groups.insert(
                group.clone(),
                crate::workbench_layout::Group {
                    id: group,
                    view_ids: vec![],
                    active_view_id: None,
                    explicit_empty: true,
                },
            );
        }
        host.focused_group_id = host.ordered_groups()[0].clone();
        host.sidebars.left.ratio = self.left_ratio;
        host.sidebars.right.ratio = self.right_ratio;
        let mut tools: Vec<_> = self
            .tools
            .iter()
            .filter(|(_, t)| t.location().is_some())
            .collect();
        tools.sort_by_key(|(key, t)| (t.order().unwrap_or(u32::MAX), *key));
        for (key, tool) in tools {
            let group = host.sidebars.group_mut(tool.location().unwrap());
            group.entries.push(crate::workbench_layout::ToolSlot {
                definition_key: key.clone(),
                view_id: None,
            });
            if tool.visible {
                group.expanded_key = Some(key.clone());
            }
        }
        host.validate()?;
        Ok(host)
    }
    pub fn destination(
        &self,
        host: &Host,
        key: &str,
    ) -> Option<crate::workbench_move::Destination> {
        let tool = self.tools.get(key)?;
        Some(crate::workbench_move::Destination {
            group_id: tool.group().map(|g| format!("{}-{g}", host.id)),
            side: tool.location().map(|l| l.side_name().to_owned()),
            zone: tool.location().map(|l| l.zone_name().to_owned()),
            ..Default::default()
        })
    }
    pub fn apply_tools(&self, host: &mut Host, views: &[(String, String)]) -> Result<(), String> {
        for (view, key) in views {
            let Some(tool) = self.tools.get(key) else {
                continue;
            };
            if let Some(group) = tool.group() {
                host.place(
                    view,
                    &format!("{}-{group}", host.id),
                    usize::MAX,
                    tool.visible,
                )?;
            } else if let Some(location) = tool.location() {
                host.dock(view, key, location, tool.visible)?;
            }
        }
        Ok(())
    }
    fn capture(host: &Host, w: &WorkspaceUi, definitions: &BTreeMap<String, Registered>) -> Self {
        let groups: BTreeMap<_, _> = host
            .ordered_groups()
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, format!("g{i}")))
            .collect();
        fn normalize(node: &Node, groups: &BTreeMap<String, String>, next: &mut usize) -> Node {
            match node {
                Node::Group { group_id } => Node::Group {
                    group_id: groups[group_id].clone(),
                },
                Node::Split {
                    axis,
                    ratio,
                    first,
                    second,
                    ..
                } => {
                    let id = format!("s{}", *next);
                    *next += 1;
                    Node::Split {
                        id,
                        axis: axis.clone(),
                        ratio: *ratio,
                        first: Box::new(normalize(first, groups, next)),
                        second: Box::new(normalize(second, groups, next)),
                    }
                }
            }
        }
        let mut tools: BTreeMap<_, _> = w
            .views
            .iter()
            .filter(|v| {
                definitions
                    .get(&v.definition_key)
                    .is_some_and(|d| d.definition.container == "sidebar")
                    && host.contains(&v.id)
            })
            .filter_map(|v| {
                let group = host.group_of(&v.id)?;
                Some((
                    v.definition_key.clone(),
                    Tool {
                        visible: host.groups[&group].active_view_id.as_ref() == Some(&v.id),
                        placement: Placement::Center {
                            group: groups[&group].clone(),
                        },
                    },
                ))
            })
            .collect();
        for (location, slots) in host.sidebars.groups() {
            for (order, entry) in slots.entries.iter().enumerate() {
                tools.insert(
                    entry.definition_key.clone(),
                    Tool {
                        placement: Placement::Sidebar {
                            location,
                            order: order as u32,
                        },
                        visible: slots.expanded_key.as_ref() == Some(&entry.definition_key),
                    },
                );
            }
        }
        let layout = host.layout.clone();
        Self {
            slot: host.layout_slot,
            legacy_sides: vec![],
            center: normalize(&host.center, &groups, &mut 0),
            layout,
            tools,
            left_ratio: host.sidebars.left.ratio,
            right_ratio: host.sidebars.right.ratio,
            bounds: host.bounds.clone(),
        }
    }
    fn validate_source(&self) -> Result<(), SourceText> {
        if self.slot > 1024
            || !(160..=480).contains(&self.layout.left_width)
            || !(160..=480).contains(&self.layout.right_width)
            || self.tools.len() > 128
        {
            return Err(source("memory.invalidLayout", "保存的工作台布局无效"));
        }
        let host = self.seed("validation".into()).map_err(raw)?;
        let mut groups = vec![];
        self.center.groups(&mut groups);
        if self.tools.iter().any(|(key, t)| {
            key.len() > 256
                || key.is_empty()
                || t.order().is_some_and(|o| o >= 128)
                || t.group().is_some_and(|g| !groups.iter().any(|id| id == g))
        }) || self.bounds.as_ref().is_some_and(|b| {
            !b.width.is_finite()
                || !b.height.is_finite()
                || !(720.0..=16384.0).contains(&b.width)
                || !(480.0..=16384.0).contains(&b.height)
        }) {
            return Err(source(
                "memory.invalidPlacement",
                "保存的工具位置或窗口尺寸无效",
            ));
        }
        for (location, _) in host.sidebars.groups() {
            let tools: Vec<_> = self
                .tools
                .values()
                .filter(|t| t.location() == Some(location))
                .collect();
            let orders: Vec<_> = tools.iter().filter_map(|t| t.order()).collect();
            if orders
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != orders.len()
                || tools.iter().filter(|t| t.visible).count() > 1
            {
                return Err(source(
                    "memory.duplicateOrder",
                    "保存的工具区域顺序或选择重复",
                ));
            }
        }
        host.validate().map_err(raw)
    }
}
fn migrate(value: &mut serde_json::Value) -> Result<(), SourceText> {
    let version = value["schemaVersion"]
        .as_u64()
        .ok_or_else(|| source("memory.invalidVersion", "布局版本无效"))?;
    if version == 3 {
        return Ok(());
    }
    if ![1, 2].contains(&version) {
        return Err(source("memory.invalidVersion", "布局版本无效"));
    }
    let servers = value["servers"]
        .as_object_mut()
        .ok_or_else(|| source("memory.invalidLayout", "保存的工作台布局无效"))?;
    for server in servers.values_mut() {
        let hosts = server["hosts"]
            .as_object_mut()
            .ok_or_else(|| source("memory.invalidLayout", "保存的工作台布局无效"))?;
        for host in hosts.values_mut() {
            host["leftRatio"] = serde_json::json!(0.5);
            host["rightRatio"] = serde_json::json!(0.5);
            let legacy_sides: Vec<_> = ["left", "right"]
                .into_iter()
                .filter(|side| {
                    host["tools"].as_object().is_some_and(|tools| {
                        let group: Vec<_> = tools
                            .values()
                            .filter(|t| t["side"].as_str() == Some(*side))
                            .collect();
                        !group.is_empty() && group.iter().all(|t| t["order"].is_null())
                    })
                })
                .collect();
            host["legacySides"] = serde_json::json!(legacy_sides);
            let tools = host["tools"]
                .as_object_mut()
                .ok_or_else(|| source("memory.invalidPlacement", "保存的工具位置无效"))?;
            let mut order = 0u32;
            let mut selected = std::collections::HashSet::new();
            let mut keys: Vec<_> = tools.keys().cloned().collect();
            keys.sort_by_key(|key| {
                (
                    tools[key]["order"].as_u64().unwrap_or(u64::MAX),
                    key.clone(),
                )
            });
            for key in keys {
                let t = &mut tools[&key];
                let group = t["group"].as_str().map(str::to_owned);
                let side = t["side"].as_str().map(str::to_owned);
                let placement = match (group, side) {
                    (Some(group), None) => serde_json::json!({"kind":"center","group":group}),
                    (None, Some(side)) => {
                        DockLocation::top(&side).map_err(raw)?;
                        let ordinal = t["order"].as_u64().unwrap_or(order as u64);
                        if ordinal >= 128 {
                            return Err(source("memory.invalidPlacement", "保存的工具顺序无效"));
                        }
                        if t["visible"] == true && !selected.insert(side.clone()) {
                            t["visible"] = serde_json::json!(false);
                        }
                        order += 1;
                        serde_json::json!({"kind":"sidebar","side":side,"zone":"top","order":ordinal})
                    }
                    _ => return Err(source("memory.invalidPlacement", "保存的工具位置无效")),
                };
                let visible = t["visible"]
                    .as_bool()
                    .ok_or_else(|| source("memory.invalidPlacement", "保存的工具显示状态无效"))?;
                *t = serde_json::json!({"placement":placement,"visible":visible});
            }
        }
    }
    value["schemaVersion"] = serde_json::json!(3);
    Ok(())
}
impl Memory {
    pub fn open(root: &Path) -> Self {
        Self::open_localized(root, Language::ZhCn)
    }
    pub fn open_localized(root: &Path, language: Language) -> Self {
        let mut imported = false;
        let loaded = (|| -> Result<Document, SourceText> {
            let bytes = match fs::read(root.join("workbench-layout.json")) {
                Ok(v) => v,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Document::default())
                }
                Err(e) => return Err(raw(e)),
            };
            if bytes.len() > 1024 * 1024 {
                return Err(source("memory.fileLimit", "布局文件超过 1 MiB"));
            }
            let mut value: serde_json::Value = serde_json::from_slice(&bytes).map_err(raw)?;
            imported = value["schemaVersion"].as_u64() != Some(3);
            migrate(&mut value)?;
            let mut doc: Document = serde_json::from_value(value).map_err(raw)?;
            if doc.schema_version != 3 || doc.servers.len() > 1024 {
                return Err(source("memory.invalidVersion", "布局版本或服务器数量无效"));
            }
            for server in doc.servers.values() {
                if server.hosts.is_empty()
                    || server.hosts.len() > 32
                    || !server.hosts.contains_key(&server.primary)
                {
                    return Err(source("memory.invalidSlot", "布局槽无效"));
                }
                for (slot, host) in &server.hosts {
                    if slot != &host.slot {
                        return Err(source("memory.inconsistentSlot", "布局槽不一致"));
                    }
                    host.validate_source()?;
                }
            }
            if !imported {
                for server in doc.servers.values() {
                    let mut keys = std::collections::HashSet::new();
                    if server
                        .hosts
                        .values()
                        .flat_map(|h| h.tools.keys())
                        .any(|key| !keys.insert(key))
                    {
                        return Err(source("memory.invalidPlacement", "保存的工具存在重复位置"));
                    }
                }
            }
            for server in doc.servers.values_mut() {
                let mut seen = std::collections::HashSet::new();
                let mut slots: Vec<_> = server.hosts.keys().copied().collect();
                slots.sort_by_key(|slot| (*slot != server.primary, *slot));
                for slot in slots {
                    server
                        .hosts
                        .get_mut(&slot)
                        .unwrap()
                        .tools
                        .retain(|key, _| seen.insert(key.clone()));
                }
            }
            Ok(doc)
        })();
        let (document, error_source) = match loaded {
            Ok(d) => (d, None),
            Err(e) => (Document::default(), Some(MemoryError::Restore(e))),
        };
        Self {
            language,
            error: error_source.as_ref().map(|source| source.render(language)),
            blocked: error_source.is_some(),
            imported,
            error_source,
            root: root.into(),
            document,
        }
    }
    pub(crate) fn set_ui_language(&mut self, language: Language) {
        self.language = language;
        self.error = self.error_message(language);
    }
    pub(crate) fn error_message(&self, language: Language) -> Option<String> {
        self.error_source
            .as_ref()
            .map(|source| source.render(language))
            .or_else(|| self.error.clone())
    }
    pub(crate) fn reconcile_containers(&mut self, containers: &BTreeMap<String, String>) {
        for server in self.document.servers.values_mut() {
            for host in server.hosts.values_mut() {
                let count = host.tools.len();
                host.tools
                    .retain(|key, _| containers.get(key).is_none_or(|kind| kind == "sidebar"));
                if host.tools.len() != count {
                    self.imported = true;
                }
            }
        }
    }
    pub fn primary(&self, server: &str) -> Option<SavedHost> {
        let s = self.document.servers.get(server)?;
        s.hosts.get(&s.primary).cloned()
    }
    pub fn tool_slot(&self, server: &str, key: &str) -> Option<u32> {
        self.document
            .servers
            .get(server)?
            .hosts
            .values()
            .find(|h| h.tools.contains_key(key))
            .map(|h| h.slot)
    }
    pub fn hosts(&self, server: &str) -> Vec<SavedHost> {
        self.document
            .servers
            .get(server)
            .map(|s| s.hosts.values().cloned().collect())
            .unwrap_or_default()
    }
    pub fn capture(
        &mut self,
        contexts: &[Context],
        workspaces: &std::collections::HashMap<String, WorkspaceUi>,
        definitions: &BTreeMap<String, Registered>,
        owners: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        if self.blocked {
            return Err(self.error_message(self.language).unwrap_or_else(|| {
                text(
                    self.language,
                    "memory.blocked",
                    &serde_json::json!({}),
                    "布局原文件异常，未覆盖",
                )
            }));
        }
        let mut next = self.document.clone();
        next.schema_version = 3;
        for c in contexts {
            let Some(w) = workspaces.get(&c.workspace_id) else {
                continue;
            };
            let entry = next.servers.entry(c.server_id.clone()).or_default();
            for h in w.hosts.values() {
                let mut captured = SavedHost::capture(h, w, definitions);
                if let Some(previous) = entry.hosts.get(&h.layout_slot) {
                    let mut groups = vec![];
                    captured.center.groups(&mut groups);
                    for (key, tool) in &previous.tools {
                        if !definitions
                            .get(key)
                            .is_some_and(|d| d.available || d.definition.container != "sidebar")
                        {
                            let mut tool = tool.clone();
                            if tool
                                .group()
                                .is_some_and(|g| !groups.iter().any(|id| id == g))
                            {
                                tool.placement = Placement::Sidebar {
                                    location: DockLocation::LEFT_TOP,
                                    order: 127,
                                };
                                tool.visible = false;
                            }
                            captured.tools.entry(key.clone()).or_insert(tool);
                        }
                    }
                }
                for location in [
                    DockLocation::LEFT_TOP,
                    DockLocation::LEFT_BOTTOM,
                    DockLocation::RIGHT_TOP,
                    DockLocation::RIGHT_BOTTOM,
                ] {
                    let mut keys: Vec<_> = captured
                        .tools
                        .iter()
                        .filter(|(_, t)| t.location() == Some(location))
                        .map(|(key, t)| (t.order().unwrap_or(u32::MAX), key.clone()))
                        .collect();
                    keys.sort();
                    for (order, (_, key)) in keys.into_iter().enumerate() {
                        if let Placement::Sidebar { order: o, .. } =
                            &mut captured.tools.get_mut(&key).unwrap().placement
                        {
                            *o = order as u32;
                        }
                    }
                }
                entry.hosts.insert(h.layout_slot, captured);
            }
            let locations: BTreeMap<_, _> = w
                .hosts
                .values()
                .flat_map(|h| {
                    SavedHost::capture(h, w, definitions)
                        .tools
                        .into_keys()
                        .map(move |key| (key, h.layout_slot))
                })
                .collect();
            for h in entry.hosts.values_mut() {
                h.tools
                    .retain(|key, _| locations.get(key).is_none_or(|slot| *slot == h.slot));
            }
            if let Some(host) = owners
                .get(&c.workspace_id)
                .and_then(|window| w.hosts.get(window))
            {
                entry.primary = host.layout_slot;
            }
        }
        if next == self.document && !self.imported {
            return Ok(());
        }
        let result: Result<(), SourceText> = (|| {
            if next.servers.len() > 1024
                || next.servers.values().any(|s| s.hosts.len() > 32)
                || serde_json::to_vec_pretty(&next).map_err(raw)?.len() > 1024 * 1024
            {
                return Err(source("memory.saveLimit", "布局记录超出保存额度"));
            }
            for server in next.servers.values() {
                for host in server.hosts.values() {
                    host.validate_source()?;
                }
            }
            if self.root.join("workbench-layout.json").exists() {
                fs::copy(
                    self.root.join("workbench-layout.json"),
                    self.root.join("workbench-layout.json.bak"),
                )
                .map_err(|e| SourceText::new("memory.backupFailed", serde_json::json!({"path":self.root.join("workbench-layout.json").display().to_string(),"error":e.to_string()}), "无法备份工作台布局 {path}：{error}"))?;
            }
            storage::write_json_source(&self.root.join("workbench-layout.json"), &next)
        })();
        match result {
            Ok(()) => {
                self.document = next;
                self.imported = false;
                self.error = None;
                self.error_source = None;
                Ok(())
            }
            Err(e) => {
                self.error_source = Some(MemoryError::Save(e));
                self.error = self.error_message(self.language);
                Err(self.error.clone().unwrap())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_memory_localizes_real_save_failures_and_preserves_original_layout() {
        let root = tempfile::tempdir().unwrap();
        let mut memory = Memory::open_localized(root.path(), Language::En);
        let context = Context {
            workspace_id: "用户workspace".into(),
            server_id: "server <>&".into(),
            connection_id: "connection".into(),
            generation: 1,
        };
        let owners = BTreeMap::from([(context.workspace_id.clone(), "main".into())]);
        let mut workspaces = std::collections::HashMap::from([(
            context.workspace_id.clone(),
            WorkspaceUi {
                hosts: BTreeMap::from([("main".into(), Host::new("original-host".into()))]),
                ..Default::default()
            },
        )]);
        memory
            .capture(
                std::slice::from_ref(&context),
                &workspaces,
                &BTreeMap::new(),
                &owners,
            )
            .unwrap();
        let target = root.path().join("workbench-layout.json");
        let original = fs::read(&target).unwrap();
        let original_document = serde_json::to_value(&memory.document).unwrap();
        let backup = root.path().join("workbench-layout.json.bak");
        fs::create_dir(&backup).unwrap();
        fs::write(backup.join("preserve"), b"user bytes <>&").unwrap();
        workspaces
            .get_mut(&context.workspace_id)
            .unwrap()
            .hosts
            .get_mut("main")
            .unwrap()
            .layout
            .left_width = 300;
        let english = memory
            .capture(
                std::slice::from_ref(&context),
                &workspaces,
                &BTreeMap::new(),
                &owners,
            )
            .unwrap_err();
        assert!(
            english.starts_with(
                "The workbench layout was not saved: Could not back up the workbench layout "
            ),
            "{english}"
        );
        assert!(english.contains(&target.display().to_string()));
        memory.set_ui_language(Language::ZhCn);
        let current = memory.error_message(Language::ZhCn).unwrap();
        assert!(
            current.starts_with("工作台布局未保存：无法备份工作台布局 "),
            "{current}"
        );
        assert_eq!(memory.error.as_deref(), Some(current.as_str()));
        let chinese = memory
            .capture(&[context], &workspaces, &BTreeMap::new(), &owners)
            .unwrap_err();
        assert_eq!(chinese, current);
        assert!(english.starts_with("The workbench layout was not saved:"));
        assert_eq!(
            serde_json::to_value(&memory.document).unwrap(),
            original_document
        );
        assert_eq!(fs::read(&target).unwrap(), original);
        assert_eq!(
            fs::read(backup.join("preserve")).unwrap(),
            b"user bytes <>&"
        );
        assert_eq!(
            workspaces["用户workspace"].hosts["main"].id,
            "original-host"
        );
        assert_eq!(
            workspaces["用户workspace"].hosts["main"].layout.left_width,
            300
        );
    }
    #[test]
    fn restore_errors_keep_their_source_reason_across_language_changes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workbench-layout.json");
        let original = br#"{"schemaVersion":99,"servers":{}}"#;
        fs::write(&path, original).unwrap();
        let mut memory = Memory::open_localized(root.path(), Language::En);
        assert_eq!(memory.error.as_deref(), Some("The workbench layout could not be restored. The original file was preserved: Invalid layout version or server count"));
        memory.set_ui_language(Language::ZhCn);
        let chinese = "工作台布局无法恢复，原文件已保留：布局版本或服务器数量无效";
        assert_eq!(memory.error.as_deref(), Some(chinese));
        assert_eq!(
            memory
                .capture(
                    &[],
                    &std::collections::HashMap::new(),
                    &BTreeMap::new(),
                    &BTreeMap::new()
                )
                .unwrap_err(),
            chinese
        );
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    #[cfg(windows)]
    #[test]
    fn a_locked_layout_reports_atomic_commit_failure_in_each_language() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let mut memory = Memory::open_localized(root.path(), Language::En);
        let context = Context {
            workspace_id: "workspace".into(),
            server_id: "server".into(),
            connection_id: "connection".into(),
            generation: 1,
        };
        let owners = BTreeMap::from([("workspace".into(), "main".into())]);
        let mut workspaces = std::collections::HashMap::from([(
            "workspace".into(),
            WorkspaceUi {
                hosts: BTreeMap::from([("main".into(), Host::new("host".into()))]),
                ..Default::default()
            },
        )]);
        memory
            .capture(
                std::slice::from_ref(&context),
                &workspaces,
                &BTreeMap::new(),
                &owners,
            )
            .unwrap();
        let path = root.path().join("workbench-layout.json");
        let original = fs::read(&path).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        workspaces
            .get_mut("workspace")
            .unwrap()
            .hosts
            .get_mut("main")
            .unwrap()
            .layout
            .right_width = 300;
        for (language, prefix) in [
            (
                Language::En,
                "The workbench layout was not saved: Could not save ",
            ),
            (Language::ZhCn, "工作台布局未保存：无法保存 "),
        ] {
            memory.set_ui_language(language);
            let error = memory
                .capture(
                    std::slice::from_ref(&context),
                    &workspaces,
                    &BTreeMap::new(),
                    &owners,
                )
                .unwrap_err();
            assert!(error.starts_with(prefix), "{error}");
            assert_eq!(fs::read(&path).unwrap(), original);
            assert_eq!(
                fs::read(root.path().join("workbench-layout.json.bak")).unwrap(),
                original
            );
        }
        drop(lock);
        memory
            .capture(&[context], &workspaces, &BTreeMap::new(), &owners)
            .unwrap();
        assert!(memory.error.is_none());
        assert!(memory.error_message(Language::En).is_none());
        assert_eq!(memory.primary("server").unwrap().layout.right_width, 300);
    }
    #[test]
    fn legacy_slots_migrate_with_preference_order_and_primary_wins_duplicate_history() {
        let root = std::env::temp_dir().join(format!(
            "sodeck-tool-memory-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let host = serde_json::json!({"slot":1,"center":{"type":"group","groupId":"g0"},"layout":{"leftWidth":280,"rightWidth":280,"leftOpen":false,"rightOpen":false},"bounds":null,"tools":{"a":{"group":null,"side":"right","visible":false,"order":1},"b":{"group":null,"side":"right","visible":false,"order":0}}});
        let mut duplicate = host.clone();
        duplicate["slot"] = serde_json::json!(0);
        storage::write_json(&root.join("workbench-layout.json"),&serde_json::json!({"schemaVersion":1,"servers":{"server":{"primary":1,"hosts":{"0":duplicate,"1":host}}}})).unwrap();
        let original = fs::read(root.join("workbench-layout.json")).unwrap();
        let mut memory = Memory::open(&root);
        assert!(memory.error.is_none());
        assert!(memory
            .hosts("server")
            .iter()
            .find(|h| h.slot == 0)
            .unwrap()
            .tools
            .is_empty());
        let saved = memory.primary("server").unwrap();
        let mut host = saved.seed("runtime-host".into()).unwrap();
        let prefs = BTreeMap::from([
            (
                "a".into(),
                Preference {
                    side: "left".into(),
                    side_customized: false,
                    pinned: true,
                    startup: "none".into(),
                    order: 20,
                },
            ),
            (
                "b".into(),
                Preference {
                    side: "left".into(),
                    side_customized: false,
                    pinned: true,
                    startup: "none".into(),
                    order: 10,
                },
            ),
        ]);
        saved.seed_order(&mut host, &prefs);
        assert_eq!(
            host.sidebars
                .right
                .top
                .entries
                .iter()
                .map(|e| e.definition_key.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert!(host.view_ids().is_empty());
        let context = Context {
            workspace_id: "workspace".into(),
            server_id: "server".into(),
            connection_id: "connection".into(),
            generation: 1,
        };
        let w = WorkspaceUi {
            hosts: BTreeMap::from([("main".into(), host)]),
            ..Default::default()
        };
        memory
            .capture(
                &[context],
                &std::collections::HashMap::from([("workspace".into(), w)]),
                &BTreeMap::new(),
                &BTreeMap::from([("workspace".into(), "main".into())]),
            )
            .unwrap();
        assert_eq!(memory.document.schema_version, 3);
        assert_eq!(
            memory.primary("server").unwrap().tools["b"].order(),
            Some(0)
        );
        assert_eq!(
            fs::read(root.join("workbench-layout.json.bak")).unwrap(),
            original
        );
        let text = fs::read_to_string(root.join("workbench-layout.json")).unwrap();
        assert!(!text.contains("runtime-host") && !text.contains("connection"));
        let mut invalid = memory.document.clone();
        invalid
            .servers
            .get_mut("server")
            .unwrap()
            .hosts
            .get_mut(&1)
            .unwrap()
            .tools
            .get_mut("a")
            .unwrap()
            .placement = Placement::Sidebar {
            location: DockLocation::RIGHT_TOP,
            order: 0,
        };
        storage::write_json(&root.join("workbench-layout.json"), &invalid).unwrap();
        assert!(Memory::open(&root).error.is_some());
        fs::remove_dir_all(root).unwrap();
    }
}
