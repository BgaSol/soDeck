use serde_json::{json, Value};
use sodeck_plugin_client::protocol::localization::{translate, Language};
use std::sync::OnceLock;

pub fn text(language: Language, key: &str, args: &Value, fallback: &str) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| json!({
        "zh-CN": serde_json::from_str::<Value>(include_str!("../locales/zh-CN.json")).expect("valid Chinese catalog"),
        "en": serde_json::from_str::<Value>(include_str!("../locales/en.json")).expect("valid English catalog"),
    }));
    translate(catalogs, language, key, args, fallback)
}
