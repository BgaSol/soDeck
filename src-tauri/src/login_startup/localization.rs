use crate::localization::Language;
use serde_json::Value;

pub(super) fn text(language: Language, key: &str, args: Value, fallback: &str) -> String {
    static CATALOGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let catalogs=CATALOGS.get_or_init(||serde_json::json!({"zh-CN":serde_json::from_str::<Value>(include_str!("locales/zh-CN.json")).expect("Chinese login messages"),"en":serde_json::from_str::<Value>(include_str!("locales/en.json")).expect("English login messages")}));
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, &args, fallback)
}
