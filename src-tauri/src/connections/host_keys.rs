use super::Error;
use crate::storage;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Key {
    pub algorithm: String,
    pub public_key: String,
    pub fingerprint: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    schema_version: u32,
    hosts: BTreeMap<String, Key>,
}
pub(super) struct HostKeys {
    path: PathBuf,
    state: Option<Mutex<File>>,
}

/// The same scope, candidate and prior record must survive the user wait, without the lock.
pub(super) struct PendingKey<'a> {
    store: &'a HostKeys,
    scope: &'a str,
    pub key: Key,
    pub previous: Option<Key>,
}

impl HostKeys {
    pub fn open(root: &std::path::Path) -> Self {
        let path = root.join("ssh-hosts.json");
        let state = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<File>(&bytes)
                .ok()
                .filter(|f| f.schema_version == 1),
            Err(error) if error.kind() == ErrorKind::NotFound => Some(File {
                schema_version: 1,
                ..File::default()
            }),
            Err(_) => None,
        };
        Self {
            path,
            state: state.map(Mutex::new),
        }
    }
    fn records(&self) -> Result<MutexGuard<'_, File>, Error> {
        let state = self.state.as_ref().ok_or_else(|| {
            Error::source(
                "hostStorage",
                "hostStorageUnavailable",
                serde_json::json!({}),
                "无法读取 SSH 主机信任记录，已保留原文件。请检查或恢复应用数据目录中的 ssh-hosts.json，然后重启 SoDeck。",
            )
        })?;
        Ok(state.lock().unwrap())
    }
    pub fn check<'a>(&'a self, scope: &'a str, key: Key) -> Result<Option<PendingKey<'a>>, Error> {
        let records = self.records()?;
        let previous = records.hosts.get(scope);
        if previous.is_some_and(|current| current.public_key == key.public_key) {
            return Ok(None);
        }
        Ok(Some(PendingKey {
            store: self,
            scope,
            key,
            previous: previous.cloned(),
        }))
    }
}

impl PendingKey<'_> {
    pub fn confirm(self) -> Result<(), Error> {
        let Self {
            store,
            scope,
            key,
            previous,
        } = self;
        let mut records = store.records()?;
        let current = records.hosts.get(scope).map(|k| &k.public_key);
        if current == Some(&key.public_key) {
            return Ok(());
        }
        // A parallel confirmation cannot silently overwrite another user's decision.
        if current != previous.as_ref().map(|k| &k.public_key) {
            return Err(Error::source(
                "hostChanged",
                "hostChanged",
                serde_json::json!({}),
                "SSH 主机信任记录已变更，请重新连接核对指纹。",
            ));
        }
        let mut hosts = records.hosts.clone();
        hosts.insert(scope.into(), key);
        let next = File {
            schema_version: 1,
            hosts,
        };
        storage::write_json(&store.path, &next).map_err(|_| {
            Error::source(
                "hostStorage",
                "hostStorage",
                serde_json::json!({}),
                "无法保存 SSH 主机信任记录。请确认应用数据目录可写后重试。",
            )
        })?;
        *records = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(value: &str) -> Key {
        Key {
            algorithm: "ssh-ed25519".into(),
            public_key: format!("ssh-ed25519 {value}"),
            fingerprint: format!("SHA256:{value}"),
        }
    }

    #[test]
    fn concurrent_host_confirmations_preserve_the_winner_without_a_disconnect() {
        let root = tempfile::tempdir().unwrap();
        let keys = HostKeys::open(root.path());
        let ask = |value| keys.check("hop", key(value)).unwrap().unwrap();
        ask("a").confirm().unwrap();
        let (first, duplicate, stale) = (ask("b"), ask("b"), ask("c"));
        first.confirm().unwrap();
        duplicate.confirm().unwrap();
        let conflict = stale.confirm().unwrap_err();
        assert_eq!(conflict.code, "hostChanged");
        assert!(conflict.transport_failure.is_none());
        let reopened = HostKeys::open(root.path());
        for store in [&keys, &reopened] {
            assert!(store.check("hop", key("b")).unwrap().is_none());
            let mut other = key("b");
            other.public_key = key("c").public_key;
            assert!(
                store.check("hop", other).unwrap().is_some(),
                "compare the full key"
            );
        }
    }

    #[test]
    fn unreadable_or_incompatible_host_records_are_never_treated_as_empty() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("ssh-hosts.json");
        for content in ["{", r#"{"schemaVersion":2,"hosts":{}}"#] {
            fs::write(&path, content).unwrap();
            let keys = HostKeys::open(root.path());
            let error = keys.check("hop", key("a")).err().unwrap();
            assert_eq!(error.code, "hostStorage");
            assert!(error.message.contains("重启"));
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
        }
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(HostKeys::open(root.path()).check("hop", key("a")).is_err());
        assert!(path.is_dir());
    }
}
