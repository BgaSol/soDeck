//! Independent GitHub releases and staged plugin programs. No live process replacement.
use crate::{model::*, plugins, AppCore, API_VERSION, TARGET};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use tauri::Manager;

pub(crate) mod localization;
use localization::text as update_text;
use sodeck_plugin_protocol::localization::Language;
mod access;
mod cache;
mod official;
pub use official::{OfficialInstall, OfficialPreparation};
mod state;
mod workflow;
pub use state::*;
pub(crate) use workflow::*;

pub const CORE_ID: &str = "sodeck.core";
pub const REPOSITORY: &str = "BgaSol/soDeck";
const MAX_EXPANDED: u64 = 2 * 1024 * 1024 * 1024;

pub async fn open_release_page(handle: tauri::AppHandle) -> Result<(), String> {
    open_web_page(handle, "https://github.com/BgaSol/soDeck/releases").await
}

#[cfg(test)]
fn web_page_url(value: &str) -> Result<reqwest::Url, String> {
    web_page_url_localized(value, Language::En)
}
fn web_page_url_localized(value: &str, language: Language) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(value).map_err(|_| {
        update_text(
            language,
            "link.invalid",
            &serde_json::json!({}),
            "更新说明链接无效",
        )
        .to_string()
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(update_text(
            language,
            "link.httpOnly",
            &serde_json::json!({}),
            "更新说明仅支持 HTTP/HTTPS 链接",
        )
        .into());
    }
    Ok(url)
}

pub async fn open_web_page(handle: tauri::AppHandle, value: &str) -> Result<(), String> {
    let language = handle.state::<Arc<AppCore>>().locale().language;
    let url = web_page_url_localized(value, language)?;
    crate::desktop_open::web_page(handle, url).await
}

#[cfg(test)]
mod web_page_tests {
    use super::web_page_url;

    #[test]
    fn update_links_only_accept_absolute_web_urls() {
        for value in [
            "https://github.com/BgaSol/soDeck/releases",
            "http://example.com/notes?q=中文&version=1#changes",
        ] {
            assert!(web_page_url(value).is_ok(), "{value}");
        }
        for value in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "releases/v0.9.0.md",
            "--help",
            "https://",
        ] {
            assert!(web_page_url(value).is_err(), "{value}");
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateView {
    pub id: String,
    pub phase: String,
    pub version: Option<String>,
    pub notes: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub error: Option<String>,
    pub error_stage: Option<String>,
    pub ready_version: Option<String>,
    pub ready_api: Option<String>,
    pub retryable: bool,
    pub retry_at: Option<u64>,
    pub required_api: Option<String>,
    pub checked_at: Option<u64>,
    #[serde(default)]
    pub network: Option<crate::update_network::Attempt>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "test-fixtures")]
    #[test]
    fn pinned_upgrade_uses_exact_component_and_rejects_incompatible_inputs() {
        let source = UpdateSource {
            repository: REPOSITORY.into(),
            tag_prefix: "plugin-docker-v".into(),
        };
        let manifest: UpdateManifest = serde_json::from_value(serde_json::json!({
            "id": "sodeck.docker", "version": "0.1.3", "apiVersion": "2.1",
            "source": source, "manifestUrl": "https://github.com/BgaSol/soDeck/releases/download/plugin-docker-v0.1.3/plugin-update.json",
            "platforms": { (TARGET): { "url": "https://github.com/BgaSol/soDeck/releases/download/plugin-docker-v0.1.3/package.zip", "sha256": "a".repeat(64) } }
        })).unwrap();
        let client = ReleaseClient::github()
            .unwrap()
            .test_pin(vec![manifest.clone()]);
        assert_eq!(
            client
                .discover(&source, "sodeck.docker", "0.1.2")
                .unwrap()
                .unwrap()
                .version,
            "0.1.3"
        );
        assert!(client
            .discover(&source, "sodeck.docker", "0.1.3")
            .unwrap()
            .is_none());
        assert!(client.discover(&source, CORE_ID, "0.1.2").is_err());
        for invalid in 0..4 {
            let mut changed = manifest.clone();
            match invalid {
                0 => changed.source.as_mut().unwrap().repository = "other/repo".into(),
                1 => changed.api_version = "3.0".into(),
                2 => changed.platforms.clear(),
                _ => {
                    changed.platforms.get_mut(TARGET).unwrap().url =
                        "file:///tmp/package.zip".into()
                }
            }
            assert!(ReleaseClient::github()
                .unwrap()
                .test_pin(vec![changed])
                .discover(&source, "sodeck.docker", "0.1.2")
                .is_err());
        }
    }
    #[test]
    fn repository_blob_accepts_both_cached_formats_and_rejects_invalid_envelopes() {
        use russh::keys::ssh_encoding::base64::{Base64, Encoding};
        let raw = br#"{"id":"test.plugin","name":"test"}"#;
        let encoded = Base64::encode_string(raw);
        let envelope = serde_json::json!({"encoding":"base64","size":raw.len(),"content":format!("{}\n{}", &encoded[..8], &encoded[8..])});
        let a: serde_json::Value = decode_repository_blob(raw).unwrap();
        let b: serde_json::Value =
            decode_repository_blob(&serde_json::to_vec(&envelope).unwrap()).unwrap();
        assert_eq!(a, b);
        for invalid in [
            serde_json::json!({"encoding":"base64","size":1,"content":encoded}),
            serde_json::json!({"encoding":"base64","size":1,"content":"!"}),
            serde_json::json!({"encoding":"utf8","content":"{}"}),
        ] {
            assert!(decode_repository_blob::<serde_json::Value>(
                &serde_json::to_vec(&invalid).unwrap()
            )
            .is_err());
        }
    }
    #[test]
    fn tar_gzip_extracts_regular_files_and_rejects_links() {
        let root = std::env::temp_dir().join(format!(
            "sodeck-tar-{}-{}",
            std::process::id(),
            crate::core::now()
        ));
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("plugin.tar.gz");
        for link in [false, true] {
            let file = File::create(&archive).unwrap();
            let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
                file,
                flate2::Compression::default(),
            ));
            let manifest = serde_json::json!({"id":"test.tar","name":"Tar","version":"0.1.0","apiVersion":"1","target":TARGET,"entry":"bin/tool"}).to_string();
            for (name, bytes) in [
                ("plugin/plugin.json", manifest.as_bytes()),
                ("plugin/bin/tool", b"tool".as_slice()),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_size(bytes.len() as u64);
                header.set_mode(0o755);
                header.set_cksum();
                builder.append_data(&mut header, name, bytes).unwrap();
            }
            if link {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header.set_mode(0o777);
                header.set_link_name("../../outside").unwrap();
                header.set_cksum();
                builder
                    .append_data(&mut header, "plugin/link", std::io::empty())
                    .unwrap();
            }
            builder.into_inner().unwrap().finish().unwrap();
            let result = unpack(
                &archive,
                &root.join(if link { "linked" } else { "normal" }),
                false,
                Language::ZhCn,
            );
            if link {
                assert!(result.unwrap_err().contains("普通文件"));
            } else {
                assert_eq!(fs::read(result.unwrap().join("bin/tool")).unwrap(), b"tool");
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PackageAsset {
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub api_version: String,
    #[serde(default)]
    pub notes: String,
    pub platforms: HashMap<String, PackageAsset>,
    #[serde(default)]
    pub manifest_url: String,
    #[serde(default)]
    pub source: Option<UpdateSource>,
}

#[derive(Clone, Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}
#[derive(Clone, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct TagRef {
    #[serde(rename = "ref")]
    name: String,
}

pub fn validate_source(source: &UpdateSource) -> Result<(), String> {
    validate_source_localized(source, Language::En)
}
pub(crate) fn validate_source_localized(
    source: &UpdateSource,
    language: Language,
) -> Result<(), String> {
    let parts: Vec<_> = source.repository.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|s| {
            s.is_empty()
                || *s == "."
                || *s == ".."
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return Err(update_text(
            language,
            "source.repository",
            &serde_json::json!({}),
            "发行仓库应为 owner/repository",
        )
        .into());
    }
    if source.tag_prefix.is_empty()
        || source.tag_prefix.len() > 100
        || !source
            .tag_prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(update_text(
            language,
            "source.tagPrefix",
            &serde_json::json!({}),
            "标签前缀只能包含英文字母、数字、点、横线和下划线",
        )
        .into());
    }
    Ok(())
}

fn stable_version(value: &str) -> Result<Version, String> {
    stable_version_localized(value, Language::En)
}
fn stable_version_localized(value: &str, language: Language) -> Result<Version, String> {
    let version = Version::parse(value).map_err(|_| {
        update_text(
            language,
            "version.invalid",
            &serde_json::json!({}),
            "版本应为 major.minor.patch",
        )
        .to_string()
    })?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err(update_text(
            language,
            "version.stable",
            &serde_json::json!({}),
            "当前只发布正式版本",
        )
        .into());
    }
    Ok(version)
}

#[derive(Clone)]
pub struct ReleaseClient {
    pub(crate) network: crate::update_network::Transport,
    api_base: String,
    pinned: Option<Vec<UpdateManifest>>,
}

#[cfg(test)]
fn decode_repository_blob<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<T, crate::update_network::Error> {
    decode_repository_blob_localized(bytes, Language::En)
}
fn decode_repository_blob_localized<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    language: Language,
) -> Result<T, crate::update_network::Error> {
    use crate::update_network::Error;
    use russh::keys::ssh_encoding::base64::{Base64, Encoding};
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| {
        Error::remote(update_text(
            language,
            "blob.format",
            &serde_json::json!({"error":e.to_string()}),
            "Update failed",
        ))
    })?;
    // Public proxies may cache either GitHub's raw JSON or its base64 envelope for this URL.
    if value.get("encoding").is_some() || value.get("content").is_some() {
        if value["encoding"] != "base64" {
            return Err(Error::remote(update_text(
                language,
                "blob.encoding",
                &serde_json::json!({}),
                "插件配置编码不受支持",
            )));
        }
        let content = value["content"].as_str().ok_or_else(|| {
            Error::remote(update_text(
                language,
                "blob.missing",
                &serde_json::json!({}),
                "插件配置内容缺失",
            ))
        })?;
        let content: String = content
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        let decoded = Base64::decode_vec(&content).map_err(|_| {
            Error::remote(update_text(
                language,
                "blob.base64",
                &serde_json::json!({}),
                "插件配置 Base64 无效",
            ))
        })?;
        if value["size"].as_u64() != Some(decoded.len() as u64) {
            return Err(Error::remote(update_text(
                language,
                "blob.length",
                &serde_json::json!({}),
                "插件配置长度不一致",
            )));
        }
        serde_json::from_slice(&decoded).map_err(|e| {
            Error::remote(update_text(
                language,
                "blob.format",
                &serde_json::json!({"error":e.to_string()}),
                "Update failed",
            ))
        })
    } else {
        serde_json::from_value(value).map_err(|e| {
            Error::remote(update_text(
                language,
                "blob.format",
                &serde_json::json!({"error":e.to_string()}),
                "Update failed",
            ))
        })
    }
}

impl ReleaseClient {
    pub(crate) fn language(&self) -> Language {
        self.network.language()
    }
    pub(crate) fn localized(mut self, language: Language) -> Self {
        self.network = self.network.localized(language);
        self
    }

    pub fn diagnose(
        &self,
        prefix: Option<&str>,
    ) -> Result<Vec<crate::update_network::Diagnostic>, String> {
        use crate::update_network::{diagnostic, BUILTIN_MIRRORS};
        let network = self.network.clone().only_endpoint(prefix)?;
        let file_only = prefix.is_some_and(|p| {
            BUILTIN_MIRRORS
                .iter()
                .any(|m| m.prefix == p && !m.supports_api)
        });
        let client = Self::with_network(self.api_base.clone(), network);
        let mut results = Vec::new();
        if !file_only {
            diagnostic(
                &mut results,
                &update_text(
                    self.language(),
                    "diagnostic.releaseApi",
                    &serde_json::json!({}),
                    "发行版本 API",
                ),
                || {
                    client.component_tags(&UpdateSource {
                        repository: REPOSITORY.into(),
                        tag_prefix: "v".into(),
                    })
                },
            );
            diagnostic(
                &mut results,
                &update_text(
                    self.language(),
                    "diagnostic.catalog",
                    &serde_json::json!({}),
                    "插件目录与配置",
                ),
                || {
                    let tree: serde_json::Value =
                        client.official_repository_json("git/trees/main?recursive=1", false)?;
                    if tree["truncated"] != false {
                        return Err(update_text(
                            self.language(),
                            "repository.incomplete",
                            &serde_json::json!({}),
                            "仓库目录不完整",
                        )
                        .into());
                    }
                    let blob = tree["tree"]
                        .as_array()
                        .and_then(|entries| {
                            entries.iter().find(|entry| {
                                entry["type"] == "blob"
                                    && entry["path"].as_str().is_some_and(|p| {
                                        p.starts_with("plugins/") && p.ends_with("/release.json")
                                    })
                            })
                        })
                        .and_then(|entry| entry["sha"].as_str())
                        .ok_or(update_text(
                            self.language(),
                            "repository.configMissing",
                            &serde_json::json!({}),
                            "未找到插件配置",
                        ))?;
                    if blob.len() != 40 || !blob.bytes().all(|c| c.is_ascii_hexdigit()) {
                        return Err(update_text(
                            self.language(),
                            "repository.configId",
                            &serde_json::json!({}),
                            "插件配置标识无效",
                        )
                        .into());
                    }
                    let _: crate::official_plugins::OfficialPlugin =
                        client.official_repository_json(&format!("git/blobs/{blob}"), true)?;
                    Ok(())
                },
            );
        }
        let manifest = diagnostic(
            &mut results,
            &update_text(
                self.language(),
                "diagnostic.manifest",
                &serde_json::json!({}),
                "更新清单",
            ),
            || {
                let url = format!(
                    "https://github.com/{REPOSITORY}/releases/latest/download/core-update.json"
                );
                #[cfg(feature = "test-fixtures")]
                let url = if client.api_base.starts_with("http://127.0.0.1:") {
                    format!("{}/core-update.json", client.api_base)
                } else {
                    url
                };
                let manifest: UpdateManifest = client.json(&url)?;
                if manifest.id != CORE_ID {
                    return Err(update_text(
                        self.language(),
                        "manifest.coreId",
                        &serde_json::json!({}),
                        "核心更新清单 ID 无效",
                    )
                    .into());
                }
                stable_version_localized(&manifest.version, self.language())?;
                let asset = manifest.platforms.get(TARGET).ok_or(update_text(
                    self.language(),
                    "manifest.noPackage",
                    &serde_json::json!({}),
                    "当前平台没有更新包",
                ))?;
                client.url(&asset.url)?;
                if asset.signature.is_empty() {
                    return Err(update_text(
                        self.language(),
                        "manifest.noSignature",
                        &serde_json::json!({}),
                        "核心更新清单缺少签名",
                    )
                    .into());
                }
                Ok(manifest)
            },
        );
        if let Some(manifest) = manifest {
            diagnostic(
                &mut results,
                &update_text(
                    self.language(),
                    "diagnostic.package",
                    &serde_json::json!({}),
                    "安装包首段（最多 64 KiB）",
                ),
                || {
                    client
                        .network
                        .sample_package(&manifest.platforms[TARGET].url)
                },
            );
        }
        Ok(results)
    }

    pub fn github() -> Result<Self, String> {
        let preferences = crate::update_network::Preferences {
            fallback_enabled: false,
            ..Default::default()
        };
        let network =
            crate::update_network::Transport::new(preferences, Arc::new(Default::default()))?;
        Ok(Self::with_network("https://api.github.com".into(), network))
    }
    pub(crate) fn with_network(
        api_base: String,
        network: crate::update_network::Transport,
    ) -> Self {
        Self {
            network,
            api_base,
            pinned: None,
        }
    }
    #[cfg(feature = "test-fixtures")]
    pub fn test_github(token: String) -> Result<Self, String> {
        let mut client = Self::github()?;
        client.network = client.network.test_token(token);
        Ok(client)
    }
    #[cfg(feature = "test-fixtures")]
    pub fn test_pin(mut self, manifests: Vec<UpdateManifest>) -> Self {
        self.pinned = Some(manifests);
        self
    }
    // Used only by explicit isolated package validation; never accepts application input.
    pub(crate) fn verification(manifests: Vec<UpdateManifest>) -> Result<Self, String> {
        let mut client = Self::github()?;
        client.pinned = Some(manifests);
        Ok(client)
    }
    #[cfg(all(test, feature = "test-fixtures"))]
    pub(crate) fn pinned_for_test(&self) -> Vec<UpdateManifest> {
        self.pinned.clone().unwrap()
    }
    #[cfg(feature = "test-fixtures")]
    pub fn test_proxy(prefix: &str) -> Result<Self, String> {
        let mut client = Self::github()?;
        client.network = client.network.only_endpoint(Some(prefix))?;
        Ok(client)
    }
    #[cfg(feature = "test-fixtures")]
    pub fn test_server(base: &str) -> Self {
        Self::test_mirrors(base, Vec::new(), Arc::new(Default::default()))
    }

    #[cfg(feature = "test-fixtures")]
    pub fn test_mirrors(
        base: &str,
        mirrors: Vec<(String, bool)>,
        state: Arc<crate::update_network::State>,
    ) -> Self {
        Self::with_network(
            base.into(),
            crate::update_network::Transport::test_server(base, mirrors, state),
        )
    }

    pub fn for_component(&self, core: &Arc<AppCore>, id: &str) -> Self {
        Self {
            network: self
                .network
                .clone()
                .follow_language(core)
                .for_attempt()
                .observed(core.update_network_observer(Some(id)), {
                    let weak = Arc::downgrade(core);
                    Arc::new(move || weak.upgrade().is_none_or(|core| core.is_closing()))
                }),
            api_base: self.api_base.clone(),
            pinned: self.pinned.clone(),
        }
    }
    fn url(&self, value: &str) -> Result<reqwest::Url, String> {
        self.network.validate_url(value)
    }
    fn json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T, String> {
        self.json_with_accept(url, "application/json")
    }

    pub(crate) fn official_repository_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        raw: bool,
    ) -> Result<T, String> {
        let url = format!("{}/repos/{REPOSITORY}/{path}", self.api_base);
        if raw {
            self.network.read(
                &url,
                crate::update_network::RequestKind::Api,
                "application/vnd.github+json",
                |bytes| decode_repository_blob_localized(bytes, self.language()),
            )
        } else {
            self.json_with_accept(&url, "application/vnd.github+json")
        }
    }

    pub(crate) fn official_icon_blob(&self, sha: &str) -> Result<Vec<u8>, String> {
        use base64::Engine;
        self.network.read(
            &format!("{}/repos/{REPOSITORY}/git/blobs/{sha}", self.api_base),
            crate::update_network::RequestKind::Api,
            "application/vnd.github+json",
            |bytes| {
                use crate::update_network::Error;
                let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| {
                    Error::remote(update_text(
                        self.language(),
                        "blob.iconFormat",
                        &serde_json::json!({}),
                        "图标 Blob 格式无效",
                    ))
                })?;
                if value["encoding"] != "base64"
                    || value["size"]
                        .as_u64()
                        .is_none_or(|size| size > crate::plugin_icons::MAX_BYTES)
                {
                    return Err(Error::remote(update_text(
                        self.language(),
                        "blob.iconSize",
                        &serde_json::json!({}),
                        "图标 Blob 编码或大小无效",
                    )));
                }
                let content: String = value["content"]
                    .as_str()
                    .ok_or_else(|| {
                        Error::remote(update_text(
                            self.language(),
                            "blob.iconMissing",
                            &serde_json::json!({}),
                            "图标 Blob 内容缺失",
                        ))
                    })?
                    .chars()
                    .filter(|c| !c.is_ascii_whitespace())
                    .collect();
                let decoded = base64::engine::general_purpose::STANDARD
                    .decode(content)
                    .map_err(|_| {
                        Error::remote(update_text(
                            self.language(),
                            "blob.iconBase64",
                            &serde_json::json!({}),
                            "图标 Base64 无效",
                        ))
                    })?;
                if value["size"].as_u64() != Some(decoded.len() as u64)
                    || decoded.len() as u64 > crate::plugin_icons::MAX_BYTES
                {
                    return Err(Error::remote(update_text(
                        self.language(),
                        "blob.iconLength",
                        &serde_json::json!({}),
                        "图标 Blob 长度不一致",
                    )));
                }
                Ok(decoded)
            },
        )
    }

    fn json_with_accept<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        accept: &str,
    ) -> Result<T, String> {
        let parsed = self.url(url)?;
        let kind = if parsed.host_str() == Some("api.github.com")
            || parsed.path().starts_with("/repos/")
        {
            crate::update_network::RequestKind::Api
        } else {
            crate::update_network::RequestKind::File
        };
        self.network.json(url, kind, accept)
    }

    pub fn discover(
        &self,
        source: &UpdateSource,
        id: &str,
        current: &str,
    ) -> Result<Option<UpdateManifest>, DiscoveryError> {
        validate_source_localized(source, self.language())?;
        let current = stable_version_localized(current, self.language())?;
        if let Some(pinned) = &self.pinned {
            let manifest = pinned.iter().find(|m| m.id == id).ok_or(update_text(
                self.language(),
                "pin.component",
                &serde_json::json!({}),
                "固定输入缺少组件",
            ))?;
            let binding = manifest.source.as_ref().ok_or(update_text(
                self.language(),
                "pin.source",
                &serde_json::json!({}),
                "固定输入缺少来源",
            ))?;
            if binding.repository != source.repository || binding.tag_prefix != source.tag_prefix {
                return Err(update_text(
                    self.language(),
                    "pin.sourceMismatch",
                    &serde_json::json!({}),
                    "固定输入来源不匹配",
                )
                .into());
            }
            if stable_version_localized(&manifest.version, self.language())? <= current {
                return Ok(None);
            }
            if !manifest.platforms.contains_key(TARGET)
                || (id != CORE_ID && !sodeck_plugin_protocol::supports(&manifest.api_version))
            {
                return Err(DiscoveryError::incompatible(update_text(
                    self.language(),
                    "pin.incompatible",
                    &serde_json::json!({}),
                    "固定输入平台或 API 不兼容",
                )));
            }
            self.url(&manifest.manifest_url)?;
            self.url(&manifest.platforms[TARGET].url)?;
            return Ok(Some(manifest.clone()));
        }
        for (version, tag) in self.component_tags(source)? {
            if version <= current {
                break;
            }
            let Some(release) = self.release_by_tag(&source.repository, &tag)? else {
                continue;
            };
            if release.tag_name != tag {
                return Err(update_text(
                    self.language(),
                    "release.tagMismatch",
                    &serde_json::json!({}),
                    "请求标签与发行标签不一致",
                )
                .into());
            }
            if release.draft || release.prerelease {
                continue;
            }
            let name = if id == CORE_ID {
                "core-update.json"
            } else {
                "plugin-update.json"
            };
            let asset = release
                .assets
                .iter()
                .find(|a| a.name == name)
                .ok_or(update_text(
                    self.language(),
                    "release.manifestMissing",
                    &serde_json::json!({}),
                    "最新正式发行缺少更新清单",
                ))?;
            let mut manifest: UpdateManifest = self.json(&asset.browser_download_url)?;
            if manifest.id != id
                || stable_version_localized(&manifest.version, self.language())? != version
            {
                return Err(update_text(
                    self.language(),
                    "release.componentMismatch",
                    &serde_json::json!({}),
                    "发行标签与更新清单的组件或版本不一致",
                )
                .into());
            }
            if id != CORE_ID && !sodeck_plugin_protocol::supports(&manifest.api_version) {
                return Err(DiscoveryError::incompatible(update_text(
                    self.language(),
                    "release.apiRequired",
                    &serde_json::json!({"version":manifest.version,"required":manifest.api_version,"current":API_VERSION}),
                    "Update failed",
                )));
            }
            if !manifest.platforms.contains_key(TARGET) {
                return Err(DiscoveryError::incompatible(update_text(
                    self.language(),
                    "release.platformMissing",
                    &serde_json::json!({"version":manifest.version,"target":TARGET}),
                    "Update failed",
                )));
            }
            self.url(&manifest.platforms[TARGET].url)?;
            manifest.manifest_url = asset.browser_download_url.clone();
            manifest.source = Some(source.clone());
            return Ok(Some(manifest));
        }
        Ok(None)
    }

    fn component_tags(&self, source: &UpdateSource) -> Result<Vec<(Version, String)>, String> {
        let refs: Vec<TagRef> = self.json_with_accept(
            &format!(
                "{}/repos/{}/git/matching-refs/tags/{}",
                self.api_base, source.repository, source.tag_prefix
            ),
            "application/vnd.github+json",
        )?;
        let expected = format!("refs/tags/{}", source.tag_prefix);
        let mut tags = Vec::new();
        for reference in refs {
            let version = reference.name.strip_prefix(&expected).ok_or(update_text(
                self.language(),
                "release.foreignTag",
                &serde_json::json!({}),
                "标签目录包含其他来源的引用",
            ))?;
            if let Ok(version) = stable_version(version) {
                tags.push((version, reference.name["refs/tags/".len()..].to_string()));
            }
        }
        tags.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        tags.dedup_by(|a, b| a.1 == b.1);
        Ok(tags)
    }

    fn release_by_tag(&self, repository: &str, tag: &str) -> Result<Option<Release>, String> {
        self.network.json_optional(
            &format!("{}/repos/{repository}/releases/tags/{tag}", self.api_base),
            crate::update_network::RequestKind::Api,
            "application/vnd.github+json",
        )
    }

    fn validate_candidate(&self, cached: &UpdateManifest) -> Result<(), String> {
        let fresh: UpdateManifest = self.json(&cached.manifest_url)?;
        if fresh.id != cached.id
            || fresh.version != cached.version
            || fresh.api_version != cached.api_version
            || serde_json::to_value(&fresh.platforms).ok()
                != serde_json::to_value(&cached.platforms).ok()
        {
            return Err(update_text(
                self.language(),
                "release.changed",
                &serde_json::json!({}),
                "发行信息已改变，请重新检查更新",
            )
            .into());
        }
        Ok(())
    }

    fn download(
        &self,
        asset: &PackageAsset,
        path: &Path,
        progress: impl FnMut(u64, Option<u64>),
        verifying: impl Fn(),
    ) -> Result<(), String> {
        if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(update_text(
                self.language(),
                "package.sha256Missing",
                &serde_json::json!({}),
                "更新包缺少有效的 SHA-256",
            )
            .into());
        }
        self.network
            .download(&asset.url, path, progress, |_, hash| {
                verifying();
                if hash != asset.sha256.to_lowercase() {
                    Err(crate::update_network::Error::integrity(update_text(
                        self.language(),
                        "package.checksum",
                        &serde_json::json!({}),
                        "下载包不完整或 SHA-256 不匹配，旧插件未改变",
                    )))
                } else {
                    Ok(())
                }
            })
    }

    pub(crate) fn download_core(
        &self,
        update: &tauri_plugin_updater::Update,
        path: &Path,
        progress: impl FnMut(u64, Option<u64>),
        verifying: impl Fn(),
    ) -> Result<(), String> {
        let fallback = format!(
            "https://github.com/{REPOSITORY}/releases/download/v{}/core-update.json",
            update.version
        );
        let source = update
            .raw_json
            .get("manifestUrl")
            .and_then(|value| value.as_str())
            .unwrap_or(&fallback);
        let fresh: UpdateManifest = self.json(source)?;
        let asset = fresh.platforms.get(TARGET).ok_or(update_text(
            self.language(),
            "package.corePlatform",
            &serde_json::json!({}),
            "核心更新不支持本机平台",
        ))?;
        if fresh.id != CORE_ID
            || fresh.version != update.version
            || asset.url != update.download_url.as_str()
            || asset.signature != update.signature
        {
            return Err(update_text(
                self.language(),
                "release.coreChanged",
                &serde_json::json!({}),
                "核心发行信息已改变，请重新检查更新",
            )
            .into());
        }
        self.network
            .download(update.download_url.as_str(), path, progress, |path, _| {
                verifying();
                let bytes = crate::desktop_updates::read_package(path, self.language())
                    .map_err(crate::update_network::Error::Local)?;
                update.verify(&bytes).map_err(|e| {
                    crate::update_network::Error::integrity(update_text(
                        self.language(),
                        "package.signature",
                        &serde_json::json!({"error":e.to_string()}),
                        "Update failed",
                    ))
                })
            })
    }
}

fn safe_path(path: &Path, language: Language) -> Result<(), String> {
    if path.as_os_str().is_empty()
        || path.to_string_lossy().contains(['\\', ':'])
        || path
            .components()
            .any(|p| !matches!(p, Component::Normal(_)))
    {
        return Err(update_text(
            language,
            "package.unsafePath",
            &serde_json::json!({}),
            "插件包包含不安全的路径",
        )
        .into());
    }
    Ok(())
}

fn unpack(
    archive: &Path,
    output: &Path,
    zip_format: bool,
    language: Language,
) -> Result<PathBuf, String> {
    fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let mut expanded = 0u64;
    let mut entries = 0usize;
    let mut write =
        |path: &Path, directory: bool, size: u64, reader: &mut dyn Read| -> Result<(), String> {
            safe_path(path, language)?;
            entries += 1;
            expanded = expanded.checked_add(size).ok_or(update_text(
                language,
                "package.invalidSize",
                &serde_json::json!({}),
                "解压大小无效",
            ))?;
            if expanded > MAX_EXPANDED || entries > 20_000 {
                return Err(update_text(
                    language,
                    "package.expandedLimit",
                    &serde_json::json!({}),
                    "插件包解压大小或文件数超限",
                )
                .into());
            }
            let target = output.join(path);
            if directory {
                return fs::create_dir_all(target).map_err(|e| e.to_string());
            }
            fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map_err(|e| e.to_string())?;
            let copied =
                std::io::copy(&mut reader.take(size + 1), &mut file).map_err(|e| e.to_string())?;
            if copied != size {
                return Err(update_text(
                    language,
                    "package.sizeMismatch",
                    &serde_json::json!({}),
                    "插件包文件大小不一致",
                )
                .into());
            }
            Ok(())
        };
    if zip_format {
        let mut archive = zip::ZipArchive::new(File::open(archive).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
            if entry.is_symlink() {
                return Err(update_text(
                    language,
                    "package.symlink",
                    &serde_json::json!({}),
                    "插件包不支持符号链接",
                )
                .into());
            }
            let name = entry.name().map_err(|e| e.to_string())?;
            let path = PathBuf::from(name.trim_end_matches('/'));
            write(&path, entry.is_dir(), entry.size(), &mut entry)?;
        }
    } else {
        let decoded = flate2::read::GzDecoder::new(File::open(archive).map_err(|e| e.to_string())?);
        let mut archive = tar::Archive::new(decoded);
        for entry in archive.entries().map_err(|e| e.to_string())? {
            let mut entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.header().entry_type();
            if !kind.is_file() && !kind.is_dir() {
                return Err(update_text(
                    language,
                    "package.regularFiles",
                    &serde_json::json!({}),
                    "插件包只支持普通文件和目录",
                )
                .into());
            }
            let path = entry.path().map_err(|e| e.to_string())?.into_owned();
            write(&path, kind.is_dir(), entry.size(), &mut entry)?;
        }
    }
    let root = if output.join("plugin.json").is_file() {
        output.to_owned()
    } else {
        let children = fs::read_dir(output)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        if children.len() != 1 || !children[0].path().is_dir() {
            return Err(update_text(
                language,
                "package.root",
                &serde_json::json!({}),
                "插件包应包含一个带 plugin.json 的目录",
            )
            .into());
        }
        children[0].path()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let manifest: Manifest =
            serde_json::from_slice(&fs::read(root.join("plugin.json")).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        safe_path(Path::new(&manifest.entry), language)?;
        fs::set_permissions(root.join(manifest.entry), fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    Ok(root)
}

#[derive(Clone, Debug)]
pub struct DiscoveryError {
    pub message: String,
    pub incompatible: bool,
}
impl DiscoveryError {
    fn incompatible(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            incompatible: true,
        }
    }
}
impl From<String> for DiscoveryError {
    fn from(message: String) -> Self {
        Self {
            message,
            incompatible: false,
        }
    }
}
impl From<&str> for DiscoveryError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}
impl From<DiscoveryError> for String {
    fn from(error: DiscoveryError) -> Self {
        error.message
    }
}
impl std::fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DiscoveryError {}

impl AppCore {
    pub(crate) fn validate_update_candidate(
        &self,
        candidate: &UpdateManifest,
    ) -> Result<(), String> {
        let state = self.updates.inner.lock().unwrap();
        if state.candidates.get(&candidate.id).is_some_and(|previous| {
            previous.version == candidate.version
                && previous.source == candidate.source
                && (previous.platforms != candidate.platforms
                    || previous.api_version != candidate.api_version)
        }) {
            return Err(update_text(
                self.locale().language,
                "release.identityChanged",
                &serde_json::json!({}),
                "同一发行版本的包身份已改变，请核对发行来源或等待新版本",
            )
            .into());
        }
        Ok(())
    }
    pub fn check_component(
        self: &Arc<Self>,
        id: &str,
        client: &ReleaseClient,
    ) -> Result<Option<UpdateManifest>, String> {
        let client = client.for_component(self, id);
        let _operation = self.update_operation(id)?;
        self.update_phase(id, "checking", None);
        let result =
            (|| {
                let (source, current) =
                    if id == CORE_ID {
                        (
                            UpdateSource {
                                repository: REPOSITORY.into(),
                                tag_prefix: "v".into(),
                            },
                            self.version().to_owned(),
                        )
                    } else {
                        let store = self.store.lock().unwrap();
                        let record = store.plugins.iter().find(|p| p.manifest.id == id).ok_or(
                            update_text(
                                self.locale().language,
                                "plugin.missing",
                                &serde_json::json!({}),
                                "插件记录不存在",
                            ),
                        )?;
                        (
                            record.manifest.update_source.clone().ok_or(update_text(
                                self.locale().language,
                                "plugin.noSource",
                                &serde_json::json!({}),
                                "本地插件尚未配置更新来源",
                            ))?,
                            record
                                .pending_update
                                .as_ref()
                                .map(|p| p.manifest.version.clone())
                                .unwrap_or_else(|| record.manifest.version.clone()),
                        )
                    };
                let result = client.discover(&source, id, &current);
                if self.is_closing() {
                    return Err(update_text(
                        self.locale().language,
                        "app.closing",
                        &serde_json::json!({}),
                        "应用正在退出或重启",
                    )
                    .into());
                }
                result
            })();
        let result = result.and_then(|candidate| {
            if let Some(candidate) = &candidate {
                self.validate_update_candidate(candidate)?;
            }
            Ok(candidate)
        });
        match &result {
            Ok(candidate) => {
                let mut updates = self.updates.inner.lock().unwrap();
                let previous_notes = updates
                    .items
                    .get(id)
                    .map(|view| view.notes.clone())
                    .unwrap_or_default();
                updates.items.insert(
                    id.into(),
                    UpdateView {
                        id: id.into(),
                        phase: if candidate.is_some() {
                            "available"
                        } else {
                            "current"
                        }
                        .into(),
                        version: candidate.as_ref().map(|m| m.version.clone()),
                        notes: candidate
                            .as_ref()
                            .map(|m| m.notes.clone())
                            .unwrap_or(previous_notes),
                        checked_at: Some(crate::core::now()),
                        ..Default::default()
                    },
                );
                updates.candidates.remove(id);
                if candidate.is_none() {
                    updates.control.downloads.remove(id);
                }
                if let Some(candidate) = candidate {
                    updates.candidates.insert(id.into(), candidate.clone());
                }
                drop(updates);
                self.updates_changed();
            }
            Err(error) => self.update_phase(
                id,
                if error.incompatible {
                    "incompatible"
                } else {
                    "error"
                },
                Some(error.message.clone()),
            ),
        }
        self.network_failure(id, client.network.retryable_failure());
        self.persist_update_cache();
        result.map_err(Into::into)
    }
    pub fn download_plugin(
        self: &Arc<Self>,
        id: &str,
        client: &ReleaseClient,
    ) -> Result<bool, String> {
        if id == CORE_ID {
            return Err(update_text(
                self.locale().language,
                "core.useEntry",
                &serde_json::json!({}),
                "核心更新请使用应用更新入口",
            )
            .into());
        }
        let _operation = self.update_operation(id)?;
        self.download_plugin_reserved(id, client, _operation)
    }

    pub fn download_plugin_reserved(
        self: &Arc<Self>,
        id: &str,
        client: &ReleaseClient,
        _operation: Operation,
    ) -> Result<bool, String> {
        let client = client.for_component(self, id);
        let candidate = self
            .updates
            .inner
            .lock()
            .unwrap()
            .candidates
            .get(id)
            .cloned()
            .ok_or(update_text(
                self.locale().language,
                "plugin.checkFirst",
                &serde_json::json!({}),
                "请先检查插件更新",
            ))?;
        self.update_phase(id, "downloading", None);
        let result = self.prepare_plugin(id, &candidate, &client, false);
        match &result {
            Ok(restart) => self.update_phase(id, if *restart { "ready" } else { "current" }, None),
            Err(error) => self.update_phase(id, "error", Some(error.clone())),
        }
        self.network_failure(id, client.network.retryable_failure());
        self.persist_update_cache();
        result
    }
    fn prepare_plugin(
        &self,
        id: &str,
        candidate: &UpdateManifest,
        client: &ReleaseClient,
        initial_install: bool,
    ) -> Result<bool, String> {
        let root = self.store.lock().unwrap().root.clone();
        let archive = root.join(format!("plugin-download-{}.part", self.next_id()));
        let output =
            root.join("plugins")
                .join(id)
                .join(format!("{}-{}", candidate.version, self.next_id()));
        let result = (|| {
            client.validate_candidate(candidate)?;
            let asset = candidate.platforms.get(TARGET).ok_or(update_text(
                self.locale().language,
                "plugin.unsupported",
                &serde_json::json!({}),
                "更新不支持本机平台",
            ))?;
            let expected_pending = self
                .store
                .lock()
                .unwrap()
                .plugins
                .iter()
                .find(|p| p.manifest.id == id)
                .and_then(|p| {
                    p.pending_update
                        .as_ref()
                        .map(|pending| pending.manifest.version.clone())
                });
            client.download(
                asset,
                &archive,
                |n, total| {
                    if n == 0 {
                        self.update_phase(id, "downloading", None);
                    }
                    self.update_progress(id, n, total)
                },
                || self.update_phase(id, "preparing", None),
            )?;
            self.update_phase(id, "preparing", None);
            let zip_format = reqwest::Url::parse(&asset.url)
                .map_err(|e| e.to_string())?
                .path()
                .ends_with(".zip");
            let directory = unpack(&archive, &output, zip_format, self.locale().language)?;
            let mut package = plugins::read_manifest_localized(&directory, self.locale().language)?;
            if package.manifest.id != id
                || package.manifest.version != candidate.version
                || package.manifest.api_version != candidate.api_version
            {
                return Err(update_text(
                    self.locale().language,
                    "package.manifestMismatch",
                    &serde_json::json!({}),
                    "下载包的 ID、版本或 API 与更新清单不一致",
                )
                .into());
            }
            let _mutation = self.mutations.lock().unwrap();
            if self.is_closing() {
                return Err(update_text(
                    self.locale().language,
                    "app.closing",
                    &serde_json::json!({}),
                    "应用正在退出或重启",
                )
                .into());
            }
            let active = self.plugin_needs_restart(id);
            let mut store = self.store.lock().unwrap();
            if initial_install {
                if store.plugins.iter().any(|p| p.manifest.id == id) {
                    return Err(update_text(
                        self.locale().language,
                        "plugin.exists",
                        &serde_json::json!({}),
                        "该插件已有记录，请在详情中检查更新",
                    )
                    .into());
                }
                if self.is_closing() {
                    return Err(update_text(
                        self.locale().language,
                        "app.closing",
                        &serde_json::json!({}),
                        "应用正在退出或重启",
                    )
                    .into());
                }
                package.manifest.update_source = candidate.source.clone();
                package.enabled = true;
                let saved = store.register(package);
                drop(store);
                drop(_mutation);
                saved.inspect_err(|_| self.application_changed())?;
                self.log(
                    None,
                    "info",
                    &update_text(
                        self.locale().language,
                        "plugin.installed",
                        &serde_json::json!({"id":id,"version":candidate.version}),
                        "Update failed",
                    ),
                    None,
                );
                return Ok(true);
            }
            let mut record = store
                .plugins
                .iter()
                .find(|p| p.manifest.id == id)
                .cloned()
                .ok_or(update_text(
                    self.locale().language,
                    "plugin.removed",
                    &serde_json::json!({}),
                    "插件记录已移除",
                ))?;
            if record.manifest.update_source != candidate.source {
                return Err(update_text(
                    self.locale().language,
                    "plugin.sourceChanged",
                    &serde_json::json!({}),
                    "更新来源已改变，请重新检查更新",
                )
                .into());
            }
            if stable_version_localized(&record.manifest.version, self.locale().language)?
                >= stable_version_localized(&candidate.version, self.locale().language)?
                || record
                    .pending_update
                    .as_ref()
                    .map(|p| p.manifest.version.clone())
                    != expected_pending
                || expected_pending.as_ref().is_some_and(|v| {
                    stable_version(v).ok() >= stable_version(&candidate.version).ok()
                })
            {
                return Err(update_text(
                    self.locale().language,
                    "plugin.versionChanged",
                    &serde_json::json!({}),
                    "插件版本已改变，请重新检查更新",
                )
                .into());
            }
            let mut manifest = package.manifest;
            manifest.update_source = record.manifest.update_source.clone();
            let package = PluginPackage {
                directory,
                manifest,
            };
            let restart = record.enabled || active;
            record.update_error = None;
            if restart {
                record.pending_update = Some(package);
            } else {
                record.previous = Some(PluginPackage {
                    directory: record.directory.clone(),
                    manifest: record.manifest.clone(),
                });
                record.directory = package.directory;
                record.manifest = package.manifest;
            }
            let saved = store.register(record);
            drop(store);
            drop(_mutation);
            saved.inspect_err(|_| self.application_changed())?;
            self.log(
                None,
                "info",
                &update_text(
                    self.locale().language,
                    if restart {
                        "plugin.downloadedEnabled"
                    } else {
                        "plugin.downloadedDisabled"
                    },
                    &serde_json::json!({"id":id,"version":candidate.version}),
                    "Plugin downloaded",
                ),
                None,
            );
            Ok(restart)
        })();
        let _ = fs::remove_file(&archive);
        if result.is_err() && output.starts_with(root.join("plugins")) {
            let _ = fs::remove_dir_all(&output);
        }
        if result.is_ok() {
            self.plugins_changed();
        }
        result
    }

    pub(crate) fn install_official_reserved(
        self: &Arc<Self>,
        plugin: &crate::official_plugins::OfficialPlugin,
        client: &ReleaseClient,
        _operation: Operation,
    ) -> Result<String, String> {
        let id = plugin.id.as_str();
        let source = plugin.source();
        let client = client.for_component(self, id);
        self.update_phase(id, "checking", None);
        let result: Result<String, String> = (|| {
            if self
                .store
                .lock()
                .unwrap()
                .plugins
                .iter()
                .any(|p| p.manifest.id == id)
            {
                return Err(update_text(
                    self.locale().language,
                    "plugin.exists",
                    &serde_json::json!({}),
                    "该插件已有记录，请在详情中检查更新",
                )
                .into());
            }
            let candidate = client.discover(&source, id, "0.0.0")?.ok_or(update_text(
                self.locale().language,
                "plugin.noRelease",
                &serde_json::json!({}),
                "该官方插件尚未发布适用的正式版本",
            ))?;
            self.updates.inner.lock().unwrap().items.insert(
                id.into(),
                UpdateView {
                    id: id.into(),
                    phase: "downloading".into(),
                    version: Some(candidate.version.clone()),
                    notes: candidate.notes.clone(),
                    ..Default::default()
                },
            );
            self.updates_changed();
            self.prepare_plugin(id, &candidate, &client, true)?;
            Ok(id.to_string())
        })();
        match &result {
            Ok(_) => self.update_phase(id, "ready", None),
            Err(error) => self.update_phase(id, "error", Some(error.clone())),
        }
        result
    }
}
