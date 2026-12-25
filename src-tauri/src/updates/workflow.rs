use super::*;
use tokio::sync::Notify;

const RETRY_DELAY: u64 = 15 * 60 * 1000;
pub(crate) const CHECK_INTERVAL: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct UpdateControl {
    pub paused: bool,
    pub downloads: HashMap<String, DownloadIntent>,
    pub checks: HashMap<String, u64>,
    pub last_summary: String,
    pub explanation_seen: bool,
    pub api_version: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct DownloadIntent {
    pub manifest: UpdateManifest,
    pub retry_at: u64,
    pub retries_left: u8,
}

pub(crate) struct UpdateRun {
    core: Arc<AppCore>,
}

impl Drop for UpdateRun {
    fn drop(&mut self) {
        let mut state = self.core.updates.inner.lock().unwrap();
        state.running = false;
        state.checking_all = false;
        drop(state);
        self.core.update_wake().notify_one();
        self.core.updates_changed();
    }
}

impl AppCore {
    pub(crate) fn reserve_pending_download(
        self: &Arc<Self>,
        job: &DownloadIntent,
    ) -> Result<Option<Operation>, String> {
        let _mutation = self.mutations.lock().unwrap();
        let id = &job.manifest.id;
        let valid_plugin = id == CORE_ID || {
            let store = self.store.lock().unwrap();
            store.plugins.iter().any(|p| {
                p.manifest.id == *id
                    && p.manifest.update_source == job.manifest.source
                    && Version::parse(&p.manifest.version).ok()
                        < Version::parse(&job.manifest.version).ok()
                    && p.pending_update.as_ref().is_none_or(|pending| {
                        Version::parse(&pending.manifest.version).ok()
                            < Version::parse(&job.manifest.version).ok()
                    })
            })
        };
        let mut state = self.updates.inner.lock().unwrap();
        if self.is_closing() || state.control.paused || state.cache_error.is_some() {
            return Ok(None);
        }
        if !state.control.downloads.get(id).is_some_and(|current| {
            serde_json::to_value(&current.manifest).ok() == serde_json::to_value(&job.manifest).ok()
        }) {
            return Ok(None);
        }
        if !valid_plugin {
            state.control.downloads.remove(id);
            return Ok(None);
        }
        if !state.busy.insert(id.clone()) {
            return Err(update_text(
                self.locale().language,
                "task.componentBusy",
                &serde_json::json!({}),
                "该组件已有更新任务",
            )
            .into());
        }
        state.candidates.insert(id.clone(), job.manifest.clone());
        let view = state.items.entry(id.clone()).or_insert_with(|| UpdateView {
            id: id.clone(),
            ..Default::default()
        });
        view.version = Some(job.manifest.version.clone());
        view.notes = job.manifest.notes.clone();
        view.phase = "waiting".into();
        Ok(Some(Operation {
            core: self.clone(),
            id: id.clone(),
        }))
    }

    pub(crate) fn update_delay(&self, now: u64) -> Option<std::time::Duration> {
        let automatic = self.store.lock().unwrap().preferences.automatic_updates;
        let state = self.updates.inner.lock().unwrap();
        if state.is_busy() || self.is_closing() || state.cache_error.is_some() {
            return None;
        }
        let retries = state
            .control
            .checks
            .values()
            .copied()
            .chain(state.control.downloads.values().map(|job| job.retry_at))
            .filter(|at| *at != u64::MAX && !state.control.paused);
        automatic
            .then_some(state.next_check_at)
            .into_iter()
            .chain(retries)
            .min()
            .map(|due| std::time::Duration::from_millis(due.saturating_sub(now).min(RETRY_DELAY)))
    }

    pub(crate) fn update_wake(&self) -> Arc<Notify> {
        self.update_wake.clone()
    }

    pub(crate) fn begin_update_run(self: &Arc<Self>) -> Result<UpdateRun, String> {
        let mutation = self.mutations.lock().unwrap();
        let mut state = self.updates.inner.lock().unwrap();
        if self.is_closing() || state.is_busy() {
            return Err(update_text(
                self.locale().language,
                "task.busyOrClosing",
                &serde_json::json!({}),
                "已有更新任务在处理中，或应用正在退出，请稍后重试",
            )
            .into());
        }
        if let Some(error) = &state.cache_error {
            return Err(error.clone());
        }
        state.running = true;
        drop(state);
        drop(mutation);
        self.updates_changed();
        Ok(UpdateRun { core: self.clone() })
    }

    pub(crate) fn downloads_paused(&self) -> bool {
        let state = self.updates.inner.lock().unwrap();
        state.control.paused || state.cache_error.is_some()
    }

    pub fn pause_update_downloads(&self, paused: bool) -> Result<(), String> {
        let mutation = self.mutations.lock().unwrap();
        let invalid = {
            let state = self.updates.inner.lock().unwrap();
            if state.official_installing || self.is_closing() {
                return Err(update_text(
                    self.locale().language,
                    "task.installingOrClosing",
                    &serde_json::json!({}),
                    "当前正在安装或退出，请稍后重试",
                )
                .into());
            }
            !paused && state.cache_error.is_some()
        };
        if invalid {
            let root = self.store.lock().unwrap().root.clone();
            let file = root.join("updates-cache.json");
            if file.exists() {
                fs::copy(
                    &file,
                    root.join(format!("updates-cache-invalid-{}.json", self.next_id())),
                )
                .map_err(|e| {
                    update_text(
                        self.locale().language,
                        "cache.preserve",
                        &serde_json::json!({"error":e.to_string()}),
                        "Update failed",
                    )
                })?;
            }
        }
        {
            let mut state = self.updates.inner.lock().unwrap();
            if invalid {
                state.cache_error = None;
            }
            state.control.paused = paused;
        }
        let result = self.save_update_cache();
        drop(mutation);
        self.update_wake().notify_one();
        self.updates_changed();
        result
    }

    pub fn acknowledge_update_explanation(&self) -> Result<(), String> {
        self.updates.inner.lock().unwrap().control.explanation_seen = true;
        let result = self.save_update_cache();
        self.updates_changed();
        result
    }

    pub(crate) fn finish_update_checks(&self, full: bool, successes: usize, failures: usize) {
        let mut state = self.updates.inner.lock().unwrap();
        state.checking_all = false;
        if full {
            if successes > 0 {
                state.last_checked_at = crate::core::now();
            }
            state.next_check_at = crate::core::now() + CHECK_INTERVAL;
            state.check_failures = failures;
        }
        drop(state);
        self.persist_update_cache();
        self.updates_changed();
    }

    pub(crate) fn queue_update(
        &self,
        manifest: UpdateManifest,
        reset_retry: bool,
    ) -> Result<(), String> {
        let mut state = self.updates.inner.lock().unwrap();
        let same = state
            .control
            .downloads
            .get(&manifest.id)
            .is_some_and(|old| {
                serde_json::to_value(&old.manifest).ok() == serde_json::to_value(&manifest).ok()
            });
        if !same || reset_retry {
            state.control.downloads.insert(
                manifest.id.clone(),
                DownloadIntent {
                    manifest: manifest.clone(),
                    retry_at: 0,
                    retries_left: 1,
                },
            );
        }
        if let Some(view) = state.items.get_mut(&manifest.id) {
            if view.phase == "available" || reset_retry {
                view.phase = "waiting".into();
                view.error = None;
                view.error_stage = None;
            }
        }
        drop(state);
        self.save_update_cache()?;
        self.updates_changed();
        Ok(())
    }

    pub(crate) fn update_candidates(&self) -> Vec<UpdateManifest> {
        let state = self.updates.inner.lock().unwrap();
        state
            .candidates
            .values()
            .filter(|candidate| {
                state
                    .items
                    .get(&candidate.id)
                    .is_some_and(|view| view.phase == "available")
            })
            .cloned()
            .collect()
    }

    pub(crate) fn pending_downloads(&self) -> Vec<DownloadIntent> {
        let state = self.updates.inner.lock().unwrap();
        if state.control.paused || state.cache_error.is_some() || self.is_closing() {
            return Vec::new();
        }
        let mut pending: Vec<_> = state
            .control
            .downloads
            .values()
            .filter(|job| job.retry_at != u64::MAX && job.retry_at <= crate::core::now())
            .cloned()
            .collect();
        pending.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        pending
    }

    pub(crate) fn finish_download(&self, id: &str, success: bool, stopped: bool) {
        let mut state = self.updates.inner.lock().unwrap();
        let retryable = state.items.get(id).is_some_and(|view| view.retryable);
        if success {
            state.control.downloads.remove(id);
        } else if stopped {
            if let Some(view) = state.items.get_mut(id) {
                view.phase = "waiting".into();
                view.error = None;
                view.error_stage = None;
            }
        } else if let Some(job) = state.control.downloads.get_mut(id) {
            if retryable && job.retries_left > 0 {
                job.retries_left -= 1;
                job.retry_at = crate::core::now() + RETRY_DELAY;
            } else {
                job.retry_at = u64::MAX;
            }
        }
        drop(state);
        self.persist_update_cache();
        self.updates_changed();
    }

    pub(crate) fn record_check_retry(&self, id: &str, retry: bool) {
        let mut state = self.updates.inner.lock().unwrap();
        let retryable = state.items.get(id).is_some_and(|view| view.retryable);
        if retry && retryable {
            state
                .control
                .checks
                .insert(id.into(), crate::core::now() + RETRY_DELAY);
        } else {
            state.control.checks.remove(id);
        }
        drop(state);
        self.persist_update_cache();
    }

    pub(crate) fn due_check_retries(&self) -> Vec<String> {
        let state = self.updates.inner.lock().unwrap();
        if state.control.paused {
            return Vec::new();
        }
        state
            .control
            .checks
            .iter()
            .filter(|(_, at)| **at <= crate::core::now())
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub(crate) fn network_failure(&self, id: &str, retryable: bool) {
        if let Some(view) = self.updates.inner.lock().unwrap().items.get_mut(id) {
            view.retryable = retryable;
        }
    }

    pub(crate) fn publish_update_summary(&self) {
        let snapshot = self.update_snapshot();
        let mut results: Vec<_> = snapshot
            .items
            .values()
            .filter(|view| {
                (view.phase == "current" && view.version.is_some())
                    || view.ready_version.is_some()
                    || ["ready", "error", "incompatible"].contains(&view.phase.as_str())
            })
            .collect();
        results.sort_by(|a, b| a.id.cmp(&b.id));
        if results.is_empty() || self.is_closing() {
            return;
        }
        let key = format!(
            "update-summary:{}",
            serde_json::to_string(
                &results
                    .iter()
                    .map(|view| {
                        (
                            &view.id,
                            &view.version,
                            &view.ready_version,
                            &view.phase,
                            &view.error_stage,
                        )
                    })
                    .collect::<Vec<_>>()
            )
            .unwrap()
        );
        {
            let state = self.updates.inner.lock().unwrap();
            if state.control.paused
                || state.control.last_summary == key
                || !state.control.checks.is_empty()
                || state
                    .control
                    .downloads
                    .values()
                    .any(|job| job.retry_at != u64::MAX)
            {
                return;
            }
        }
        let ready = results
            .iter()
            .filter(|view| view.ready_version.is_some() || view.phase == "ready")
            .count();
        let failed = results
            .iter()
            .filter(|view| ["error", "incompatible"].contains(&view.phase.as_str()))
            .count();
        let title = if failed == 0 {
            update_text(
                self.locale().language,
                "summary.ready",
                &serde_json::json!({"count":ready}),
                "Update failed",
            )
        } else {
            update_text(
                self.locale().language,
                "summary.attention",
                &serde_json::json!({"ready":ready,"count":failed}),
                "Update failed",
            )
        };
        let existing = self.store.lock().unwrap().messages.iter().any(|message| {
            message.source == "core"
                && message.plugin_id.is_none()
                && message.dedupe_key.as_ref() == Some(&key)
        });
        if !existing {
            let message = Message {
                id: self.next_id(),
                source: "core".into(),
                plugin_id: None,
                instance_id: None,
                received_at: crate::core::now(),
                title,
                body: update_text(
                    self.locale().language,
                    "summary.body",
                    &serde_json::json!({}),
                    "打开软件更新查看结果；方便时再重启，当前连接和任务不会自动中断。",
                )
                .into(),
                level: if failed > 0 { "warning" } else { "success" }.into(),
                read: false,
                count: 1,
                dedupe_key: Some(key.clone()),
                action: Some(MessageAction::OpenUpdates),
            };
            if self.commit_message(message, true).is_err() {
                return;
            }
        }
        self.updates.inner.lock().unwrap().control.last_summary = key;
        self.persist_update_cache();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_deadline_uses_retries_and_sleeps_when_disabled_or_busy() {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::open(directory.path().to_owned(), "1.0.0".into()).unwrap();
        core.set_automatic_updates(false).unwrap();
        let now = crate::core::now();
        assert_eq!(core.update_delay(now), None);
        core.updates
            .inner
            .lock()
            .unwrap()
            .control
            .checks
            .insert(CORE_ID.into(), now + 71);
        assert_eq!(
            core.update_delay(now),
            Some(std::time::Duration::from_millis(71))
        );
        let run = core.begin_update_run().unwrap();
        assert_eq!(core.update_delay(now), None);
        drop(run);
        assert_eq!(core.update_delay(now + 71), Some(std::time::Duration::ZERO));
        core.pause_update_downloads(true).unwrap();
        assert_eq!(core.update_delay(now), None);
    }
    #[test]
    fn localized_summary_keeps_actions_deduplication_and_historical_text() {
        let directory = tempfile::tempdir().unwrap();
        let core = AppCore::open(directory.path().to_owned(), "1.0.0".into()).unwrap();
        core.set_language("en").unwrap();
        core.updates.inner.lock().unwrap().items.insert(
            CORE_ID.into(),
            UpdateView {
                id: CORE_ID.into(),
                phase: "ready".into(),
                version: Some("2.0.0".into()),
                ..Default::default()
            },
        );
        core.publish_update_summary();
        let first = core.messages().pop().unwrap();
        assert_eq!(first.title, "1 update is ready");
        assert_eq!(first.level, "success");
        assert_eq!(
            first.body,
            "Open Software updates to review the results. Restart when convenient; current connections and tasks will not be interrupted automatically."
        );
        assert!(matches!(first.action, Some(MessageAction::OpenUpdates)));
        core.set_language("zh-CN").unwrap();
        core.publish_update_summary();
        core.updates
            .inner
            .lock()
            .unwrap()
            .control
            .last_summary
            .clear();
        core.publish_update_summary();
        let messages = core.messages();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].id, first.id);
        assert_eq!(messages[0].title, first.title);
        assert_eq!(messages[0].body, first.body);
        core.set_language("en").unwrap();
        core.update_phase(CORE_ID, "error", Some("remote 原文".into()));
        core.publish_update_summary();
        let messages = core.messages();
        let failed = messages
            .iter()
            .find(|message| message.id != first.id)
            .unwrap();
        assert_eq!(failed.title, "0 ready; 1 update needs attention");
        assert_eq!(failed.level, "warning");
        assert!(matches!(failed.action, Some(MessageAction::OpenUpdates)));
        assert_ne!(failed.dedupe_key, first.dedupe_key);
        assert_eq!(
            core.update_views()[CORE_ID].error.as_deref(),
            Some("remote 原文")
        );
    }
    #[test]
    fn retry_budget_and_pause_are_durable_and_success_releases_intent() {
        let directory = std::env::temp_dir().join(format!(
            "sodeck-update-budget-{}-{}",
            std::process::id(),
            crate::core::now()
        ));
        let core = AppCore::open(directory.clone(), "1.0.0".into()).unwrap();
        let manifest: UpdateManifest = serde_json::from_value(serde_json::json!({"id":CORE_ID,"version":"2.0.0","manifestUrl":"https://example.com/core-update.json","platforms":{TARGET:{"url":"https://example.com/package","signature":"fixture"}}})).unwrap();
        core.queue_update(manifest, false).unwrap();
        core.update_phase(CORE_ID, "error", Some("temporary network failure".into()));
        core.network_failure(CORE_ID, true);
        core.finish_download(CORE_ID, false, false);
        {
            let state = core.updates.inner.lock().unwrap();
            let job = &state.control.downloads[CORE_ID];
            assert_eq!(job.retries_left, 0);
            assert!(job.retry_at > crate::core::now());
            assert!(job.retry_at < u64::MAX);
        }
        core.pause_update_downloads(true).unwrap();
        drop(core);
        let core = AppCore::open(directory.clone(), "1.0.0".into()).unwrap();
        assert!(core.update_overview().paused);
        assert!(core.pending_downloads().is_empty());
        assert_eq!(
            core.updates.inner.lock().unwrap().control.downloads[CORE_ID].retries_left,
            0
        );
        core.update_phase(CORE_ID, "error", Some("network still unavailable".into()));
        core.network_failure(CORE_ID, true);
        core.finish_download(CORE_ID, false, false);
        assert_eq!(
            core.updates.inner.lock().unwrap().control.downloads[CORE_ID].retry_at,
            u64::MAX
        );
        core.finish_download(CORE_ID, true, false);
        assert!(core
            .updates
            .inner
            .lock()
            .unwrap()
            .control
            .downloads
            .is_empty());
        drop(core);
        fs::remove_dir_all(directory).unwrap();
    }
}
