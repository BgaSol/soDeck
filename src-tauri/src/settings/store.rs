use super::declaration::Page;
use crate::localization::{text, Language, SourceText};
use crate::storage::write_json_source;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
};

const FILE_BYTES: usize = 4 * 1024 * 1024;
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Document {
    pub pages: BTreeMap<String, StoredPage>,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPage {
    pub token: String,
    pub revision: u64,
    pub structure: Value,
    pub values: Map<String, Value>,
    pub history: Vec<History>,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct History {
    pub structure: Value,
    pub values: Map<String, Value>,
}
#[derive(Clone)]
pub struct Receipt {
    pub key: String,
    pub request: String,
    pub body: Value,
    pub result: Value,
}
pub struct SettingsStore {
    language: Language,
    startup_error: Option<(bool, SourceText)>,
    error_source: Option<SourceText>,
    path: PathBuf,
    pub document: Document,
    pub error: Option<String>,
    corrupt: bool,
    blocked: bool,
    pub receipts: VecDeque<Receipt>,
    pub applications: BTreeMap<String, Value>,
}
fn raw(error: impl ToString) -> SourceText {
    SourceText::new(
        "raw.detail",
        serde_json::json!({"error":error.to_string()}),
        "{error}",
    )
}
fn read(path: &Path) -> Result<Document, SourceText> {
    let bytes = fs::read(path).map_err(raw)?;
    if bytes.len() > FILE_BYTES {
        return Err(SourceText::new(
            "settings.store.fileLimit",
            serde_json::json!({}),
            "组件设置文件超过 4 MiB",
        ));
    }
    serde_json::from_slice(&bytes).map_err(raw)
}
impl SettingsStore {
    pub(crate) fn set_ui_language(&mut self, language: Language) {
        self.language = language;
    }
    pub(crate) fn error_message(&self, language: Language) -> Option<String> {
        if let Some(source) = &self.error_source {
            return Some(source.render(language));
        }
        if let Some((recovered, cause)) = &self.startup_error {
            return Some(text(
                language,
                if *recovered {
                    "settings.store.recovered"
                } else {
                    "settings.store.unreadable"
                },
                &serde_json::json!({"error":cause.render(language)}),
                if *recovered {
                    "组件设置已从备份恢复，损坏原文件保留：{error}"
                } else {
                    "组件设置无法读取，原文件已保留：{error}"
                },
            ));
        }
        self.error.clone()
    }
    pub fn open_localized(root: &Path, language: Language) -> Self {
        let path = root.join("component-settings.json");
        let mut s = Self {
            language,
            startup_error: None,
            error_source: None,
            path,
            document: Document::default(),
            error: None,
            corrupt: false,
            blocked: false,
            receipts: VecDeque::new(),
            applications: BTreeMap::new(),
        };
        match read(&s.path) {
            Ok(doc) => s.document = doc,
            Err(_) if !s.path.exists() => {}
            Err(e) => {
                s.corrupt = true;
                s.startup_error = Some((false, e.clone()));
                s.error = s.error_message(language);
                match read(&s.path.with_extension("json.bak")) {
                    Ok(doc) => {
                        s.document = doc;
                        s.startup_error = Some((true, e));
                        s.error = s.error_message(language);
                    }
                    Err(_) => s.blocked = true,
                }
            }
        }
        s
    }
    pub fn commit(&mut self, doc: Document) -> Result<(), String> {
        if self.blocked {
            return Err(self.error_message(self.language).unwrap_or_else(|| {
                text(
                    self.language,
                    "settings.store.readonly",
                    &serde_json::json!({}),
                    "组件设置处于只读状态",
                )
            }));
        }
        let result: Result<(), SourceText> = (|| {
            if serde_json::to_vec_pretty(&doc).map_err(raw)?.len() + 1 > FILE_BYTES {
                return Err(SourceText::new(
                    "settings.store.commitLimit",
                    serde_json::json!({}),
                    "组件设置文件超过 4 MiB，原设置已保留",
                ));
            }
            if self.corrupt {
                let copy = self
                    .path
                    .with_extension(format!("json.corrupt-{}", crate::core::now()));
                fs::copy(&self.path, &copy).map_err(|error| {
                    SourceText::new(
                        "settings.store.preserveFailed",
                        serde_json::json!({"error":error.to_string()}),
                        "无法保留损坏设置文件：{error}",
                    )
                })?;
            }
            let backup = self.path.with_extension("json.bak");
            // Serialize the previous known-good memory snapshot, never the corrupt file.
            write_json_source(&backup, &self.document)?;
            write_json_source(&self.path, &doc)?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.document = doc;
                self.error = None;
                self.error_source = None;
                self.startup_error = None;
                self.corrupt = false;
                Ok(())
            }
            Err(e) => {
                self.error_source = Some(e.clone());
                let message = e.render(self.language);
                self.error = Some(message.clone());
                Err(message)
            }
        }
    }
    pub fn reconcile(&mut self, key: &str, page: &Page, token: &str) -> Result<StoredPage, String> {
        let mut saved = self.document.pages.get(key).cloned().unwrap_or_default();
        if saved.token == token {
            return Ok(saved);
        }
        let structure = page.structure();
        if !saved.token.is_empty() && saved.structure != structure {
            let old = History {
                structure: saved.structure.clone(),
                values: saved.values.clone(),
            };
            saved.history.retain(|h| h.structure != old.structure);
            saved.history.insert(0, old);
            let mut values = Map::new();
            for field in page.fields() {
                let candidate = if saved.structure[&field.key] == structure[&field.key] {
                    saved.values.get(&field.key)
                } else {
                    saved
                        .history
                        .iter()
                        .find(|h| h.structure[&field.key] == structure[&field.key])
                        .and_then(|h| h.values.get(&field.key))
                };
                if let Some(value) = candidate {
                    values.insert(field.key.clone(), value.clone());
                }
            }
            saved.values = values;
            saved.history.truncate(2);
        }
        saved.token = token.into();
        saved.structure = structure;
        saved.revision = saved.revision.checked_add(1).ok_or_else(|| {
            text(
                self.language,
                "settings.store.revisionLimit",
                &serde_json::json!({}),
                "设置修订已耗尽",
            )
        })?;
        let mut doc = self.document.clone();
        doc.pages.insert(key.into(), saved.clone());
        self.commit(doc)?;
        Ok(saved)
    }
    pub fn remember(&mut self, receipt: Receipt) {
        self.receipts.push_back(receipt);
        while self.receipts.len() > 128 {
            self.receipts.pop_front();
        }
    }
}
