//! Official plugins are discovered from the repository's own release configurations.
use crate::updates::localization::text as update_text;
use crate::{
    model::UpdateSource,
    updates::{validate_source_localized, ReleaseClient, CORE_ID, REPOSITORY},
    AppCore,
};
use serde::{Deserialize, Serialize};
use sodeck_plugin_protocol::localization::Language;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
};

const CACHE_TTL: u64 = 60 * 60 * 1000;
const MAX_PLUGINS: usize = 128;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPlugin {
    #[serde(default)]
    pub localizations: serde_json::Value,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub tag_prefix: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub icons: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_data: Option<String>,
    #[serde(default)]
    pub order: i32,
}

impl OfficialPlugin {
    pub fn source(&self) -> UpdateSource {
        UpdateSource {
            repository: REPOSITORY.into(),
            tag_prefix: self.tag_prefix.clone(),
        }
    }

    fn validate(&self, language: Language) -> Result<(), String> {
        if self.id == CORE_ID
            || self.id.is_empty()
            || self.id.len() > 128
            || !self.id.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(update_text(
                language,
                "catalog.invalidId",
                &serde_json::json!({}),
                "官方插件 ID 无效",
            )
            .into());
        }
        if self.name.trim().is_empty() || self.name.len() > 256 || self.description.len() > 4096 {
            return Err(update_text(
                language,
                "catalog.invalidText",
                &serde_json::json!({"id":self.id}),
                "Update failed",
            ));
        }
        if self.icon.len() > 64
            || !self
                .icon
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(update_text(
                language,
                "catalog.invalidIcon",
                &serde_json::json!({"id":self.id}),
                "Update failed",
            ));
        }
        crate::plugin_icons::validate_localized(&self.icons, language)?;
        if self
            .icon_data
            .as_ref()
            .is_some_and(|s| s.len() > 44 * 1024 || !s.starts_with("data:image/svg+xml;base64,"))
        {
            return Err(update_text(
                language,
                "catalog.invalidIconCache",
                &serde_json::json!({}),
                "官方图标缓存无效",
            )
            .into());
        }
        validate_source_localized(&self.source(), language)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialCatalog {
    pub plugins: Vec<OfficialPlugin>,
    pub fetched_at: u64,
    #[serde(default)]
    pub error: Option<String>,
}

fn validate_plugins(plugins: &[OfficialPlugin], language: Language) -> Result<(), String> {
    if plugins.len() > MAX_PLUGINS {
        return Err(update_text(
            language,
            "catalog.tooLarge",
            &serde_json::json!({}),
            "官方插件列表过大",
        )
        .into());
    }
    let mut ids = HashSet::new();
    let mut prefixes = HashSet::new();
    for plugin in plugins {
        plugin.validate(language)?;
        if !ids.insert(&plugin.id) || !prefixes.insert(&plugin.tag_prefix) {
            return Err(update_text(
                language,
                "catalog.duplicate",
                &serde_json::json!({}),
                "官方插件列表包含重复 ID 或发行标签前缀",
            )
            .into());
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<TreeEntry>,
    truncated: bool,
}

#[derive(Deserialize)]
struct TreeEntry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    sha: String,
}

impl ReleaseClient {
    fn official_plugins(&self) -> Result<Vec<OfficialPlugin>, String> {
        let tree: Tree = self.official_repository_json("git/trees/main?recursive=1", false)?;
        if tree.truncated {
            return Err(update_text(
                self.language(),
                "catalog.incomplete",
                &serde_json::json!({}),
                "仓库目录不完整，无法读取官方插件列表",
            )
            .into());
        }
        let mut plugins = Vec::new();
        for entry in &tree.tree {
            let parts: Vec<_> = entry.path.split('/').collect();
            if entry.kind != "blob"
                || parts.len() != 3
                || parts[0] != "plugins"
                || parts[2] != "release.json"
            {
                continue;
            }
            if plugins.len() >= MAX_PLUGINS
                || entry.sha.len() != 40
                || !entry.sha.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(update_text(
                    self.language(),
                    "catalog.directoryInvalid",
                    &serde_json::json!({}),
                    "仓库插件目录无效或过大",
                )
                .into());
            }
            // Blob IDs keep all metadata pinned to the tree that was just discovered.
            let mut plugin: OfficialPlugin = self
                .official_repository_json(&format!("git/blobs/{}", entry.sha), true)
                .map_err(|error| {
                    update_text(
                        self.language(),
                        "catalog.read",
                        &serde_json::json!({"path":entry.path,"error":error}),
                        "Update failed",
                    )
                })?;
            plugin.validate(self.language())?;
            // Ignore supplied preview URLs/data: only the matching blob in this tree is a source.
            plugin.icon_data = None;
            if let Some(asset) = plugin.icons.get(&plugin.icon) {
                let path = format!("plugins/{}/{}", parts[1], asset);
                if let Some(icon) = tree.tree.iter().find(|e| {
                    e.kind == "blob"
                        && e.path == path
                        && e.sha.len() == 40
                        && e.sha.bytes().all(|b| b.is_ascii_hexdigit())
                }) {
                    if let Ok(bytes) = self.official_icon_blob(&icon.sha) {
                        use base64::Engine;
                        plugin.icon_data = Some(format!(
                            "data:image/svg+xml;base64,{}",
                            base64::engine::general_purpose::STANDARD.encode(bytes)
                        ));
                    }
                }
            }
            plugins.push(plugin);
        }
        validate_plugins(&plugins, self.language())?;
        plugins.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        Ok(plugins)
    }
}

impl AppCore {
    pub fn official_plugins(
        &self,
        client: &ReleaseClient,
        refresh: bool,
    ) -> Result<OfficialCatalog, String> {
        let path = self
            .store
            .lock()
            .unwrap()
            .root
            .join("official-plugins.json");
        // Only catalog requests share this lock; server work and plugin updates stay independent.
        let mut cached = self.official_catalog.lock().unwrap();
        if cached.is_none() {
            if let Ok(bytes) = fs::read(&path) {
                if bytes.len() <= 8 * 1024 * 1024 {
                    if let Ok(value) = serde_json::from_slice::<OfficialCatalog>(&bytes) {
                        if validate_plugins(&value.plugins, self.locale().language).is_ok() {
                            *cached = Some(value);
                        }
                    }
                }
            }
        }
        let now = crate::core::now();
        if !refresh {
            if let Some(value) = cached
                .as_ref()
                .filter(|v| v.fetched_at <= now && now - v.fetched_at < CACHE_TTL)
            {
                return Ok(value.clone());
            }
        }
        match client
            .clone()
            .localized(self.locale().language)
            .official_plugins()
        {
            Ok(plugins) => {
                let mut catalog = OfficialCatalog {
                    plugins,
                    fetched_at: crate::core::now(),
                    error: None,
                };
                if let Err(error) =
                    crate::storage::write_json_localized(self.locale().language, &path, &catalog)
                {
                    catalog.error = Some(update_text(
                        self.locale().language,
                        "catalog.cache",
                        &serde_json::json!({"error":error}),
                        "Update failed",
                    ));
                }
                *cached = Some(catalog.clone());
                Ok(catalog)
            }
            Err(error) => match cached.as_mut() {
                Some(value) => {
                    value.error = Some(update_text(
                        self.locale().language,
                        "catalog.stale",
                        &serde_json::json!({"error":error}),
                        "Update failed",
                    ));
                    Ok(value.clone())
                }
                None => Err(update_text(
                    self.locale().language,
                    "catalog.unavailable",
                    &serde_json::json!({"error":error}),
                    "Update failed",
                )),
            },
        }
    }
}
