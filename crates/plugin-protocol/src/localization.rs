//! Display language is independent of resource identity and operation state.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Language {
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[default]
    #[serde(rename = "en")]
    En,
}
impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Preference {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}
impl Preference {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "zh-CN" => Some(Self::ZhCn),
            "en" => Some(Self::En),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SystemFallback {
    Unsupported,
    Unavailable,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocaleState {
    pub preference: Preference,
    pub language: Language,
    pub revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_fallback: Option<SystemFallback>,
}
impl LocaleState {
    pub fn initial() -> Self {
        Self {
            revision: "0".into(),
            ..Self::default()
        }
    }
    pub fn revision_number(&self) -> Option<u64> {
        let value = self.revision.parse::<u64>().ok()?;
        (value.to_string() == self.revision).then_some(value)
    }
}

/// Only named substitutions and English one/other. Insertions are never parsed again.
pub fn translate(
    catalogs: &Value,
    language: Language,
    key: &str,
    args: &Value,
    fallback: &str,
) -> String {
    let select = |entry: &Value| -> Option<String> {
        entry
            .as_str()
            .or_else(|| {
                entry[if language == Language::En && args["count"].as_f64() == Some(1.0) {
                    "one"
                } else {
                    "other"
                }]
                .as_str()
            })
            .map(str::to_owned)
    };
    let message = select(&catalogs[language.as_str()][key])
        .or_else(|| select(&catalogs["zh-CN"][key]))
        .unwrap_or_else(|| fallback.into());
    let mut out = String::new();
    let mut rest = message.as_str();
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find('}') else {
            out.push_str(tail);
            return out;
        };
        let name = &tail[1..end];
        let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
        if let Some(value) = valid.then(|| args.get(name)).flatten() {
            match value {
                Value::String(s) => out.push_str(s),
                _ => out.push_str(&value.to_string()),
            }
        } else {
            out.push_str(&tail[..=end]);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn substitutions_are_plain_text_and_not_recursive() {
        let c = json!({"zh-CN":{"count":"{count} 项"},"en":{"count":{"one":"{count} item","other":"{count} items"},"name":"Hello {name}"}});
        assert_eq!(
            translate(&c, Language::En, "count", &json!({"count":1}), ""),
            "1 item"
        );
        assert_eq!(
            translate(&c, Language::En, "count", &json!({"count":0}), ""),
            "0 items"
        );
        assert_eq!(
            translate(&c, Language::En, "name", &json!({"name":"<x>{count}"}), ""),
            "Hello <x>{count}"
        );
        assert_eq!(
            translate(&c, Language::En, "missing", &json!({}), "Readable"),
            "Readable"
        );
        assert_eq!(LocaleState::initial().revision_number(), Some(0));
    }
}
