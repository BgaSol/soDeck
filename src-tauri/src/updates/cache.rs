use super::*;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct UpdateCache {
    format: u32,
    items: HashMap<String, UpdateView>,
    candidates: HashMap<String, UpdateManifest>,
    control: UpdateControl,
    last_checked_at: u64,
    next_check_at: u64,
    check_failures: usize,
    error: Option<String>,
}

impl AppCore {
    pub(crate) fn save_update_cache(&self) -> Result<(), String> {
        let _io = self.update_cache_io.lock().unwrap();
        let root = self.store.lock().unwrap().root.clone();
        let cache = {
            let state = self.updates.inner.lock().unwrap();
            if let Some(error) = &state.cache_error {
                return Err(error.clone());
            }
            UpdateCache {
                format: 1,
                items: state
                    .items
                    .iter()
                    .map(|(id, view)| {
                        let mut view = view.clone();
                        view.network = None;
                        if ["checking", "downloading", "preparing"].contains(&view.phase.as_str()) {
                            view.phase = if state.control.downloads.contains_key(id) {
                                "waiting"
                            } else {
                                "idle"
                            }
                            .into();
                        }
                        (id.clone(), view)
                    })
                    .collect(),
                candidates: state.candidates.clone(),
                control: state.control.clone(),
                last_checked_at: state.last_checked_at,
                next_check_at: state.next_check_at,
                check_failures: state.check_failures,
                error: state.error.clone(),
            }
        };
        let result = crate::storage::write_json_localized(
            self.locale().language,
            &root.join("updates-cache.json"),
            &cache,
        );
        if let Err(error) = &result {
            self.updates.inner.lock().unwrap().cache_error = Some(error.clone());
            drop(_io);
            self.log(None, "warn", error, None);
            self.updates_changed();
        }
        result
    }

    pub(crate) fn persist_update_cache(&self) {
        let _ = self.save_update_cache();
    }

    pub(crate) fn restore_update_cache(&self) {
        let path = self.store.lock().unwrap().root.join("updates-cache.json");
        let result = (|| -> Result<Option<UpdateCache>, String> {
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.to_string()),
            };
            let cache: UpdateCache = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if cache.format > 1 {
                return Err(update_text(
                    self.locale().language,
                    "cache.newer",
                    &serde_json::json!({}),
                    "此更新记录来自较新版本",
                )
                .into());
            }
            Ok(Some(cache))
        })();
        let mut cache = match result {
            Ok(Some(cache)) => cache,
            Ok(None) => return,
            Err(error) => {
                self.updates.inner.lock().unwrap().cache_error = Some(update_text(
                    self.locale().language,
                    "cache.restore",
                    &serde_json::json!({"error":error}),
                    "Update failed",
                ));
                return;
            }
        };
        let plugins = self.plugin_views();
        let valid = |id: &str, manifest: &UpdateManifest| {
            manifest.id == id
                && manifest.platforms.contains_key(TARGET)
                && if id == CORE_ID {
                    stable_version(&manifest.version).ok() > stable_version(self.version()).ok()
                } else {
                    plugins.iter().any(|plugin| {
                        plugin.manifest.id == id
                            && plugin.manifest.update_source == manifest.source
                            && stable_version(&plugin.manifest.version).ok()
                                < stable_version(&manifest.version).ok()
                            && plugin.pending_version.as_ref().is_none_or(|v| {
                                stable_version(v).ok() < stable_version(&manifest.version).ok()
                            })
                            && sodeck_plugin_protocol::supports(&manifest.api_version)
                    })
                }
        };
        cache.candidates.retain(|id, m| valid(id, m));
        cache
            .control
            .downloads
            .retain(|id, job| valid(id, &job.manifest));
        if cache.format == 0 {
            for (id, manifest) in &cache.candidates {
                cache.control.downloads.insert(
                    id.clone(),
                    DownloadIntent {
                        manifest: manifest.clone(),
                        retry_at: 0,
                        retries_left: 1,
                    },
                );
            }
        }
        cache.control.checks.retain(|id, _| {
            id == CORE_ID
                || plugins
                    .iter()
                    .any(|p| p.manifest.id == *id && p.manifest.update_source.is_some())
        });
        cache.items.retain(|id, view| {
            view.network = None;
            if id == CORE_ID {
                return cache.candidates.contains_key(id);
            }
            plugins
                .iter()
                .any(|p| p.manifest.id == *id && p.manifest.update_source.is_some())
                && (["current", "error", "incompatible"].contains(&view.phase.as_str())
                    || cache.candidates.contains_key(id))
        });
        let mut state = self.updates.inner.lock().unwrap();
        state.items = cache.items;
        state.candidates = cache.candidates;
        state.control = cache.control;
        state.last_checked_at = cache.last_checked_at;
        state.check_failures = cache.check_failures;
        state.error = cache.error;
        state.next_check_at = cache.next_check_at.min(crate::core::now() + CHECK_INTERVAL);
    }
}
