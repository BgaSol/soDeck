use crate::updates::localization::text as update_text;
use crate::{model::*, storage, updates::*, AppCore, TARGET};
use serde::{Deserialize, Serialize};
use sodeck_plugin_protocol::localization::Language;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri_plugin_updater::{Update, UpdaterExt};

mod service;
pub use crate::updates::{OfficialInstall, OfficialPreparation};
pub use service::UpdateService;

#[derive(Clone)]
struct PreparedCore {
    update: Update,
    path: PathBuf,
}
impl PreparedCore {
    fn info(&self) -> PreparedInfo {
        PreparedInfo {
            version: self.update.version.clone(),
            notes: self.update.body.clone().unwrap_or_default(),
            api: self
                .update
                .raw_json
                .get("apiVersion")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
        }
    }
    fn verify(&self, language: Language) -> Result<(), String> {
        self.update
            .verify(&read_package(&self.path, language)?)
            .map_err(|e| {
                update_text(
                    language,
                    "core.cacheVerify",
                    &serde_json::json!({"error":e.to_string()}),
                    "Cached package verification failed",
                )
            })
    }
}
#[derive(Default)]
struct Packages {
    prepared: Option<PreparedCore>,
    frozen: Option<(String, PreparedCore)>,
}
#[derive(Default)]
pub struct CoreUpdater {
    packages: Mutex<Packages>,
}

#[derive(Default)]
pub(crate) struct CoreCheck {
    pub candidate: Option<UpdateManifest>,
    pub prepared: Option<PreparedInfo>,
    pub unsupported: bool,
}
#[derive(Deserialize, Serialize)]
struct CachedCore {
    target: String,
    current_version: String,
    raw_json: serde_json::Value,
    #[serde(default)]
    package: Option<String>,
}

impl CoreUpdater {
    fn prepared(&self) -> Option<PreparedCore> {
        self.packages.lock().unwrap().prepared.clone()
    }
    pub(crate) fn prepared_info(&self) -> Option<PreparedInfo> {
        self.prepared().map(|p| p.info())
    }
    pub(crate) fn supported<R: tauri::Runtime>(_handle: &tauri::AppHandle<R>) -> bool {
        #[cfg(target_os = "linux")]
        {
            _handle.env().appimage.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            true
        }
    }
    pub(crate) fn restore<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        core: &Arc<AppCore>,
    ) -> Result<Option<CoreCheck>, String> {
        if !Self::supported(handle) {
            return Ok(Some(CoreCheck {
                unsupported: true,
                ..Default::default()
            }));
        }
        let result = self.restore_cache(handle, core);
        if result.is_ok() {
            self.cleanup_cache(core);
        }
        result
    }
    fn restore_cache<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        core: &Arc<AppCore>,
    ) -> Result<Option<CoreCheck>, String> {
        let root = core.store.lock().unwrap().root.join("updates/core");
        let metadata = root.join("metadata.json");
        if !metadata.exists() {
            return Ok(None);
        }
        let cached: CachedCore =
            serde_json::from_slice(&fs::read(&metadata).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if cached.target != TARGET || cached.current_version != core.version() {
            self.clear_cache(&root);
            return Ok(Some(CoreCheck::default()));
        }
        let update = handle
            .updater_builder()
            .target(TARGET)
            .endpoints(vec![format!(
                "https://api.github.com/repos/{REPOSITORY}/releases"
            )
            .parse()
            .unwrap()])
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?
            .restore_update(cached.raw_json)
            .map_err(|e| e.to_string())?;
        let Some(update) = update else {
            self.clear_cache(&root);
            return Ok(Some(CoreCheck::default()));
        };
        if update.download_url.scheme() != "https" {
            return Err(update_text(
                core.locale().language,
                "core.cacheDownloadUrl",
                &serde_json::json!({}),
                "Invalid cached core download address",
            ));
        }
        let relative = cached.package.as_deref().unwrap_or("package.bin");
        if std::path::Path::new(relative)
            .components()
            .any(|p| !matches!(p, std::path::Component::Normal(_)))
        {
            return Err(update_text(
                core.locale().language,
                "core.cachePath",
                &serde_json::json!({}),
                "Invalid cached core path",
            ));
        }
        let path = root.join(relative);
        if !path.exists() {
            let mut raw = update.raw_json.clone();
            raw["id"] = serde_json::json!(CORE_ID);
            raw["manifestUrl"] = serde_json::json!(format!(
                "https://github.com/{REPOSITORY}/releases/download/v{}/core-update.json",
                update.version
            ));
            let mut candidate: UpdateManifest =
                serde_json::from_value(raw).map_err(|e| e.to_string())?;
            candidate.source = Some(UpdateSource {
                repository: REPOSITORY.into(),
                tag_prefix: "v".into(),
            });
            return Ok(Some(CoreCheck {
                candidate: Some(candidate),
                ..Default::default()
            }));
        }
        let prepared = PreparedCore { update, path };
        prepared.verify(core.locale().language)?;
        let info = prepared.info();
        self.packages.lock().unwrap().prepared = Some(prepared);
        Ok(Some(CoreCheck {
            prepared: Some(info),
            ..Default::default()
        }))
    }
    fn cleanup_cache(&self, core: &AppCore) {
        let root = core.store.lock().unwrap().root.join("updates/core");
        let prepared = self.prepared().map(|p| p.path);
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.strip_prefix("prepared-").is_some_and(|id| {
                    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-')
                }) && entry
                    .file_type()
                    .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink())
                    && prepared
                        .as_ref()
                        .is_none_or(|path| path.parent() != Some(entry.path().as_path()))
                {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
    }
    fn clear_cache(&self, root: &std::path::Path) {
        for name in ["metadata.json", "package.bin", "package.part"] {
            let _ = fs::remove_file(root.join(name));
        }
    }
    pub(crate) fn discover<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        core: &Arc<AppCore>,
        client: &ReleaseClient,
    ) -> Result<CoreCheck, String> {
        if !Self::supported(handle) {
            return Ok(CoreCheck {
                unsupported: true,
                ..Default::default()
            });
        }
        let prepared = self.prepared_info();
        let current = prepared
            .as_ref()
            .map(|p| p.version.as_str())
            .unwrap_or(core.version());
        let candidate = client.discover(
            &UpdateSource {
                repository: REPOSITORY.into(),
                tag_prefix: "v".into(),
            },
            CORE_ID,
            current,
        )?;
        if core.is_closing() {
            return Err(update_text(
                core.locale().language,
                "app.closing",
                &serde_json::json!({}),
                "The application is quitting or restarting",
            ));
        }
        if let Some(candidate) = &candidate {
            self.update_for(handle, candidate, core.locale().language)?;
        }
        Ok(CoreCheck {
            candidate,
            prepared,
            unsupported: false,
        })
    }
    fn update_for<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        candidate: &UpdateManifest,
        language: Language,
    ) -> Result<Update, String> {
        let update = handle
            .updater_builder()
            .target(TARGET)
            .endpoints(vec![candidate.manifest_url.parse().map_err(|_| {
                update_text(
                    language,
                    "core.updateUrl",
                    &serde_json::json!({}),
                    "Invalid core update address",
                )
            })?])
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?
            .restore_update(serde_json::to_value(candidate).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                update_text(
                    language,
                    "core.candidateExpired",
                    &serde_json::json!({}),
                    "The core update candidate expired",
                )
            })?;
        if update.version != candidate.version || update.download_url.scheme() != "https" {
            return Err(update_text(
                language,
                "core.inconsistent",
                &serde_json::json!({}),
                "Invalid core update information",
            ));
        }
        Ok(update)
    }
    pub(crate) fn download_reserved<R: tauri::Runtime>(
        &self,
        handle: &tauri::AppHandle<R>,
        core: &Arc<AppCore>,
        manifest: UpdateManifest,
        _operation: Operation,
        client: &ReleaseClient,
    ) -> Result<(), String> {
        let update = self.update_for(handle, &manifest, core.locale().language)?;
        self.download_update(core, manifest, update, _operation, client)
    }
    fn download_update(
        &self,
        core: &Arc<AppCore>,
        manifest: UpdateManifest,
        update: Update,
        _operation: Operation,
        client: &ReleaseClient,
    ) -> Result<(), String> {
        if self
            .prepared()
            .is_some_and(|p| p.update.version == update.version)
        {
            core.core_prepared(self.prepared_info());
            return Ok(());
        }
        let client = client.for_component(core, CORE_ID);
        core.update_phase(CORE_ID, "downloading", None);
        let root = core.store.lock().unwrap().root.join("updates/core");
        let name = format!("prepared-{}", core.next_id());
        let directory = root.join(&name);
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let temporary = directory.join("package.part");
        let result = (|| {
            client.download_core(
                &update,
                &temporary,
                |count, total| {
                    if count == 0 {
                        core.update_phase(CORE_ID, "downloading", None);
                    }
                    core.update_progress(CORE_ID, count, total)
                },
                || core.update_phase(CORE_ID, "preparing", None),
            )?;
            core.update_phase(CORE_ID, "preparing", None);
            let mutation = core.mutations.lock().unwrap();
            core.validate_core_commit(&manifest)?;
            let path = directory.join("package.bin");
            fs::rename(&temporary, &path).map_err(|e| e.to_string())?;
            storage::write_json_localized(
                core.locale().language,
                &root.join("metadata.json"),
                &CachedCore {
                    target: TARGET.into(),
                    current_version: core.version().into(),
                    raw_json: update.raw_json.clone(),
                    package: Some(format!("{name}/package.bin")),
                },
            )?;
            let prepared = PreparedCore { update, path };
            let info = prepared.info();
            self.packages.lock().unwrap().prepared = Some(prepared);
            // State publication is part of the same commit observed by close admission.
            core.core_prepared(Some(info));
            drop(mutation);
            core.updates_changed();
            Ok(())
        })();
        core.network_failure(CORE_ID, client.network.retryable_failure());
        if result.is_err() {
            let _ = fs::remove_dir_all(&directory);
        }
        result
    }
    pub fn verify_ready(&self, language: Language) -> Result<(), String> {
        self.prepared()
            .ok_or_else(|| {
                update_text(
                    language,
                    "core.downloadFirst",
                    &serde_json::json!({}),
                    "Download the core update first",
                )
            })?
            .verify(language)
    }
    pub(crate) fn verify_for_close(
        &self,
        core: &AppCore,
        request: &str,
    ) -> Result<PreparedInfo, String> {
        let prepared = {
            let mut packages = self.packages.lock().unwrap();
            if let Some((owner, package)) = &packages.frozen {
                if owner != request {
                    return Err(update_text(
                        core.locale().language,
                        "core.otherClose",
                        &serde_json::json!({}),
                        "Another close request reserved this core update",
                    ));
                }
                package.clone()
            } else {
                let prepared = packages.prepared.clone().ok_or_else(|| {
                    update_text(
                        core.locale().language,
                        "core.downloadFirst",
                        &serde_json::json!({}),
                        "Download the core update first",
                    )
                })?;
                packages.frozen = Some((request.into(), prepared.clone()));
                prepared
            }
        };
        if let Err(error) = prepared.verify(core.locale().language) {
            let remaining = {
                let mut packages = self.packages.lock().unwrap();
                if packages
                    .frozen
                    .as_ref()
                    .is_some_and(|(owner, _)| owner == request)
                {
                    packages.frozen = None;
                }
                if packages
                    .prepared
                    .as_ref()
                    .is_some_and(|p| p.path == prepared.path)
                {
                    packages.prepared = None;
                }
                packages.prepared.as_ref().map(PreparedCore::info)
            };
            core.core_prepared(remaining);
            core.fail_update(CORE_ID, error.clone());
            return Err(error);
        }
        // Cancellation may have released this request while verification was in flight.
        if !self
            .packages
            .lock()
            .unwrap()
            .frozen
            .as_ref()
            .is_some_and(|(owner, _)| owner == request)
        {
            return Err(update_text(
                core.locale().language,
                "core.closeCancelled",
                &serde_json::json!({}),
                "The close request was cancelled",
            ));
        }
        Ok(prepared.info())
    }
    pub(crate) fn unfreeze(&self, request: &str) {
        let mut packages = self.packages.lock().unwrap();
        if packages
            .frozen
            .as_ref()
            .is_some_and(|(owner, _)| owner == request)
        {
            packages.frozen = None;
        }
    }
    #[cfg(test)]
    fn frozen_info(&self, request: &str) -> Option<PreparedInfo> {
        self.packages
            .lock()
            .unwrap()
            .frozen
            .as_ref()
            .filter(|(owner, _)| owner == request)
            .map(|(_, p)| p.info())
    }
    pub fn install(&self, language: Language) -> Result<(), String> {
        let prepared = self
            .packages
            .lock()
            .unwrap()
            .frozen
            .as_ref()
            .map(|(_, p)| p.clone())
            .ok_or_else(|| {
                update_text(
                    language,
                    "core.confirmFirst",
                    &serde_json::json!({}),
                    "Confirm the core update to install first",
                )
            })?;
        prepared
            .update
            .install(read_package(&prepared.path, language)?)
            .map_err(|e| {
                update_text(
                    language,
                    "core.installFailed",
                    &serde_json::json!({"error":e.to_string()}),
                    "Core installation failed",
                )
            })?;
        let mut packages = self.packages.lock().unwrap();
        if packages
            .prepared
            .as_ref()
            .is_some_and(|p| p.path == prepared.path)
        {
            packages.prepared = None;
        }
        packages.frozen = None;
        Ok(())
    }
    pub fn ready(&self) -> bool {
        self.prepared().is_some()
    }
    pub fn discard_prepared(&self) {
        self.packages.lock().unwrap().prepared = None;
    }
}
pub(crate) fn read_package(path: &std::path::Path, language: Language) -> Result<Vec<u8>, String> {
    if fs::metadata(path)
        .map_err(|e| {
            update_text(
                language,
                "core.cacheRead",
                &serde_json::json!({"error":e.to_string()}),
                "Unable to read the cached core package",
            )
        })?
        .len()
        > 512 * 1024 * 1024
    {
        return Err(update_text(
            language,
            "core.cacheLarge",
            &serde_json::json!({}),
            "The cached core package is too large",
        ));
    }
    fs::read(path).map_err(|e| {
        update_text(
            language,
            "core.cacheRead",
            &serde_json::json!({"error":e.to_string()}),
            "Unable to read the cached core package",
        )
    })
}

#[cfg(all(test, feature = "test-fixtures"))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
    // Public signed "test" vector from tauri-plugin-updater's offline tests, bound to version 2.0.0.
    const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEE0OUVGNDc0NkZBNkU2RDcKUldUWDVxWnZkUFNlcERHV2cyYno4bjZBclFuQk13Z1FLMWdlVm9zb3JjYkx6Y3VuRCtLSitjWWU=";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWDVxWnZkUFNlcFBGMnpzanZQL0wvVFF0QkxSbldSdmFxKzRvbUsxVUV1Z3RRcC9VU3JHaUkxdjc2MnNEeTNpZDNhb3I3YlJDOUVUeWVvdDZsTUhIcldvWjVoalVNMVFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkxNjQ5MDUxCWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCkREcTJDTE9FbDVjUW1DMmVKUkhsblpQVlZpT1pzdTFDanBQS1FvZWk0QS9YQmZrRHFHTzBCK1FNcmNySGdFUTVxVjNtbmU3NXRkRldoSnBxVVhoOUFBPT0=";
    fn download_test(
        updater: &CoreUpdater,
        update: Update,
        core: &Arc<AppCore>,
        operation: Operation,
        client: Arc<ReleaseClient>,
    ) -> Result<(), String> {
        let manifest: UpdateManifest = serde_json::from_value(update.raw_json.clone()).unwrap();
        core.publish_core_check(CoreCheck {
            candidate: Some(manifest.clone()),
            prepared: updater.prepared_info(),
            unsupported: false,
        })?;
        updater.download_update(core, manifest, update, operation, &client)
    }
    fn restore_test<R: tauri::Runtime>(
        updater: &CoreUpdater,
        handle: &tauri::AppHandle<R>,
        core: &Arc<AppCore>,
    ) -> Result<(), String> {
        let result = updater.restore_cache(handle, core).and_then(|result| {
            if let Some(result) = result {
                core.restore_core_check(result)?;
            }
            Ok(())
        });
        if let Err(error) = &result {
            core.fail_update(CORE_ID, error.clone());
        }
        result
    }
    fn app() -> tauri::App<tauri::test::MockRuntime> {
        app_with_key(PUBLIC_KEY)
    }
    fn app_with_key(public_key: &str) -> tauri::App<tauri::test::MockRuntime> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), json!({"pubkey":public_key}));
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
    fn core_update_validation_uses_the_selected_language_without_reserving_an_install() {
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().to_owned(), "0.2.0".into()).unwrap();
        let updater = CoreUpdater::default();
        let app = app();
        let candidate: UpdateManifest = serde_json::from_value(json!({
            "id":CORE_ID,"version":"2.0.0","manifestUrl":"relative/path",
            "platforms":{TARGET:{"url":"https://example.invalid/package","signature":SIGNATURE}}
        }))
        .unwrap();
        assert_eq!(
            updater
                .update_for(app.handle(), &candidate, Language::En)
                .err()
                .unwrap(),
            "Invalid core update address"
        );
        assert_eq!(
            updater.verify_ready(Language::En).unwrap_err(),
            "Download the core update first."
        );
        assert_eq!(
            updater.install(Language::En).unwrap_err(),
            "Confirm the core update to install first."
        );
        core.set_language("zh-CN").unwrap();
        assert_eq!(
            updater.verify_for_close(&core, "empty-close").unwrap_err(),
            "请先下载核心更新"
        );
        assert!(updater.packages.lock().unwrap().frozen.is_none());
        assert!(!updater.ready());
        let error = read_package(&root.path().join("missing.bin"), Language::En).unwrap_err();
        assert!(
            error.starts_with("Unable to read the cached core package: "),
            "{error}"
        );
    }
    #[test]
    fn discovery_preserves_ready_package_and_freeze_is_owned_by_the_close_request() {
        let root = std::env::temp_dir().join(format!(
            "sodeck-core-freeze-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let core = AppCore::open(root.clone(), "0.2.0".into()).unwrap();
        let app = app();
        let updater = CoreUpdater::default();
        let raw = json!({"id":CORE_ID,"version":"2.0.0","apiVersion":"2.1","manifestUrl":"https://example.invalid/core-update.json","source":{"repository":REPOSITORY,"tagPrefix":"v"},"platforms":{TARGET:{"url":"https://example.invalid/package","signature":SIGNATURE}}});
        let update = updater
            .update_for(
                app.handle(),
                &serde_json::from_value(raw.clone()).unwrap(),
                core.locale().language,
            )
            .unwrap();
        let path = root.join("prepared-a.bin");
        fs::write(&path, b"test").unwrap();
        updater.packages.lock().unwrap().prepared = Some(PreparedCore {
            update: update.clone(),
            path: path.clone(),
        });
        let mut candidate = raw;
        candidate["version"] = json!("3.0.0");
        let client = ReleaseClient::test_server("http://127.0.0.1:1")
            .test_pin(vec![serde_json::from_value(candidate).unwrap()]);
        core.publish_core_check(updater.discover(app.handle(), &core, &client).unwrap())
            .unwrap();
        let view = core.update_views().remove(CORE_ID).unwrap();
        assert_eq!(view.version.as_deref(), Some("3.0.0"));
        assert_eq!(view.ready_version.as_deref(), Some("2.0.0"));
        assert_eq!(view.ready_api.as_deref(), Some("2.1"));
        updater.verify_for_close(&core, "close-a").unwrap();
        let next_path = root.join("prepared-b.bin");
        fs::write(&next_path, b"test").unwrap();
        updater.packages.lock().unwrap().prepared = Some(PreparedCore {
            update,
            path: next_path,
        });
        assert!(updater.verify_for_close(&core, "close-b").is_err());
        updater.unfreeze("late-old-request");
        assert!(updater.frozen_info("close-a").is_some());
        assert_eq!(
            updater
                .packages
                .lock()
                .unwrap()
                .frozen
                .as_ref()
                .unwrap()
                .1
                .path,
            path
        );
        updater.unfreeze("close-a");
        updater.verify_for_close(&core, "close-b").unwrap();
        updater.unfreeze("close-a");
        assert!(updater.frozen_info("close-b").is_some());
        fs::write(updater.prepared().unwrap().path, b"damaged").unwrap();
        assert!(updater.verify_for_close(&core, "close-b").is_err());
        assert!(!updater.ready());
        assert!(updater.install(core.locale().language).is_err());
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "Explicit public test downloads and verifies the real core update in isolated data; does not install"]
    fn core_download_live_mirror() {
        let root = std::env::temp_dir().join(format!(
            "sodeck-core-live-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let core = AppCore::open(root.clone(), "0.0.1".into()).unwrap();
        let prefix = std::env::var("SODECK_TEST_MIRROR")
            .expect("Set SODECK_TEST_MIRROR to auto or a single HTTPS prefix");
        let client = Arc::new(if prefix == "auto" {
            core.release_client().unwrap()
        } else {
            ReleaseClient::test_proxy(&prefix).unwrap()
        });
        let candidate = client
            .discover(
                &UpdateSource {
                    repository: REPOSITORY.into(),
                    tag_prefix: "v".into(),
                },
                CORE_ID,
                "0.0.1",
            )
            .unwrap()
            .unwrap();
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let app = app_with_key(config["plugins"]["updater"]["pubkey"].as_str().unwrap());
        let update = app
            .handle()
            .updater_builder()
            .target(TARGET)
            .endpoints(vec![candidate.manifest_url.parse().unwrap()])
            .unwrap()
            .build()
            .unwrap()
            .restore_update(serde_json::to_value(&candidate).unwrap())
            .unwrap()
            .unwrap();
        let updater = CoreUpdater::default();

        let operation = core.update_operation(CORE_ID).unwrap();
        download_test(&updater, update, &core, operation, client.clone()).unwrap();
        updater.verify_ready(core.locale().language).unwrap();
        assert_eq!(core.update_views()[CORE_ID].phase, "ready");
        println!("Core {} {} real package downloaded, verified with configured public key and prepared; installer not run",candidate.version,TARGET);
        for log in core
            .logs(&Default::default())
            .into_iter()
            .filter(|log| log.message == "更新访问线路已切换或失败")
            .take(20)
        {
            if let Some(network) = log.fields.and_then(|fields| fields.get("network").cloned()) {
                println!("Network attempt: {network}");
            }
        }
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn shared_transport_retries_bad_core_signature_and_prepares_only_verified_package() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::atomic::{AtomicBool, Ordering},
            thread,
            time::Duration,
        };
        let direct = TcpListener::bind("127.0.0.1:0").unwrap();
        let mirror = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", direct.local_addr().unwrap());
        let prefix = format!("http://{}/", mirror.local_addr().unwrap());
        let raw = json!({"id":CORE_ID,"version":"2.0.0","manifestUrl":format!("{base}/core-update.json"),"platforms":{TARGET:{"url":format!("{base}/package.zip"),"signature":SIGNATURE}}});
        let stopped = Arc::new(AtomicBool::new(false));
        let mut workers = Vec::new();
        for (listener, proxy) in [(direct, false), (mirror, true)] {
            listener.set_nonblocking(true).unwrap();
            let stopped = stopped.clone();
            let metadata = raw.to_string();
            workers.push(thread::spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    let Ok((mut socket, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    socket.set_nonblocking(false).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut bytes = Vec::new();
                    let mut byte = [0];
                    while !bytes.ends_with(b"\r\n\r\n") && bytes.len() < 8192 {
                        if socket.read(&mut byte).unwrap_or(0) == 0 {
                            break;
                        }
                        bytes.push(byte[0]);
                    }
                    let header = String::from_utf8_lossy(&bytes);
                    let body: &[u8] = if header
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .ends_with("core-update.json")
                    {
                        metadata.as_bytes()
                    } else if proxy {
                        b"test"
                    } else {
                        b"corrupt"
                    };
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(body);
                }
            }));
        }
        let root = std::env::temp_dir().join(format!(
            "sodeck-core-network-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let core = AppCore::open(root.clone(), "0.2.0".into()).unwrap();
        let app = app();
        let update = app
            .handle()
            .updater_builder()
            .target(TARGET)
            .endpoints(vec![format!("{base}/core-update.json").parse().unwrap()])
            .unwrap()
            .build()
            .unwrap()
            .restore_update(raw.clone())
            .unwrap()
            .unwrap();
        let updater = CoreUpdater::default();

        let client = Arc::new(ReleaseClient::test_mirrors(
            &base,
            vec![(prefix, true)],
            Arc::new(Default::default()),
        ));
        let operation = core.update_operation(CORE_ID).unwrap();
        download_test(&updater, update, &core, operation, client.clone()).unwrap();
        updater.verify_ready(core.locale().language).unwrap();
        assert_eq!(core.update_views()[CORE_ID].phase, "ready");
        assert_eq!(fs::read(updater.prepared().unwrap().path).unwrap(), b"test");
        assert!(!root.join("updates/core/package.part").exists());
        let cached: CachedCore =
            serde_json::from_slice(&fs::read(root.join("updates/core/metadata.json")).unwrap())
                .unwrap();
        assert_eq!(
            cached.raw_json["platforms"][TARGET]["url"],
            raw["platforms"][TARGET]["url"]
        );
        let before = fs::read(root.join("updates/core/metadata.json")).unwrap();
        updater.verify_for_close(&core, "test-close").unwrap();
        let frozen = updater
            .packages
            .lock()
            .unwrap()
            .frozen
            .as_ref()
            .unwrap()
            .1
            .path
            .clone();
        let mut changed = raw.clone();
        changed["version"] = json!("3.0.0");
        let next = app
            .handle()
            .updater_builder()
            .target(TARGET)
            .endpoints(vec![format!("{base}/core-update.json").parse().unwrap()])
            .unwrap()
            .build()
            .unwrap()
            .restore_update(changed)
            .unwrap()
            .unwrap();
        let update = next;
        let operation = core.update_operation(CORE_ID).unwrap();
        assert!(download_test(&updater, update, &core, operation, client.clone()).is_err());
        assert!(updater.ready());
        updater.verify_ready(core.locale().language).unwrap();
        assert_eq!(
            fs::read(root.join("updates/core/metadata.json")).unwrap(),
            before
        );
        assert_eq!(
            updater
                .packages
                .lock()
                .unwrap()
                .frozen
                .as_ref()
                .unwrap()
                .1
                .path,
            frozen
        );
        stopped.store(true, Ordering::Release);
        for worker in workers {
            worker.join().unwrap();
        }
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn metadata_only_legacy_core_cache_restores_unfinished_intent_without_a_daily_check() {
        let root = std::env::temp_dir().join(format!(
            "sodeck-core-metadata-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let core = AppCore::open(root.clone(), "0.2.0".into()).unwrap();
        core.set_automatic_updates(false).unwrap();
        let cache = root.join("updates/core");
        fs::create_dir_all(&cache).unwrap();
        storage::write_json(&cache.join("metadata.json"), &CachedCore {
            target: TARGET.into(), current_version: "0.2.0".into(), package: None,
            raw_json: json!({"version":"2.0.0","platforms":{TARGET:{"url":"https://example.invalid/package","signature":SIGNATURE}}}),
        }).unwrap();
        let app = app();
        let updater = CoreUpdater::default();
        restore_test(&updater, app.handle(), &core).unwrap();
        assert_eq!(core.update_views()[CORE_ID].phase, "available");
        assert!(!updater.ready());
        assert!(!core.snapshot().preferences.automatic_updates);
        assert_eq!(core.pending_downloads()[0].manifest.version, "2.0.0");
        drop(core);
        let core = AppCore::open(root.clone(), "0.2.0".into()).unwrap();
        assert_eq!(core.pending_downloads().len(), 1);
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn core_cache_restores_offline_and_rejects_corruption_and_version_tampering() {
        for (payload, version, valid) in [
            (b"test".as_slice(), "2.0.0", true),
            (b"changed".as_slice(), "2.0.0", false),
            (b"test".as_slice(), "3.0.0", false),
        ] {
            let root = std::env::temp_dir().join(format!(
                "sodeck-core-cache-{}-{}",
                std::process::id(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ));
            let core = AppCore::open(root.clone(), "0.2.0".into()).unwrap();
            let cache = root.join("updates/core");
            fs::create_dir_all(&cache).unwrap();
            let metadata = CachedCore {
                target: TARGET.into(),
                current_version: "0.2.0".into(),
                package: None,
                raw_json: json!({"version":version,"notes":"cached notes","platforms":{TARGET:{"url":"https://example.invalid/package","signature":SIGNATURE}}}),
            };
            storage::write_json(&cache.join("metadata.json"), &metadata).unwrap();
            fs::write(cache.join("package.bin"), payload).unwrap();
            drop(core);
            let core = AppCore::open(root.clone(), "0.2.0".into()).unwrap();
            let app = app();
            let updater = CoreUpdater::default();
            let restored = restore_test(&updater, app.handle(), &core);
            assert_eq!(restored.is_ok(), valid, "{restored:?}");
            assert_eq!(updater.ready(), valid);
            if valid {
                assert_eq!(core.update_views()[CORE_ID].phase, "ready");
                assert_eq!(core.update_views()[CORE_ID].notes, "cached notes");
                updater.verify_ready(core.locale().language).unwrap();
                fs::write(cache.join("package.bin"), b"corrupt after restore").unwrap();
                assert!(updater.verify_ready(core.locale().language).is_err());
                drop(core);
                let upgraded = AppCore::open(root.clone(), "2.0.0".into()).unwrap();
                let updater = CoreUpdater::default();
                restore_test(&updater, app.handle(), &upgraded).unwrap();
                assert!(!updater.ready());
                assert!(!cache.join("metadata.json").exists());
                assert!(!cache.join("package.bin").exists());
                drop(upgraded);
            } else {
                assert_eq!(
                    core.update_views()[CORE_ID].error_stage.as_deref(),
                    Some("download")
                );
                drop(core);
            }
            fs::remove_dir_all(root).unwrap();
        }
    }
}
