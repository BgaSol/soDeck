use crate::localization::Language;
use serde_json::Value;
use std::sync::OnceLock;

pub(super) fn text(language: Language, key: &str, args: &Value, fallback: &str) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| serde_json::json!({
        "zh-CN":serde_json::from_str::<Value>(include_str!("locales/zh-CN.json")).expect("connection Chinese catalog"),
        "en":serde_json::from_str::<Value>(include_str!("locales/en.json")).expect("connection English catalog")
    }));
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, args, fallback)
}

#[cfg(test)]
mod tests {
    use super::super::Error;
    use super::*;

    #[test]
    fn owned_error_sources_render_once_and_keep_codes_details_and_history() {
        let source = || {
            Error::source(
                "socksConnect",
                "socksConnect",
                serde_json::json!({"code":5}),
                "SOCKS5 无法访问下一站（响应码 {code}）",
            )
        };
        let english = source().localized(Language::En);
        assert_eq!(english.code, "socksConnect");
        assert_eq!(
            english.message,
            "SOCKS5 could not reach the next hop (response code 5)"
        );
        assert_eq!(
            english.clone().localized(Language::ZhCn).message,
            english.message,
            "historical error is already rendered"
        );
        assert_eq!(
            source().localized(Language::ZhCn).message,
            "SOCKS5 无法访问下一站（响应码 5）"
        );
        assert_eq!(
            serde_json::to_value(&english).unwrap(),
            serde_json::json!({"code":"socksConnect","stage":"","message":english.message})
        );
        let raw = "远端原始 detail {message}";
        assert_eq!(
            Error::new("remote", raw).localized(Language::En).message,
            raw
        );
        let nested = Error::source(
            "credentialsSave",
            "credentialsSave",
            serde_json::json!({"message":raw}),
            "认证已成功，但保存连接凭据失败：{message}。请重试连接。",
        )
        .localized(Language::En);
        assert!(
            nested.message.contains(raw),
            "remote detail is interpolated once"
        );
    }
}
