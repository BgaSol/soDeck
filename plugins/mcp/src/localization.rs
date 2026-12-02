use serde_json::Value;
use sodeck_plugin_client::{protocol::localization::translate, Client};
use std::sync::OnceLock;

pub fn t(client: &Client, key: &str, args: Value, fallback: &str) -> String {
    in_language(client.locale().language, key, args, fallback)
}

pub fn in_language(
    language: sodeck_plugin_client::protocol::localization::Language,
    key: &str,
    args: Value,
    fallback: &str,
) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs=CATALOGS.get_or_init(||serde_json::json!({"zh-CN":serde_json::from_str::<Value>(include_str!("../locales/zh-CN.json")).unwrap(),"en":serde_json::from_str::<Value>(include_str!("../locales/en.json")).unwrap()}));
    translate(catalogs, language, key, &args, fallback)
}
