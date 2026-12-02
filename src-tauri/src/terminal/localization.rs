use crate::AppCore;
use serde_json::Value;
use sodeck_plugin_protocol::localization::Language;
use std::sync::{OnceLock, Weak};

#[derive(Clone, Default)]
pub(crate) struct Localizer(pub Weak<AppCore>);
impl Localizer {
    pub(crate) fn language(&self) -> Language {
        self.0
            .upgrade()
            .map(|core| core.locale().language)
            .unwrap_or(Language::En)
    }
    pub(crate) fn text(&self, key: &str, args: &Value, fallback: &str) -> String {
        text(self.language(), key, args, fallback)
    }
    pub(crate) fn failure(&self, code: &str, key: &str, fallback: &str) -> String {
        format!(
            "{code}:{}",
            self.text(key, &serde_json::json!({}), fallback)
        )
    }
}
pub(crate) fn text(language: Language, key: &str, args: &Value, fallback: &str) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| serde_json::json!({
        "zh-CN":serde_json::from_str::<Value>(include_str!("locales/zh-CN.json")).expect("Chinese execution catalog"),
        "en":serde_json::from_str::<Value>(include_str!("locales/en.json")).expect("English execution catalog"),
    }));
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, args, fallback)
}
