use crate::localization::{text, Language, SourceText};
use crate::model::*;
use serde::{de::DeserializeOwned, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, File, OpenOptions},
    io::{BufReader, Write},
    path::{Path, PathBuf},
};

const LOG_BYTES: u64 = 10 * 1024 * 1024;
const LOG_FILES: usize = 5;
const MESSAGE_LIMIT: usize = 1000;

#[cfg(test)]
mod log_tests;

pub struct Store {
    language: Language,
    error_sources: [Option<SourceText>; 4],
    pub root: PathBuf,
    pub plugins: Vec<PluginRecord>,
    pub messages: Vec<Message>,
    pub preferences: Preferences,
    pub errors: [Option<String>; 4],
    pub recent: VecDeque<LogRecord>,
    _lease: crate::app_data::Lease,
    blocked: [bool; 3],
}

fn read_json<T: DeserializeOwned + Default>(path: &Path) -> (T, Option<SourceText>) {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => (value, None),
            Err(error) => (
                T::default(),
                Some(SourceText::new(
                    "storage.invalidConfig",
                    serde_json::json!({"path":path.display().to_string(),"error":error.to_string()}),
                    "配置无法读取，原文件已保留：{path}：{error}",
                )),
            ),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (T::default(), None),
        Err(error) => (
            T::default(),
            Some(SourceText::new(
                "storage.readFailed",
                serde_json::json!({"path":path.display().to_string(),"error":error.to_string()}),
                "无法读取 {path}：{error}",
            )),
        ),
    }
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    write_json_localized(
        crate::localization::detected("system").language,
        path,
        value,
    )
}
pub(crate) fn write_json_localized(
    language: Language,
    path: &Path,
    value: &impl Serialize,
) -> Result<(), String> {
    write_json_source(path, value).map_err(|source| source.render(language))
}
pub(crate) fn write_json_source(path: &Path, value: &impl Serialize) -> Result<(), SourceText> {
    let result = atomic_write(path, |file| {
        serde_json::to_writer_pretty(&mut *file, value)?;
        file.write_all(b"\n")?;
        Ok(())
    });
    result.map_err(|error| {
        SourceText::new(
            "storage.writeFailed",
            serde_json::json!({"path":path.display().to_string(),"error":error.to_string()}),
            "无法保存 {path}：{error}",
        )
    })
}

pub(crate) fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Target has no parent directory"))?;
    // tempfile calls Win32 directly when persisting; preserve extended long-path semantics.
    let parent = fs::canonicalize(parent)?;
    let target = parent.join(
        path.file_name()
            .ok_or_else(|| std::io::Error::other("Target has no file name"))?,
    );
    let mut temporary = tempfile::NamedTempFile::new_in(&parent)?;
    match fs::metadata(path) {
        Ok(metadata) => {
            #[cfg(unix)]
            temporary
                .as_file()
                .set_permissions(metadata.permissions())?;
            #[cfg(windows)]
            if metadata.permissions().readonly() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "Target is a read-only file",
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    write(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    temporary.persist(target).map_err(|e| e.error)?;
    Ok(())
}

impl Store {
    pub(crate) fn set_ui_language(&mut self, language: Language) {
        self.language = language;
    }
    pub(crate) fn error_messages(&self, language: Language) -> Vec<String> {
        (0..4)
            .filter_map(|index| {
                self.error_sources[index]
                    .as_ref()
                    .map(|source| source.render(language))
                    .or_else(|| self.errors[index].clone())
            })
            .collect()
    }
    fn error_message(&self, index: usize) -> String {
        self.error_sources[index]
            .as_ref()
            .map(|source| source.render(self.language))
            .or_else(|| self.errors[index].clone())
            .unwrap_or_default()
    }
    fn set_error(&mut self, index: usize, source: Option<SourceText>) {
        self.errors[index] = source.as_ref().map(|source| source.render(self.language));
        self.error_sources[index] = source;
    }
    pub fn set_language(&mut self, language: &str) -> Result<(), String> {
        if crate::localization::Preference::parse(language).is_none() {
            return Err("Unsupported language preference".into());
        }
        if self.blocked[2] {
            return Err(self.error_message(2));
        }
        if self.preferences.language == language {
            return Ok(());
        }
        let mut preferences = self.preferences.clone();
        preferences.language = language.into();
        self.save(2, "preferences.json", &preferences)?;
        self.preferences = preferences;
        Ok(())
    }
    #[cfg(test)]
    pub fn open(root: PathBuf) -> Result<Self, String> {
        let lease = crate::app_data::Lease::acquire(&root)
            .map_err(|e| format!("无法取得应用数据锁：{e}"))?;
        Self::open_locked(lease)
    }

    pub fn open_locked(lease: crate::app_data::Lease) -> Result<Self, String> {
        let root = lease.root.clone();
        let (plugins, plugin_error) = read_json(&root.join("plugins.json"));
        let (messages, message_error) = read_json(&root.join("messages.json"));
        let (preferences, preference_error): (Preferences, _) =
            read_json(&root.join("preferences.json"));
        let language = crate::localization::detected(&preferences.language).language;
        let blocked = [
            plugin_error.is_some(),
            message_error.is_some(),
            preference_error.is_some(),
        ];
        let mut store = Self {
            language,
            error_sources: [
                plugin_error.clone(),
                message_error.clone(),
                preference_error.clone(),
                None,
            ],
            root,
            plugins,
            messages,
            preferences,
            errors: [
                plugin_error.map(|source| source.render(language)),
                message_error.map(|source| source.render(language)),
                preference_error.map(|source| source.render(language)),
                None,
            ],
            recent: VecDeque::new(),
            _lease: lease,
            blocked,
        };
        if let Err(error) = fs::create_dir_all(store.root.join("logs")) {
            store.set_error(
                3,
                Some(SourceText::new(
                    "storage.logDirectory",
                    serde_json::json!({"error":error.to_string()}),
                    "无法创建日志目录：{error}",
                )),
            );
        }
        // Retire the two former demonstration packages before startup/update selection.
        // As with removing a plugin record, leave external programs and user data alone.
        let mut plugins = store.plugins.clone();
        plugins.retain(|p| !matches!(p.manifest.id.as_str(), "sodeck.hello" | "sodeck.ui-example"));
        if plugins.len() != store.plugins.len() {
            store.save(0, "plugins.json", &plugins)?;
            store.plugins = plugins;
        }
        store.recent = query_logs(&store.root, &[], &LogFilter::default(), 5000).into();
        Ok(store)
    }

    pub fn register(&mut self, record: PluginRecord) -> Result<(), String> {
        if self.blocked[0] {
            return Err(self.error_message(0));
        }
        let mut records = self.plugins.clone();
        records.retain(|item| item.manifest.id != record.manifest.id);
        records.push(record);
        self.save(0, "plugins.json", &records)?;
        self.plugins = records;
        Ok(())
    }

    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        if self.blocked[0] {
            return Err(self.error_message(0));
        }
        let records: Vec<_> = self
            .plugins
            .iter()
            .filter(|r| r.manifest.id != id)
            .cloned()
            .collect();
        self.save(0, "plugins.json", &records)?;
        self.plugins = records;
        Ok(())
    }

    pub fn set_theme(&mut self, theme: &str) -> Result<(), String> {
        let themes: serde_json::Value =
            serde_json::from_str(include_str!("../../packages/ui/themes.json"))
                .expect("built-in theme registry");
        if theme != "system"
            && !themes
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"].as_str() == Some(theme))
        {
            return Err(text(
                self.language,
                "storage.unknownTheme",
                &serde_json::json!({}),
                "未知的主题设置",
            ));
        }
        if self.blocked[2] {
            return Err(self.error_message(2));
        }
        let mut preferences = self.preferences.clone();
        preferences.theme = theme.into();
        self.save(2, "preferences.json", &preferences)?;
        self.preferences = preferences;
        Ok(())
    }

    pub fn set_weather_ambience_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if self.blocked[2] {
            return Err(self.error_message(2));
        }
        let mut preferences = self.preferences.clone();
        preferences.weather_ambience_enabled = enabled;
        self.save(2, "preferences.json", &preferences)?;
        self.preferences = preferences;
        Ok(())
    }

    pub fn set_automatic_updates(&mut self, enabled: bool) -> Result<(), String> {
        if self.blocked[2] {
            return Err(self.error_message(2));
        }
        let mut preferences = self.preferences.clone();
        preferences.automatic_updates = enabled;
        self.save(2, "preferences.json", &preferences)?;
        self.preferences = preferences;
        Ok(())
    }

    pub fn set_desktop_preferences(
        &mut self,
        behavior: Option<CloseBehavior>,
        explained: bool,
    ) -> Result<(), String> {
        if self.blocked[2] {
            return Err(self.error_message(2));
        }
        let mut preferences = self.preferences.clone();
        if let Some(behavior) = behavior {
            preferences.close_behavior = behavior;
        }
        preferences.background_close_explained |= explained;
        self.save(2, "preferences.json", &preferences)?;
        self.preferences = preferences;
        Ok(())
    }

    pub fn set_update_network(
        &mut self,
        expected_revision: u64,
        input: crate::update_network::Preferences,
    ) -> Result<crate::update_network::Preferences, String> {
        if self.blocked[2] {
            return Err(self.error_message(2));
        }
        if self.preferences.update_network.revision != expected_revision {
            return Err(text(
                self.language,
                "storage.networkConflict",
                &serde_json::json!({}),
                "网络设置已在另一窗口修改，请重新读取后再保存。当前输入仍保留。",
            ));
        }
        let mut input = input.validated_localized(self.language)?;
        input.revision = expected_revision.checked_add(1).ok_or_else(|| {
            text(
                self.language,
                "storage.networkRevision",
                &serde_json::json!({}),
                "网络设置修订号无效",
            )
        })?;
        let mut preferences = self.preferences.clone();
        preferences.update_network = input.clone();
        self.save(2, "preferences.json", &preferences)?;
        self.preferences = preferences;
        Ok(input)
    }

    pub fn append_log(&mut self, mut record: LogRecord) {
        if record.message.len() > 6000 {
            let mut end = 6000;
            while !record.message.is_char_boundary(end) {
                end -= 1;
            }
            record.message.truncate(end);
            record.message.push_str(&text(
                self.language,
                "storage.truncated",
                &serde_json::json!({}),
                "…[已截断]",
            ));
        }
        if serde_json::to_vec(&record).is_ok_and(|v| v.len() > 8192) {
            record.fields = None;
        }
        while serde_json::to_vec(&record).is_ok_and(|v| v.len() > 8192) {
            let mut end = record.message.len() / 2;
            while !record.message.is_char_boundary(end) {
                end -= 1;
            }
            record.message.truncate(end);
            record.message.push_str(&text(
                self.language,
                "storage.truncated",
                &serde_json::json!({}),
                "…[已截断]",
            ));
        }
        if let Err(error) = self.write_log(&record) {
            self.set_error(
                3,
                Some(SourceText::new(
                    "storage.logFailed",
                    serde_json::json!({"error":error.to_string()}),
                    "日志保存失败，近期记录暂存于内存：{error}",
                )),
            );
        } else {
            self.set_error(3, None);
        }
        self.recent.push_back(record);
        while self.recent.len() > 5000 {
            self.recent.pop_front();
        }
    }

    fn write_log(&self, record: &LogRecord) -> std::io::Result<()> {
        let directory = self.root.join("logs");
        fs::create_dir_all(&directory)?;
        let path = directory.join("current.jsonl");
        let mut encoded = serde_json::to_vec(record)?;
        encoded.push(b'\n');
        if fs::metadata(&path).is_ok_and(|m| m.len() + encoded.len() as u64 > LOG_BYTES) {
            let last = directory.join(format!("{}.jsonl", LOG_FILES - 1));
            if last.exists() {
                fs::remove_file(last)?;
            }
            for index in (1..LOG_FILES - 1).rev() {
                let old = directory.join(format!("{index}.jsonl"));
                if old.exists() {
                    fs::rename(old, directory.join(format!("{}.jsonl", index + 1)))?;
                }
            }
            fs::rename(&path, directory.join("1.jsonl"))?;
        }
        let mut file = OpenOptions::new().append(true).create(true).open(path)?;
        file.write_all(&encoded)
    }

    pub fn publish(&mut self, message: Message) -> Result<(Message, bool), String> {
        if self.blocked[1] {
            return Err(self.error_message(1));
        }
        let mut messages = self.messages.clone();
        let duplicate = message
            .dedupe_key
            .as_ref()
            .filter(|key| !key.is_empty())
            .and_then(|key| {
                messages.iter().position(|old| {
                    old.source == message.source
                        && old.plugin_id == message.plugin_id
                        && old.dedupe_key.as_ref() == Some(key)
                        && message.received_at.saturating_sub(old.received_at) <= 300_000
                })
            });
        let mut saved = message;
        if let Some(index) = duplicate {
            let old = messages.remove(index);
            saved.id = old.id;
            saved.count = old.count.saturating_add(1);
        }
        messages.push(saved.clone());
        if messages.len() > MESSAGE_LIMIT {
            messages.drain(..messages.len() - MESSAGE_LIMIT);
        }
        self.save(1, "messages.json", &messages)?;
        self.messages = messages;
        Ok((saved, duplicate.is_none()))
    }

    pub fn mark_read(&mut self, id: Option<&str>) -> Result<(), String> {
        if self.blocked[1] {
            return Err(self.error_message(1));
        }
        let mut messages = self.messages.clone();
        for message in &mut messages {
            if id.is_none_or(|id| message.id == id) {
                message.read = true;
            }
        }
        self.save(1, "messages.json", &messages)?;
        self.messages = messages;
        Ok(())
    }

    fn save(&mut self, index: usize, file: &str, value: &impl Serialize) -> Result<(), String> {
        let result = write_json_source(&self.root.join(file), value);
        self.set_error(index, result.as_ref().err().cloned());
        result.map_err(|source| source.render(self.language))
    }
}

pub fn query_logs(
    root: &Path,
    fallback: &[LogRecord],
    filter: &LogFilter,
    limit: usize,
) -> Vec<LogRecord> {
    let mut found = VecDeque::new();
    let mut seen = HashSet::new();
    let mut paths: Vec<_> = (1..LOG_FILES)
        .rev()
        .map(|i| root.join(format!("logs/{i}.jsonl")))
        .collect();
    paths.push(root.join("logs/current.jsonl"));
    for path in paths {
        let Ok(file) = File::open(path) else { continue };
        let mut reader = BufReader::new(file);
        loop {
            let Ok(Some(bytes)) = crate::plugins::read_frame(&mut reader, 16 * 1024) else {
                break;
            };
            let Ok(record) = serde_json::from_slice::<LogRecord>(&bytes) else {
                continue;
            };
            if filter.matches(&record) {
                seen.insert(record.id.clone());
                found.push_back(record);
                while found.len() > limit {
                    found.pop_front();
                }
            }
        }
    }
    for record in fallback {
        if !seen.contains(&record.id) && filter.matches(record) {
            found.push_back(record.clone());
        }
    }
    let mut result: Vec<_> = found.into();
    result.sort_by_key(|r| r.received_at);
    if result.len() > limit {
        result.drain(..result.len() - limit);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_writes_preserve_original_and_clean_failed_staging() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("config.json");
        fs::write(&target, b"original").unwrap();
        assert!(atomic_write(&target, |file| {
            file.write_all(b"partial")?;
            Err(std::io::Error::other("injected short write"))
        })
        .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        write_json(&target, &serde_json::json!({"ok":true})).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"{\n  \"ok\": true\n}\n");
        let blocked = directory.path().join("directory");
        fs::create_dir(&blocked).unwrap();
        assert!(atomic_write(&blocked, |f| f.write_all(b"new")).is_err());
        assert!(blocked.is_dir());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_writes_preserve_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("config");
        fs::write(&target, b"old").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        atomic_write(&target, |f| f.write_all(b"new")).unwrap();
        assert_eq!(
            fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_destination_is_not_truncated_or_removed() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("locked.json");
        fs::write(&target, b"original").unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        assert!(write_json(&target, &serde_json::json!({"new":true})).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        drop(lock);
    }

    #[test]
    fn log_query_stops_only_the_oversized_file_and_skips_short_invalid_json() {
        let root =
            std::env::temp_dir().join(format!("sodeck-log-query-test-{}", std::process::id()));
        fs::create_dir_all(root.join("logs")).unwrap();
        let record = |id: &str, received_at| LogRecord {
            id: id.into(),
            received_at,
            source: "core".into(),
            plugin_id: None,
            instance_id: None,
            level: "info".into(),
            message: id.into(),
            fields: None,
        };
        let before = record("before", 1);
        let after = record("after", 2);
        let current = record("current", 3);
        let fallback = record("fallback", 4);
        let mut rotated = serde_json::to_vec(&before).unwrap();
        rotated.push(b'\n');
        rotated.extend(vec![b'x'; 16 * 1024]);
        rotated.push(b'\n');
        rotated.extend(serde_json::to_vec(&after).unwrap());
        rotated.push(b'\n');
        fs::write(root.join("logs/1.jsonl"), rotated).unwrap();
        let mut active = b"invalid json\n".to_vec();
        active.extend(serde_json::to_vec(&current).unwrap());
        active.push(b'\n');
        fs::write(root.join("logs/current.jsonl"), active).unwrap();

        let found = query_logs(&root, &[before, fallback], &LogFilter::default(), 10);
        assert_eq!(
            found
                .iter()
                .map(|record| record.id.as_str())
                .collect::<Vec<_>>(),
            ["before", "current", "fallback"]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn logs_bound_escaped_messages_and_rotate_files() {
        let root = std::env::temp_dir().join(format!("sodeck-log-test-{}", std::process::id()));
        let mut store = Store::open(root.clone()).unwrap();
        let record = LogRecord {
            id: "escaped".into(),
            received_at: 1,
            source: "core".into(),
            plugin_id: None,
            instance_id: None,
            level: "info".into(),
            message: "\0".repeat(6000),
            fields: None,
        };
        store.append_log(record);
        assert!(fs::metadata(root.join("logs/current.jsonl")).unwrap().len() <= 8193);
        for index in 0..6 {
            let file = OpenOptions::new()
                .write(true)
                .open(root.join("logs/current.jsonl"))
                .unwrap();
            file.set_len(LOG_BYTES).unwrap();
            drop(file);
            let mut record = store.recent[0].clone();
            record.id = index.to_string();
            record.message = "next".into();
            store.append_log(record);
        }
        assert_eq!(fs::read_dir(root.join("logs")).unwrap().count(), 5);
        assert!(store.errors[3].is_none());
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_save_reports_error_and_can_recover() {
        let root = std::env::temp_dir().join(format!("sodeck-save-test-{}", std::process::id()));
        let mut store = Store::open(root.clone()).unwrap();
        fs::create_dir(root.join("preferences.json")).unwrap();
        assert!(store.set_theme("dark").is_err());
        assert!(store.errors[2].is_some());
        assert_eq!(store.preferences.theme, "system");
        assert!(store.set_weather_ambience_enabled(true).is_err());
        assert!(!store.preferences.weather_ambience_enabled);
        assert!(store
            .set_desktop_preferences(Some(CloseBehavior::Exit), true)
            .is_err());
        assert_eq!(store.preferences.close_behavior, CloseBehavior::Background);
        assert!(!store.preferences.background_close_explained);
        fs::remove_dir(root.join("preferences.json")).unwrap();
        store.set_theme("dark").unwrap();
        store.set_weather_ambience_enabled(true).unwrap();
        store
            .set_desktop_preferences(Some(CloseBehavior::Exit), false)
            .unwrap();
        store.set_desktop_preferences(None, true).unwrap();
        assert_eq!(store.preferences.theme, "dark");
        assert_eq!(store.preferences.close_behavior, CloseBehavior::Exit);
        assert!(store.preferences.background_close_explained);
        assert!(store.errors[2].is_none());
        assert!(
            Store::open(root.clone()).is_err(),
            "second writer must not open the same data"
        );
        drop(store);
        let reopened = Store::open(root.clone()).unwrap();
        assert!(reopened.preferences.weather_ambience_enabled);
        assert_eq!(reopened.preferences.close_behavior, CloseBehavior::Exit);
        assert!(reopened.preferences.background_close_explained);
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }
}
