use super::CoreUpdater;
use crate::{updates::*, AppCore};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

/// One application-owned update workflow; all admission and durable intent live in AppCore.
pub struct UpdateService {
    pub(super) core: Arc<AppCore>,
    pub updater: Arc<CoreUpdater>,
    initialized: OnceCell<()>,
    started: AtomicBool,
    stop: CancellationToken,
    #[cfg(feature = "test-fixtures")]
    test_client: Option<Arc<ReleaseClient>>,
}

impl UpdateService {
    pub fn new(core: Arc<AppCore>) -> Self {
        Self {
            core,
            updater: Arc::default(),
            initialized: OnceCell::new(),
            started: AtomicBool::new(false),
            stop: CancellationToken::new(),
            #[cfg(feature = "test-fixtures")]
            test_client: None,
        }
    }
    #[cfg(feature = "test-fixtures")]
    pub fn with_test_client(core: Arc<AppCore>, client: ReleaseClient) -> Self {
        let mut service = Self::new(core);
        service.test_client = Some(Arc::new(client));
        service
    }
    pub(super) fn client(&self) -> Result<Arc<ReleaseClient>, String> {
        #[cfg(feature = "test-fixtures")]
        if let Some(client) = &self.test_client {
            return Ok(client.clone());
        }
        self.core.release_client().map(Arc::new)
    }
    async fn initialize<R: tauri::Runtime>(&self, handle: &tauri::AppHandle<R>) {
        self.initialized
            .get_or_init(|| async {
                let updater = self.updater.clone();
                let core = self.core.clone();
                let handle = handle.clone();
                let previous_core = self
                    .core
                    .updates
                    .lock()
                    .unwrap()
                    .items
                    .get(CORE_ID)
                    .cloned();
                let result =
                    tauri::async_runtime::spawn_blocking(move || updater.restore(&handle, &core))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|v| v);
                if let Err(error) = result {
                    self.core.fail_check(CORE_ID, error);
                }
                if let Some(mut previous) = previous_core {
                    let mut state = self.core.updates.lock().unwrap();
                    if let Some(ready) = state
                        .items
                        .get(CORE_ID)
                        .and_then(|v| v.ready_version.clone())
                    {
                        if previous.version.as_ref().is_some_and(|v| {
                            semver::Version::parse(v).ok() > semver::Version::parse(&ready).ok()
                        }) {
                            previous.ready_version = Some(ready);
                            previous.ready_api =
                                state.items.get(CORE_ID).and_then(|v| v.ready_api.clone());
                            state.items.insert(CORE_ID.into(), previous);
                        }
                    }
                }
                let plugins = self.core.snapshot().plugins;
                let mut state = self.core.updates.lock().unwrap();
                if state
                    .items
                    .get(CORE_ID)
                    .is_some_and(|view| view.phase == "unsupported")
                {
                    state.control.downloads.remove(CORE_ID);
                    state.candidates.remove(CORE_ID);
                }
                for plugin in plugins.iter().filter(|p| {
                    p.manifest.update_source.is_some()
                        && !sodeck_plugin_protocol::supports(&p.manifest.api_version)
                }) {
                    state.control.checks.insert(plugin.manifest.id.clone(), 0);
                }
                if !state.control.api_version.is_empty()
                    && state.control.api_version != crate::API_VERSION
                {
                    for id in self
                        .core
                        .snapshot()
                        .plugins
                        .into_iter()
                        .filter(|p| p.manifest.update_source.is_some())
                        .map(|p| p.manifest.id)
                    {
                        state.control.checks.insert(id, 0);
                    }
                }
                state.control.api_version = crate::API_VERSION.into();
                drop(state);
                self.core.persist_update_cache();
            })
            .await;
    }
    pub fn start<R: tauri::Runtime>(self: &Arc<Self>, handle: tauri::AppHandle<R>) {
        self.start_with_timing(handle, Duration::from_secs(10), Duration::from_secs(60));
    }
    pub(crate) fn start_with_timing<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: tauri::AppHandle<R>,
        delay: Duration,
        interval: Duration,
    ) {
        if self.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let weak = Arc::downgrade(self);
        let stop = self.stop.clone();
        let wake = self.core.update_wake();
        tauri::async_runtime::spawn(async move {
            if let Some(service) = weak.upgrade() {
                service.initialize(&handle).await;
            }
            let mut wait = delay;
            loop {
                tokio::select! { _ = stop.cancelled() => break, _ = tokio::time::sleep(wait) => {}, _ = wake.notified() => {} }
                let Some(service) = weak.upgrade() else {
                    break;
                };
                if !service.core.is_closing() {
                    let checks = service.core.due_check_retries();
                    if !checks.is_empty() || !service.core.pending_downloads().is_empty() {
                        if let Ok(run) = service.core.begin_update_run() {
                            let _ = service.run_checks(&handle, checks, false, false, run).await;
                        }
                    } else {
                        let _ = service.check(&handle, None, true).await;
                    }
                }
                wait = interval;
            }
        });
    }
    pub fn stop(&self) {
        self.stop.cancel();
    }
    pub fn initialized(&self) -> bool {
        self.started.load(Ordering::Acquire) && self.initialized.get().is_some()
    }

    pub async fn request_check<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: &tauri::AppHandle<R>,
        id: Option<String>,
    ) -> Result<(), String> {
        self.initialize(handle).await;
        let run = self.core.begin_update_run()?;
        let full = id.is_none();
        let ids = id
            .map(|id| vec![id])
            .unwrap_or_else(|| self.core.update_check_ids());
        let service = self.clone();
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let _ = service.run_checks(&handle, ids, full, true, run).await;
        });
        Ok(())
    }
    pub async fn request_retry<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: &tauri::AppHandle<R>,
        id: Option<String>,
    ) -> Result<(), String> {
        self.initialize(handle).await;
        let run = self.core.begin_update_run()?;
        let views = self.core.update_views();
        let ids: Vec<_> = views
            .values()
            .filter(|v| {
                id.as_ref().is_none_or(|id| *id == v.id)
                    && ["error", "incompatible"].contains(&v.phase.as_str())
            })
            .map(|v| v.id.clone())
            .collect();
        let mut checks = if ids.is_empty() && self.core.update_overview().error.is_some() {
            self.core.update_check_ids()
        } else {
            Vec::new()
        };
        for id in ids {
            let candidate = self
                .core
                .updates
                .lock()
                .unwrap()
                .candidates
                .get(&id)
                .cloned();
            if views[&id].error_stage.as_deref() != Some("check") {
                if let Some(candidate) = candidate {
                    self.core.queue_update(candidate, true)?;
                    continue;
                }
            }
            checks.push(id);
        }
        let service = self.clone();
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let _ = service.run_checks(&handle, checks, false, true, run).await;
        });
        Ok(())
    }
    pub async fn check<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: &tauri::AppHandle<R>,
        id: Option<String>,
        automatic: bool,
    ) -> Result<(), String> {
        self.initialize(handle).await;
        if automatic
            && (!self.core.snapshot().preferences.automatic_updates
                || self.core.update_overview().next_check_at > crate::core::now())
        {
            return Ok(());
        }
        let run = match self.core.begin_update_run() {
            Ok(run) => run,
            Err(_) if automatic => return Ok(()),
            Err(error) => return Err(error),
        };
        let full = id.is_none();
        let ids = id
            .map(|id| vec![id])
            .unwrap_or_else(|| self.core.update_check_ids());
        self.run_checks(handle, ids, full, true, run).await
    }
    async fn run_checks<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: &tauri::AppHandle<R>,
        ids: Vec<String>,
        full: bool,
        retry: bool,
        _run: UpdateRun,
    ) -> Result<(), String> {
        let client = match self.client() {
            Ok(client) => client,
            Err(error) => {
                {
                    let mut state = self.core.updates.lock().unwrap();
                    state.error = Some(error.clone());
                    for id in &ids {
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
                self.core.finish_update_checks(full, 0, 1);
                return Err(error);
            }
        };
        {
            let mut state = self.core.updates.lock().unwrap();
            state.checking_all = !ids.is_empty();
            state.error = None;
            for id in &ids {
                state.control.checks.insert(id.clone(), 0);
            }
        }
        self.core.save_update_cache()?;
        self.core.changed();
        let mut successes = 0;
        let mut failures = 0;
        for id in ids {
            if self.core.is_closing() {
                break;
            }
            let result = if id == CORE_ID {
                self.updater
                    .check_with_client(handle, &self.core, client.clone())
                    .await
            } else {
                let core = self.core.clone();
                let client = client.clone();
                let component = id.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    core.check_component(&component, &client).map(|_| ())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|v| v)
            };
            if let Err(error) = result {
                self.core.fail_check(&id, error);
                failures += 1;
                if !self.core.is_closing() {
                    self.core.record_check_retry(&id, retry);
                }
            } else {
                successes += 1;
                self.core.record_check_retry(&id, false);
            }
        }
        // Keep run admission throughout this transition and persist intent before downloading.
        self.core.finish_update_checks(full, successes, failures);
        for candidate in self.core.update_candidates() {
            self.core.queue_update(candidate, retry)?;
        }
        self.download_pending(handle, client).await?;
        self.core.publish_update_summary();
        Ok(())
    }
    async fn download_pending<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: &tauri::AppHandle<R>,
        client: Arc<ReleaseClient>,
    ) -> Result<(), String> {
        let mut pending = std::collections::VecDeque::from(self.core.pending_downloads());
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            while tasks.len() < 2 && !self.core.downloads_paused() && !self.core.is_closing() {
                let Some(job) = pending.pop_front() else {
                    break;
                };
                let id = job.manifest.id.clone();
                if id == CORE_ID {
                    if let Err(error) = self.updater.select_candidate(handle, &job.manifest) {
                        self.core.fail_update(&id, error);
                        self.core.finish_download(&id, false, false);
                        continue;
                    }
                }
                let operation = match self.core.reserve_pending_download(&job) {
                    Ok(Some(operation)) => operation,
                    Ok(None) => continue,
                    Err(error) => {
                        self.core.fail_update(&id, error);
                        self.core.finish_download(&id, false, false);
                        continue;
                    }
                };
                let service = self.clone();
                let client = client.clone();
                tasks.spawn(async move {
                    service.download_reserved(id, operation, client).await;
                });
            }
            let Some(result) = tasks.join_next().await else {
                break;
            };
            if let Err(error) = result {
                self.core.updates.lock().unwrap().error = Some(format!("更新任务中断：{error}"));
            }
        }
        Ok(())
    }
    async fn download_reserved(
        &self,
        id: String,
        operation: Operation,
        client: Arc<ReleaseClient>,
    ) {
        let weak = Arc::downgrade(&self.core);
        let mut client = (*client).clone();
        client.network = client.network.with_attempt_stop();
        client.network = client.network.observed(
            Arc::new(|_| {}),
            Arc::new(move || weak.upgrade().is_none_or(|core| core.downloads_paused())),
        );
        let outcome = client.network.clone();
        let client = Arc::new(client);
        let result = if id == CORE_ID {
            self.updater
                .download_reserved_with_client(&self.core, operation, client)
                .await
        } else {
            let core = self.core.clone();
            let component = id.clone();
            tauri::async_runtime::spawn_blocking(move || {
                core.download_plugin_reserved(&component, &client, operation)
                    .map(|_| ())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|v| v)
        };
        let stopped =
            outcome.stopped_attempt() || self.core.downloads_paused() || self.core.is_closing();
        if let Err(error) = &result {
            if !stopped {
                self.core.fail_update(&id, error.clone());
            }
        }
        self.core.finish_download(&id, result.is_ok(), stopped);
    }
}
impl Drop for UpdateService {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[cfg(all(test, feature = "test-fixtures"))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::PathBuf, sync::atomic::AtomicUsize};
    static SEQUENCE: AtomicUsize = AtomicUsize::new(0);

    fn fixture() -> (PathBuf, Arc<AppCore>, Arc<UpdateService>) {
        let root = std::env::temp_dir().join(format!(
            "sodeck-auto-update-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let plugin = root.join("plugin");
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join("entry"), b"not executed").unwrap();
        fs::write(plugin.join("plugin.json"), json!({"id":"test.auto","name":"Auto fixture","version":"0.1.0","apiVersion":"2.1","target":crate::TARGET,"entry":"entry","updateSource":{"repository":"test/repo","tagPrefix":"plugin-auto-v"}}).to_string()).unwrap();
        let core = AppCore::open(root.join("data"), "2.0.0".into()).unwrap();
        core.add_plugin(&plugin).unwrap();
        core.set_enabled("test.auto", false).unwrap();
        let manifests = [
            json!({"id":CORE_ID,"version":"2.0.0","source":{"repository":REPOSITORY,"tagPrefix":"v"}}),
            json!({"id":"test.auto","version":"0.1.1","source":{"repository":"test/repo","tagPrefix":"plugin-auto-v"}}),
        ].into_iter().map(|mut value| {
            value["apiVersion"] = json!("2.0");
            value["manifestUrl"] = json!("https://example.com/update.json");
            value["platforms"] = json!({(crate::TARGET):{"url":"https://example.com/package.zip","sha256":"a".repeat(64)}});
            serde_json::from_value(value).unwrap()
        }).collect();
        let client = ReleaseClient::test_server("http://127.0.0.1:1").test_pin(manifests);
        let service = Arc::new(UpdateService::with_test_client(core.clone(), client));
        (root, core, service)
    }

    fn app() -> tauri::App<tauri::test::MockRuntime> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), json!({"pubkey":"test-discovery-only"}));
        tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap()
    }

    #[test]
    fn automatic_service_starts_without_frontend_and_resumes_after_close_is_cancelled() {
        let (root, core, service) = fixture();
        let app = app();
        core.pause_update_downloads(true).unwrap();
        core.set_closing(true);
        service.start_with_timing(
            app.handle().clone(),
            Duration::from_millis(5),
            Duration::from_millis(10),
        );
        service.start_with_timing(
            app.handle().clone(),
            Duration::from_millis(5),
            Duration::from_millis(10),
        );
        tauri::async_runtime::block_on(async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            assert_eq!(core.update_views()["test.auto"].phase, "idle");
            core.set_closing(false);
            tokio::time::timeout(Duration::from_secs(3), async {
                while {
                    let state = core.update_snapshot();
                    state.items["test.auto"].phase != "waiting" || state.overview.busy
                } {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert!(!core.update_overview().checking);
        });
        assert_eq!(core.messages().len(), 0);
        assert!(!core.snapshot().plugins[0].enabled);
        service.stop();
        drop(service);
        drop(core);
        drop(app);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn disabled_automatic_checks_allow_manual_checks_and_initialization_failure_retries() {
        let (root, core, service) = fixture();
        let app = app();
        core.pause_update_downloads(true).unwrap();
        core.set_automatic_updates(false).unwrap();
        tauri::async_runtime::block_on(async {
            service.check(app.handle(), None, true).await.unwrap();
            assert_eq!(core.update_views()["test.auto"].phase, "idle");
            service
                .check(app.handle(), Some("test.auto".into()), false)
                .await
                .unwrap();
            assert_eq!(core.update_views()["test.auto"].phase, "waiting");
            assert_eq!(core.update_overview().next_check_at, 0);
            core.set_automatic_updates(true).unwrap();
            let mut invalid = UpdateService::new(core.clone());
            invalid.test_client = None;
            core.store
                .lock()
                .unwrap()
                .preferences
                .update_network
                .custom_mirrors
                .push(crate::update_network::UpdateMirror {
                    name: "invalid".into(),
                    prefix: "http://invalid.example/".into(),
                    enabled: true,
                });
            assert!(Arc::new(invalid)
                .check(app.handle(), None, true)
                .await
                .is_err());
            let state = core.update_overview();
            assert!(!state.checking && state.error.is_some());
            assert!(state.next_check_at > crate::core::now() + 23 * 60 * 60 * 1000);
            core.store
                .lock()
                .unwrap()
                .preferences
                .update_network
                .custom_mirrors
                .clear();
            service.check(app.handle(), None, false).await.unwrap();
            assert!(core.update_overview().error.is_none());
        });
        drop(service);
        drop(core);
        drop(app);
        let _ = fs::remove_dir_all(root);
    }
}
