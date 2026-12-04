use crate::ports;
use serde_json::{json, Value};
use sodeck_plugin_client::protocol::localization::Language;

pub fn validate_navigation(value: &Value) -> Result<(), ()> {
    if serde_json::to_vec(value).map_err(|_| ())?.len() > 8192 {
        return Err(());
    }
    let object = value.as_object().ok_or(())?;
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "selected" | "expanded" | "history"))
    {
        return Err(());
    }
    for field in ["selected", "expanded", "history"] {
        let values = value[field].as_array().ok_or(())?;
        if values.len() > 100 {
            return Err(());
        }
        for entry in values {
            let key = if field == "expanded" {
                entry.as_str()
            } else {
                entry[0].as_str()
            }
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .ok_or(())?;
            if key.chars().any(char::is_control) {
                return Err(());
            }
            if field == "expanded" {
                continue;
            }
            if entry.as_array().is_none_or(|a| a.len() != 2) {
                return Err(());
            }
            if field == "selected" {
                entry[1]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
                    .ok_or(())?;
            } else {
                let targets = entry[1].as_array().filter(|a| a.len() <= 2).ok_or(())?;
                for target in targets {
                    target["host"]
                        .as_str()
                        .and_then(|v| v.parse::<std::net::IpAddr>().ok())
                        .ok_or(())?;
                    target["port"]
                        .as_u64()
                        .filter(|p| *p > 0 && *p <= 65535)
                        .ok_or(())?;
                }
            }
        }
    }
    Ok(())
}

pub fn matches(group: &Value, input: &Value) -> bool {
    group["key"] == input["groupKey"]
        && group["bindings"] == input["expectedBindings"]
        && group["reason"].is_null()
        && group["targets"].as_array().is_some_and(|a| !a.is_empty())
}
pub fn prepare(language: Language, container: &Value, input: &Value) -> Result<Value, String> {
    let key = input["groupKey"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .ok_or_else(|| {
            crate::localization::in_language(
                language,
                "collaboration.bindingInvalid",
                json!({}),
                "端口绑定身份无效",
            )
        })?;
    let group = ports::verify_group(language, container, key, &input["expectedBindings"])?;
    let name = format!(
        "Docker · {} · {} → {}",
        container["Name"]
            .as_str()
            .unwrap_or("Docker")
            .trim_start_matches('/'),
        group["containerPort"].as_str().unwrap_or(""),
        group["hostPort"]
    )
    .chars()
    .take(128)
    .collect::<String>();
    Ok(
        json!({"version":2,"targets":group["targets"],"suggestedName":name,"selectedRule":input["selectedRule"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bounded_display_preferences_are_restored() {
        let value = json!({"selected":[["group","rule"]],"expanded":["group"],"history":[["group",[{"host":"::1","port":8080}]]]});
        assert!(validate_navigation(&value).is_ok());
        for invalid in [
            json!({}),
            json!({"selected":[],"expanded":[],"history":[],"credentials":"unexpected"}),
            json!({"selected":[["group",42]],"expanded":[],"history":[]}),
            json!({"selected":[],"expanded":[],"history":[["group",[{"host":"invalid","port":80}]]]}),
        ] {
            assert!(validate_navigation(&invalid).is_err());
        }
    }
}
