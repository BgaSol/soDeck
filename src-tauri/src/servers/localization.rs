use crate::localization::Language;
use serde_json::Value;
use std::sync::OnceLock;

pub(super) fn text(language: Language, key: &str, args: Value, fallback: &str) -> String {
    static CATALOGS: OnceLock<Value> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| {
        serde_json::json!({
            "zh-CN":serde_json::from_str::<Value>(include_str!("locales/zh-CN.json")).unwrap(),
            "en":serde_json::from_str::<Value>(include_str!("locales/en.json")).unwrap()
        })
    });
    sodeck_plugin_protocol::localization::translate(catalogs, language, key, &args, fallback)
}

// Loading precedes AppCore locale initialization, so retain the specific failure until display.
#[derive(Clone, Debug)]
pub(super) struct LoadError {
    key: &'static str,
    fallback: &'static str,
}
impl LoadError {
    pub(super) fn new(key: &'static str, fallback: &'static str) -> Self {
        Self { key, fallback }
    }
    pub(super) fn message(&self, language: Language) -> String {
        text(language, self.key, serde_json::json!({}), self.fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogs_have_matching_keys_and_named_parameters() {
        let chinese: Value = serde_json::from_str(include_str!("locales/zh-CN.json")).unwrap();
        let english: Value = serde_json::from_str(include_str!("locales/en.json")).unwrap();
        let chinese = chinese.as_object().unwrap();
        let english = english.as_object().unwrap();
        assert_eq!(
            chinese.keys().collect::<Vec<_>>(),
            english.keys().collect::<Vec<_>>()
        );
        let parameters = |value: &Value| {
            let text = value.as_str().unwrap();
            text.split('{')
                .skip(1)
                .map(|part| part.split('}').next().unwrap().to_string())
                .collect::<std::collections::BTreeSet<_>>()
        };
        for (key, value) in chinese {
            assert_eq!(parameters(value), parameters(&english[key]), "{key}");
        }
    }
}
