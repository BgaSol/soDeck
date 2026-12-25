use serde_json::{json, Value};
use sodeck_plugin_client::{protocol::localization::Language, RpcError};

pub fn read_status(
    language: Language,
    data: &Value,
    copied: &Value,
    context: &Value,
    consumed: bool,
) -> Result<Value, RpcError> {
    let query = &data["read"];
    if !data.as_object().is_some_and(|fields| {
        fields
            .keys()
            .all(|key| matches!(key.as_str(), "read" | "observe"))
    }) || data.get("observe").is_some_and(|flag| !flag.is_boolean())
        || query["action"] != "clipboardStatus"
        || !query["revision"].is_string()
        || !query.as_object().is_some_and(|fields| fields.len() == 3)
        || query.to_string().len() > 24 * 1024
    {
        return Err(RpcError::invalid(crate::localization::text(
            language,
            "params.core",
            &json!({}),
            "核心请求参数无效",
        )));
    }
    let target = query["targetPath"].as_str().ok_or_else(|| {
        RpcError::invalid(crate::localization::text(
            language,
            "params.pasteTarget",
            &json!({}),
            "缺少粘贴目标",
        ))
    })?;
    Ok(status_localized(
        language,
        copied,
        context,
        &query["revision"],
        target,
        consumed,
    ))
}

fn status_localized(
    language: Language,
    copied: &Value,
    context: &Value,
    revision: &Value,
    target: &str,
    consumed: bool,
) -> Value {
    if copied.is_null() || copied["revision"] != *revision || consumed {
        return json!({"remote":false,"reason":crate::localization::text(language, "clipboard.empty", &json!({}), "没有可粘贴的文件")});
    }
    if copied["roots"].as_array().is_none_or(Vec::is_empty) {
        return json!({"remote":false,"reason":crate::localization::text(language, "clipboard.empty", &json!({}), "没有可粘贴的文件")});
    }
    if copied["context"] != *context {
        return json!({"remote":false,"reason":crate::localization::text(language, "clipboard.otherConnection", &json!({}), "复制来源属于其他连接")});
    }
    let target = target.trim_end_matches('/');
    if copied["roots"].as_array().is_some_and(|roots| {
        roots.iter().filter_map(Value::as_str).any(|root| {
            let root = root.trim_end_matches('/');
            target == root
                || target
                    .strip_prefix(root)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }) {
        return json!({"remote":false,"reason":crate::localization::text(language, "clipboard.insideSource", &json!({}), "不能粘贴到来源目录内部")});
    }
    json!({"remote":true,"clipboardId":copied["id"],"kind":if copied["cut"]==true {"move"} else {"copy"}})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_read_accepts_only_the_clipboard_query_and_an_optional_observation_flag() {
        let query = json!({"action":"clipboardStatus","revision":"gtk:0","targetPath":"/dest"});
        let read =
            |data: Value| read_status(Language::En, &data, &Value::Null, &Value::Null, false);
        let empty = read(json!({"read":query})).unwrap();
        assert_eq!(empty["remote"], false);
        assert_eq!(read(json!({"read":query,"observe":true})).unwrap(), empty);
        for data in [
            json!({"read":query,"observe":"true"}),
            json!({"read":query,"action":"pasteEntries"}),
            json!({"read":{"action":"clipboardStatus","targetPath":"/dest"}}),
            json!({"read":{"action":"clipboardStatus","revision":"7"}}),
            json!({"read":{"action":"clipboardStatus","revision":"7","targetPath":"x".repeat(24*1024)}}),
        ] {
            assert_eq!(read(data).unwrap_err().data["code"], "invalidParams");
        }
    }

    #[test]
    fn remote_clipboard_requires_current_source_and_valid_destination() {
        let context = json!({"connectionId":"one","generation":1});
        let copied = json!({"id":"copy-one","roots":["/home/source"],"context":context,"revision":"7","cut":true});
        let valid = status_localized(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            &copied,
            &context,
            &json!("7"),
            "/home/target",
            false,
        );
        assert_eq!(valid["remote"], true);
        assert_eq!(valid["kind"], "move");
        assert_eq!(valid["clipboardId"], "copy-one");
        for target in ["/home/source", "/home/source/", "/home/source/child"] {
            assert_eq!(
                status_localized(
                    sodeck_plugin_client::protocol::localization::Language::ZhCn,
                    &copied,
                    &context,
                    &json!("7"),
                    target,
                    false
                )["remote"],
                false
            );
        }
        assert_eq!(
            status_localized(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &copied,
                &context,
                &json!("7"),
                "/home/source-other",
                false
            )["remote"],
            true
        );
        assert_eq!(
            status_localized(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &copied,
                &context,
                &json!("8"),
                "/home/target",
                false
            )["remote"],
            false
        );
        assert_eq!(
            status_localized(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &copied,
                &json!({"connectionId":"two","generation":1}),
                &json!("7"),
                "/home/target",
                false
            )["remote"],
            false
        );
        assert_eq!(
            status_localized(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &copied,
                &context,
                &json!("7"),
                "/home/target",
                true
            )["remote"],
            false
        );
        assert_eq!(
            status_localized(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &Value::Null,
                &context,
                &json!("7"),
                "/home/target",
                false
            )["remote"],
            false
        );
        assert_eq!(copied["roots"][0], "/home/source");
    }
}
