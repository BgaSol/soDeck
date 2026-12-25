//! Local server directory. This module does not open network connections.
pub(crate) mod change;
pub(crate) mod connection_profile;
mod localization;
mod managed_keys;
mod read;
mod rpc;
mod sharing;
mod validation;
use crate::localization::Language;
use crate::{core::now, storage, AppCore};
pub use change::{AuthInput, CatalogChange, ProxyInput, SecretChange, ServerInput, ServerPatch};
use localization::{text, LoadError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub use sharing::{ShareError, SHARE_LIMIT};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};
use validation::validate;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RouteStep {
    #[serde(rename_all = "camelCase")]
    Ssh { id: String, server_id: String },
    #[serde(rename_all = "camelCase")]
    Socks5 { id: String, proxy_id: String },
}
impl RouteStep {
    fn id(&self) -> &str {
        match self {
            Self::Ssh { id, .. } | Self::Socks5 { id, .. } => id,
        }
    }
    fn new_id(&mut self, value: String) {
        match self {
            Self::Ssh { id, .. } | Self::Socks5 { id, .. } => *id = value,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Authentication {
    #[serde(rename_all = "camelCase")]
    Password {
        saved_password: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PrivateKey {
        private_key_path: Option<String>,
        saved_passphrase: Option<String>,
    },
    None,
    #[serde(rename_all = "camelCase")]
    UsernamePassword {
        username: String,
        saved_password: Option<String>,
    },
}
impl Authentication {
    fn secret(&self) -> Option<&String> {
        match self {
            Self::Password { saved_password } | Self::UsernamePassword { saved_password, .. } => {
                saved_password.as_ref()
            }
            Self::PrivateKey {
                saved_passphrase, ..
            } => saved_passphrase.as_ref(),
            Self::None => None,
        }
    }
    fn set_secret(&mut self, value: Option<String>) {
        match self {
            Self::Password { saved_password } | Self::UsernamePassword { saved_password, .. } => {
                *saved_password = value
            }
            Self::PrivateKey {
                saved_passphrase, ..
            } => *saved_passphrase = value,
            Self::None => (),
        }
    }
    fn view(&self, session: bool) -> Value {
        let mut v = serde_json::to_value(self).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("savedPassword");
        obj.remove("savedPassphrase");
        obj.insert("hasSavedSecret".into(), json!(self.secret().is_some()));
        obj.insert("hasSessionSecret".into(), json!(session));
        v
    }
    fn identity(&self) -> Self {
        let mut a = self.clone();
        a.set_secret(None);
        a
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Server {
    id: String,
    name: String,
    tag_ids: Vec<String>,
    protocol: String,
    host: String,
    port: u16,
    username: String,
    authentication: Authentication,
    route: Vec<RouteStep>,
    created_at: String,
    updated_at: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Proxy {
    id: String,
    name: String,
    protocol: String,
    host: String,
    port: u16,
    authentication: Authentication,
    created_at: String,
    updated_at: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    schema_version: u32,
    revision: u64,
    tags: Vec<Tag>,
    servers: Vec<Server>,
    proxies: Vec<Proxy>,
}
impl Default for Catalog {
    fn default() -> Self {
        Self {
            schema_version: 2,
            revision: 0,
            tags: vec![],
            servers: vec![],
            proxies: vec![],
        }
    }
}

pub(crate) struct ServerStore {
    path: PathBuf,
    catalog: Catalog,
    sessions: HashMap<String, String>,
    pub error: Option<String>,
    load_error: Option<LoadError>,
    migration_pending: bool,
}
impl ServerStore {
    pub(crate) fn workspace_names(&self) -> HashMap<String, String> {
        self.catalog
            .servers
            .iter()
            .map(|s| (s.id.clone(), s.name.clone()))
            .collect()
    }
}
fn decode_catalog(bytes: &[u8]) -> Result<Catalog, LoadError> {
    let mut value: Value = serde_json::from_slice(bytes)
        .map_err(|_| LoadError::new("load.json", "服务器目录 JSON 格式不正确"))?;
    match value["schemaVersion"].as_u64() {
        Some(1) => {
            let object = value
                .as_object_mut()
                .ok_or(LoadError::new("load.json", "服务器目录 JSON 格式不正确"))?;
            let tags = object
                .remove("groups")
                .ok_or(LoadError::new("load.groupsMissing", "服务器目录缺少分组"))?;
            object.insert("tags".into(), tags);
            object.insert("schemaVersion".into(), json!(2));
            for server in object
                .get_mut("servers")
                .and_then(Value::as_array_mut)
                .ok_or(LoadError::new(
                    "load.serversMissing",
                    "服务器目录缺少服务器列表",
                ))?
            {
                let server = server
                    .as_object_mut()
                    .ok_or(LoadError::new("load.serverFormat", "服务器资料格式不正确"))?;
                let group = server.remove("groupId").unwrap_or(Value::Null);
                if !group.is_null() && !group.is_string() {
                    return Err(LoadError::new("load.groupFormat", "服务器分组格式不正确"));
                }
                server.insert(
                    "tagIds".into(),
                    if group.is_null() {
                        json!([])
                    } else {
                        json!([group])
                    },
                );
            }
        }
        Some(2) => (),
        _ => return Err(LoadError::new("load.version", "不支持该服务器目录版本")),
    }
    serde_json::from_value(value)
        .map_err(|_| LoadError::new("load.json", "服务器目录 JSON 格式不正确"))
}
fn read(path: &std::path::Path) -> Result<Catalog, LoadError> {
    let bytes =
        fs::read(path).map_err(|_| LoadError::new("load.read", "无法读取服务器目录文件"))?;
    let c = decode_catalog(&bytes)?;
    validate(&c)?;
    Ok(c)
}
impl ServerStore {
    pub fn open(root: PathBuf) -> Self {
        let path = root.join("servers.json");
        let result = if path.try_exists().unwrap_or(true) {
            read(&path)
        } else {
            Ok(Catalog::default())
        };
        let (catalog, load_error) = match result {
            Ok(c) => (c, None),
            Err(e) => (Catalog::default(), Some(e)),
        };
        let error = load_error
            .as_ref()
            .map(|e| Self::load_error_message(e, Language::ZhCn));
        let migration_pending = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|value| value["schemaVersion"] == 1);
        let store = Self {
            migration_pending,
            path,
            catalog,
            sessions: HashMap::new(),
            error,
            load_error,
        };
        if store.error.is_none() {
            managed_keys::cleanup(&root, &store.catalog);
        }
        store
    }
    pub(crate) fn error_message(&self, language: Language) -> Option<String> {
        self.load_error
            .as_ref()
            .map(|e| Self::load_error_message(e, language))
            .or_else(|| self.error.clone())
    }
    fn load_error_message(error: &LoadError, language: Language) -> String {
        text(
            language,
            "load.preserved",
            json!({"detail":error.message(language)}),
            "{detail}。原文件已保留，请从备份恢复或修复文件后重开应用。",
        )
    }
    fn view(&self, language: Language) -> Value {
        // Construct public views explicitly: disk authentication is never returned.
        json!({"schemaVersion":2,"revision":self.catalog.revision,"tags":self.catalog.tags,
            "servers":self.catalog.servers.iter().map(|s|json!({"id":s.id,"name":s.name,"tagIds":s.tag_ids,
                "protocol":s.protocol,"host":s.host,"port":s.port,"username":s.username,"route":s.route,
                "authentication":s.authentication.view(self.sessions.contains_key(&s.id)),"createdAt":s.created_at,"updatedAt":s.updated_at})).collect::<Vec<_>>(),
            "proxies":self.catalog.proxies.iter().map(|p|json!({"id":p.id,"name":p.name,"protocol":p.protocol,"host":p.host,"port":p.port,
                "authentication":p.authentication.view(self.sessions.contains_key(&p.id)),"createdAt":p.created_at,"updatedAt":p.updated_at})).collect::<Vec<_>>(),
            "error":self.error_message(language),"canRecover":read(&self.path.with_extension("json.bak")).is_ok()})
    }
    fn commit(
        &mut self,
        language: Language,
        mut c: Catalog,
        sessions: HashMap<String, String>,
    ) -> Result<(), String> {
        validate(&c).map_err(|e| e.message(language))?;
        c.revision = self.catalog.revision.checked_add(1).ok_or(text(
            language,
            "catalog.revisionOverflow",
            json!({}),
            "目录修订已超出范围",
        ))?;
        if self.path.exists() {
            let original: Value = serde_json::from_slice(&fs::read(&self.path).map_err(|e| {
                text(
                    language,
                    "catalog.readOriginal",
                    json!({"detail":e.to_string()}),
                    "无法读取原目录：{detail}",
                )
            })?)
            .map_err(|e| {
                text(
                    language,
                    "catalog.readOriginal",
                    json!({"detail":e.to_string()}),
                    "无法读取原目录：{detail}",
                )
            })?;
            let legacy = self.path.with_file_name("servers.v1.json.bak");
            if original["schemaVersion"] == 1 && !legacy.exists() {
                write_json(language, &legacy, &original)?;
            }
            write_json(
                language,
                &self.path.with_extension("json.bak"),
                &self.catalog,
            )?;
        }
        write_json(language, &self.path, &c)?;
        self.catalog = c;
        self.sessions = sessions;
        self.migration_pending = false;
        Ok(())
    }
}

fn write_json(
    language: Language,
    path: &std::path::Path,
    value: &impl Serialize,
) -> Result<(), String> {
    use std::io::Write;
    storage::atomic_write(path, |file| {
        serde_json::to_writer_pretty(&mut *file, value)?;
        file.write_all(b"\n")?;
        Ok(())
    })
    .map_err(|error| {
        let detail = match error.kind() {
            std::io::ErrorKind::PermissionDenied => text(
                language,
                "catalog.writeDenied",
                json!({}),
                "文件为只读或当前用户没有写入权限",
            ),
            std::io::ErrorKind::NotFound => text(
                language,
                "catalog.writeMissing",
                json!({}),
                "目标文件夹不存在",
            ),
            _ => error.to_string(),
        };
        text(
            language,
            "catalog.writeFailed",
            json!({"path":path.display().to_string(),"detail":detail}),
            "无法保存 {path}：{detail}",
        )
    })
}

fn endpoint_name(name: &str, h: &str, port: u16, default: u16) -> String {
    if !name.trim().is_empty() {
        return name.trim().into();
    }
    if port == default {
        h.into()
    } else if h.contains(':') {
        format!("[{h}]:{port}")
    } else {
        format!("{h}:{port}")
    }
}
fn timestamp(language: Language, millis: u64) -> Result<String, String> {
    let time = time::OffsetDateTime::from_unix_timestamp((millis / 1000) as i64).map_err(|e| {
        text(
            language,
            "catalog.timestamp",
            json!({"detail":e.to_string()}),
            "无法生成资料时间：{detail}",
        )
    })?;
    time.format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| {
            text(
                language,
                "catalog.timestamp",
                json!({"detail":e.to_string()}),
                "无法生成资料时间：{detail}",
            )
        })
}

impl AppCore {
    pub fn server_catalog(&self) -> Value {
        self.servers.lock().unwrap().view(self.locale().language)
    }
    pub fn recover_catalog(&self) -> Result<Value, String> {
        let language = self.locale().language;
        let _operation = self.mutations.lock().unwrap();
        if self.is_closing() {
            return Err(text(language, "catalog.closing", json!({}), "应用正在关闭"));
        }
        let mut store = self.servers.lock().unwrap();
        if self
            .connections
            .views()
            .iter()
            .any(|v| matches!(v.state.as_str(), "connected" | "connecting"))
            || self
                .ui_state()
                .lifecycle
                .operations
                .values()
                .any(|op| op.configuration_apply.is_some() && !op.phase.terminal())
        {
            return Err("连接仍在使用，请先关闭工作区后恢复目录".into());
        }
        if store.error.is_none() {
            return Err(text(
                language,
                "catalog.noRecovery",
                json!({}),
                "当前目录无需恢复",
            ));
        }
        let mut backup =
            read(&store.path.with_extension("json.bak")).map_err(|e| e.message(language))?;
        let preserved = store
            .path
            .with_file_name(format!("servers.corrupt-{}.json", self.next_id()));
        fs::copy(&store.path, preserved).map_err(|e| {
            text(
                language,
                "catalog.preserveCorrupt",
                json!({"detail":e.to_string()}),
                "无法保留损坏文件：{detail}",
            )
        })?;
        backup.revision = backup.revision.checked_add(1).ok_or(text(
            language,
            "catalog.revisionOverflow",
            json!({}),
            "目录修订已超出范围",
        ))?;
        write_json(language, &store.path, &backup)?;
        store.catalog = backup;
        store.sessions.clear();
        store.error = None;
        store.load_error = None;
        let view = store.view(language);
        drop(store);
        drop(_operation);
        self.application_changed();
        self.event("server-catalog-changed", Value::Null);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::{timestamp, Language};

    #[test]
    fn catalog_timestamps_keep_utc_second_precision() {
        for (millis, expected) in [
            (0, "1970-01-01T00:00:00Z"),
            (999, "1970-01-01T00:00:00Z"),
            (951_782_400_000, "2000-02-29T00:00:00Z"),
            (1_709_164_800_123, "2024-02-29T00:00:00Z"),
            (2_147_483_648_000, "2038-01-19T03:14:08Z"),
            (4_107_542_400_000, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(timestamp(Language::ZhCn, millis).unwrap(), expected);
        }
        assert!(timestamp(Language::ZhCn, u64::MAX).is_err());
    }
}

fn effective_secret(
    sessions: &HashMap<String, String>,
    id: &str,
    auth: &Authentication,
) -> Option<String> {
    sessions.get(id).cloned().or_else(|| auth.secret().cloned())
}

impl AppCore {
    pub(crate) fn publish_catalog_changed(&self) {
        self.workspace_changed();
        self.event("server-catalog-changed", Value::Null);
    }
    fn catalog_committed(&self, store: &ServerStore) {
        self.connections.cancel_stale(store);
        self.workspace_state().rename(&store.workspace_names());
    }
}
