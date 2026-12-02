use crate::localization::Language;
use serde_json::Value;
use std::sync::OnceLock;

pub(super) fn text(language: Language, key: &str, args: &Value, fallback: &str) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| serde_json::json!({
        "zh-CN":serde_json::from_str::<Value>(include_str!("locales/zh-CN.json")).expect("file service Chinese catalog"),
        "en":serde_json::from_str::<Value>(include_str!("locales/en.json")).expect("file service English catalog"),
    }));
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, args, fallback)
}
