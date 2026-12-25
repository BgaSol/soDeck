use super::CoreUpdater;
use crate::updates::localization::text as update_text;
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

/// Admission and persisted intent belong to AppCore; blocking work owns its guards until it ends.
pub struct UpdateService {
    pub(crate) core: Arc<AppCore>,
    pub updater: Arc<CoreUpdater>,
    initialized: OnceCell<()>,
    started: AtomicBool,
    stop: CancellationToken,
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
            test_client: None,
        }
    }
    #[cfg(feature = "test-fixtures")]
    pub fn with_test_client(core: Arc<AppCore>, client: ReleaseClient) -> Self {
        let mut service = Self::new(core);
        service.test_client = Some(Arc::new(client));
        service
    }
    pub(crate) fn client(&self) -> Result<Arc<ReleaseClient>, String> {
        if let Some(client) = &self.test_client {
            return Ok(client.clone());
        }
        self.core.release_client().map(Arc::new)
    }
    pub(crate) fn verification(
        core: Arc<AppCore>,
        manifests: Vec<UpdateManifest>,
    ) -> Result<Self, String> {
        let mut service = Self::new(core);
        service.test_client = Some(Arc::new(ReleaseClient::verification(manifests)?));
        Ok(service)
    }
    async fn initialize<R: tauri::Runtime>(&self, handle: &tauri::AppHandle<R>) {
        self.initialized
            .get_or_init(|| async {
                let updater = self.updater.clone();
                let core = self.core.clone();
                let handle = handle.clone();
                let result = tauri::async_runtime::spawn_blocking(move || {
                    match updater.restore(&handle, &core) {
                        Ok(Some(result)) => {
                            if let Err(error) = core.restore_core_check(result) {
                                core.fail_check(CORE_ID, error);
                            }
                        }
                        Ok(None) => {}
                        Err(error) => core.fail_update(CORE_ID, error),
                    }
                    core.initialize_update_checks();
                })
                .await;
                if let Err(error) = result {
                    self.core.update_run_failed(update_text(
                        self.core.locale().language,
                        "core.initializeInterrupted",
                        &serde_json::json!({"error":error.to_string()}),
                        "Update initialization was interrupted",
                    ));
                }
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
            // A user can resume a persisted download during the startup delay.
            tokio::select! {
                biased;
                _ = stop.cancelled() => return,
                _ = wake.notified() => {},
                _ = tokio::time::sleep(delay) => {},
            }
            let mut retry_after: Option<tokio::time::Instant> = None;
            loop {
                let Some(service) = weak.upgrade() else {
                    break;
                };
                let wait = service.core.update_delay(crate::core::now()).map(|wait| {
                    wait.max(retry_after.map_or(Duration::ZERO, |at| {
                        at.saturating_duration_since(tokio::time::Instant::now())
                    }))
                });
                if wait == Some(Duration::ZERO) {
                    let _ = service.check(&handle, None, true).await;
                    // A failed admission or cache write must not spin on an
                    // overdue timestamp. Ordinary completion advances the due time.
                    retry_after = (service.core.update_delay(crate::core::now())
                        == Some(Duration::ZERO))
                    .then(|| tokio::time::Instant::now() + interval);
                    if stop.is_cancelled() {
                        break;
                    }
                    continue;
                }
                drop(service);
                match wait {
                    Some(wait) => {
                        tokio::select! {_=stop.cancelled()=>break,_=wake.notified()=>{},_=tokio::time::sleep(wait)=>{}}
                    }
                    None => tokio::select! {_=stop.cancelled()=>break,_=wake.notified()=>{}},
                }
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
        let core = self.core.clone();
        let full = id.is_none();
        let (run, ids) = tauri::async_runtime::spawn_blocking(move || {
            let run = core.begin_update_run()?;
            let ids = id
                .map(|id| vec![id])
                .unwrap_or_else(|| core.update_check_ids());
            Ok::<_, String>((run, ids))
        })
        .await
        .map_err(|e| e.to_string())??;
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
        let core = self.core.clone();
        let (run, checks) = tauri::async_runtime::spawn_blocking(move || {
            let run = core.begin_update_run()?;
            let views = core.update_views();
            let ids: Vec<_> = views
                .values()
                .filter(|v| {
                    id.as_ref().is_none_or(|id| *id == v.id)
                        && ["error", "incompatible"].contains(&v.phase.as_str())
                })
                .map(|v| v.id.clone())
                .collect();
            let mut checks = if ids.is_empty() && core.update_overview().error.is_some() {
                core.update_check_ids()
            } else {
                Vec::new()
            };
            for id in ids {
                if views[&id].error_stage.as_deref() != Some("check") {
                    if let Some(candidate) = core.update_candidate(&id) {
                        core.queue_update(candidate, true)?;
                        continue;
                    }
                }
                checks.push(id);
            }
            Ok::<_, String>((run, checks))
        })
        .await
        .map_err(|e| e.to_string())??;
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
        let core = self.core.clone();
        let full = id.is_none();
        let admission = tauri::async_runtime::spawn_blocking(move || {
            let retries = if automatic {
                core.due_check_retries()
            } else {
                Vec::new()
            };
            let recovering = !retries.is_empty() || !core.pending_downloads().is_empty();
            if automatic && !recovering {
                let enabled = core.store.lock().unwrap().preferences.automatic_updates;
                if !enabled || core.update_overview().next_check_at > crate::core::now() {
                    return Ok(None);
                }
            }
            let run = match core.begin_update_run() {
                Ok(run) => run,
                Err(_) if automatic => return Ok(None),
                Err(e) => return Err(e),
            };
            let ids = if recovering {
                retries
            } else {
                id.map(|id| vec![id])
                    .unwrap_or_else(|| core.update_check_ids())
            };
            Ok(Some((run, ids, full && !recovering, !recovering)))
        })
        .await
        .map_err(|e| e.to_string())??;
        let Some((run, ids, full, retry)) = admission else {
            return Ok(());
        };
        self.run_checks(handle, ids, full, retry, run).await
    }
    async fn run_checks<R: tauri::Runtime>(
        self: &Arc<Self>,
        handle: &tauri::AppHandle<R>,
        ids: Vec<String>,
        full: bool,
        retry: bool,
        run: UpdateRun,
    ) -> Result<(), String> {
        let service = self.clone();
        let handle = handle.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let _run = run;
            service.run_checks_blocking(&handle, ids, full, retry)
        })
        .await
        .map_err(|e| {
            update_text(
                self.core.locale().language,
                "core.runInterrupted",
                &serde_json::json!({"error":e.to_string()}),
                "The update task was interrupted",
            )
        })
        .and_then(|v| v);
        if let Err(error) = &result {
            self.core.update_run_failed(error.clone());
        }
        result
    }
    fn run_checks_blocking<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        ids: Vec<String>,
        full: bool,
        retry: bool,
    ) -> Result<(), String> {
        let client = match self.client() {
            Ok(client) => client,
            Err(error) => {
                self.core
                    .fail_update_initialization(&ids, retry, error.clone());
                self.core.finish_update_checks(full, 0, 1);
                return Err(error);
            }
        };
        self.core.start_update_checks(&ids)?;
        let mut successes = 0;
        let mut failures = 0;
        for id in ids {
            if self.core.is_closing() {
                break;
            }
            let result = if id == CORE_ID {
                let operation = self.core.update_operation(CORE_ID)?;
                self.core.update_phase(CORE_ID, "checking", None);
                let client = client.for_component(&self.core, CORE_ID);
                let result = self
                    .updater
                    .discover(handle, &self.core, &client)
                    .and_then(|result| self.core.publish_core_check(result));
                self.core
                    .network_failure(CORE_ID, client.network.retryable_failure());
                if let Err(error) = &result {
                    self.core.fail_check(CORE_ID, error.clone());
                }
                drop(operation);
                result
            } else {
                self.core.check_component(&id, &client).map(|_| ())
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
        self.core.finish_update_checks(full, successes, failures);
        for candidate in self.core.update_candidates() {
            self.core.queue_update(candidate, retry)?;
        }
        self.download_pending(handle, client);
        self.core.publish_update_summary();
        Ok(())
    }
    fn download_pending<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        client: Arc<ReleaseClient>,
    ) {
        let mut pending = std::collections::VecDeque::from(self.core.pending_downloads());
        std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let mut active = 0;
            loop {
                while active < 2 && !self.core.downloads_paused() && !self.core.is_closing() {
                    let Some(job) = pending.pop_front() else {
                        break;
                    };
                    let id = job.manifest.id.clone();
                    let operation = match self.core.reserve_pending_download(&job) {
                        Ok(Some(op)) => op,
                        Ok(None) => continue,
                        Err(error) => {
                            self.core.fail_update(&id, error);
                            self.core.finish_download(&id, false, false);
                            continue;
                        }
                    };
                    let tx = tx.clone();
                    let client = client.clone();
                    scope.spawn(move || {
                        // The completion signal also runs during unwinding; the scope still joins the real worker.
                        struct Completion(std::sync::mpsc::Sender<()>);
                        impl Drop for Completion {
                            fn drop(&mut self) {
                                let _ = self.0.send(());
                            }
                        }
                        let _completion = Completion(tx);
                        self.download_reserved(handle, job.manifest, operation, client);
                    });
                    active += 1;
                }
                if active == 0 {
                    break;
                }
                rx.recv().unwrap();
                active -= 1;
            }
        });
    }
    fn download_reserved<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        manifest: UpdateManifest,
        operation: Operation,
        client: Arc<ReleaseClient>,
    ) {
        let id = manifest.id.clone();
        let weak = Arc::downgrade(&self.core);
        let mut client = (*client).clone();
        client.network = client.network.with_attempt_stop().observed(
            Arc::new(|_| {}),
            Arc::new(move || weak.upgrade().is_none_or(|core| core.downloads_paused())),
        );
        let outcome = client.network.clone();
        let result = if id == CORE_ID {
            self.updater
                .download_reserved(handle, &self.core, manifest, operation, &client)
        } else {
            self.core
                .download_plugin_reserved(&id, &client, operation)
                .map(|_| ())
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
        let builder = tauri::test::mock_builder();
        #[cfg(target_os = "linux")]
        let builder = {
            let mut environment = tauri::Env::default();
            environment.appimage = Some("/tmp/sodeck-test.AppImage".into());
            builder.manage(environment)
        };
        builder
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap()
    }

    #[test]
    fn applicable_core_update_does_not_block_the_service() {
        const CHILD: &str = "SODECK_DISCOVERY_REGRESSION_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "desktop_updates::service::tests::applicable_core_update_does_not_block_the_service", "--nocapture"])
                .env(CHILD, "1")
                .spawn().unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    assert!(status.success(), "discovery child failed: {status}");
                    return;
                }
                if std::time::Instant::now() >= deadline {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("core discovery blocked the service and update snapshot");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let (root, core, service) = fixture();
        let app = app();
        core.pause_update_downloads(true).unwrap();
        let manifests = service.test_client.as_ref().unwrap().pinned_for_test();
        let mut manifests = manifests;
        manifests[0].version = "3.0.0".into();
        manifests[0]
            .platforms
            .get_mut(crate::TARGET)
            .unwrap()
            .signature = "discovery-only".into();
        let service = Arc::new(UpdateService::with_test_client(
            core.clone(),
            ReleaseClient::test_server("http://127.0.0.1:1").test_pin(manifests),
        ));
        tauri::async_runtime::block_on(service.check(app.handle(), None, false)).unwrap();
        let snapshot = core.update_snapshot();
        assert_eq!(snapshot.items[CORE_ID].phase, "waiting");
        assert_eq!(snapshot.items[CORE_ID].version.as_deref(), Some("3.0.0"));
        assert_eq!(snapshot.items["test.auto"].phase, "waiting");
        assert!(!snapshot.overview.busy && !snapshot.overview.checking);
        drop(service);
        drop(core);
        fs::remove_dir_all(root).unwrap();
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
