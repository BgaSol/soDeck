use serde_json::Value;
use sodeck_plugin_protocol::localization::Language;

pub(super) fn text(language: Language, key: &str, fallback: &str) -> String {
    static CATALOGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let catalogs=CATALOGS.get_or_init(||serde_json::json!({
        "zh-CN":serde_json::from_str::<Value>(include_str!("../locales/zh-CN.json")).expect("Chinese client messages"),
        "en":serde_json::from_str::<Value>(include_str!("../locales/en.json")).expect("English client messages")
    }));
    sodeck_plugin_protocol::localization::translate(
        catalogs,
        language,
        key,
        &serde_json::json!({}),
        fallback,
    )
}
