use super::*;
use crate::desktop_updates::CoreCheck;

impl AppCore {
    pub(crate) fn update_component_busy(&self, id: &str) -> bool {
        self.updates.inner.lock().unwrap().busy.contains(id)
    }
    pub(crate) fn official_installing(&self) -> bool {
        self.updates.inner.lock().unwrap().official_installing
    }
    pub(crate) fn update_candidate(&self, id: &str) -> Option<UpdateManifest> {
        self.updates
            .inner
            .lock()
            .unwrap()
            .candidates
            .get(id)
            .cloned()
    }
    pub(crate) fn update_attempt(&self, id: &str, attempt: crate::update_network::Attempt) {
        let mut state = self.updates.inner.lock().unwrap();
        if let Some(view) = state
            .items
            .get_mut(id)
            .filter(|view| ["checking", "downloading", "preparing"].contains(&view.phase.as_str()))
        {
            view.network = Some(attempt);
            drop(state);
            self.updates_changed();
        }
    }
    pub(crate) fn update_run_failed(&self, error: String) {
        self.updates.inner.lock().unwrap().error = Some(error);
        self.updates_changed();
    }
    pub(crate) fn start_update_checks(&self, ids: &[String]) -> Result<(), String> {
        {
            let mut state = self.updates.inner.lock().unwrap();
            state.checking_all = !ids.is_empty();
            state.error = None;
            for id in ids {
                state.control.checks.insert(id.clone(), 0);
            }
        }
        self.save_update_cache()?;
        self.updates_changed();
        Ok(())
    }
    pub(crate) fn fail_update_initialization(&self, ids: &[String], retry: bool, error: String) {
        let mut state = self.updates.inner.lock().unwrap();
        state.error = Some(error);
        for id in ids {
            if retry {
                state
                    .control
                    .checks
                    .insert(id.clone(), crate::core::now() + 15 * 60 * 1000);
            } else {
                state.control.checks.remove(id);
            }
        }
    }
    pub(crate) fn initialize_update_checks(&self) {
        let plugins = self.plugin_views();
        let mut state = self.updates.inner.lock().unwrap();
        let api_changed = !state.control.api_version.is_empty()
            && state.control.api_version != crate::API_VERSION;
        if state
            .items
            .get(CORE_ID)
            .is_some_and(|v| v.phase == "unsupported")
        {
            state.candidates.remove(CORE_ID);
            state.control.downloads.remove(CORE_ID);
        }
        for plugin in plugins
            .iter()
            .filter(|p| p.manifest.update_source.is_some())
        {
            if api_changed || !sodeck_plugin_protocol::supports(&plugin.manifest.api_version) {
                state.control.checks.insert(plugin.manifest.id.clone(), 0);
            }
        }
        state.control.api_version = crate::API_VERSION.into();
        drop(state);
        self.persist_update_cache();
    }
    pub(crate) fn publish_core_check(&self, result: CoreCheck) -> Result<(), String> {
        self.store_core_check(result)?;
        self.updates_changed();
        Ok(())
    }
    fn store_core_check(&self, result: CoreCheck) -> Result<(), String> {
        if let Some(candidate) = &result.candidate {
            self.validate_update_candidate(candidate)?;
        }
        let mut state = self.updates.inner.lock().unwrap();
        let ready_version = result.prepared.as_ref().map(|p| p.version.clone());
        let ready_notes = result.prepared.as_ref().map(|p| p.notes.clone());
        let ready_api = result.prepared.and_then(|p| p.api);
        let view = if result.unsupported {
            UpdateView {
                id: CORE_ID.into(),
                phase: "unsupported".into(),
                ..Default::default()
            }
        } else {
            let candidate = result.candidate.as_ref();
            UpdateView {
                id: CORE_ID.into(),
                phase: if candidate.is_some() {
                    "available"
                } else if ready_version.is_some() {
                    "ready"
                } else {
                    "current"
                }
                .into(),
                version: candidate
                    .map(|m| m.version.clone())
                    .or_else(|| ready_version.clone()),
                required_api: candidate
                    .and_then(|m| (!m.api_version.is_empty()).then(|| m.api_version.clone())),
                notes: candidate
                    .map(|m| m.notes.clone())
                    .or(ready_notes)
                    .or_else(|| state.items.get(CORE_ID).map(|v| v.notes.clone()))
                    .unwrap_or_default(),
                ready_version,
                ready_api,
                checked_at: Some(crate::core::now()),
                ..Default::default()
            }
        };
        state.items.insert(CORE_ID.into(), view);
        if let Some(candidate) = result.candidate {
            state.candidates.insert(CORE_ID.into(), candidate);
        } else {
            state.candidates.remove(CORE_ID);
            state.control.downloads.remove(CORE_ID);
        }
        Ok(())
    }
    pub(crate) fn restore_core_check(&self, mut result: CoreCheck) -> Result<(), String> {
        let previous = self
            .updates
            .inner
            .lock()
            .unwrap()
            .items
            .get(CORE_ID)
            .cloned();
        if !result.unsupported {
            let incoming = result
                .candidate
                .as_ref()
                .map(|m| m.version.as_str())
                .or_else(|| result.prepared.as_ref().map(|p| p.version.as_str()))
                .unwrap_or(self.version());
            if let Some(candidate) = self
                .update_candidate(CORE_ID)
                .filter(|m| Version::parse(&m.version).ok() > Version::parse(incoming).ok())
            {
                result.candidate = Some(candidate);
            }
        }
        self.store_core_check(result)?;
        if let Some(mut previous) = previous {
            let mut state = self.updates.inner.lock().unwrap();
            if let Some(ready) = state
                .items
                .get(CORE_ID)
                .and_then(|v| v.ready_version.clone())
            {
                if previous
                    .version
                    .as_ref()
                    .is_some_and(|v| Version::parse(v).ok() > Version::parse(&ready).ok())
                {
                    previous.ready_version = Some(ready);
                    previous.ready_api = state.items.get(CORE_ID).and_then(|v| v.ready_api.clone());
                    state.items.insert(CORE_ID.into(), previous);
                }
            }
        }
        if let Some(candidate) = self.update_candidate(CORE_ID) {
            let mut state = self.updates.inner.lock().unwrap();
            state
                .control
                .downloads
                .entry(CORE_ID.into())
                .or_insert(DownloadIntent {
                    manifest: candidate,
                    retry_at: 0,
                    retries_left: 1,
                });
        }
        self.persist_update_cache();
        self.updates_changed();
        Ok(())
    }
    pub(crate) fn core_prepared(&self, info: Option<PreparedInfo>) {
        let mut state = self.updates.inner.lock().unwrap();
        let view = state
            .items
            .entry(CORE_ID.into())
            .or_insert_with(|| UpdateView {
                id: CORE_ID.into(),
                ..Default::default()
            });
        view.ready_version = info.as_ref().map(|p| p.version.clone());
        view.ready_api = info.and_then(|p| p.api);
        if view.ready_version.is_some() && view.ready_version == view.version {
            view.phase = "ready".into();
            view.error = None;
            view.error_stage = None;
        }
        drop(state);
    }
    pub(crate) fn validate_core_commit(&self, candidate: &UpdateManifest) -> Result<(), String> {
        if self.is_closing() {
            return Err(update_text(
                self.locale().language,
                "app.closing",
                &serde_json::json!({}),
                "应用正在退出或重启",
            )
            .into());
        }
        let state = self.updates.inner.lock().unwrap();
        if !state.candidates.get(CORE_ID).is_some_and(|current| {
            serde_json::to_value(current).ok() == serde_json::to_value(candidate).ok()
        }) {
            return Err(update_text(
                self.locale().language,
                "core.candidateChanged",
                &serde_json::json!({}),
                "核心更新候选已改变，请重新检查",
            )
            .into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::{Action, Target};
    fn fixture() -> (tempfile::TempDir, Arc<AppCore>, UpdateManifest) {
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().into(), "1.0.0".into()).unwrap();
        let manifest = serde_json::from_value(serde_json::json!({"id":CORE_ID,"version":"3.0.0","apiVersion":"2.2","manifestUrl":"https://example.invalid/core-update.json","platforms":{TARGET:{"url":"https://example.invalid/package","signature":"fixture"}}})).unwrap();
        (root, core, manifest)
    }
    #[test]
    fn restoring_an_older_prepared_core_preserves_the_newer_persisted_candidate_and_retry() {
        let (_root, core, manifest) = fixture();
        core.publish_core_check(CoreCheck {
            candidate: Some(manifest.clone()),
            ..Default::default()
        })
        .unwrap();
        core.queue_update(manifest, true).unwrap();
        core.updates
            .inner
            .lock()
            .unwrap()
            .control
            .downloads
            .get_mut(CORE_ID)
            .unwrap()
            .retries_left = 0;
        core.restore_core_check(CoreCheck {
            prepared: Some(PreparedInfo {
                version: "2.0.0".into(),
                api: Some("2.1".into()),
                notes: String::new(),
            }),
            ..Default::default()
        })
        .unwrap();
        let state = core.update_snapshot();
        assert_eq!(state.items[CORE_ID].ready_version.as_deref(), Some("2.0.0"));
        assert_eq!(state.items[CORE_ID].version.as_deref(), Some("3.0.0"));
        assert_eq!(core.pending_downloads()[0].manifest.version, "3.0.0");
        assert_eq!(
            core.updates.inner.lock().unwrap().control.downloads[CORE_ID].retries_left,
            0
        );
    }
    #[test]
    fn close_observes_a_committed_prepared_package_and_rejects_later_commits() {
        let (_root, core, manifest) = fixture();
        core.register_close_host("main").unwrap();
        core.publish_core_check(CoreCheck {
            candidate: Some(manifest.clone()),
            ..Default::default()
        })
        .unwrap();
        let mutation = core.mutations.lock().unwrap();
        let (entered, waiting) = std::sync::mpsc::channel();
        let (finished, result) = std::sync::mpsc::channel();
        let close_core = core.clone();
        let worker = std::thread::spawn(move || {
            entered.send(()).unwrap();
            finished
                .send(close_core.close_prepare(
                    "main",
                    "commit-close",
                    Target::Application {
                        action: Action::Exit,
                    },
                ))
                .unwrap();
        });
        waiting.recv().unwrap();
        assert!(!core.update_snapshot().overview.checking);
        core.validate_core_commit(&manifest).unwrap();
        core.core_prepared(Some(PreparedInfo {
            version: "3.0.0".into(),
            api: Some("2.2".into()),
            notes: String::new(),
        }));
        drop(mutation);
        let operation = result
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(
            operation.update_summary.unwrap().prepared,
            vec![format!("{CORE_ID} → 3.0.0")]
        );
        assert!(core.validate_core_commit(&manifest).is_err());
        worker.join().unwrap();
    }
}
