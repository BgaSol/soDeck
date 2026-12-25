use super::*;

#[derive(Default)]
pub(crate) struct Updates {
    pub(super) inner: std::sync::Mutex<UpdateState>,
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedInfo {
    pub version: String,
    pub api: Option<String>,
    pub notes: String,
}

#[derive(Default)]
pub(super) struct UpdateState {
    pub(super) running: bool,
    pub(super) control: UpdateControl,
    pub(super) cache_error: Option<String>,
    pub(super) check_failures: usize,
    pub(super) items: HashMap<String, UpdateView>,
    pub(super) candidates: HashMap<String, UpdateManifest>,
    pub(super) busy: HashSet<String>,
    pub(super) checking_all: bool,
    pub(super) official_installing: bool,
    pub(super) official_preparation: Option<crate::desktop_updates::OfficialPreparation>,
    pub(super) last_checked_at: u64,
    pub(super) next_check_at: u64,
    pub(super) error: Option<String>,
}

impl UpdateState {
    pub(crate) fn is_busy(&self) -> bool {
        self.running || self.checking_all || self.official_installing || !self.busy.is_empty()
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOverview {
    pub checking: bool,
    pub busy: bool,
    pub last_checked_at: u64,
    pub next_check_at: u64,
    pub error: Option<String>,
    pub paused: bool,
    pub pausing: bool,
    pub explanation_seen: bool,
    pub check_failures: usize,
    pub incompatible_plugins: Vec<String>,
}

#[derive(Clone, Serialize)]
pub struct UpdateSnapshot {
    pub items: HashMap<String, UpdateView>,
    pub overview: UpdateOverview,
    #[serde(rename = "officialPreparation")]
    pub official_preparation: Option<crate::desktop_updates::OfficialPreparation>,
}

#[cfg(feature = "test-fixtures")]
pub struct CheckBatch {
    core: Arc<AppCore>,
    successes: usize,
    failures: usize,
    full: bool,
    completed: bool,
}
#[cfg(feature = "test-fixtures")]
impl CheckBatch {
    pub fn succeeded(&mut self) {
        self.successes += 1;
    }
    pub fn failed(&mut self) {
        self.failures += 1;
    }
    pub fn finish(mut self, error: Option<String>) {
        self.complete(error);
    }
    fn complete(&mut self, error: Option<String>) {
        self.completed = true;
        let mut state = self.core.updates.inner.lock().unwrap();
        state.checking_all = false;
        if self.full {
            let time = crate::core::now();
            if self.successes > 0 {
                state.last_checked_at = time;
            }
            state.next_check_at = time
                + if self.failures > 0 || error.is_some() {
                    15 * 60 * 1000
                } else {
                    24 * 60 * 60 * 1000
                };
        }
        state.error = error;
        drop(state);
        self.core.persist_update_cache();
        self.core.update_wake().notify_one();
        self.core.updates_changed();
    }
}
#[cfg(feature = "test-fixtures")]
impl Drop for CheckBatch {
    fn drop(&mut self) {
        if !self.completed {
            self.complete(Some(
                update_text(
                    self.core.locale().language,
                    "check.interrupted",
                    &serde_json::json!({}),
                    "更新检查已中断，请重试",
                )
                .into(),
            ));
        }
    }
}

pub struct Operation {
    pub(super) core: Arc<AppCore>,
    pub(super) id: String,
}
impl Drop for Operation {
    fn drop(&mut self) {
        let mut state = self.core.updates.inner.lock().unwrap();
        state.busy.remove(&self.id);
        if let Some(view) = state.items.get_mut(&self.id) {
            if ["waiting", "downloading", "preparing", "checking"].contains(&view.phase.as_str()) {
                view.error_stage = Some(
                    if view.phase == "checking" {
                        "check"
                    } else {
                        "download"
                    }
                    .into(),
                );
                view.phase = "error".into();
                view.error = Some(
                    update_text(
                        self.core.locale().language,
                        "task.interrupted",
                        &serde_json::json!({}),
                        "更新任务已中断，请重试",
                    )
                    .into(),
                );
            }
        }
        drop(state);
        self.core.update_wake().notify_one();
        self.core.updates_changed();
    }
}

impl AppCore {
    pub(crate) fn invalidate_update(&self, id: &str) {
        let mut state = self.updates.inner.lock().unwrap();
        state.items.remove(id);
        state.candidates.remove(id);
        state.control.downloads.remove(id);
        state.control.checks.remove(id);
        state.next_check_at = 0;
        self.update_wake().notify_one();
        drop(state);
        self.persist_update_cache();
    }
    pub fn fail_update(&self, id: &str, error: String) {
        self.update_phase(id, "error", Some(error));
    }
    pub fn fail_check(&self, id: &str, error: String) {
        if self
            .updates
            .inner
            .lock()
            .unwrap()
            .items
            .get(id)
            .is_some_and(|v| v.phase == "incompatible")
        {
            return;
        }
        self.update_phase(id, "checking", None);
        self.update_phase(id, "error", Some(error));
    }
    pub fn failed_core_install(&self, error: String) {
        if let Some(view) = self.updates.inner.lock().unwrap().items.get_mut(CORE_ID) {
            view.phase = "ready".into();
            view.error_stage = Some("install".into());
            view.error = Some(error);
        }
        self.updates_changed();
    }
    pub fn updates_busy(&self) -> bool {
        let state = self.updates.inner.lock().unwrap();
        state.is_busy()
    }
    pub fn update_views(&self) -> HashMap<String, UpdateView> {
        self.update_snapshot().items
    }

    pub fn update_snapshot(&self) -> UpdateSnapshot {
        let state = self.updates.inner.lock().unwrap();
        let mut items = state.items.clone();
        let mut overview = UpdateOverview {
            checking: state.checking_all,
            busy: state.running || state.official_installing || !state.busy.is_empty(),
            last_checked_at: state.last_checked_at,
            next_check_at: state.next_check_at,
            error: state.cache_error.clone().or_else(|| state.error.clone()),
            paused: state.control.paused,
            pausing: state.control.paused && !state.busy.is_empty(),
            explanation_seen: state.control.explanation_seen,
            check_failures: state.check_failures,
            incompatible_plugins: Vec::new(),
        };
        let official_preparation = state.official_preparation.clone();
        for (id, job) in &state.control.downloads {
            if job.retry_at > crate::core::now() && job.retry_at != u64::MAX {
                if let Some(view) = items.get_mut(id) {
                    view.retry_at = Some(job.retry_at);
                }
            }
        }
        drop(state);
        // The installed manifest stays authoritative until restart replaces
        // it. Progress reads need no instance, directory or connection probe.
        let language = self.locale().language;
        let store = self.store.lock().unwrap();
        if let Some(api) = items.get(CORE_ID).and_then(|v| v.ready_api.as_ref()) {
            overview.incompatible_plugins = store
                .plugins
                .iter()
                .filter(|p| !sodeck_plugin_protocol::compatible(api, &p.manifest.api_version))
                .map(|p| {
                    sodeck_plugin_protocol::localization::translate(
                        &p.manifest.localizations,
                        language,
                        "plugin.name",
                        &serde_json::json!({}),
                        &p.manifest.name,
                    )
                })
                .collect();
            overview.incompatible_plugins.sort();
        }
        for p in &store.plugins {
            if let Some(pending) = &p.pending_update {
                let version = &pending.manifest.version;
                let view = items
                    .entry(p.manifest.id.clone())
                    .or_insert_with(|| UpdateView {
                        id: p.manifest.id.clone(),
                        ..Default::default()
                    });
                view.ready_version = Some(version.clone());
                if ![
                    "checking",
                    "waiting",
                    "downloading",
                    "preparing",
                    "error",
                    "incompatible",
                    "available",
                ]
                .contains(&view.phase.as_str())
                    || view.version.as_ref() == Some(version)
                {
                    view.phase = "ready".into();
                    view.version = Some(version.clone());
                }
            } else {
                items
                    .entry(p.manifest.id.clone())
                    .or_insert_with(|| UpdateView {
                        id: p.manifest.id.clone(),
                        phase: if p.manifest.update_source.is_some() {
                            "idle"
                        } else {
                            "local"
                        }
                        .into(),
                        ..Default::default()
                    });
            }
        }
        UpdateSnapshot {
            items,
            overview,
            official_preparation,
        }
    }

    pub fn update_overview(&self) -> UpdateOverview {
        let state = self.updates.inner.lock().unwrap();
        UpdateOverview {
            checking: state.checking_all,
            busy: state.running || state.official_installing || !state.busy.is_empty(),
            last_checked_at: state.last_checked_at,
            next_check_at: state.next_check_at,
            error: state.cache_error.clone().or_else(|| state.error.clone()),
            paused: state.control.paused,
            pausing: state.control.paused && !state.busy.is_empty(),
            explanation_seen: state.control.explanation_seen,
            check_failures: state.check_failures,
            incompatible_plugins: Vec::new(),
        }
    }

    #[cfg(feature = "test-fixtures")]
    pub fn begin_update_check(self: &Arc<Self>, automatic: bool) -> Option<CheckBatch> {
        self.begin_check(automatic, true)
    }

    #[cfg(feature = "test-fixtures")]
    pub fn begin_component_check(self: &Arc<Self>) -> Option<CheckBatch> {
        self.begin_check(false, false)
    }

    #[cfg(feature = "test-fixtures")]
    fn begin_check(self: &Arc<Self>, automatic: bool, full: bool) -> Option<CheckBatch> {
        let enabled = self.store.lock().unwrap().preferences.automatic_updates;
        let mut state = self.updates.inner.lock().unwrap();
        if self.is_closing()
            || state.is_busy()
            || (automatic && (!enabled || state.next_check_at > crate::core::now()))
        {
            return None;
        }
        state.checking_all = true;
        state.error = None;
        drop(state);
        self.updates_changed();
        Some(CheckBatch {
            core: self.clone(),
            successes: 0,
            failures: 0,
            full,
            completed: false,
        })
    }

    pub fn update_check_ids(&self) -> Vec<String> {
        let mut ids = vec![CORE_ID.to_string()];
        ids.extend(
            self.plugin_views()
                .into_iter()
                .filter(|p| p.manifest.update_source.is_some())
                .map(|p| p.manifest.id),
        );
        ids
    }

    #[cfg(feature = "test-fixtures")]
    pub fn reserve_update_downloads(
        self: &Arc<Self>,
        ids: &[String],
    ) -> Result<Vec<(String, Operation)>, String> {
        if ids.is_empty() || ids.len() > 200 {
            return Err(update_text(
                self.locale().language,
                "task.choose",
                &serde_json::json!({}),
                "请选择要下载的更新",
            )
            .into());
        }
        let mut state = self.updates.inner.lock().unwrap();
        if state.checking_all || state.official_installing || !state.busy.is_empty() {
            return Err(update_text(
                self.locale().language,
                "task.wait",
                &serde_json::json!({}),
                "已有更新任务在处理中，请完成后继续",
            )
            .into());
        }
        let mut unique = HashSet::new();
        for id in ids {
            if self.is_closing() || !unique.insert(id) || state.busy.contains(id) {
                return Err(update_text(
                    self.locale().language,
                    "task.running",
                    &serde_json::json!({}),
                    "更新任务已在处理中",
                )
                .into());
            }
            let view = state.items.get(id).ok_or(update_text(
                self.locale().language,
                "check.first",
                &serde_json::json!({}),
                "请先检查更新",
            ))?;
            if !["available", "error", "waiting"].contains(&view.phase.as_str())
                || view.version.is_none()
                || view.error_stage.as_deref() == Some("check")
            {
                return Err(update_text(
                    self.locale().language,
                    "task.changed",
                    &serde_json::json!({}),
                    "所选更新的状态已改变，请刷新后重试",
                )
                .into());
            }
        }
        let mut tasks = Vec::new();
        for id in ids {
            state.busy.insert(id.clone());
            let view = state.items.get_mut(id).unwrap();
            view.phase = "waiting".into();
            view.error = None;
            view.error_stage = None;
            tasks.push((
                id.clone(),
                Operation {
                    core: self.clone(),
                    id: id.clone(),
                },
            ));
        }
        drop(state);
        self.updates_changed();
        Ok(tasks)
    }

    pub(crate) fn update_progress(&self, id: &str, downloaded: u64, total: Option<u64>) {
        let mut state = self.updates.inner.lock().unwrap();
        let Some(view) = state.items.get_mut(id) else {
            return;
        };
        if (view.downloaded_bytes, view.total_bytes) == (downloaded, total) {
            return;
        }
        view.downloaded_bytes = downloaded;
        view.total_bytes = total;
        drop(state);
        self.updates_changed();
    }
    pub(crate) fn update_phase(&self, id: &str, phase: &str, error: Option<String>) {
        let mut updates = self.updates.inner.lock().unwrap();
        let view = updates
            .items
            .entry(id.into())
            .or_insert_with(|| UpdateView {
                id: id.into(),
                ..Default::default()
            });
        view.error_stage = error.as_ref().map(|_| {
            if view.phase == "checking" {
                "check"
            } else {
                "download"
            }
            .into()
        });
        view.phase = phase.into();
        view.error = error.clone();
        drop(updates);
        if let Some(error) = error {
            self.log(None, "error", &format!("更新 {id}：{error}"), None);
        }
        self.updates_changed();
    }
    pub(crate) fn update_operation(self: &Arc<Self>, id: &str) -> Result<Operation, String> {
        let mut updates = self.updates.inner.lock().unwrap();
        if self.is_closing() {
            return Err(update_text(
                self.locale().language,
                "app.closing",
                &serde_json::json!({}),
                "应用正在退出或重启",
            )
            .into());
        }
        if !updates.busy.insert(id.into()) {
            return Err(update_text(
                self.locale().language,
                "task.componentActive",
                &serde_json::json!({}),
                "该组件正在检查或下载更新",
            )
            .into());
        }
        Ok(Operation {
            core: self.clone(),
            id: id.into(),
        })
    }
}
