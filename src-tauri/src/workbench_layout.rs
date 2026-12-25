//! Pure host layout. A layout never creates or disposes a plugin resource.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Node {
    Group {
        #[serde(rename = "groupId")]
        group_id: String,
    },
    Split {
        id: String,
        axis: String,
        ratio: f64,
        first: Box<Node>,
        second: Box<Node>,
    },
}
impl Node {
    pub fn minimum(&self) -> (f64, f64) {
        match self {
            Self::Group { .. } => (280., 180.),
            Self::Split {
                axis,
                first,
                second,
                ..
            } => {
                let (aw, ah) = first.minimum();
                let (bw, bh) = second.minimum();
                if axis == "x" {
                    (aw + bw + 6., ah.max(bh))
                } else {
                    (aw.max(bw), ah + bh + 6.)
                }
            }
        }
    }
    fn graft(&mut self, group: &str, other: &Node, id: &str, axis: &str, before: bool) -> bool {
        match self {
            Self::Group { group_id } if group_id == group => {
                let original = self.clone();
                let (first, second) = if before {
                    (other.clone(), original)
                } else {
                    (original, other.clone())
                };
                *self = Self::Split {
                    id: id.into(),
                    axis: axis.into(),
                    ratio: 0.5,
                    first: Box::new(first),
                    second: Box::new(second),
                };
                true
            }
            Self::Split { first, second, .. } => {
                first.graft(group, other, id, axis, before)
                    || second.graft(group, other, id, axis, before)
            }
            _ => false,
        }
    }
    pub fn groups(&self, out: &mut Vec<String>) {
        match self {
            Self::Group { group_id } => out.push(group_id.clone()),
            Self::Split { first, second, .. } => {
                first.groups(out);
                second.groups(out);
            }
        }
    }
    fn split(&mut self, group: &str, other: &str, id: &str, axis: &str, before: bool) -> bool {
        match self {
            Self::Group { group_id } if group_id == group => {
                let original = self.clone();
                let added = Self::Group {
                    group_id: other.into(),
                };
                let (first, second) = if before {
                    (added, original)
                } else {
                    (original, added)
                };
                *self = Self::Split {
                    id: id.into(),
                    axis: axis.into(),
                    ratio: 0.5,
                    first: Box::new(first),
                    second: Box::new(second),
                };
                true
            }
            Self::Split { first, second, .. } => {
                first.split(group, other, id, axis, before)
                    || second.split(group, other, id, axis, before)
            }
            _ => false,
        }
    }
    fn without(self, group: &str) -> Option<Self> {
        match self {
            Self::Group { group_id } => (group_id != group).then_some(Self::Group { group_id }),
            Self::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => match (first.without(group), second.without(group)) {
                (Some(first), Some(second)) => Some(Self::Split {
                    id,
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (first, second) => first.or(second),
            },
        }
    }
    fn resize(&mut self, split: &str, value: f64) -> bool {
        match self {
            Self::Split { id, ratio, .. } if id == split => {
                *ratio = value;
                true
            }
            Self::Split { first, second, .. } => {
                first.resize(split, value) || second.resize(split, value)
            }
            _ => false,
        }
    }
    fn validate(
        &self,
        depth: usize,
        nodes: &mut HashSet<String>,
        groups: &mut Vec<String>,
    ) -> Result<(), String> {
        if depth > 8 {
            return Err("分屏层级不能超过 8 层".into());
        }
        match self {
            Self::Group { group_id } => groups.push(group_id.clone()),
            Self::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => {
                if !nodes.insert(id.clone())
                    || !["x", "y"].contains(&axis.as_str())
                    || !ratio.is_finite()
                    || !(0.05..=0.95).contains(ratio)
                {
                    return Err("分屏节点无效".into());
                }
                first.validate(depth + 1, nodes, groups)?;
                second.validate(depth + 1, nodes, groups)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub view_ids: Vec<String>,
    pub active_view_id: Option<String>,
    pub explicit_empty: bool,
}
impl Group {
    fn new(id: String, explicit_empty: bool) -> Self {
        Self {
            id,
            view_ids: vec![],
            active_view_id: None,
            explicit_empty,
        }
    }
    fn remove(&mut self, view: &str) {
        let index = self.view_ids.iter().position(|id| id == view).unwrap_or(0);
        self.view_ids.retain(|id| id != view);
        if self.active_view_id.as_deref() == Some(view) {
            self.active_view_id = self
                .view_ids
                .get(index.min(self.view_ids.len().saturating_sub(1)))
                .cloned();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolSlot {
    pub definition_key: String,
    pub view_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Left,
    Right,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Zone {
    Top,
    Bottom,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DockLocation {
    pub side: Side,
    pub zone: Zone,
}
impl DockLocation {
    pub const LEFT_TOP: Self = Self {
        side: Side::Left,
        zone: Zone::Top,
    };
    pub const LEFT_BOTTOM: Self = Self {
        side: Side::Left,
        zone: Zone::Bottom,
    };
    pub const RIGHT_TOP: Self = Self {
        side: Side::Right,
        zone: Zone::Top,
    };
    pub const RIGHT_BOTTOM: Self = Self {
        side: Side::Right,
        zone: Zone::Bottom,
    };
    pub fn top(side: &str) -> Result<Self, String> {
        Self::parse(side, "top")
    }
    pub fn parse(side: &str, zone: &str) -> Result<Self, String> {
        Ok(Self {
            side: match side {
                "left" => Side::Left,
                "right" => Side::Right,
                _ => return Err("无效停靠侧".into()),
            },
            zone: match zone {
                "top" => Zone::Top,
                "bottom" => Zone::Bottom,
                _ => return Err("无效工具区域".into()),
            },
        })
    }
    pub fn side_name(self) -> &'static str {
        match self.side {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
    pub fn zone_name(self) -> &'static str {
        match self.zone {
            Zone::Top => "top",
            Zone::Bottom => "bottom",
        }
    }
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    pub entries: Vec<ToolSlot>,
    pub expanded_key: Option<String>,
}
impl Serialize for Tools {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("Tools", 4)?;
        s.serialize_field("entries", &self.entries)?;
        s.serialize_field("expandedKey", &self.expanded_key)?;
        s.serialize_field("activeViewId", &self.active_view_id())?;
        s.serialize_field("viewIds", &self.view_ids())?;
        s.end()
    }
}
impl Tools {
    pub fn view_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| e.view_id.clone())
            .collect()
    }
    pub fn active_view_id(&self) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| Some(&e.definition_key) == self.expanded_key.as_ref())
            .and_then(|e| e.view_id.as_deref())
    }
    pub fn hide(&mut self, key: &str) {
        if self.expanded_key.as_deref() == Some(key) {
            self.expanded_key = None;
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SidePanel {
    pub top: Tools,
    pub bottom: Tools,
    pub ratio: f64,
}
impl Default for SidePanel {
    fn default() -> Self {
        Self {
            top: Tools::default(),
            bottom: Tools::default(),
            ratio: 0.5,
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sidebars {
    pub left: SidePanel,
    pub right: SidePanel,
}
impl Sidebars {
    pub fn groups(&self) -> impl Iterator<Item = (DockLocation, &Tools)> {
        [
            (DockLocation::LEFT_TOP, &self.left.top),
            (DockLocation::LEFT_BOTTOM, &self.left.bottom),
            (DockLocation::RIGHT_TOP, &self.right.top),
            (DockLocation::RIGHT_BOTTOM, &self.right.bottom),
        ]
        .into_iter()
    }
    pub fn groups_mut(&mut self) -> impl Iterator<Item = (DockLocation, &mut Tools)> {
        [
            (DockLocation::LEFT_TOP, &mut self.left.top),
            (DockLocation::LEFT_BOTTOM, &mut self.left.bottom),
            (DockLocation::RIGHT_TOP, &mut self.right.top),
            (DockLocation::RIGHT_BOTTOM, &mut self.right.bottom),
        ]
        .into_iter()
    }
    pub fn panel(&self, side: Side) -> &SidePanel {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }
    pub fn panel_mut(&mut self, side: Side) -> &mut SidePanel {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }
    pub fn group(&self, location: DockLocation) -> &Tools {
        let panel = self.panel(location.side);
        match location.zone {
            Zone::Top => &panel.top,
            Zone::Bottom => &panel.bottom,
        }
    }
    pub fn group_mut(&mut self, location: DockLocation) -> &mut Tools {
        let panel = self.panel_mut(location.side);
        match location.zone {
            Zone::Top => &mut panel.top,
            Zone::Bottom => &mut panel.bottom,
        }
    }
    pub fn entries(&self) -> impl Iterator<Item = &ToolSlot> {
        self.groups().flat_map(|(_, g)| &g.entries)
    }
    pub fn view_ids(&self) -> impl Iterator<Item = String> + '_ {
        self.entries().filter_map(|e| e.view_id.clone())
    }
    pub fn location(&self, key: &str) -> Option<DockLocation> {
        self.groups()
            .find(|(_, g)| g.entries.iter().any(|e| e.definition_key == key))
            .map(|(l, _)| l)
    }
    pub fn view_location(&self, view: &str) -> Option<DockLocation> {
        self.groups()
            .find(|(_, g)| g.entries.iter().any(|e| e.view_id.as_deref() == Some(view)))
            .map(|(l, _)| l)
    }
    fn take_view(&mut self, view: &str) {
        for (_, g) in self.groups_mut() {
            if let Some(key) = g
                .entries
                .iter()
                .find(|e| e.view_id.as_deref() == Some(view))
                .map(|e| e.definition_key.clone())
            {
                g.hide(&key);
                g.entries.retain(|e| e.definition_key != key);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Host {
    pub id: String,
    pub layout_slot: u32,
    pub bounds: Option<crate::workbench_memory::Bounds>,
    pub layout: crate::workspaces::Layout,
    pub center: Node,
    pub groups: BTreeMap<String, Group>,
    pub sidebars: Sidebars,
    pub dialogs: Vec<String>,
    pub focused_group_id: String,
    pub zoom_group_id: Option<String>,
    pub revision: u64,
}
impl Host {
    pub(crate) fn preserve_focus(&mut self, before: &Self) {
        if self.groups.contains_key(&before.focused_group_id) {
            self.focused_group_id = before.focused_group_id.clone();
        }
        for (id, g) in &mut self.groups {
            if let Some(b) = before.groups.get(id) {
                if b.active_view_id
                    .as_ref()
                    .is_none_or(|v| g.view_ids.contains(v))
                {
                    g.active_view_id = b.active_view_id.clone();
                }
            }
        }
        for (location, old) in before.sidebars.groups() {
            let group = self.sidebars.group_mut(location);
            if old
                .expanded_key
                .as_ref()
                .is_none_or(|key| group.entries.iter().any(|e| &e.definition_key == key))
            {
                group.expanded_key = old.expanded_key.clone();
            }
        }
    }
    pub fn insert_portion(
        &mut self,
        other: Self,
        group: &str,
        axis: &str,
        before: bool,
        split_id: String,
    ) -> Result<(), String> {
        let mut next = self.clone();
        if !["x", "y"].contains(&axis)
            || next.groups.keys().any(|id| other.groups.contains_key(id))
            || !next
                .center
                .graft(group, &other.center, &split_id, axis, before)
        {
            return Err("标签组落点无效".into());
        }
        next.groups.extend(other.groups);
        next.focused_group_id = other.focused_group_id;
        next.zoom_group_id = None;
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn relocate_group(
        &mut self,
        source: &str,
        target: &str,
        edge: &str,
        split_id: String,
    ) -> Result<(), String> {
        if source == target {
            return Ok(());
        }
        if ["center", "tab"].contains(&edge) {
            return self.merge_group(source, target);
        }
        let mut next = self.clone();
        let g = next.remove_group(source)?;
        let mut portion = Host::new(format!("portion-{split_id}"));
        portion.groups.clear();
        portion.groups.insert(source.into(), g);
        portion.center = Node::Group {
            group_id: source.into(),
        };
        portion.focused_group_id = source.into();
        next.insert_portion(
            portion,
            target,
            if ["left", "right"].contains(&edge) {
                "x"
            } else {
                "y"
            },
            ["left", "top"].contains(&edge),
            split_id,
        )?;
        *self = next;
        Ok(())
    }
    pub fn new(id: String) -> Self {
        let group = format!("{id}-root");
        Self {
            id,
            layout_slot: 0,
            bounds: None,
            layout: Default::default(),
            center: Node::Group {
                group_id: group.clone(),
            },
            groups: BTreeMap::from([(group.clone(), Group::new(group.clone(), true))]),
            sidebars: Sidebars::default(),
            dialogs: vec![],
            focused_group_id: group,
            zoom_group_id: None,
            revision: 0,
        }
    }
    pub fn ordered_groups(&self) -> Vec<String> {
        let mut groups = vec![];
        self.center.groups(&mut groups);
        groups
    }
    pub fn view_ids(&self) -> Vec<String> {
        self.ordered_groups()
            .iter()
            .flat_map(|id| self.groups[id].view_ids.clone())
            .chain(self.sidebars.view_ids())
            .chain(self.dialogs.clone())
            .collect()
    }
    pub fn contains(&self, view: &str) -> bool {
        self.groups
            .values()
            .any(|g| g.view_ids.iter().any(|id| id == view))
            || self.sidebars.view_location(view).is_some()
            || self.dialogs.iter().any(|id| id == view)
    }
    pub fn group_of(&self, view: &str) -> Option<String> {
        self.groups
            .values()
            .find(|g| g.view_ids.iter().any(|id| id == view))
            .map(|g| g.id.clone())
    }
    pub fn active_view(&self) -> Option<String> {
        self.groups
            .get(&self.focused_group_id)
            .and_then(|g| g.active_view_id.clone())
    }
    pub fn split(
        &mut self,
        group: &str,
        axis: &str,
        new_group: String,
        split_id: String,
        before: bool,
    ) -> Result<(), String> {
        if !["x", "y"].contains(&axis)
            || !self.groups.contains_key(group)
            || self.groups.contains_key(&new_group)
            || self.groups.len() >= 16
        {
            return Err("分屏目标、方向或组数量无效".into());
        }
        let mut next = self.clone();
        next.center
            .split(group, &new_group, &split_id, axis, before);
        next.groups
            .insert(new_group.clone(), Group::new(new_group.clone(), true));
        next.focused_group_id = new_group;
        next.zoom_group_id = None;
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn remove(&mut self, view: &str) {
        self.dialogs.retain(|id| id != view);
        for g in self.groups.values_mut() {
            g.remove(view);
        }
        self.sidebars.take_view(view);
        let empty = self
            .groups
            .values()
            .filter(|g| g.view_ids.is_empty() && !g.explicit_empty)
            .map(|g| g.id.clone())
            .collect::<Vec<_>>();
        for id in empty {
            if self.groups.len() > 1 {
                let _ = self.remove_group(&id);
            }
        }
        self.revision += 1;
    }
    pub fn place(
        &mut self,
        view: &str,
        group: &str,
        index: usize,
        activate: bool,
    ) -> Result<(), String> {
        if !self.groups.contains_key(group) {
            return Err("目标标签组已关闭".into());
        }
        // Keep the destination while removing its existing occurrence.
        for g in self.groups.values_mut() {
            g.remove(view);
        }
        self.sidebars.take_view(view);
        let g = self.groups.get_mut(group).unwrap();
        g.view_ids.insert(index.min(g.view_ids.len()), view.into());
        g.explicit_empty = false;
        if activate || g.active_view_id.is_none() {
            g.active_view_id = Some(view.into());
        }
        if activate {
            self.focused_group_id = group.into();
        }
        self.prune();
        self.revision += 1;
        Ok(())
    }
    pub fn tool_key(&self, view: &str) -> Option<&str> {
        self.sidebars
            .entries()
            .find(|e| e.view_id.as_deref() == Some(view))
            .map(|e| e.definition_key.as_str())
    }
    pub fn tool_location(&self, key: &str) -> Option<DockLocation> {
        self.sidebars.location(key)
    }
    pub fn has_content(&self) -> bool {
        !self.view_ids().is_empty() || self.sidebars.entries().next().is_some()
    }
    pub fn release(&mut self, view: &str) {
        let slot = self.sidebars.view_location(view).and_then(|l| {
            self.sidebars
                .group(l)
                .entries
                .iter()
                .position(|e| e.view_id.as_deref() == Some(view))
                .map(|i| {
                    (
                        l,
                        i,
                        self.sidebars.group(l).entries[i].definition_key.clone(),
                    )
                })
        });
        self.remove(view);
        if let Some((l, i, key)) = slot {
            let g = self.sidebars.group_mut(l);
            g.entries.insert(
                i.min(g.entries.len()),
                ToolSlot {
                    definition_key: key,
                    view_id: None,
                },
            );
        }
    }
    pub fn dock(
        &mut self,
        view: &str,
        key: &str,
        location: DockLocation,
        activate: bool,
    ) -> Result<(), String> {
        let mut next = self.clone();
        if key.is_empty()
            || key.len() > 256
            || (next.tool_location(key).is_none() && next.sidebars.entries().count() >= 128)
        {
            return Err("工具槽位无效或超出额度".into());
        }
        let at = next
            .sidebars
            .group(location)
            .entries
            .iter()
            .position(|e| e.definition_key == key);
        next.remove(view);
        for (_, g) in next.sidebars.groups_mut() {
            g.hide(key);
            g.entries.retain(|e| e.definition_key != key);
        }
        let g = next.sidebars.group_mut(location);
        g.entries.insert(
            at.unwrap_or(g.entries.len()).min(g.entries.len()),
            ToolSlot {
                definition_key: key.into(),
                view_id: Some(view.into()),
            },
        );
        if activate {
            g.expanded_key = Some(key.into());
        }
        next.revision = self.revision + 1;
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn move_tool(
        &mut self,
        key: &str,
        location: DockLocation,
        before: Option<&str>,
    ) -> Result<(), String> {
        let mut next = self.clone();
        let source = next.tool_location(key).ok_or("工具位置已改变")?;
        let from = next.sidebars.group_mut(source);
        let index = from
            .entries
            .iter()
            .position(|e| e.definition_key == key)
            .ok_or("工具位置已改变")?;
        let entry = from.entries.remove(index);
        let expanded = from.expanded_key.as_deref() == Some(key);
        if source != location {
            from.hide(key);
        }
        let to = next.sidebars.group_mut(location);
        let index = match before {
            Some(b) if b == key => index.min(to.entries.len()),
            Some(b) => to
                .entries
                .iter()
                .position(|e| e.definition_key == b)
                .ok_or("目标工具顺序已改变")?,
            None => to.entries.len(),
        };
        if source != location && expanded {
            to.expanded_key = Some(key.into());
        }
        to.entries.insert(index, entry);
        next.validate()?;
        if next.sidebars != self.sidebars {
            next.revision = self.revision + 1;
            *self = next;
        }
        Ok(())
    }
    pub fn hide_tool(&mut self, key: &str) -> Result<(), String> {
        let l = self.tool_location(key).ok_or("工具位置已改变")?;
        let g = self.sidebars.group_mut(l);
        if g.expanded_key.as_deref() == Some(key) {
            g.expanded_key = None;
            self.revision += 1;
        }
        Ok(())
    }
    pub fn select(&mut self, view: &str) -> Result<(), String> {
        if let Some(group) = self.group_of(view) {
            if self.groups[&group].active_view_id.as_deref() == Some(view)
                && self.focused_group_id == group
            {
                return Ok(());
            }
            self.groups.get_mut(&group).unwrap().active_view_id = Some(view.into());
            self.focused_group_id = group;
        } else if let Some(location) = self.sidebars.view_location(view) {
            let g = self.sidebars.group_mut(location);
            let key = g
                .entries
                .iter()
                .find(|e| e.view_id.as_deref() == Some(view))
                .unwrap()
                .definition_key
                .clone();
            if g.expanded_key.as_ref() == Some(&key) {
                return Ok(());
            }
            g.expanded_key = Some(key);
        } else if !self.dialogs.iter().any(|id| id == view) {
            return Err("页面不属于此工作台".into());
        }
        self.revision += 1;
        Ok(())
    }
    pub fn remove_group(&mut self, group: &str) -> Result<Group, String> {
        if self.groups.len() == 1 {
            return Err("工作台需保留一个标签组".into());
        }
        let root = self
            .center
            .clone()
            .without(group)
            .ok_or("不能移除最后一个组")?;
        let removed = self.groups.remove(group).ok_or("标签组已关闭")?;
        self.center = root;
        if !self.groups.contains_key(&self.focused_group_id) {
            self.focused_group_id = self.ordered_groups()[0].clone();
        }
        if self.zoom_group_id.as_deref() == Some(group) {
            self.zoom_group_id = None;
        }
        self.revision += 1;
        Ok(removed)
    }
    fn prune(&mut self) {
        let empty = self
            .groups
            .values()
            .filter(|g| g.view_ids.is_empty() && !g.explicit_empty)
            .map(|g| g.id.clone())
            .collect::<Vec<_>>();
        for id in empty {
            if self.groups.len() > 1 {
                let _ = self.remove_group(&id);
            }
        }
    }
    pub fn resize(&mut self, split: &str, ratio: f64) -> Result<(), String> {
        if !ratio.is_finite()
            || !(0.05..=0.95).contains(&ratio)
            || !self.center.resize(split, ratio)
        {
            return Err("分屏比例或节点无效".into());
        }
        self.revision += 1;
        Ok(())
    }
    pub fn merge_group(&mut self, source: &str, target: &str) -> Result<(), String> {
        if source == target || !self.groups.contains_key(target) {
            return Err("合并目标无效".into());
        }
        let mut next = self.clone();
        let g = next.remove_group(source)?;
        let to = next.groups.get_mut(target).unwrap();
        to.view_ids.extend(g.view_ids);
        to.explicit_empty = false;
        if g.active_view_id.is_some() {
            to.active_view_id = g.active_view_id;
        }
        next.focused_group_id = target.into();
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn merge_tool_slots(&mut self, other: &Sidebars, collapsed: bool) -> Result<(), String> {
        let mut next = self.sidebars.clone();
        for (location, b) in other.groups() {
            for entry in &b.entries {
                if let Some(existing_location) = next.location(&entry.definition_key) {
                    let a = next.group_mut(existing_location);
                    let index = a
                        .entries
                        .iter()
                        .position(|e| e.definition_key == entry.definition_key)
                        .unwrap();
                    if a.entries[index].view_id.is_some() && entry.view_id.is_some() {
                        return Err("工具存在重复布局位置".into());
                    }
                    if entry.view_id.is_none() {
                        continue;
                    }
                    a.hide(&entry.definition_key);
                    a.entries.remove(index);
                }
                next.group_mut(location).entries.push(entry.clone());
            }
            let a = next.group_mut(location);
            if !collapsed
                && a.expanded_key.is_none()
                && b.expanded_key
                    .as_ref()
                    .is_some_and(|key| a.entries.iter().any(|e| &e.definition_key == key))
            {
                a.expanded_key = b.expanded_key.clone();
            }
        }
        if next.entries().count() > 128 {
            return Err("工具槽位超出额度".into());
        }
        self.sidebars = next;
        Ok(())
    }
    pub fn merge_host(&mut self, other: Self, split_id: String) -> Result<(), String> {
        let mut next = self.clone();
        let empty = !next.has_content();
        if next.groups.len() == 1 && next.groups.values().all(|g| g.view_ids.is_empty()) {
            next.center = other.center;
            next.groups = other.groups;
            next.focused_group_id = other.focused_group_id;
        } else if other.groups.len() == 1 && other.groups.values().all(|g| g.view_ids.is_empty()) {
            // A tool-only host contributes no empty central split.
        } else {
            if next.groups.keys().any(|id| other.groups.contains_key(id)) {
                return Err("标签组标识重复".into());
            }
            next.center = Node::Split {
                id: split_id,
                axis: "x".into(),
                ratio: 0.5,
                first: Box::new(next.center),
                second: Box::new(other.center),
            };
            next.groups.extend(other.groups);
        }
        if empty {
            next.layout = other.layout.clone();
        }
        next.merge_tool_slots(&other.sidebars, false)?;
        if empty {
            next.sidebars.left.ratio = other.sidebars.left.ratio;
            next.sidebars.right.ratio = other.sidebars.right.ratio;
        }
        next.zoom_group_id = None;
        next.revision += 1;
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn validate(&self) -> Result<(), String> {
        let mut nodes = HashSet::new();
        let mut ids = vec![];
        self.center.validate(0, &mut nodes, &mut ids)?;
        if ids.len() > 16
            || ids.len() != self.groups.len()
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
            || ids.iter().any(|id| !self.groups.contains_key(id))
            || !self.groups.contains_key(&self.focused_group_id)
        {
            return Err("标签组归属无效".into());
        }
        let views = self.view_ids();
        if views.iter().collect::<HashSet<_>>().len() != views.len() {
            return Err("页面存在重复布局位置".into());
        }
        if self
            .zoom_group_id
            .as_ref()
            .is_some_and(|id| !self.groups.contains_key(id))
        {
            return Err("放大标签组已关闭".into());
        }
        for (id, g) in &self.groups {
            if id != &g.id
                || g.active_view_id
                    .as_ref()
                    .is_some_and(|id| !g.view_ids.contains(id))
            {
                return Err("活动页面不在标签组中".into());
            }
        }
        for (_, tools) in self.sidebars.groups() {
            if tools
                .expanded_key
                .as_ref()
                .is_some_and(|key| !tools.entries.iter().any(|e| &e.definition_key == key))
            {
                return Err("活动工具不在停靠组中".into());
            }
        }
        for panel in [&self.sidebars.left, &self.sidebars.right] {
            if !panel.ratio.is_finite() || !(0.05..=0.95).contains(&panel.ratio) {
                return Err("工具区域比例无效".into());
            }
        }
        let slots: Vec<_> = self.sidebars.entries().collect();
        if slots.len() > 128
            || slots
                .iter()
                .any(|e| e.definition_key.is_empty() || e.definition_key.len() > 256)
            || slots
                .iter()
                .map(|e| &e.definition_key)
                .collect::<HashSet<_>>()
                .len()
                != slots.len()
        {
            return Err("工具槽位无效或重复".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_split_move_and_merge_keep_unique_instances() {
        let mut h = Host::new("h".into());
        let root = h.focused_group_id.clone();
        h.place("a", &root, 0, true).unwrap();
        h.place("b", &root, 1, true).unwrap();
        h.split(&root, "x", "right".into(), "s1".into(), false)
            .unwrap();
        h.place("b", "right", 0, true).unwrap();
        h.split("right", "y", "bottom".into(), "s2".into(), false)
            .unwrap();
        h.place("c", "bottom", 0, true).unwrap();
        h.resize("s2", 0.7).unwrap();
        h.validate().unwrap();
        assert_eq!(
            h.ordered_groups(),
            vec![root.clone(), "right".into(), "bottom".into()]
        );
        h.merge_group("bottom", "right").unwrap();
        assert_eq!(h.groups["right"].view_ids, vec!["b", "c"]);
        assert_eq!(h.active_view().as_deref(), Some("c"));
        h.validate().unwrap();
    }
    #[test]
    fn empty_split_survives_and_close_selects_next_then_previous() {
        let mut h = Host::new("h".into());
        let root = h.focused_group_id.clone();
        for id in ["a", "b", "c"] {
            h.place(id, &root, usize::MAX, true).unwrap();
        }
        h.select("b").unwrap();
        h.remove("b");
        assert_eq!(h.active_view().as_deref(), Some("c"));
        h.split(&root, "y", "empty".into(), "s".into(), false)
            .unwrap();
        h.remove("c");
        assert!(h.groups.contains_key("empty"));
        assert_eq!(h.groups[&root].active_view_id.as_deref(), Some("a"));
        h.validate().unwrap();
    }
    #[test]
    fn docking_moves_without_duplication_and_merge_failure_is_atomic() {
        let mut h = Host::new("h".into());
        let root = h.focused_group_id.clone();
        h.place("tool", &root, 0, true).unwrap();
        h.dock("tool", "test:tool", DockLocation::RIGHT_TOP, true)
            .unwrap();
        assert_eq!(h.view_ids(), vec!["tool"]);
        assert!(h.active_view().is_none());
        h.validate().unwrap();
        let before = h.clone();
        assert!(h
            .split(&root, "z", "bad".into(), "s".into(), false)
            .is_err());
        assert_eq!(h, before);
        assert!(h.resize("s", f64::NAN).is_err());
        assert_eq!(h, before);
    }
    #[test]
    fn a_returning_host_replaces_its_empty_origin_with_the_same_group_id() {
        let mut origin = Host::new("origin".into());
        let mut returning = origin.clone();
        let root = returning.focused_group_id.clone();
        returning.place("terminal", &root, 0, true).unwrap();
        returning
            .split(&root, "y", "bottom".into(), "split".into(), false)
            .unwrap();
        returning.place("editor", "bottom", 0, true).unwrap();
        origin
            .merge_host(returning.clone(), "merge".into())
            .unwrap();
        assert_eq!(origin.center, returning.center);
        assert_eq!(origin.view_ids(), returning.view_ids());
        let before = origin.clone();
        assert!(origin.merge_host(returning, "duplicate".into()).is_err());
        assert_eq!(origin, before);
    }
    #[test]
    fn slot_order_and_activity_are_atomic_and_noop_keeps_revision() {
        let mut h = Host::new("h".into());
        h.sidebars.left.top.entries.push(ToolSlot {
            definition_key: "a".into(),
            view_id: None,
        });
        h.dock("b-view", "b", DockLocation::LEFT_TOP, true).unwrap();
        h.dock("c-view", "c", DockLocation::RIGHT_TOP, true)
            .unwrap();
        let before = h.clone();
        assert!(h
            .move_tool("a", DockLocation::RIGHT_TOP, Some("missing"))
            .is_err());
        assert_eq!(h, before);
        h.move_tool("a", DockLocation::LEFT_TOP, Some("b")).unwrap();
        assert_eq!(h, before);
        h.move_tool("a", DockLocation::RIGHT_TOP, Some("c"))
            .unwrap();
        assert_eq!(h.sidebars.right.top.active_view_id(), Some("c-view"));
        h.move_tool("b", DockLocation::RIGHT_TOP, Some("c"))
            .unwrap();
        assert!(h.sidebars.left.top.expanded_key.is_none());
        assert_eq!(h.sidebars.right.top.active_view_id(), Some("b-view"));
        assert_eq!(
            h.sidebars
                .right
                .top
                .entries
                .iter()
                .map(|e| e.definition_key.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        let before = h.clone();
        h.move_tool("c", DockLocation::RIGHT_TOP, None).unwrap();
        assert_eq!(h, before);
    }
}
