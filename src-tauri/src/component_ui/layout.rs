//! Registration, persisted defaults and per-workspace view selection.
use super::*;

impl Runtime {
    pub(crate) fn set_ui_language(&mut self, language: Language) {
        self.language = language;
        self.memory.set_ui_language(language);
        for workspace in self.workspaces.values_mut() {
            workspace.language = language;
        }
        if let Some(source) = &self.error_source {
            self.error = Some(source.render(language));
        }
    }
    pub(super) fn text(&self, key: &str, args: &Value, fallback: &str) -> String {
        crate::localization::text(self.language, key, args, fallback)
    }
    pub(crate) fn layout_admission(
        &self,
        workspace: &str,
        window: &str,
        group: Option<&str>,
        view: Option<&str>,
        location: Option<DockLocation>,
    ) -> Result<(), String> {
        if self.lifecycle.host_closing(workspace,window)
            || view.is_some_and(|v|self.lifecycle.view_frozen(v))
            || self.lifecycle.operations.values().any(|o|!o.phase.terminal()&&o.adopted_by.is_none()&&o.window==window&&matches!(&o.target,crate::lifecycle::Target::Group{id,workspace_id} if workspace_id==workspace && group==Some(id))) {
            return Err(self.text("component.feedback.the.page.or.tab.group.is.closing",&json!({}),"页面或标签组正在关闭"));
        }
        if self.transfers.values().any(|t| {
            t.movement.workspace_id == workspace && t.blocks(window, group, view, location)
        }) {
            return Err(self.text(
                "component.feedback.the.page.or.destination.tab.group.is.transferring",
                &json!({}),
                "页面或目标标签组正在交接",
            ));
        }
        Ok(())
    }
    pub(crate) fn remove_window_surfaces(&mut self, window: &str) {
        self.surfaces.retain(|_, s| s.window != window);
    }
    pub(crate) fn close_surfaces(&self, ids: &[String]) -> HashMap<String, Vec<String>> {
        let mut windows: HashMap<String, Vec<String>> = HashMap::new();
        for (id, surface) in &self.surfaces {
            if ids.contains(&surface.view) {
                windows
                    .entry(surface.window.clone())
                    .or_default()
                    .push(id.clone());
            }
        }
        windows
    }
    pub(crate) fn remove_views(&mut self, ids: &[String]) {
        for request in self.open_requests.values_mut() {
            if ids.contains(&request.view_id) {
                request.closed = true;
            }
        }
        for w in self.workspaces.values_mut() {
            w.views.retain(|v| !ids.contains(&v.id));
            w.return_locations.retain(|id, _| !ids.contains(id));
            for host in w.hosts.values_mut() {
                for id in ids {
                    host.release(id);
                }
            }
            if w.focused_view_id
                .as_ref()
                .is_some_and(|id| ids.contains(id))
            {
                w.focused_view_id = None;
            }
        }
        self.surfaces.retain(|_, s| !ids.contains(&s.view));
    }
    pub(crate) fn rebind_context(&mut self, context: &Context) {
        self.retain_request_contexts(std::slice::from_ref(context), Some(&context.workspace_id));
        if let Some(w) = self.workspaces.get_mut(&context.workspace_id) {
            let ids: HashSet<_> = w.views.iter().map(|v| v.id.clone()).collect();
            for view in w
                .views
                .iter_mut()
                .filter(|view| view.ended_target.is_none())
            {
                view.context = context.clone();
                view.reset_binding();
            }
            self.surfaces.retain(|_, s| {
                !ids.contains(&s.view)
                    || w.views
                        .iter()
                        .any(|v| v.id == s.view && v.ended_target.is_some())
            });
        }
    }
    pub fn open(root: &Path) -> Result<Self, String> {
        Self::open_localized(root, Language::ZhCn)
    }
    pub fn open_localized(root: &Path, language: Language) -> Result<Self, String> {
        let (preferences, error_source) = match fs::read(root.join("ui-layout.json")) {
            Ok(bytes) => match serde_json::from_slice::<Preferences>(&bytes) {
                Ok(p)
                    if p.schema_version == 1
                        && (160..=480).contains(&p.left_width)
                        && (160..=480).contains(&p.right_width)
                        && p.definitions.values().all(|v| {
                            ["left", "right"].contains(&v.side.as_str())
                                && ["none", "reveal", "createOne"].contains(&v.startup.as_str())
                        }) =>
                {
                    (p, None)
                }
                _ => (
                    Preferences::default(),
                    Some(SourceText::new("component.feedback.component.layout.could.not.be.read.the.original.file.was.preserved",json!({}),"组件布局无法读取，原文件已保留")),
                ),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Preferences::default(), None),
            Err(e) => (
                Preferences::default(),
                Some(SourceText::new("component.feedback.component.layout.could.not.be.read.value",json!({"e":e.to_string()}),"组件布局无法读取：{e}")),
            ),
        };
        Ok(Self {
            language,
            error: error_source.as_ref().map(|source| source.render(language)),
            error_source,
            root: root.into(),
            memory: crate::workbench_memory::Memory::open_localized(root, language),
            restoring_layout: false,
            preferences,
            definitions: BTreeMap::new(),
            actions: BTreeMap::new(),
            open_requests: HashMap::new(),
            workspaces: HashMap::new(),
            surfaces: HashMap::new(),
            lifecycle: crate::lifecycle::Lifecycle::default(),
            requests: HashMap::new(),
            clock: 0,
            startup_loading: false,
            transfers: HashMap::new(),
            move_receipts: HashMap::new(),
            tool_receipts: HashMap::new(),
            window_returns: HashMap::new(),
        })
    }
    pub fn frozen(&self, workspace: &str) -> bool {
        self.lifecycle.frozen(workspace)
    }
    pub fn widths(&self) -> (u16, u16) {
        (self.preferences.left_width, self.preferences.right_width)
    }
    pub fn save_widths(&mut self, left: u16, right: u16) -> Result<(), String> {
        if self.error.is_some() {
            return Err(self.text("component.feedback.the.original.component.layout.file.is.invalid.and.was.not.overwritten",&json!({}),"组件布局原文件异常，未覆盖"));
        }
        if !(160..=480).contains(&left) || !(160..=480).contains(&right) {
            return Err(self.text(
                "component.feedback.the.panel.width.is.out.of.range",
                &json!({}),
                "面板宽度超出范围",
            ));
        }
        let mut preferences = self.preferences.clone();
        preferences.left_width = left;
        preferences.right_width = right;
        storage::write_json_localized(
            self.language,
            &self.root.join("ui-layout.json"),
            &preferences,
        )?;
        self.preferences = preferences;
        Ok(())
    }
    pub(super) fn view(&self, id: &str) -> Result<&View, String> {
        self.workspaces
            .values()
            .flat_map(|w| &w.views)
            .find(|v| v.id == id)
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.component.page.is.closed",
                    &json!({}),
                    "组件页面已关闭",
                )
            })
    }
    pub(crate) fn resource_view(&self, id: &str) -> Result<&View, String> {
        self.view(id)
    }
    pub(crate) fn update_metadata(&mut self, id: &str, metadata: &Value) -> Result<bool, String> {
        self.apply_metadata(id, metadata, MetadataSource::Direct)
    }
    pub(super) fn apply_metadata(
        &mut self,
        id: &str,
        metadata: &Value,
        source: MetadataSource<'_>,
    ) -> Result<bool, String> {
        let language = self.language;
        if matches!(source, MetadataSource::Close(..)) && !self.lifecycle.view_frozen(id) {
            return Err(self.text(
                "component.feedback.close.confirmation.expired",
                &json!({}),
                "关闭确认已失效",
            ));
        }
        let deferred = matches!(source, MetadataSource::Push) && self.lifecycle.view_frozen(id);
        if deferred
            && !(metadata.as_object().is_some_and(|m| m.len() == 1)
                && metadata["busy"].is_boolean())
        {
            return Err(self.text(
                "component.feedback.the.workspace.is.confirming.closure",
                &json!({}),
                "工作区正在确认关闭",
            ));
        }
        if let Some(title) = metadata["title"].as_str() {
            if title.is_empty() || title.len() > 512 {
                return Err(crate::localization::text(
                    language,
                    "component.feedback.invalidTitle",
                    &json!({}),
                    "组件标题无效",
                ));
            }
        }
        if let Some(message) = metadata
            .get("titleMessage")
            .filter(|value| !value.is_null())
        {
            if !message["key"]
                .as_str()
                .is_some_and(|key| key.starts_with("titles.") && key.len() <= 128)
                || !message["args"].is_object()
                || serde_json::to_vec(message).map_or(true, |bytes| bytes.len() > 2048)
            {
                return Err(crate::localization::text(
                    language,
                    "component.feedback.invalidGeneratedTitle",
                    &json!({}),
                    "Invalid generated title description",
                ));
            }
        }
        let v = self
            .workspaces
            .values_mut()
            .flat_map(|w| &mut w.views)
            .find(|v| v.id == id)
            .ok_or_else(|| {
                crate::localization::text(
                    language,
                    "component.feedback.the.component.page.is.closed",
                    &json!({}),
                    "组件页面已关闭",
                )
            })?;
        if let MetadataSource::Reply(original) | MetadataSource::Close(original, _) = source {
            if !v.same_binding(original) {
                return Err(crate::localization::text(
                    language,
                    "component.feedback.the.component.context.changed",
                    &json!({}),
                    "组件上下文已改变",
                ));
            }
        }
        let before = (v.title.clone(), v.dirty, v.busy, v.title_message.clone());
        if let Some(title) = metadata["title"].as_str() {
            v.title = title.into();
            v.title_message = None;
        }
        if let Some(message) = metadata.get("titleMessage") {
            v.title_message = (!message.is_null()).then(|| message.clone());
        }
        if let Some(dirty) = metadata["dirty"].as_bool() {
            v.dirty = dirty;
        }
        if let Some(busy) = metadata["busy"].as_bool() {
            match source {
                MetadataSource::Push => {
                    v.busy_updates.revision += 1;
                    if deferred {
                        v.busy_updates.deferred = Some(busy);
                    } else {
                        v.busy = busy;
                    }
                }
                MetadataSource::Reply(original) => {
                    if v.busy_updates.revision == original.busy_updates.revision {
                        v.busy = busy;
                    }
                }
                MetadataSource::Close(_, revision) => {
                    // A close check owns the decision, but cannot consume a later push.
                    if v.busy_updates.revision == revision {
                        v.busy_updates.deferred = None;
                    }
                    v.busy = busy;
                }
                MetadataSource::Direct => {
                    v.busy_updates.deferred = None;
                    v.busy = busy;
                }
            }
        }
        Ok(before != (v.title.clone(), v.dirty, v.busy, v.title_message.clone()))
    }
    pub(crate) fn resume_busy_updates(&mut self) {
        for view in self.workspaces.values_mut().flat_map(|w| &mut w.views) {
            let Some(busy) = view.busy_updates.deferred else {
                continue;
            };
            if self.lifecycle.view_frozen(&view.id) {
                continue;
            }
            view.busy_updates.deferred = None;
            if view.ended_target.is_none() {
                view.busy = busy;
            }
        }
    }
    pub(crate) fn open_view(
        &mut self,
        context: &Context,
        window: &str,
        group: Option<&str>,
        key: &str,
        resource_key: Option<String>,
        params: Value,
        id: String,
        locate: bool,
    ) -> Result<String, String> {
        if self.frozen(&context.workspace_id) {
            return Err(self.text(
                "component.feedback.the.workspace.is.confirming.closure",
                &json!({}),
                "工作区正在确认关闭",
            ));
        }
        let d = self
            .definitions
            .get(key)
            .filter(|d| d.available)
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.component.is.unregistered.or.unavailable",
                    &json!({}),
                    "组件未登记或不可用",
                )
            })?
            .clone();
        if d.definition.instance_policy == "perResource"
            && resource_key
                .as_ref()
                .is_none_or(|s| s.is_empty() || s.len() > 2048)
        {
            return Err(self.text(
                "component.feedback.a.stable.resource.identifier.is.missing",
                &json!({}),
                "缺少稳定资源标识",
            ));
        }
        let w = self.workspaces.get(&context.workspace_id).ok_or_else(|| {
            self.text(
                "component.feedback.the.component.workspace.has.not.been.initialized",
                &json!({}),
                "组件工作区尚未初始化",
            )
        })?;
        let actual_window = if d.definition.container == "sidebar" {
            w.views
                .iter()
                .find(|v| v.definition_key == key)
                .and_then(|v| w.view_window(&v.id))
                .or_else(|| {
                    w.hosts
                        .iter()
                        .find(|(_, h)| h.tool_location(key).is_some())
                        .map(|(id, _)| id.clone())
                })
                .unwrap_or_else(|| window.into())
        } else {
            window.into()
        };
        let host = self
            .workspaces
            .get(&context.workspace_id)
            .ok_or_else(|| {
                self.text(
                    "component.feedback.the.component.workspace.has.not.been.initialized",
                    &json!({}),
                    "组件工作区尚未初始化",
                )
            })?
            .host(&actual_window)?;
        let destination_group = group.unwrap_or(&host.focused_group_id);
        if d.definition.container == "sidebar"
            && host.tool_location(key).is_none()
            && host.sidebars.entries().count() >= 128
        {
            return Err(self.text(
                "component.feedback.this.workspace.has.reached.its.tool.slot.limit",
                &json!({}),
                "此工作台的工具槽位已满",
            ));
        }
        self.layout_admission(
            &context.workspace_id,
            &actual_window,
            Some(destination_group),
            None,
            if d.definition.container == "sidebar" {
                Some(
                    host.tool_location(key)
                        .unwrap_or(DockLocation::top(&d.definition.default_side)?),
                )
            } else {
                None
            },
        )?;
        let w = self.workspaces.get_mut(&context.workspace_id).unwrap();
        self.clock += 1;
        let existing = w
            .views
            .iter_mut()
            .filter(|v| {
                v.definition_key == key
                    && v.ended_target.is_none()
                    && v.context == *context
                    && (locate
                        || d.definition.instance_policy == "perWorkspace"
                        || (d.definition.instance_policy == "perResource"
                            && v.resource_key == resource_key))
            })
            .max_by_key(|v| v.last_used);
        let selected = if let Some(v) = existing {
            v.last_used = self.clock;
            v.ui_requested = true;
            v.id.clone()
        } else {
            w.views.push(View {
                calls: std::sync::Arc::new(crate::resource_tasks::Tasks::default()),
                creation: Default::default(),
                busy_updates: Default::default(),
                attaching: Default::default(),
                parent_view_id: None,
                id: id.clone(),
                definition_key: key.into(),
                plugin_id: d.plugin_id,
                plugin_instance_id: d.plugin_instance_id,
                context: context.clone(),
                resource_key,
                params,
                title: d.definition.title,
                title_message: Some(
                    json!({"key":format!("views.{}.title",d.definition.id),"args":{}}),
                ),
                dirty: false,
                busy: false,
                error: None,
                last_used: self.clock,
                ended_target: None,
                ui_requested: true,
            });
            id
        };
        // Locate an existing singleton/resource in its current window; opening is not a move.
        let actual_window = w.view_window(&selected).unwrap_or(actual_window);
        let side = w.preferences[key].side.clone();
        let host = w.host_mut(&actual_window)?;
        if host.contains(&selected) {
            host.select(&selected)?;
        } else if d.definition.container == "sidebar" {
            let location = host.tool_location(key).unwrap_or(DockLocation::top(&side)?);
            host.dock(&selected, key, location, true)?;
        } else if d.definition.container == "editor" {
            let group = group
                .filter(|id| host.groups.contains_key(*id))
                .unwrap_or(&host.focused_group_id)
                .to_owned();
            host.place(&selected, &group, usize::MAX, true)?;
        } else if d.definition.container == "dialog" {
            host.dialogs.push(selected.clone());
        }
        Ok(selected)
    }
    pub fn target_ready(&self, workspace: &str, window: &str) -> bool {
        self.workspaces.get(workspace).is_none_or(|w| {
            w.views.iter().filter(|v| v.ui_requested).all(|v| {
                self.surfaces
                    .values()
                    .any(|s| s.view == v.id && s.window == window && s.ready)
            })
        })
    }
    pub fn mounted_surface(&self, view: &str, window: &str) -> Option<String> {
        self.surfaces
            .iter()
            .find(|(_, s)| s.view == view && s.window == window && s.ready)
            .map(|(id, _)| id.clone())
    }
    pub fn require_closed(&self, ids: &[String]) -> Result<(), String> {
        if ids
            .iter()
            .any(|id| self.workspaces.get(id).is_some_and(|w| !w.views.is_empty()))
        {
            return Err(self.text(
                "component.feedback.finish.confirming.component.page.closure.first",
                &json!({}),
                "请先完成组件页面的关闭确认",
            ));
        }
        Ok(())
    }
}
impl AppCore {
    pub(crate) fn reconcile_ui(&self) -> Result<(), String> {
        let plugins = self.plugin_views();
        let containers = crate::workbench_memory::declared_containers(&plugins);
        let startup_commands = {
            let mut state = self.workbench_state();
            let result = self.reconcile_ui_locked(&mut state, &plugins, containers);
            // Earlier removals are committed even if a later layout restore fails.
            self.sync_shared_ui_locked(&state.ui);
            result?
        };
        for (window, params) in startup_commands {
            if let Err(error) = self.command_host_request(&window, &params) {
                self.log(
                    None,
                    "warn",
                    "默认页面命令未接纳",
                    Some(json!({"code":error.code,"message":error.message})),
                );
            }
        }
        Ok(())
    }
    fn reconcile_ui_locked(
        &self,
        state: &mut crate::workbench::State,
        plugins: &[crate::model::PluginView],
        containers: BTreeMap<String, String>,
    ) -> Result<Vec<(String, Value)>, String> {
        let crate::workbench::State {
            workspaces,
            ui,
            commands,
        } = state;
        let contexts = workspaces.contexts();
        commands.retain_contexts(&contexts);
        for p in plugins.iter().filter(|p| p.status != PluginStatus::Running) {
            if let Some(instance) = &p.instance_id {
                commands.stop_instance(&p.manifest.id, instance);
            }
        }
        ui.memory.reconcile_containers(&containers);
        let mut restored = Vec::new();
        let mut startup_commands = Vec::new();
        let live = workspaces.ids();

        let initializing =
            ui.startup_loading || plugins.iter().any(|p| p.status == PluginStatus::Starting);
        ui.retain_request_contexts(&contexts, None);
        for context in &contexts {
            if workspaces.validate_context(context).is_err() {
                commands.invalidate_context(context, "连接已断开");
            }
        }
        ui.workspaces.retain(|id, _| live.contains(id));
        let live_views: HashSet<_> = ui
            .workspaces
            .values()
            .flat_map(|w| w.views.iter().map(|v| v.id.clone()))
            .collect();
        ui.surfaces.retain(|_, s| live_views.contains(&s.view));
        ui.surfaces.retain(|_, s| {
            ui.workspaces
                .values()
                .any(|w| w.view_window(&s.view).as_deref() == Some(&s.window))
                || ui
                    .transfers
                    .values()
                    .any(|t| t.movement.target == s.window && t.views.contains(&s.view))
                || workspaces.pending_for_target(&s.window).is_some_and(|m| {
                    ui.workspaces.get(&m.workspace_id).is_some_and(|w| {
                        w.hosts.get(&m.source).is_some_and(|h| h.contains(&s.view))
                    })
                })
        });
        for d in ui.definitions.values_mut() {
            d.available = false;
        }
        for a in ui.actions.values_mut() {
            a.available = false;
            a.reason = Some(self.text(
                "component.feedback.the.action.provider.is.not.running",
                &json!({}),
                "行为提供者未运行",
            ));
        }
        let mut preferences = ui.preferences.clone();
        for p in plugins.iter().filter(|p| p.status == PluginStatus::Running) {
            if let Some(declaration) = &p.manifest.ui {
                let available = true;
                for a in &declaration.actions {
                    let command_error = self.command_provider(&a.command).err();
                    let available = available && command_error.is_none();
                    let key = format!("{}:{}", p.manifest.id, a.id);
                    ui.actions.insert(
                        key.clone(),
                        RegisteredAction {
                            definition: a.clone(),
                            key,
                            plugin_id: p.manifest.id.clone(),
                            plugin_name: p.manifest.name.clone(),
                            plugin_instance_id: p.instance_id.clone().unwrap(),
                            available,
                            reason: command_error.map(|e| e.to_string()).or_else(|| {
                                (!available).then(|| {
                                    self.text(
                                        "component.feedback.the.action.provider.needs.an.update",
                                        &json!({}),
                                        "行为提供者需要升级",
                                    )
                                })
                            }),
                        },
                    );
                }
                for d in &declaration.views {
                    let key = format!("{}:{}", p.manifest.id, d.id);
                    let preference =
                        preferences
                            .definitions
                            .entry(key.clone())
                            .or_insert(Preference {
                                side: d.default_side.clone(),
                                side_customized: false,
                                pinned: d.default_pinned,
                                startup: d.open_on_workspace.clone(),
                                order: d.startup_order,
                            });
                    if !preference.side_customized {
                        preference.side = d.default_side.clone();
                    }
                    let mut definition = d.clone();
                    let entry = definition
                        .entry
                        .take()
                        .unwrap_or_else(|| declaration.entry.clone());
                    ui.definitions.insert(
                        key.clone(),
                        Registered {
                            definition,
                            key,
                            plugin_id: p.manifest.id.clone(),
                            plugin_name: p.manifest.name.clone(),
                            plugin_instance_id: p.instance_id.clone().unwrap(),
                            entry,
                            available: true,
                            icon_url: crate::plugin_icons::url(&p.manifest, &d.icon),
                            view_changes: sodeck_plugin_protocol::compatible(
                                &p.manifest.api_version,
                                "2.5",
                            ),
                        },
                    );
                }
            }
        }
        if !initializing && preferences.default_create_action.is_none() {
            preferences.default_create_action = ui
                .actions
                .values()
                .find(|a| a.available && a.definition.default_create)
                .map(|a| a.key.clone());
        }
        if ui.error.is_none()
            && serde_json::to_value(&preferences).unwrap()
                != serde_json::to_value(&ui.preferences).unwrap()
            && !initializing
        {
            storage::write_json_localized(
                ui.language,
                &ui.root.join("ui-layout.json"),
                &preferences,
            )?;
            ui.preferences = preferences;
        }
        // Definitions may change container across plugin upgrades; live ordinary pages remain reachable.
        let sidebar_keys: HashSet<_> = containers
            .iter()
            .filter(|(_, kind)| kind.as_str() == "sidebar")
            .map(|(key, _)| key.clone())
            .collect();
        let known_keys: HashSet<_> = containers.keys().cloned().collect();
        for w in ui.workspaces.values_mut() {
            for host in w.hosts.values_mut() {
                let invalid: Vec<_> = host
                    .sidebars
                    .entries()
                    .filter(|e| {
                        known_keys.contains(&e.definition_key)
                            && !sidebar_keys.contains(&e.definition_key)
                    })
                    .cloned()
                    .collect();
                for slot in invalid {
                    if let Some(view) = slot.view_id {
                        let group = host.focused_group_id.clone();
                        host.place(&view, &group, usize::MAX, false)?;
                    } else if let Some(location) = host.tool_location(&slot.definition_key) {
                        let g = host.sidebars.group_mut(location);
                        g.hide(&slot.definition_key);
                        g.entries
                            .retain(|e| e.definition_key != slot.definition_key);
                        host.revision += 1;
                    }
                }
            }
        }
        for context in &contexts {
            let id = &context.workspace_id;
            if ui.frozen(id) || self.is_closing() {
                continue;
            }
            if initializing {
                continue;
            }
            if !ui.workspaces.contains_key(id) {
                let prefs = ui.preferences.definitions.clone();
                let window = workspaces.owner(id).ok_or_else(|| {
                    self.text(
                        "component.feedback.the.workspace.is.closed",
                        &json!({}),
                        "工作区已关闭",
                    )
                })?;
                let mut host = crate::workbench_layout::Host::new(format!("{id}@{window}"));
                host.layout = workspaces
                    .projection(&window)?
                    .workspaces
                    .iter()
                    .find(|w| w.context.workspace_id == *id)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.workspace.is.closed",
                            &json!({}),
                            "工作区已关闭",
                        )
                    })?
                    .layout
                    .clone();
                if let Some(saved) = ui
                    .memory
                    .primary(&context.server_id)
                    .map(|saved| saved.compatible(&containers))
                {
                    host = saved.seed(host.id.clone())?;
                    saved.seed_order(&mut host, &prefs);
                    restored.push((id.clone(), window.clone(), saved));
                }
                ui.workspaces.insert(
                    id.clone(),
                    WorkspaceUi {
                        language: ui.language,
                        preferences: prefs,
                        hosts: BTreeMap::from([(window.clone(), host)]),
                        ..Default::default()
                    },
                );
                ui.seed_tool_slots(id, &window, &context.server_id);
                let mut defs: Vec<_> = ui
                    .definitions
                    .values()
                    .filter(|d| d.available)
                    .cloned()
                    .collect();
                defs.sort_by_key(|d| (d.definition.startup_order, d.key.clone()));
                for d in defs {
                    if let Some(preference) = ui.preferences.definitions.get(&d.key).cloned() {
                        ui.workspaces
                            .get_mut(id)
                            .unwrap()
                            .preferences
                            .entry(d.key.clone())
                            .or_insert(preference);
                    }
                    let policy = ui.workspaces[id]
                        .preferences
                        .get(&d.key)
                        .map(|p| p.startup.clone())
                        .unwrap_or_else(none);
                    if restored.iter().any(|(workspace, _, saved)| {
                        workspace == id && saved.tools.get(&d.key).is_some_and(|t| !t.visible)
                    }) {
                        continue;
                    }
                    if d.definition.container == "sidebar"
                        && ui
                            .memory
                            .tool_slot(&context.server_id, &d.key)
                            .is_some_and(|slot| {
                                ui.workspaces[id]
                                    .hosts
                                    .values()
                                    .all(|h| h.layout_slot != slot)
                            })
                    {
                        continue;
                    }
                    let state = &ui.workspaces[id];
                    let location =
                        state
                            .host(&window)?
                            .tool_location(&d.key)
                            .unwrap_or(DockLocation::top(
                                state
                                    .preferences
                                    .get(&d.key)
                                    .map(|p| p.side.as_str())
                                    .unwrap_or("left"),
                            )?);
                    let occupied = if d.definition.container == "editor" {
                        state.host(&window)?.active_view().is_some()
                    } else {
                        state
                            .host(&window)?
                            .sidebars
                            .group(location)
                            .expanded_key
                            .is_some()
                    };
                    if policy != "none" && !occupied {
                        if let Some(action_id) = &d.definition.create_action_id {
                            if let Some(action) =
                                ui.actions.get(&format!("{}:{action_id}", d.plugin_id))
                            {
                                let name = &action.definition.command;
                                startup_commands.push((window.clone(),json!({"op":"submit","expectedContext":context,"name":name,"requestId":format!("startup:{}",d.definition.id),"startupDefinition":d.key,"payload":null})));
                                continue;
                            }
                            continue;
                        }
                        ui.open_view(
                            context,
                            &window,
                            None,
                            &d.key,
                            None,
                            Value::Null,
                            self.next_id(),
                            false,
                        )?;
                    }
                }
            }
        }
        let preferences = ui.preferences.definitions.clone();
        for w in ui.workspaces.values_mut() {
            for (key, p) in &preferences {
                w.preferences
                    .entry(key.clone())
                    .or_insert_with(|| p.clone());
            }
        }
        for context in &contexts {
            if let Some(window) = workspaces.owner(&context.workspace_id) {
                ui.seed_tool_slots(&context.workspace_id, &window, &context.server_id);
            }
        }
        for context in &contexts {
            if ui.frozen(&context.workspace_id)
                || !ui.workspaces.contains_key(&context.workspace_id)
            {
                continue;
            }
            let defs: Vec<_> = ui
                .definitions
                .values()
                .filter(|d| d.available && d.definition.background_on_workspace)
                .cloned()
                .collect();
            for d in defs {
                let w = ui.workspaces.get_mut(&context.workspace_id).unwrap();
                if let Some(v) = w.views.iter_mut().find(|v| v.definition_key == d.key) {
                    if v.plugin_instance_id != d.plugin_instance_id {
                        ui.surfaces.retain(|_, s| s.view != v.id);
                        v.plugin_instance_id = d.plugin_instance_id.clone();
                        v.reset_binding();
                        v.error = None;
                    }
                } else {
                    w.views.push(View {
                        calls: std::sync::Arc::new(crate::resource_tasks::Tasks::default()),
                        creation: Default::default(),
                        busy_updates: Default::default(),
                        attaching: Default::default(),
                        parent_view_id: None,
                        id: self.next_id(),
                        definition_key: d.key,
                        plugin_id: d.plugin_id,
                        plugin_instance_id: d.plugin_instance_id,
                        context: context.clone(),
                        resource_key: None,
                        params: Value::Null,
                        title: d.definition.title,
                        title_message: None,
                        dirty: false,
                        busy: false,
                        error: None,
                        last_used: 0,
                        ended_target: None,
                        ui_requested: false,
                    });
                }
            }
        }
        for (id, window, saved) in restored {
            for (key, tool) in &saved.tools {
                if !tool.visible {
                    continue;
                }
                if ui.definitions.get(key).is_some_and(|d| {
                    d.available
                        && d.definition.container == "sidebar"
                        && d.definition.instance_policy == "perWorkspace"
                }) {
                    let context = contexts.iter().find(|c| c.workspace_id == id).unwrap();
                    ui.open_view(
                        context,
                        &window,
                        None,
                        key,
                        None,
                        Value::Null,
                        self.next_id(),
                        false,
                    )?;
                }
            }
            let w = ui.workspaces.get_mut(&id).unwrap();
            let tools = w
                .views
                .iter()
                .filter(|v| w.host(&window).is_ok_and(|h| h.contains(&v.id)))
                .map(|v| (v.id.clone(), v.definition_key.clone()))
                .collect::<Vec<_>>();
            saved.apply_tools(w.host_mut(&window)?, &tools)?;
        }
        Ok(startup_commands)
    }
    pub fn ui_snapshot(&self, window: &str) -> Result<Value, String> {
        let locale = self.locale();
        let catalogs: HashMap<String, Value> = self
            .store
            .lock()
            .unwrap()
            .plugins
            .iter()
            .map(|p| (p.manifest.id.clone(), p.manifest.localizations.clone()))
            .collect();
        let mut state = self.workbench_state();
        state.commands.refresh();
        let ui = &state.ui;
        let projection = Self::workspace_projection_locked(&state, window)?;
        let ids: HashSet<_> = projection
            .workspaces
            .iter()
            .chain(projection.incoming_workspaces.iter())
            .map(|w| w.context.workspace_id.clone())
            .chain(
                ui.transfers
                    .values()
                    .filter(|t| t.movement.target == window)
                    .map(|t| t.movement.workspace_id.clone()),
            )
            .collect();
        let mut displayed = HashMap::new();
        for (id, w) in ui.workspaces.iter().filter(|(id, _)| ids.contains(*id)) {
            let mut display = w.clone();
            let mut transfers: Vec<_> = ui
                .transfers
                .values()
                .filter(|t| t.movement.target == window && t.movement.workspace_id == *id)
                .collect();
            transfers.sort_by_key(|t| &t.movement.token);
            for t in &transfers {
                let target = t.target_projection(display.hosts.get(window))?;
                display.hosts.insert(window.into(), target);
            }
            if transfers.is_empty() {
                if let Some(m) = state.workspaces.pending_for_workspace(window, id) {
                    if let Some(host) = w.hosts.get(&m.source) {
                        display.hosts.insert(window.into(), host.clone());
                    }
                }
            }
            let mut projected = display.projection(window);
            projected["tools"] = ui.tool_projection(w);
            if let Some(host) = display.hosts.get(window) {
                let server = state
                    .workspaces
                    .contexts()
                    .into_iter()
                    .find(|c| c.workspace_id == *id)
                    .map(|c| c.server_id);
                if let Some(saved) = server.and_then(|s| {
                    ui.memory
                        .hosts(&s)
                        .into_iter()
                        .find(|h| h.slot == host.layout_slot)
                }) {
                    projected["unavailableTools"]=json!(saved.tools.iter().filter(|(key,_)|!ui.definitions.get(*key).is_some_and(|d|d.available)).map(|(key,t)|json!({"key":key,"groupId":t.group().map(|g|format!("{}-{g}",host.id)),"side":t.location().map(|l|l.side_name()),"zone":t.location().map(|l|l.zone_name())})).collect::<Vec<_>>());
                }
            }
            displayed.insert(id, projected);
        }
        let mut result = json!({"workspace":projection,"definitions":ui.definitions,"actions":ui.actions,"defaultCreateAction":ui.preferences.default_create_action,
          "pendingAction":state.commands.pending(window,ui).into_iter().collect::<Vec<_>>(),
          "transfers":ui.transfers.values().filter(|t|t.movement.source==window||t.movement.target==window).map(|t|t.wire()).collect::<Vec<_>>(),
          "workspaces":displayed,"error":ui.error.clone().or_else(||ui.memory.error_message(locale.language)),"layoutSaveError":ui.memory.error_message(locale.language)});
        crate::localization::project_workbench(&mut result, &catalogs, locale.language);
        Ok(result)
    }
    pub fn ui_action(
        &self,
        window: &str,
        context: &Context,
        action: Value,
    ) -> Result<Value, String> {
        if serde_json::to_vec(&action)
            .map_err(|e| e.to_string())?
            .len()
            > 24 * 1024
        {
            return Err(self.text(
                "component.feedback.the.ui.operation.exceeds.24.kib",
                &json!({}),
                "UI 操作超过 24 KiB",
            ));
        }
        if action["op"] == "open" {
            let binding = self
                .ui_state()
                .definitions
                .get(action["key"].as_str().unwrap_or_default())
                .and_then(|d| {
                    d.definition
                        .create_action_id
                        .as_ref()
                        .map(|id| format!("{}:{id}", d.plugin_id))
                });
            if let Some(key) = binding {
                let command = self
                    .ui_state()
                    .actions
                    .get(&key)
                    .map(|a| a.definition.command.clone())
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.action.has.no.registered.command",
                            &json!({}),
                            "行为没有登记命令",
                        )
                    })?;
                return self.command_host_request(window,&json!({"op":"submit","name":command,"context":context,"requestId":action["requestId"],"actionKey":key,"groupId":action["groupId"],"payload":action["params"]})).map_err(|e|e.to_string());
            }
        }
        if matches!(
            action["op"].as_str(),
            Some("moveTool" | "sidebarSize" | "showSidebarTool" | "hideSidebarTool")
        ) {
            return self.ui_move_tool(window, context, action);
        }
        let mut _workbench = self.workbench_state();
        if let Some(target) = action.get("expectedTabTarget") {
            let target: crate::tab_navigation::Target =
                serde_json::from_value(target.clone()).map_err(|e| e.to_string())?;
            if target.context != *context
                || !matches!(action["op"].as_str(), Some("select" | "hideTool"))
            {
                return Err(self.text(
                    "component.feedback.invalid.tab.action.target",
                    &json!({}),
                    "标签操作目标无效",
                ));
            }
            crate::tab_navigation::validate(
                &_workbench,
                window,
                &target,
                action["viewId"].as_str(),
            )
            .map_err(|_| {
                self.text(
                    "tabs.target.changed",
                    &json!({}),
                    "标签已变化，或正在关闭/交接，请重新操作",
                )
            })?;
        }
        let crate::workbench::State { workspaces, ui, .. } = &mut *_workbench;
        workspaces.validate_owned(window, context)?;

        if ui.lifecycle.host_closing(&context.workspace_id, window) {
            return Err(self.text(
                "component.feedback.the.workspace.is.confirming.closure",
                &json!({}),
                "工作区正在确认关闭",
            ));
        }
        let key = action["key"].as_str().unwrap_or_default();
        let op = action["op"].as_str().ok_or_else(|| {
            self.text(
                "component.feedback.the.component.operation.is.missing",
                &json!({}),
                "缺少组件操作",
            )
        })?;
        if ![
            "select",
            "focus",
            "focusGroup",
            "zoom",
            "splitRatio",
            "preference",
            "recommend",
            "collapse",
            "locate",
        ]
        .contains(&op)
        {
            let host = ui
                .workspaces
                .get(&context.workspace_id)
                .ok_or_else(|| {
                    self.text(
                        "component.feedback.the.workspace.is.closed.74",
                        &json!({}),
                        "工作台已关闭",
                    )
                })?
                .host(window)?;
            let view = action["viewId"].as_str();
            let group = action["groupId"]
                .as_str()
                .or(Some(host.focused_group_id.as_str()));
            ui.layout_admission(
                &context.workspace_id,
                window,
                group,
                view,
                action["side"]
                    .as_str()
                    .map(|side| {
                        DockLocation::parse(side, action["zone"].as_str().ok_or("缺少工具区域")?)
                    })
                    .transpose()?,
            )?;
            if let Some(source) = action["sourceGroupId"].as_str() {
                ui.layout_admission(&context.workspace_id, window, Some(source), None, None)?;
            }
            if let Some(view) = view {
                let source = host.group_of(view);
                ui.layout_admission(
                    &context.workspace_id,
                    window,
                    source.as_deref(),
                    Some(view),
                    None,
                )?;
            }
        }
        let mut result = Value::Null;
        match op {
            "split" | "moveView" | "dock" | "hideTool" | "splitRatio" | "zoom" | "mergeGroup"
            | "moveGroup" | "closeEmptyGroup" | "focusGroup" => {
                let w = ui
                    .workspaces
                    .get_mut(&context.workspace_id)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.workspace.is.closed.74",
                            &json!({}),
                            "工作台已关闭",
                        )
                    })?;
                let mut host = w.host(window)?.clone();
                if action["revision"]
                    .as_u64()
                    .is_some_and(|r| r != host.revision)
                {
                    return Err(self.text(
                        "component.feedback.the.layout.changed.read.it.again",
                        &json!({}),
                        "布局已改变，请重新读取",
                    ));
                }
                let group = action["groupId"]
                    .as_str()
                    .unwrap_or(&host.focused_group_id)
                    .to_owned();
                match op {
                    "split" => {
                        let id = self.next_id();
                        host.split(
                            &group,
                            action["axis"].as_str().ok_or_else(|| {
                                self.text(
                                    "component.feedback.the.split.direction.is.missing",
                                    &json!({}),
                                    "缺少分屏方向",
                                )
                            })?,
                            id.clone(),
                            self.next_id(),
                            action["before"] == true,
                        )?;
                        if let Some(view) = action["viewId"].as_str() {
                            if !host.contains(view) {
                                return Err(self.text(
                                    "component.feedback.the.page.does.not.belong.to.this.workspace",
                                    &json!({}),
                                    "页面不属于此工作台",
                                ));
                            }
                            // A requested split keeps its source usable even when its only page moves.
                            let source = host.groups.get_mut(&group).ok_or_else(|| {
                                self.text(
                                    "component.feedback.the.source.tab.group.is.closed",
                                    &json!({}),
                                    "源标签组已关闭",
                                )
                            })?;
                            if source.view_ids.as_slice() == [view] {
                                source.explicit_empty = true;
                            }
                            host.place(view, &id, 0, true)?;
                        }
                        result = json!({"groupId":id});
                    }
                    "moveView" => {
                        let view = action["viewId"].as_str().ok_or_else(|| {
                            self.text(
                                "component.feedback.the.page.is.missing",
                                &json!({}),
                                "缺少页面",
                            )
                        })?;
                        if !host.contains(view) {
                            return Err(self.text(
                                "component.feedback.the.page.does.not.belong.to.this.workspace",
                                &json!({}),
                                "页面不属于此工作台",
                            ));
                        }
                        host.place(
                            view,
                            &group,
                            action["index"].as_u64().unwrap_or(u64::MAX) as usize,
                            true,
                        )?;
                    }
                    "dock" | "hideTool" => {
                        let view = action["viewId"].as_str().ok_or_else(|| {
                            self.text(
                                "component.feedback.the.page.is.missing",
                                &json!({}),
                                "缺少页面",
                            )
                        })?;
                        if !host.contains(view)
                            || w.views
                                .iter()
                                .find(|v| v.id == view)
                                .and_then(|v| ui.definitions.get(&v.definition_key))
                                .is_none_or(|d| d.definition.container != "sidebar")
                        {
                            return Err(self.text(
                                "component.feedback.only.tools.from.this.workspace.can.be.docked",
                                &json!({}),
                                "只有此工作台的工具可以停靠",
                            ));
                        }
                        let key = w
                            .views
                            .iter()
                            .find(|v| v.id == view)
                            .unwrap()
                            .definition_key
                            .clone();
                        let location = if let Some(side) = action["side"].as_str() {
                            DockLocation::parse(
                                side,
                                action["zone"].as_str().ok_or("缺少工具区域")?,
                            )?
                        } else {
                            host.tool_location(&key)
                                .unwrap_or(DockLocation::top(&w.preferences[&key].side)?)
                        };
                        if host.tool_location(&key).is_some() {
                            host.move_tool(&key, location, action["beforeKey"].as_str())?;
                        } else {
                            host.dock(view, &key, location, op != "hideTool")?;
                        }
                        if op == "hideTool" {
                            host.hide_tool(&key)?;
                        }
                    }

                    "splitRatio" => host.resize(
                        action["splitId"].as_str().ok_or_else(|| {
                            self.text(
                                "component.feedback.the.split.node.is.missing",
                                &json!({}),
                                "缺少分屏节点",
                            )
                        })?,
                        action["ratio"].as_f64().ok_or_else(|| {
                            self.text(
                                "component.feedback.the.ratio.is.missing",
                                &json!({}),
                                "缺少比例",
                            )
                        })?,
                    )?,
                    "zoom" => {
                        if !host.groups.contains_key(&group) {
                            return Err(self.text(
                                "component.feedback.the.tab.group.is.closed",
                                &json!({}),
                                "标签组已关闭",
                            ));
                        }
                        host.zoom_group_id = if host.zoom_group_id.as_deref() == Some(&group) {
                            None
                        } else {
                            Some(group)
                        };
                        host.revision += 1;
                    }
                    "moveGroup" => host.relocate_group(
                        action["sourceGroupId"].as_str().ok_or_else(|| {
                            self.text(
                                "component.feedback.the.source.tab.group.is.missing",
                                &json!({}),
                                "缺少源标签组",
                            )
                        })?,
                        &group,
                        action["edge"].as_str().unwrap_or("center"),
                        self.next_id(),
                    )?,
                    "mergeGroup" => host.merge_group(
                        action["sourceGroupId"].as_str().ok_or_else(|| {
                            self.text(
                                "component.feedback.the.source.tab.group.is.missing",
                                &json!({}),
                                "缺少源标签组",
                            )
                        })?,
                        &group,
                    )?,
                    "closeEmptyGroup" => {
                        if host
                            .groups
                            .get(&group)
                            .is_none_or(|g| !g.view_ids.is_empty())
                        {
                            return Err(self.text("component.feedback.the.tab.group.still.contains.pages.close.the.pages.first",&json!({}),"标签组仍有页面，请先关闭页面"));
                        }
                        host.remove_group(&group)?;
                    }
                    "focusGroup" => {
                        if !host.groups.contains_key(&group) {
                            return Err(self.text(
                                "component.feedback.the.tab.group.is.closed",
                                &json!({}),
                                "标签组已关闭",
                            ));
                        }
                        host.focused_group_id = group;
                        host.revision += 1;
                    }
                    _ => unreachable!(),
                }
                host.validate()?;
                w.hosts.insert(window.into(), host);
            }
            "open" | "toggle" | "locate" => {
                let request = action["requestId"].as_str().ok_or_else(|| {
                    self.text(
                        "component.feedback.requestid.is.missing",
                        &json!({}),
                        "缺少 requestId",
                    )
                })?;
                if request.len() > 128 {
                    return Err(self.text(
                        "component.feedback.requestid.is.too.long",
                        &json!({}),
                        "requestId 过长",
                    ));
                }
                let request_key = json!([context, request]).to_string();
                if let Some(id) = ui.requests.get(&request_key) {
                    return Ok(
                        json!({"viewId":id,"windowId":ui.workspaces[&context.workspace_id].view_window(id)}),
                    );
                }
                let d = ui
                    .definitions
                    .get(key)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.component.is.not.registered",
                            &json!({}),
                            "组件未登记",
                        )
                    })?
                    .clone();
                let state = ui.workspaces.get(&context.workspace_id).ok_or_else(|| {
                    self.text(
                        "component.feedback.the.component.is.not.ready",
                        &json!({}),
                        "组件尚未就绪",
                    )
                })?;
                let host = state.host(window)?;

                let toggled = op == "toggle"
                    && d.definition.container == "sidebar"
                    && host.tool_location(key).is_some_and(|l| {
                        host.sidebars.group(l).expanded_key.as_deref() == Some(key)
                    });
                if toggled {
                    ui.workspaces
                        .get_mut(&context.workspace_id)
                        .unwrap()
                        .host_mut(window)?
                        .hide_tool(key)?;
                } else {
                    let id = ui.open_view(
                        context,
                        window,
                        action["groupId"].as_str(),
                        key,
                        action["resourceKey"].as_str().map(str::to_owned),
                        action["params"].clone(),
                        self.next_id(),
                        op == "locate",
                    )?;
                    if d.definition.container == "dialog" {
                        let parent = action["sourceViewId"].as_str().map(str::to_owned);
                        if let Some(v) = ui
                            .workspaces
                            .get_mut(&context.workspace_id)
                            .unwrap()
                            .views
                            .iter_mut()
                            .find(|v| v.id == id)
                        {
                            v.parent_view_id = parent;
                        }
                    }
                    if ui.requests.len() >= 256 {
                        ui.requests.clear();
                    }
                    ui.requests.insert(request_key, id.clone());
                    let location = ui.workspaces[&context.workspace_id].view_window(&id);
                    result = json!({"viewId":id,"windowId":location});
                }
            }
            "select" | "focus" => {
                let id = action["viewId"].as_str().ok_or_else(|| {
                    self.text(
                        "component.feedback.viewid.is.missing",
                        &json!({}),
                        "缺少 viewId",
                    )
                })?;
                ui.clock += 1;
                let clock = ui.clock;
                let w = ui
                    .workspaces
                    .get_mut(&context.workspace_id)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.component.workspace.is.closed",
                            &json!({}),
                            "组件工作区已关闭",
                        )
                    })?;
                let index = w.views.iter().position(|v| v.id == id).ok_or_else(|| {
                    self.text(
                        "component.feedback.the.component.page.is.closed",
                        &json!({}),
                        "组件页面已关闭",
                    )
                })?;
                w.host_mut(window)?.select(id)?;
                let v = &mut w.views[index];
                v.last_used = clock;
                if ui
                    .definitions
                    .get(&v.definition_key)
                    .is_some_and(|d| d.definition.location_provider.is_some())
                {
                    w.last_location_view_id = Some(id.into());
                }
                w.focused_view_id = Some(id.into());
                w.focused_window_id = Some(window.into());
            }
            "collapse" => {
                let location = DockLocation::parse(
                    action["side"].as_str().ok_or("缺少停靠侧")?,
                    action["zone"].as_str().ok_or("缺少工具区域")?,
                )?;
                ui.layout_admission(&context.workspace_id, window, None, None, Some(location))?;
                let w = ui
                    .workspaces
                    .get_mut(&context.workspace_id)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.component.workspace.is.closed",
                            &json!({}),
                            "组件工作区已关闭",
                        )
                    })?;
                let key = action["key"].as_str().ok_or("缺少工具 key")?;
                if w.host(window)?.tool_location(key) != Some(location) {
                    return Err("工具位置已改变".into());
                }
                w.host_mut(window)?.hide_tool(key)?;
                w.host_mut(window)?.revision += 1;
            }
            "preference" | "recommend" => {
                if ui.error.is_some() {
                    return Err(self.text("component.feedback.the.original.layout.file.is.invalid.repair.ui.layout.json.first",&json!({}),"布局原文件异常，请先修复 ui-layout.json"));
                }
                let d = ui
                    .definitions
                    .get(key)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.component.is.not.registered",
                            &json!({}),
                            "组件未登记",
                        )
                    })?
                    .clone();
                let mut prefs = ui.preferences.clone();
                let p = prefs.definitions.get_mut(key).ok_or_else(|| {
                    self.text(
                        "component.feedback.the.layout.is.not.ready",
                        &json!({}),
                        "布局尚未就绪",
                    )
                })?;
                if op == "recommend" {
                    p.side = d.definition.default_side;
                    p.side_customized = false;
                    p.pinned = d.definition.default_pinned;
                    p.startup = d.definition.open_on_workspace;
                    p.order = d.definition.startup_order;
                }
                if let Some(side) = action["side"].as_str() {
                    if !["left", "right"].contains(&side) {
                        return Err(self.text(
                            "component.feedback.invalid.sidebar",
                            &json!({}),
                            "无效侧栏",
                        ));
                    }
                    p.side = side.into();
                    p.side_customized = true;
                }
                if let Some(pinned) = action["pinned"].as_bool() {
                    p.pinned = pinned;
                }
                if let Some(startup) = action["startup"].as_str() {
                    if !["none", "reveal", "createOne"].contains(&startup)
                        || (d.definition.instance_policy == "perResource" && startup != "none")
                    {
                        return Err(self.text(
                            "component.feedback.invalid.default.opening.behavior",
                            &json!({}),
                            "无效默认打开方式",
                        ));
                    }
                    p.startup = startup.into();
                }
                if let Some(order) = action["order"].as_u64() {
                    p.order = u32::try_from(order).map_err(|_| {
                        self.text(
                            "component.feedback.the.order.value.is.too.large",
                            &json!({}),
                            "顺序过大",
                        )
                    })?;
                }
                let next = p.clone();
                storage::write_json_localized(
                    ui.language,
                    &ui.root.join("ui-layout.json"),
                    &prefs,
                )?;
                ui.preferences = prefs;
                for w in ui.workspaces.values_mut() {
                    w.preferences.insert(key.into(), next.clone());
                }
            }
            "reorder" => {
                let id = action["viewId"].as_str().ok_or_else(|| {
                    self.text(
                        "component.feedback.viewid.is.missing",
                        &json!({}),
                        "缺少 viewId",
                    )
                })?;
                let index = action["index"].as_u64().ok_or_else(|| {
                    self.text(
                        "component.feedback.the.order.is.missing",
                        &json!({}),
                        "缺少顺序",
                    )
                })? as usize;
                let w = ui
                    .workspaces
                    .get_mut(&context.workspace_id)
                    .ok_or_else(|| {
                        self.text(
                            "component.feedback.the.component.workspace.is.closed",
                            &json!({}),
                            "组件工作区已关闭",
                        )
                    })?;
                let host = w.host_mut(window)?;
                let group = host.group_of(id).ok_or_else(|| {
                    self.text(
                        "component.feedback.the.page.is.not.in.a.central.tab.group",
                        &json!({}),
                        "页面不在中央标签组中",
                    )
                })?;
                host.place(id, &group, index, false)?;
            }
            _ => {
                return Err(self.text(
                    "component.feedback.unknown.component.ui.operation.98",
                    &json!({}),
                    "未知组件 UI 操作",
                ))
            }
        }
        self.sync_shared_ui_locked(&ui);
        drop(_workbench);
        self.workspace_changed();
        Ok(result)
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    fn runtime() -> Runtime {
        let directory = tempfile::tempdir().unwrap();
        let mut runtime = Runtime::open(directory.path()).unwrap();
        let context:Context=serde_json::from_value(json!({"serverId":"server","connectionId":"connection","workspaceId":"workspace","generation":1})).unwrap();
        runtime
            .workspaces
            .entry("workspace".into())
            .or_default()
            .views
            .push(View {
                id: "view".into(),
                calls: Default::default(),
                creation: Default::default(),
                busy_updates: Default::default(),
                attaching: Default::default(),
                definition_key: "plugin:terminal".into(),
                plugin_id: "plugin".into(),
                plugin_instance_id: "instance".into(),
                context,
                resource_key: None,
                parent_view_id: None,
                params: Value::Null,
                title: "Terminal 1".into(),
                dirty: false,
                title_message: Some(json!({"key":"titles.terminal","args":{"number":1}})),
                busy: false,
                error: None,
                last_used: 0,
                ended_target: None,
                ui_requested: true,
            });
        runtime
    }

    #[test]
    fn stale_metadata_cannot_cross_instance_context_or_logical_view_replacement() {
        let mut runtime = runtime();
        let view = runtime.view("view").unwrap().clone();
        runtime.workspaces.get_mut("workspace").unwrap().views[0]
            .busy_updates
            .deferred = Some(true);
        runtime.rebind_context(&view.context);
        runtime.resume_busy_updates();
        assert!(!runtime.view("view").unwrap().busy);
        let mut old_context = runtime.view("view").unwrap().clone();
        old_context.context.generation += 1;
        let mut old_instance = runtime.view("view").unwrap().clone();
        old_instance.plugin_instance_id = "old".into();
        for previous in [old_context, old_instance, view] {
            assert!(runtime
                .apply_metadata(
                    "view",
                    &json!({"busy":true,"dirty":true,"title":"stale"}),
                    MetadataSource::Reply(&previous)
                )
                .is_err());
            let current = runtime.view("view").unwrap();
            assert!(!current.busy && !current.dirty);
            assert_eq!(current.title, "Terminal 1");
        }
    }

    #[test]
    fn explicit_custom_titles_clear_generated_messages_and_invalid_metadata_is_atomic() {
        let mut runtime = runtime();
        assert!(runtime
            .update_metadata("view", &json!({"title":"指定命令 <>&","titleMessage":null}))
            .unwrap());
        let view = runtime.view("view").unwrap();
        assert_eq!(view.title, "指定命令 <>&");
        assert_eq!(view.title_message, None);
        assert!(runtime
            .update_metadata(
                "view",
                &json!({"title":"Must not commit","titleMessage":{"key":"invalid","args":{}}})
            )
            .is_err());
        assert_eq!(runtime.view("view").unwrap().title, "指定命令 <>&");
        runtime
            .update_metadata(
                "view",
                &json!({"titleMessage":{"key":"titles.terminal","args":{"number":2}}}),
            )
            .unwrap();
        assert!(runtime.view("view").unwrap().title_message.is_some());
        runtime
            .update_metadata("view", &json!({"title":"Custom again"}))
            .unwrap();
        assert_eq!(runtime.view("view").unwrap().title_message, None);
    }
}
