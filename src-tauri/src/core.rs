use crate::{
    model::*,
    plugins::{self, Instance},
    storage::{self, Store},
    TARGET,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Listener = Arc<dyn Fn(&str, Value) + Send + Sync>;

pub struct AppCore {
    pub weather: crate::weather::Weather,
    pub(crate) locale: Mutex<crate::localization::LocaleState>,
    pub(crate) locale_commit: Mutex<()>,
    pub(crate) finalizer:
        Mutex<Option<Arc<dyn Fn(crate::lifecycle::Target) -> Result<(), String> + Send + Sync>>>,
    pub(crate) executions: crate::session_exec::Executions,
    pub(crate) command_processes: crate::session_process::Processes,
    pub(crate) content_exports: crate::content_export::Exports,
    pub(crate) background_wake: Mutex<Option<std::sync::mpsc::SyncSender<()>>>,
    pub(crate) background_dirty: AtomicBool,
    pub(crate) view_deadlines: crate::component_ui::ViewDeadlines,
    pub(crate) console_sync: crate::console_sync::ConsoleSync,
    pub desktop_files: crate::desktop_files::DesktopFiles,
    pub(crate) network: crate::network::Network,
    pub(crate) files: crate::remote_files::Files,
    pub(crate) network_metrics: crate::network_metrics::Metrics,
    pub(crate) terminals: crate::terminal::Terminals,
    pub(crate) connections: crate::connections::Connections,
    pub(crate) shared_state: Arc<crate::shared_state::StateHub>,
    pub(crate) workbench: Mutex<crate::workbench::State>,
    pub(crate) layout_io: Mutex<()>,
    pub(crate) servers: Mutex<crate::servers::ServerStore>,
    pub(crate) store: Mutex<Store>,
    pub(crate) settings: Mutex<crate::settings::store::SettingsStore>,
    pub(crate) updates: crate::updates::Updates,
    pub(crate) update_network: Arc<crate::update_network::State>,
    pub(crate) official_catalog: Mutex<Option<crate::official_plugins::OfficialCatalog>>,
    pub(crate) update_wake: Arc<tokio::sync::Notify>,
    pub(crate) update_cache_io: Mutex<()>,
    pub(crate) mutations: Mutex<()>,
    startup_enabled: HashSet<String>,
    pub(crate) started_without_plugins: bool,
    pub(crate) instances: Mutex<HashMap<String, Arc<Instance>>>,
    listener: Mutex<Option<Listener>>,
    version: String,
    started_at: u64,
    started: Instant,
    sequence: AtomicU64,
    closing: AtomicBool,
    log_rate: Mutex<(Instant, usize, u64)>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl AppCore {
    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    pub fn open(directory: PathBuf, version: String) -> Result<Arc<Self>, String> {
        // Headless callers can reopen just after shutdown while the last worker releases its Arc.
        let deadline = Instant::now() + Duration::from_secs(2);
        let lease = loop {
            match crate::app_data::Lease::acquire(&directory) {
                Ok(lease) => break lease,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(25))
                }
                Err(error) => {
                    return Err(crate::localization::text(
                        crate::localization::detected("system").language,
                        "backend.core.dataLock",
                        &json!({"error":error.to_string()}),
                        "无法取得应用数据锁：{error}",
                    ))
                }
            }
        };
        Self::open_locked(lease, version)
    }

    pub fn open_locked(
        lease: crate::app_data::Lease,
        version: String,
    ) -> Result<Arc<Self>, String> {
        let directory = lease.root.clone();
        let store = Store::open_locked(lease)?;
        let locale = crate::localization::detected(&store.preferences.language);
        let language = locale.language;
        let mut workbench = crate::workbench::State::open(&directory)?;
        workbench.workspaces.set_ui_language(language);
        workbench.ui.set_ui_language(language);
        let recovery = directory.join("terminal-recovery");
        std::thread::spawn(move || crate::streams::cleanup(&recovery));
        let recovery = directory.join("command-output");
        std::thread::spawn(move || crate::streams::cleanup(&recovery));
        let started_without_plugins = store.errors[0].is_none() && store.plugins.is_empty();
        let servers = crate::servers::ServerStore::open(directory.clone());
        let startup_enabled = store
            .plugins
            .iter()
            .filter(|p| p.enabled)
            .map(|p| p.manifest.id.clone())
            .collect();
        let (shared_state, state_wake) = crate::shared_state::StateHub::new();
        let core = Arc::new(Self {
            weather: crate::weather::Weather::open(
                &directory,
                store.preferences.weather_ambience_enabled,
            ),
            locale: Mutex::new(locale),
            locale_commit: Mutex::new(()),
            finalizer: Mutex::new(None),
            executions: crate::session_exec::Executions::default(),
            command_processes: crate::session_process::Processes::default(),
            content_exports: crate::content_export::Exports::default(),
            background_wake: Mutex::new(None),
            background_dirty: AtomicBool::new(true),
            view_deadlines: Default::default(),
            console_sync: Default::default(),
            desktop_files: crate::desktop_files::DesktopFiles::default(),
            network: crate::network::Network::default(),
            files: crate::remote_files::Files::default(),
            network_metrics: crate::network_metrics::Metrics::default(),
            terminals: crate::terminal::Terminals::default(),
            connections: crate::connections::Connections::open(&directory),
            shared_state: Arc::new(shared_state),
            workbench: Mutex::new(workbench),
            layout_io: Mutex::new(()),
            servers: Mutex::new(servers),
            store: Mutex::new(store),
            settings: Mutex::new(crate::settings::store::SettingsStore::open_localized(
                &directory, language,
            )),
            updates: crate::updates::Updates::default(),
            update_network: Arc::new(crate::update_network::State::default()),
            official_catalog: Mutex::new(None),
            update_wake: Arc::default(),
            update_cache_io: Mutex::new(()),
            mutations: Mutex::new(()),
            startup_enabled,
            started_without_plugins,
            instances: Mutex::new(HashMap::new()),
            listener: Mutex::new(None),
            version,
            started_at: now(),
            started: Instant::now(),
            sequence: AtomicU64::new(0),
            closing: AtomicBool::new(false),
            log_rate: Mutex::new((Instant::now(), 0, 0)),
        });
        core.restore_update_cache();
        crate::component_ui::start_background(&core);
        crate::shared_state::delivery::start(&core, state_wake);
        core.log(
            None,
            "info",
            &core.text("backend.core.started", &json!({}), "SoDeck 已启动"),
            None,
        );
        Ok(core)
    }

    pub fn set_listener(&self, listener: Listener) {
        *self.listener.lock().unwrap() = Some(listener);
    }
    pub fn detach_host(&self) {
        *self.listener.lock().unwrap() = None;
        *self.finalizer.lock().unwrap() = None;
    }

    pub(crate) fn event(&self, name: &str, payload: Value) {
        self.invalidate_console(name);
        let listener = self.listener.lock().unwrap().clone();
        if let Some(listener) = listener {
            listener(name, payload);
        }
    }

    pub(crate) fn application_changed(&self) {
        self.event("core-changed", Value::Null);
    }

    pub(crate) fn updates_changed(&self) {
        self.event("updates-changed", Value::Null);
    }

    /// Only a plugin definition or instance change requires rebuilding the
    /// workbench's view definitions outside the workspace lifecycle.
    pub(crate) fn plugins_changed(&self) {
        if let Err(error) = self.reconcile_ui() {
            self.log(
                None,
                "warn",
                "组件初始化未完成",
                Some(json!({"error":error})),
            );
        }
        self.wake_background();
        if !self.ui_state().workspaces.is_empty() {
            self.event("workspaces-changed", Value::Null);
        }
        self.event("plugins-changed", Value::Null);
    }

    pub(crate) fn next_id(&self) -> String {
        format!(
            "{}-{}-{}",
            self.started_at,
            std::process::id(),
            self.sequence.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn snapshot(&self) -> Snapshot {
        let weather = self.weather.snapshot(now());
        let locale = self.locale();
        let language = locale.language;
        let connections = self.connection_views();
        let store = self.store.lock().unwrap();
        let records = store.plugins.clone();
        let mut snapshot = Snapshot {
            weather,
            locale,
            connected_servers: connections
                .iter()
                .filter(|v| v.state == "connected")
                .count(),
            connecting_servers: connections
                .iter()
                .filter(|v| v.state == "connecting")
                .count(),
            version: self.version.clone(),
            target: TARGET.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            started_at: self.started_at,
            uptime_ms: self.started.elapsed().as_millis() as u64,
            data_directory: store.root.clone(),
            log_directory: store.root.join("logs"),
            preferences: store.preferences.clone(),
            update_mirrors: crate::update_network::BUILTIN_MIRRORS.to_vec(),
            plugins: Vec::new(),
            unread_count: store.messages.iter().filter(|m| !m.read).count(),
            storage_errors: store.error_messages(language),
            restart_required: false,
            started_without_plugins: self.started_without_plugins,
        };
        drop(store);
        if let Some(error) = self
            .settings
            .lock()
            .unwrap()
            .error_message(self.locale().language)
        {
            snapshot.storage_errors.push(error);
        }
        if let Some(error) = self
            .servers
            .lock()
            .unwrap()
            .error_message(self.locale().language)
        {
            snapshot.storage_errors.push(error);
        }
        snapshot.plugins = self.project_plugins(records, language);
        snapshot.restart_required = snapshot.plugins.iter().any(|p| p.pending_restart);
        snapshot
    }

    pub(crate) fn plugin_views(&self) -> Vec<PluginView> {
        let records = self.store.lock().unwrap().plugins.clone();
        self.project_plugins(records, self.locale().language)
    }

    fn project_plugins(
        &self,
        records: Vec<PluginRecord>,
        language: crate::localization::Language,
    ) -> Vec<PluginView> {
        // Snapshot the instance handles so directory checks and translations
        // don't hold either registry or nest the registry and storage locks.
        let instances = self.instances.lock().unwrap().clone();
        let mut plugins = Vec::with_capacity(records.len());
        for record in records {
            let update_source = record.manifest.update_source.clone();
            let installed = (record.directory.clone(), record.manifest.clone());
            let mut view = instances
                .get(&record.manifest.id)
                .map(|i| i.view())
                .unwrap_or_else(|| {
                    let missing = !record.directory.is_dir();
                    PluginView {
                        directory: record.directory,
                        manifest: record.manifest,
                        status: if missing {
                            PluginStatus::Failed
                        } else {
                            PluginStatus::Unloaded
                        },
                        instance_id: None,
                        pid: None,
                        started_at: None,
                        error: missing.then(|| {
                            self.text(
                                "backend.core.pluginDirectoryMissing",
                                &json!({}),
                                "插件目录不存在，请重新选择目录",
                            )
                        }),
                        cleanup_complete: true,
                        enabled: record.enabled,
                        pending_restart: false,
                        pending_version: None,
                        update_error: record.update_error.clone(),
                    }
                });
            if ![
                PluginStatus::Running,
                PluginStatus::Starting,
                PluginStatus::Stopping,
            ]
            .contains(&view.status)
            {
                view.directory = installed.0;
                view.manifest = installed.1;
            }
            if !sodeck_plugin_protocol::supports(&view.manifest.api_version) {
                view.status = PluginStatus::Failed;
                view.error = Some(self.text("backend.core.plugin.requires.core.api.current.api.is.update",&serde_json::json!({"value0":(view.manifest.api_version).to_string(),"value1":(crate::API_VERSION).to_string()}),"插件要求核心 API {value0}，当前为 {value1}；请升级插件"));
            }
            view.enabled = record.enabled;
            view.manifest.update_source = update_source;
            view.manifest.name = sodeck_plugin_protocol::localization::translate(
                &view.manifest.localizations,
                language,
                "plugin.name",
                &json!({}),
                &view.manifest.name,
            );
            view.pending_restart = record.enabled
                != self.startup_enabled.contains(&view.manifest.id)
                || record.pending_update.is_some();
            view.pending_version = record
                .pending_update
                .as_ref()
                .map(|p| p.manifest.version.clone());
            view.update_error = record.update_error;
            plugins.push(view);
        }
        plugins.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        plugins
    }

    pub fn load(self: &Arc<Self>, directory: &Path) -> Result<PluginView, String> {
        if self.closing.load(Ordering::Acquire) {
            return Err(self
                .text(
                    "backend.core.the.application.is.quitting",
                    &serde_json::json!({}),
                    "应用正在退出",
                )
                .into());
        }
        let mut record = plugins::read_manifest_localized(directory, self.locale().language)?;
        if let Some(saved) = self
            .store
            .lock()
            .unwrap()
            .plugins
            .iter()
            .find(|p| p.manifest.id == record.manifest.id)
        {
            record.enabled = saved.enabled;
            record.pending_update = saved.pending_update.clone();
            record.previous = saved.previous.clone();
            record.update_error = saved.update_error.clone();
            record.manifest.update_source = saved.manifest.update_source.clone();
        }
        let id = record.manifest.id.clone();
        let (instance, control, ready, ready_rx) =
            Instance::new(record.clone(), self.next_id(), Arc::downgrade(self));
        {
            let mut instances = self.instances.lock().unwrap();
            if self.closing.load(Ordering::Acquire) {
                return Err(self
                    .text(
                        "backend.core.the.application.is.quitting",
                        &serde_json::json!({}),
                        "应用正在退出",
                    )
                    .into());
            }
            if let Some(existing) = instances.get(&id) {
                let view = existing.view();
                if !view.cleanup_complete {
                    return Err(self.text(
                        "backend.core.plugin.is.already.loading.running.or.stopping",
                        &serde_json::json!({"value0":(view.directory.display()).to_string()}),
                        "插件已在加载、运行或停止中：{value0}",
                    ));
                }
            }
            let saved = self.store.lock().unwrap().register(record);
            if let Err(error) = saved {
                drop(instances);
                self.application_changed();
                return Err(error);
            }
            instances.insert(id, instance.clone());
        }
        self.plugins_changed();
        let core = self.clone();
        let running = instance.clone();
        std::thread::spawn(move || plugins::supervise(core, running, control, ready));
        ready_rx
            .recv_timeout(Duration::from_secs(7))
            .map_err(|_| {
                self.text(
                    "backend.core.plugin.initialization.timed.out.check.plugin.status.and",
                    &serde_json::json!({}),
                    "等待插件初始化结果超时，请查看插件状态与日志",
                )
            })??;
        Ok(instance.view())
    }

    pub fn unload(&self, id: &str) -> Result<PluginView, String> {
        let instance = self
            .instances
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                self.text(
                    "backend.core.plugin.is.not.running",
                    &serde_json::json!({}),
                    "插件未运行",
                )
            })?;
        if instance.view().status == PluginStatus::Stopping {
            return Err(self
                .text(
                    "backend.core.plugin.is.stopping.wait.for.it.to.finish",
                    &serde_json::json!({}),
                    "插件正在卸载，请等待完成",
                )
                .into());
        }
        let receiver = instance.stop()?;
        self.plugins_changed();
        receiver
            .recv_timeout(Duration::from_millis(6000))
            .map_err(|_| {
                self.text(
                    "backend.core.stopping.is.incomplete.check.the.current.state.and",
                    &serde_json::json!({}),
                    "停止尚未完成，请查看实际运行状态并重试停止",
                )
            })??;
        Ok(instance.view())
    }

    pub fn forget(&self, id: &str) -> Result<(), String> {
        let _operation = self.mutations.lock().unwrap();
        self.require_official_install_idle()?;
        if self
            .store
            .lock()
            .unwrap()
            .plugins
            .iter()
            .any(|p| p.manifest.id == id && p.enabled)
        {
            return Err(self
                .text(
                    "backend.core.turn.off.the.plugin.and.restart.before.removing",
                    &serde_json::json!({}),
                    "请先关闭插件并重启，再移除记录",
                )
                .into());
        }
        let mut instances = self.instances.lock().unwrap();
        if instances
            .get(id)
            .is_some_and(|i| !i.view().cleanup_complete)
        {
            return Err(self
                .text(
                    "backend.core.stop.the.plugin.before.removing.its.record",
                    &serde_json::json!({}),
                    "请先卸载插件再移除记录",
                )
                .into());
        }
        let saved = self.store.lock().unwrap().forget(id);
        if saved.is_ok() {
            instances.remove(id);
        }
        drop(instances);
        if saved.is_ok() {
            self.invalidate_update(id);
        }
        drop(_operation);
        saved.inspect_err(|_| self.application_changed())?;
        self.plugins_changed();
        Ok(())
    }

    pub fn shutdown(&self) -> Result<(), String> {
        let ids = self
            .ui_state()
            .workspaces
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        self.ui_state().require_closed(&ids)?;
        self.shutdown_resources()?;
        self.workspace_state().clear();
        Ok(())
    }
    pub(crate) fn shutdown_resources(&self) -> Result<(), String> {
        self.set_closing(true);
        drop(self.mutations.lock().unwrap());
        self.terminals.cancel(|_| true);
        self.executions.cancel(|_| true);
        self.command_processes.cancel(|_| true);
        self.content_exports.cancel(|_| true);
        self.network.cancel(|_| true);
        self.files.cancel(|_| true);
        // Stop transports alongside processes: an outstanding SFTP mutation can only
        // report its real unknown outcome once a lost transport has ended.
        let connections = self.connections.stop_all();
        let instances: Vec<_> = self.instances.lock().unwrap().values().cloned().collect();
        let pending: Vec<_> = instances
            .iter()
            .filter(|i| !i.view().cleanup_complete)
            .map(|i| i.stop())
            .collect();
        let deadline = Instant::now() + Duration::from_millis(6000);
        let mut errors = Vec::new();
        for pending in pending {
            match pending {
                Ok(receiver) => match receiver
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                {
                    Ok(Ok(())) => (),
                    Ok(Err(error)) => errors.push(error),
                    Err(_) => errors.push(
                        self.text(
                            "backend.core.plugin.exit.timed.out.retry.closing",
                            &serde_json::json!({}),
                            "插件退出超时，请重试关闭",
                        )
                        .into(),
                    ),
                },
                Err(error) => errors.push(error),
            }
        }
        if let Err(error) =
            self.wait_resources(|_| true, deadline.saturating_duration_since(Instant::now()))
        {
            errors.push(error);
        }
        let update_deadline = Instant::now() + Duration::from_secs(125);
        while self.updates_busy() && Instant::now() < update_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.updates_busy() {
            errors.push(
                self.text(
                    "backend.core.accepted.update.tasks.are.still.finishing.continue.closing",
                    &serde_json::json!({}),
                    "已接受的更新任务仍在收尾，请继续完成关闭",
                )
                .into(),
            );
        }
        if errors.is_empty() {
            let deadline = Instant::now() + Duration::from_secs(3);
            while connections.iter().any(|t| !t.is_cancelled()) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if connections.iter().any(|t| !t.is_cancelled()) {
                return Err(self
                    .text(
                        "backend.core.connection.resources.are.still.finishing.retry.quitting",
                        &serde_json::json!({}),
                        "连接资源仍在收尾，请重试退出",
                    )
                    .into());
            }
            Ok(())
        } else {
            Err(errors.join("；"))
        }
    }
    pub fn set_finalizer(
        &self,
        finalizer: Arc<dyn Fn(crate::lifecycle::Target) -> Result<(), String> + Send + Sync>,
    ) {
        *self.finalizer.lock().unwrap() = Some(finalizer);
    }

    pub(crate) fn wait_resources(
        &self,
        matches: impl Fn(&crate::resource_owner::Owner) -> bool,
        budget: Duration,
    ) -> Result<(), String> {
        let deadline = Instant::now() + budget;
        loop {
            let counts = [
                self.terminals.pending(&matches),
                self.files.pending(&matches),
                self.network.pending(&matches),
                self.executions.pending(&matches),
                self.command_processes.pending(&matches),
                self.content_exports.pending(&matches),
            ];
            if counts.iter().all(|n| *n == 0) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(self.text("backend.core.resources.are.still.finishing.terminals.files.network.commands",&serde_json::json!({"value0":(counts[0]).to_string(),"value1":(counts[1]).to_string(),"value2":(counts[2]).to_string(),"value3":(counts[3]).to_string(),"value4":(counts[4]).to_string(),"value5":(counts[5]).to_string()}),"资源仍在收尾：终端 {value0}，文件 {value1}，网络 {value2}，命令 {value3}，命令流 {value4}，导出 {value5}"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn add_plugin(&self, directory: &Path) -> Result<String, String> {
        let _operation = self.mutations.lock().unwrap();
        self.require_official_install_idle()?;
        let mut record = plugins::read_manifest_localized(directory, self.locale().language)?;
        let id = record.manifest.id.clone();
        let mut store = self.store.lock().unwrap();
        if store.plugins.iter().any(|p| p.manifest.id == id) {
            return Err(self
                .text(
                    "backend.core.this.plugin.already.has.a.record.manage.it",
                    &serde_json::json!({}),
                    "该插件已有记录，请在详情中管理或移除旧记录后再添加",
                )
                .into());
        }
        record.enabled = true;
        let saved = store.register(record);
        drop(store);
        drop(_operation);
        saved.inspect_err(|_| self.application_changed())?;
        self.plugins_changed();
        Ok(id)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let _operation = self.mutations.lock().unwrap();
        self.require_official_install_idle()?;
        let mut store = self.store.lock().unwrap();
        let mut record = store
            .plugins
            .iter()
            .find(|p| p.manifest.id == id)
            .cloned()
            .ok_or_else(|| {
                self.text(
                    "backend.core.plugin.record.does.not.exist",
                    &serde_json::json!({}),
                    "插件记录不存在",
                )
            })?;
        record.enabled = enabled;
        let saved = store.register(record);
        drop(store);
        drop(_operation);
        saved.inspect_err(|_| self.application_changed())?;
        self.plugins_changed();
        Ok(())
    }

    pub fn set_update_source(&self, id: &str, source: Option<UpdateSource>) -> Result<(), String> {
        self.set_update_source_checked(id, source, None)
    }

    pub fn set_update_source_checked(
        &self,
        id: &str,
        source: Option<UpdateSource>,
        expected: Option<crate::model::UpdateSourceBaseline>,
    ) -> Result<(), String> {
        if let Some(source) = &source {
            crate::updates::validate_source(source)?;
        }
        let _operation = self.mutations.lock().unwrap();
        if self.update_component_busy(id) {
            return Err(self
                .text(
                    "backend.core.this.plugin.is.checking.or.downloading.wait.before",
                    &serde_json::json!({}),
                    "该插件正在检查或下载，请完成后修改来源",
                )
                .into());
        }
        self.require_official_install_idle()?;
        let mut store = self.store.lock().unwrap();
        let mut record = store
            .plugins
            .iter()
            .find(|p| p.manifest.id == id)
            .cloned()
            .ok_or_else(|| {
                self.text(
                    "backend.core.plugin.record.does.not.exist",
                    &serde_json::json!({}),
                    "插件记录不存在",
                )
            })?;
        if expected.is_some_and(|base| base.source != record.manifest.update_source) {
            return Err(self
                .text(
                    "backend.core.another.window.changed.the.update.source.your.draft",
                    &serde_json::json!({}),
                    "更新来源已被另一窗口修改，草稿已保留；请重新读取后保存",
                )
                .into());
        }
        record.manifest.update_source = source.clone();
        // Update sources are user settings and must survive switching program versions.
        if let Some(pending) = &mut record.pending_update {
            pending.manifest.update_source = source.clone();
        }
        if let Some(previous) = &mut record.previous {
            previous.manifest.update_source = source;
        }
        let saved = store.register(record);
        drop(store);
        if saved.is_ok() {
            self.invalidate_update(id);
        }
        drop(_operation);
        saved.inspect_err(|_| self.application_changed())?;
        self.event("plugins-changed", Value::Null);
        Ok(())
    }

    /// Called once during application startup, before any UI-triggered plugin operations.
    pub fn start_enabled(self: &Arc<Self>) {
        let _operation = self.mutations.lock().unwrap();
        self.ui_state().startup_loading = true;
        let records = self.store.lock().unwrap().plugins.clone();
        for mut record in records {
            if let Some(pending) = record.pending_update.take() {
                let checked =
                    plugins::read_manifest_localized(&pending.directory, self.locale().language)
                        .and_then(|candidate| {
                            if candidate.manifest.id != record.manifest.id
                                || candidate.manifest.version != pending.manifest.version
                            {
                                return Err(self
                            .text(
                                "backend.core.the.pending.plugin.update.id.or.version.changed",
                                &serde_json::json!({}),
                                "待更新插件的 ID 或版本已改变",
                            )
                            .into());
                            }
                            Ok(())
                        });
                match checked {
                    Ok(()) => {
                        record.previous = Some(PluginPackage {
                            directory: record.directory.clone(),
                            manifest: record.manifest.clone(),
                        });
                        record.directory = pending.directory;
                        record.manifest = pending.manifest;
                        record.update_error = None;
                    }
                    Err(error) => {
                        record.update_error = Some(error);
                    }
                }
                let saved = self.store.lock().unwrap().register(record.clone());
                if let Err(error) = saved {
                    self.log(None, "error", &error, None);
                    continue;
                }
            }
            if !record.enabled {
                continue;
            }
            match self.load(&record.directory) {
                Ok(_) => {
                    if record.previous.take().is_some() {
                        let saved = self.store.lock().unwrap().register(record.clone());
                        if let Err(error) = saved {
                            self.log(None, "error", &error, None);
                        }
                    }
                }
                Err(error) => {
                    let previous = record
                        .previous
                        .as_ref()
                        .filter(|p| sodeck_plugin_protocol::supports(&p.manifest.api_version));
                    let mut restored = false;
                    if let Some(previous) = previous.cloned() {
                        let mut fallback = record.clone();
                        fallback.directory = previous.directory;
                        fallback.manifest = previous.manifest;
                        if plugins::read_manifest_localized(
                            &fallback.directory,
                            self.locale().language,
                        )
                        .is_ok()
                            && self
                                .store
                                .lock()
                                .unwrap()
                                .register(fallback.clone())
                                .is_ok()
                        {
                            if self.load(&fallback.directory).is_ok() {
                                fallback.update_error = Some(self.text(
                                    "backend.core.the.new.version.failed.to.start.the.compatible",
                                    &serde_json::json!({"error":error.to_string()}),
                                    "新版启动失败，已恢复兼容程序：{error}",
                                ));
                                let _ = self.store.lock().unwrap().register(fallback);
                                restored = true;
                            }
                        }
                    }
                    if !restored {
                        record.update_error = Some(error.clone());
                        let _ = self.store.lock().unwrap().register(record.clone());
                        self.log(
                            None,
                            "error",
                            &self.text(
                                "backend.core.pluginStartFailed",
                                &json!({"id":record.manifest.id,"error":error}),
                                "插件 {id} 启动失败：{error}",
                            ),
                            None,
                        );
                    }
                }
            }
        }
        self.ui_state().startup_loading = false;
        drop(_operation);
        self.plugins_changed();
    }

    pub(crate) fn plugin_needs_restart(&self, id: &str) -> bool {
        self.startup_enabled.contains(id)
            || self
                .instances
                .lock()
                .unwrap()
                .get(id)
                .is_some_and(|p| !p.view().cleanup_complete)
    }

    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }
    pub(crate) fn set_closing(&self, value: bool) {
        self.closing.store(value, Ordering::Release);
        self.connections.configuration_changed.notify_waiters();
        self.weather.closing_changed(value);
        self.update_wake().notify_one();
        self.wake_background();
    }

    pub fn set_theme(&self, theme: &str) -> Result<(), String> {
        let result = self.store.lock().unwrap().set_theme(theme);
        self.application_changed();
        result
    }

    pub fn set_weather_ambience_enabled(&self, enabled: bool) -> Result<(), String> {
        let result = self.weather.set_enabled(self, enabled);
        self.application_changed();
        result
    }

    pub fn resume_services(&self) {
        self.weather.resume();
        self.update_wake().notify_one();
    }

    pub fn set_automatic_updates(&self, enabled: bool) -> Result<(), String> {
        let result = self.store.lock().unwrap().set_automatic_updates(enabled);
        if result.is_ok() {
            self.update_wake().notify_one();
        }
        self.application_changed();
        result
    }

    pub fn set_update_network(
        &self,
        expected_revision: u64,
        input: crate::update_network::Preferences,
    ) -> Result<crate::update_network::Preferences, String> {
        let input = input.validated_localized(self.locale().language)?;
        let saved = self
            .store
            .lock()
            .unwrap()
            .set_update_network(expected_revision, input);
        if saved.is_ok() {
            self.update_network.clear();
        }
        self.application_changed();
        saved
    }

    pub fn release_client(self: &Arc<Self>) -> Result<crate::updates::ReleaseClient, String> {
        let preferences = self
            .store
            .lock()
            .unwrap()
            .preferences
            .update_network
            .clone();
        let weak = Arc::downgrade(self);
        let network =
            crate::update_network::Transport::new(preferences, self.update_network.clone())?
                .follow_language(self)
                .observed(
                    self.update_network_observer(None),
                    Arc::new(move || weak.upgrade().is_none_or(|core| core.is_closing())),
                );
        Ok(crate::updates::ReleaseClient::with_network(
            "https://api.github.com".into(),
            network,
        ))
    }

    pub(crate) fn update_network_observer(
        self: &Arc<Self>,
        id: Option<&str>,
    ) -> Arc<dyn Fn(crate::update_network::Attempt) + Send + Sync> {
        let weak = Arc::downgrade(self);
        let id = id.map(str::to_owned);
        Arc::new(move |attempt| {
            let Some(core) = weak.upgrade() else {
                return;
            };
            if core.is_closing() {
                return;
            }
            if let Some(id) = &id {
                core.update_attempt(id, attempt.clone());
            }
            if attempt.error.is_some() || attempt.attempt > 1 {
                core.log(
                    None,
                    "debug",
                    "更新访问线路已切换或失败",
                    Some(json!({"componentId":id,"network":attempt})),
                );
            }
        })
    }

    pub fn logs(&self, filter: &LogFilter) -> Vec<LogRecord> {
        // Diagnostics have no retry UI. Never report a mixed generation.
        storage::logs::page(&self.store, filter, None)
            .unwrap_or_else(|| storage::logs::recent_only(&self.store, filter))
    }

    pub fn prepare_log_read(
        self: &Arc<Self>,
        window: &str,
        filter: LogFilter,
        reuse: bool,
    ) -> impl FnOnce() -> Result<Vec<LogRecord>, String> + Send + 'static {
        // Capture this document's subscription before queueing blocking I/O.
        let subscription = self.log_subscription(window, reuse);
        let core = self.clone();
        move || {
            storage::logs::page(&core.store, &filter, subscription).ok_or_else(|| {
                core.text(
                    "storage.logsRotating",
                    &json!({}),
                    "日志正在连续轮转，请重试。",
                )
            })
        }
    }

    pub fn messages(&self) -> Vec<Message> {
        let mut messages = self.store.lock().unwrap().messages.clone();
        messages.reverse();
        messages
    }

    pub fn mark_read(&self, id: Option<&str>) -> Result<(), String> {
        let result = self.write_observed(|store| store.mark_read(id));
        if result.is_ok() {
            self.event("messages-changed", Value::Null);
        }
        result
    }

    pub fn unread_count(&self) -> usize {
        self.store
            .lock()
            .unwrap()
            .messages
            .iter()
            .filter(|m| !m.read)
            .count()
    }

    pub fn desktop_preferences(&self) -> (CloseBehavior, bool) {
        let store = self.store.lock().unwrap();
        (
            store.preferences.close_behavior,
            store.preferences.background_close_explained,
        )
    }

    pub fn set_desktop_preferences(
        &self,
        behavior: Option<CloseBehavior>,
        explained: bool,
    ) -> Result<(), String> {
        let result = self
            .store
            .lock()
            .unwrap()
            .set_desktop_preferences(behavior, explained);
        self.application_changed();
        result
    }

    pub(crate) fn plugin_data(&self, id: &str) -> Result<PathBuf, String> {
        let path = self.store.lock().unwrap().root.join("plugin-data").join(id);
        crate::platform::private_directory(&path).map_err(|error| {
            self.text(
                "backend.core.unable.to.create.plugin.data.directory",
                &serde_json::json!({"error":error.to_string()}),
                "无法创建插件数据目录：{error}",
            )
        })?;
        Ok(path)
    }
    pub fn plugin_data_directory(
        &self,
        window: &str,
        surface: &str,
        relative: &[String],
    ) -> Result<PathBuf, String> {
        let view = self.ui_data_writable(window, surface)?;
        if relative.len() > 32 {
            return Err(self
                .text(
                    "backend.core.plugin.data.path.is.too.long",
                    &serde_json::json!({}),
                    "插件数据路径过长",
                )
                .into());
        }
        let root = self.plugin_data(&view.plugin_id)?;
        let root = std::fs::canonicalize(root).map_err(|e| e.to_string())?;
        let mut path = root.clone();
        for part in relative {
            if !crate::platform::valid_data_component(part) {
                return Err(self
                    .text(
                        "backend.core.invalid.plugin.data.path.component",
                        &serde_json::json!({}),
                        "插件数据路径分量无效",
                    )
                    .into());
            }
            path.push(part);
            let attrs = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if attrs.file_type().is_symlink() || !attrs.is_dir() {
                return Err(self
                    .text(
                        "backend.core.plugin.data.path.is.not.a.normal.directory",
                        &serde_json::json!({}),
                        "插件数据路径不是普通目录",
                    )
                    .into());
            }
        }
        let actual = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
        if !actual.starts_with(root) {
            return Err(self
                .text(
                    "backend.core.plugin.data.path.is.outside.its.directory",
                    &serde_json::json!({}),
                    "插件数据路径超出目录",
                )
                .into());
        }
        Ok(actual)
    }

    pub(crate) fn log(
        &self,
        source: Option<(&str, &str)>,
        level: &str,
        message: &str,
        fields: Option<Value>,
    ) {
        self.write_log(source, "core", level, message, fields);
    }

    fn write_log(
        &self,
        source: Option<(&str, &str)>,
        origin: &str,
        level: &str,
        message: &str,
        fields: Option<Value>,
    ) {
        let record = LogRecord {
            id: self.next_id(),
            received_at: now(),
            source: origin.into(),
            plugin_id: source.map(|s| s.0.into()),
            instance_id: source.map(|s| s.1.into()),
            level: level.into(),
            message: message.into(),
            fields,
        };
        self.write_observed(|store| store.append_log(record));
        self.event("logs-changed", Value::Null);
    }

    /// Routine log/message writes only affect their own readers. A storage
    /// error appearing, changing or clearing also affects application health.
    fn write_observed<T>(&self, write: impl FnOnce(&mut Store) -> T) -> T {
        let mut store = self.store.lock().unwrap();
        let before = store.errors.clone();
        let result = write(&mut store);
        let changed = before != store.errors;
        drop(store);
        if changed {
            self.application_changed();
        }
        result
    }

    pub(crate) fn plugin_log(
        &self,
        id: &str,
        instance: &str,
        level: &str,
        message: &str,
        fields: Option<Value>,
    ) -> Result<bool, String> {
        if !["debug", "info", "warn", "error"].contains(&level) {
            return Err(self
                .text(
                    "backend.core.invalid.log.level",
                    &serde_json::json!({}),
                    "无效日志级别",
                )
                .into());
        }
        let mut rate = self.log_rate.lock().unwrap();
        let mut dropped = 0;
        if rate.0.elapsed() >= Duration::from_secs(1) {
            dropped = rate.2;
            *rate = (Instant::now(), 0, 0);
        }
        let accepted = rate.1 < 200;
        if accepted {
            rate.1 += 1;
        } else {
            rate.2 += 1;
        }
        drop(rate);
        if dropped > 0 {
            self.log(
                None,
                "warn",
                "插件日志输出过快，已合并丢弃记录",
                Some(json!({"droppedCount":dropped})),
            );
        }
        if accepted {
            self.write_log(Some((id, instance)), "plugin", level, message, fields);
        }
        Ok(accepted)
    }

    pub(crate) fn publish(
        &self,
        source: Option<(&str, &str)>,
        input: PublishMessage,
    ) -> Result<Message, String> {
        if input.title.trim().is_empty() || input.title.len() > 1024 || input.body.len() > 16 * 1024
        {
            return Err(self
                .text(
                    "backend.core.message.title.is.empty.or.the.title.or",
                    &serde_json::json!({}),
                    "消息标题不能为空，标题或正文过长",
                )
                .into());
        }
        if !["info", "success", "warning", "error"].contains(&input.level.as_str()) {
            return Err(self
                .text(
                    "backend.core.invalid.message.level",
                    &serde_json::json!({}),
                    "无效消息级别",
                )
                .into());
        }
        let message = Message {
            id: self.next_id(),
            plugin_id: source.map(|s| s.0.into()),
            instance_id: source.map(|s| s.1.into()),
            source: if source.is_some() { "plugin" } else { "core" }.into(),
            received_at: now(),
            title: input.title,
            body: input.body,
            level: input.level,
            read: false,
            count: 1,
            dedupe_key: input.dedupe_key,
            action: None,
        };
        self.commit_message(message, input.notify)
    }

    pub(crate) fn commit_message(&self, message: Message, notify: bool) -> Result<Message, String> {
        let (saved, fresh) = self.write_observed(|store| store.publish(message))?;
        self.event("messages-changed", Value::Null);
        if notify && fresh {
            self.event("core-message", serde_json::to_value(&saved).unwrap());
        }
        Ok(saved)
    }

    pub(crate) fn plugin_failure(&self, id: &str, instance: &str, reason: &str) {
        self.log(Some((id, instance)), "error", reason, None);
        let input = PublishMessage {
            title: self.text(
                "backend.core.plugin.failed",
                &serde_json::json!({"id":id.to_string()}),
                "插件运行失败：{id}",
            ),
            body: reason.into(),
            level: "error".into(),
            notify: true,
            dedupe_key: Some(format!("plugin-failed:{id}")),
        };
        // Lifecycle failures originate in the core, with the plugin association attached by it.
        let message = Message {
            id: self.next_id(),
            plugin_id: Some(id.into()),
            instance_id: Some(instance.into()),
            source: "core".into(),
            received_at: now(),
            title: input.title,
            body: input.body,
            level: input.level,
            read: false,
            count: 1,
            dedupe_key: input.dedupe_key,
            action: None,
        };
        let _ = self.commit_message(message, true);
    }
}

#[cfg(test)]
mod desktop_message_tests {
    use super::*;
    #[test]
    fn plugin_commit_notifies_after_storage_and_registry_locks_are_released() {
        let root = tempfile::tempdir().unwrap();
        let plugin = root.path().join("plugin");
        std::fs::create_dir(&plugin).unwrap();
        std::fs::write(plugin.join("entry"), b"not executed").unwrap();
        std::fs::create_dir(plugin.join("ui")).unwrap();
        std::fs::write(plugin.join("ui/index.html"), b"settings").unwrap();
        std::fs::write(
            plugin.join("plugin.json"),
            json!({
                "id":"test.commit","name":"Commit","version":"0.1.0",
                "apiVersion":"2.2","target":TARGET,"entry":"entry",
                "ui":{"entry":"ui/index.html","views":[{"id":"test","title":"Test",
                    "icon":"info","container":"editor","instancePolicy":"multiple"}]},
                "settings":{"schemaVersion":1,"pages":[{"id":"page","title":"Page",
                    "viewTypes":["test"],"groups":[{"id":"group","title":"Group","fields":[
                        {"key":"live","title":"Live","type":"boolean","default":true,"apply":"live"}
                    ]}]}]}
            })
            .to_string(),
        )
        .unwrap();
        let core = AppCore::open(root.path().to_owned(), "test".into()).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let received = events.clone();
        let weak = Arc::downgrade(&core);
        core.set_listener(Arc::new(move |name, _| {
            let core = weak.upgrade().unwrap();
            let snapshot = core.snapshot();
            let updates = core.update_snapshot();
            assert_eq!(snapshot.plugins.len(), updates.items.len());
            received
                .lock()
                .unwrap()
                .push((name.to_owned(), snapshot.storage_errors.len()));
        }));
        let take = || std::mem::take(&mut *events.lock().unwrap());
        let registry = root.path().join("plugins.json");
        std::fs::create_dir(&registry).unwrap();
        assert!(core.add_plugin(&plugin).is_err());
        assert_eq!(take(), [("core-changed".to_owned(), 1)]);
        std::fs::remove_dir(&registry).unwrap();
        let id = core.add_plugin(&plugin).unwrap();
        assert_eq!(take(), [("plugins-changed".to_owned(), 0)]);
        core.set_enabled(&id, false).unwrap();
        assert_eq!(take(), [("plugins-changed".to_owned(), 0)]);
        let settings = root.path().join("component-settings.json");
        std::fs::create_dir(&settings).unwrap();
        assert!(core.settings_page(&id, "page").is_err());
        assert_eq!(take(), [("core-changed".to_owned(), 1)]);
        std::fs::remove_dir(&settings).unwrap();
        core.settings_page(&id, "page").unwrap();
        assert_eq!(take(), [("core-changed".to_owned(), 0)]);
        core.settings_page(&id, "page").unwrap();
        assert!(take().is_empty());
        core.forget(&id).unwrap();
        assert_eq!(take(), [("plugins-changed".to_owned(), 0)]);
    }

    #[test]
    fn display_changes_invalidate_only_their_owners_and_storage_transitions() {
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().to_owned(), "test".into()).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let received = events.clone();
        let weak = Arc::downgrade(&core);
        core.set_listener(Arc::new(move |name, _| {
            // Delivery is allowed to read the committed state immediately.
            let core = weak.upgrade().unwrap();
            let _ = core.unread_count();
            let _ = core.update_overview();
            received.lock().unwrap().push(name.to_owned());
        }));
        let take = || std::mem::take(&mut *events.lock().unwrap());
        core.set_theme("dark").unwrap();
        assert_eq!(take(), ["core-changed"]);
        core.plugin_log("plugin", "instance", "info", "example", None)
            .unwrap();
        assert_eq!(take(), ["logs-changed"]);
        core.update_phase("test", "downloading", None);
        core.update_progress("test", 1, Some(20));
        assert_eq!(take(), ["updates-changed", "updates-changed"]);
        core.update_progress("test", 1, Some(20));
        assert!(take().is_empty());
        core.acknowledge_update_explanation().unwrap();
        assert_eq!(take(), ["updates-changed"]);

        let messages = root.path().join("messages.json");
        std::fs::create_dir(&messages).unwrap();
        assert!(core.mark_read(None).is_err());
        assert_eq!(take(), ["core-changed"]);
        std::fs::remove_dir(&messages).unwrap();
        core.mark_read(None).unwrap();
        assert_eq!(take(), ["core-changed", "messages-changed"]);
        core.mark_read(None).unwrap();
        assert_eq!(take(), ["messages-changed"]);

        let logs = root.path().join("logs");
        std::fs::rename(&logs, root.path().join("original-logs")).unwrap();
        std::fs::write(&logs, b"blocked").unwrap();
        core.log(None, "info", "first", None);
        assert_eq!(take(), ["core-changed", "logs-changed"]);
        core.log(None, "info", "same failure", None);
        assert_eq!(take(), ["logs-changed"]);
        std::fs::remove_file(&logs).unwrap();
        core.log(None, "info", "recovered", None);
        assert_eq!(take(), ["core-changed", "logs-changed"]);
    }
    #[test]
    fn unread_events_cover_silent_duplicate_failure_and_read_without_holding_storage_lock() {
        let root = std::env::temp_dir().join(format!(
            "sodeck-message-events-{}-{}",
            std::process::id(),
            now()
        ));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        let observed = Arc::new(Mutex::new(Vec::new()));
        let output = observed.clone();
        let weak = Arc::downgrade(&core);
        core.set_listener(Arc::new(move |name, _| {
            if name == "messages-changed" {
                output
                    .lock()
                    .unwrap()
                    .push(weak.upgrade().unwrap().unread_count());
            }
        }));
        let input = || PublishMessage {
            title: "silent".into(),
            body: "".into(),
            level: "info".into(),
            notify: false,
            dedupe_key: Some("key".into()),
        };
        let first = core.publish(None, input()).unwrap();
        assert_eq!(core.unread_count(), 1);
        core.mark_read(Some(&first.id)).unwrap();
        core.publish(None, input()).unwrap();
        assert_eq!(core.messages().len(), 1);
        assert_eq!(core.unread_count(), 1);
        core.plugin_failure("test", "instance", "failure");
        core.mark_read(None).unwrap();
        assert_eq!(*observed.lock().unwrap(), vec![1, 0, 1, 2, 0]);
        let messages = root.join("messages.json");
        std::fs::remove_file(&messages).unwrap();
        std::fs::create_dir(&messages).unwrap();
        assert!(core.publish(None, input()).is_err());
        assert_eq!(observed.lock().unwrap().len(), 5);
        core.detach_host();
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn old_preferences_default_to_background_without_overwriting_other_fields() {
        let preferences: Preferences = serde_json::from_value(json!({"theme":"dark"})).unwrap();
        assert_eq!(preferences.close_behavior, CloseBehavior::Background);
        assert!(!preferences.background_close_explained);
        assert_eq!(preferences.theme, "dark");
        assert!(!preferences.weather_ambience_enabled);
        assert!(serde_json::from_value::<CloseBehavior>(json!("unknown")).is_err());
    }
}
