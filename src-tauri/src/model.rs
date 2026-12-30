use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSource {
    pub repository: String,
    pub tag_prefix: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct UpdateSourceBaseline {
    pub source: Option<UpdateSource>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    #[serde(default)]
    pub localizations: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<crate::commands::Declaration>,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub icons: std::collections::BTreeMap<String, String>,
    pub version: String,
    pub api_version: String,
    pub target: String,
    pub entry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_source: Option<UpdateSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<crate::component_ui::Declaration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
}

// Installed metadata must remain readable when its executable protocol is retired.
// Executable manifests are independently validated from the actual package on load.
impl<'de> Deserialize<'de> for Manifest {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Metadata {
            #[serde(default)]
            localizations: Value,
            id: String,
            name: String,
            version: String,
            api_version: String,
            target: String,
            entry: String,
            #[serde(default)]
            icon: String,
            #[serde(default)]
            icons: std::collections::BTreeMap<String, String>,
            update_source: Option<UpdateSource>,
            ui: Option<Value>,
            commands: Option<Value>,
            settings: Option<Value>,
        }
        let raw = Metadata::deserialize(deserializer)?;
        let current = sodeck_plugin_protocol::supports(&raw.api_version);
        let ui = if current {
            raw.ui
                .map(serde_json::from_value)
                .transpose()
                .map_err(serde::de::Error::custom)?
        } else {
            None
        };
        let commands = if current {
            raw.commands
                .map(serde_json::from_value)
                .transpose()
                .map_err(serde::de::Error::custom)?
        } else {
            None
        };
        Ok(Self {
            localizations: raw.localizations,
            id: raw.id,
            name: raw.name,
            version: raw.version,
            api_version: raw.api_version,
            target: raw.target,
            entry: raw.entry,
            icon: raw.icon,
            icons: raw.icons,
            update_source: raw.update_source,
            ui,
            commands,
            settings: if current { raw.settings } else { None },
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPackage {
    pub directory: PathBuf,
    pub manifest: Manifest,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRecord {
    pub directory: PathBuf,
    pub manifest: Manifest,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub pending_update: Option<PluginPackage>,
    #[serde(default)]
    pub previous: Option<PluginPackage>,
    #[serde(default)]
    pub update_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginStatus {
    Unloaded,
    Starting,
    Running,
    Stopping,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginView {
    pub directory: PathBuf,
    pub manifest: Manifest,
    pub status: PluginStatus,
    pub instance_id: Option<String>,
    pub pid: Option<u32>,
    pub started_at: Option<u64>,
    pub error: Option<String>,
    pub cleanup_complete: bool,
    pub enabled: bool,
    pub pending_restart: bool,
    pub pending_version: Option<String>,
    pub update_error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRecord {
    pub id: String,
    pub received_at: u64,
    pub source: String,
    pub plugin_id: Option<String>,
    pub instance_id: Option<String>,
    pub level: String,
    pub message: String,
    pub fields: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LogFilter {
    pub plugin_id: String,
    pub level: String,
    pub query: String,
    pub since: Option<u64>,
    pub until: Option<u64>,
}

impl LogFilter {
    pub(crate) fn predicate(&self) -> impl Fn(&LogRecord) -> bool + '_ {
        let query = self.query.to_lowercase();
        move |record| {
            (self.plugin_id.is_empty()
                || (self.plugin_id == "core" && record.source == "core")
                || record.plugin_id.as_deref() == Some(self.plugin_id.as_str()))
                && (self.level.is_empty() || record.level == self.level)
                && self.since.is_none_or(|since| record.received_at >= since)
                && self.until.is_none_or(|until| record.received_at <= until)
                && (query.is_empty() || record.message.to_lowercase().contains(&query))
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MessageAction {
    OpenUpdates,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub plugin_id: Option<String>,
    pub instance_id: Option<String>,
    pub source: String,
    pub received_at: u64,
    pub title: String,
    pub body: String,
    pub level: String,
    pub read: bool,
    pub count: u32,
    pub dedupe_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<MessageAction>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishMessage {
    pub title: String,
    pub body: String,
    pub level: String,
    #[serde(default)]
    pub notify: bool,
    pub dedupe_key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub theme: String,
    #[serde(default)]
    pub weather_ambience_enabled: bool,
    #[serde(default = "default_language", deserialize_with = "read_language")]
    pub language: String,
    #[serde(default)]
    pub close_behavior: CloseBehavior,
    #[serde(default)]
    pub background_close_explained: bool,
    #[serde(default = "automatic_updates_default")]
    pub automatic_updates: bool,
    #[serde(default)]
    pub update_network: crate::update_network::Preferences,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseBehavior {
    #[default]
    Background,
    Exit,
}

fn automatic_updates_default() -> bool {
    true
}
fn default_language() -> String {
    "system".into()
}
fn read_language<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Value::deserialize(deserializer)?
        .as_str()
        .unwrap_or("system")
        .to_owned())
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            weather_ambience_enabled: false,
            language: default_language(),
            close_behavior: CloseBehavior::Background,
            background_close_explained: false,
            automatic_updates: true,
            update_network: crate::update_network::Preferences::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub locale: crate::localization::LocaleState,
    pub connected_servers: usize,
    pub connecting_servers: usize,
    pub version: String,
    pub target: String,
    pub os: String,
    pub arch: String,
    pub started_at: u64,
    pub uptime_ms: u64,
    pub data_directory: PathBuf,
    pub log_directory: PathBuf,
    pub preferences: Preferences,
    pub weather: crate::weather::Snapshot,
    pub update_mirrors: Vec<crate::update_network::BuiltinMirror>,
    pub plugins: Vec<PluginView>,
    pub unread_count: usize,
    pub storage_errors: Vec<String>,
    pub restart_required: bool,
    pub started_without_plugins: bool,
}
