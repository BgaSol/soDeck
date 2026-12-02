#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use sodeck_plugin_client::protocol::localization::Language;

pub const SUMMARY: &str = r#"{"id":{{json .Id}},"name":{{json .Name}},"image":{{json .Config.Image}},"imageId":{{json .Image}},"status":{{json .State.Status}},"exitCode":{{json .State.ExitCode}},"health":{{with index .State "Health"}}{{json .Status}}{{else}}null{{end}},"labels":{{json .Config.Labels}},"startedAt":{{json .State.StartedAt}}}"#;

pub fn id(language: Language, value: &str) -> Result<(), String> {
    if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(crate::localization::in_language(
            language,
            "commands.fullContainerId",
            serde_json::json!({}),
            "需要完整容器 ID",
        ))
    }
}
pub fn lines(language: Language, bytes: &[u8]) -> Result<Vec<Value>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        crate::localization::in_language(
            language,
            "commands.utf8",
            serde_json::json!({}),
            "Docker 输出不是 UTF-8",
        )
    })?;
    text.lines()
        .filter(|s| !s.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).map_err(|_| {
                crate::localization::in_language(
                    language,
                    "commands.outputFormat",
                    serde_json::json!({}),
                    "Docker 输出格式不兼容",
                )
            })
        })
        .collect()
}
pub fn object(language: Language, bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|_| {
        crate::localization::in_language(
            language,
            "commands.outputFormat",
            serde_json::json!({}),
            "Docker 输出格式不兼容",
        )
    })
}
pub fn action(
    language: Language,
    action: &str,
    container: &Value,
) -> Result<Option<Vec<String>>, String> {
    let status = container["State"]["Status"]
        .as_str()
        .ok_or(crate::localization::in_language(
            language,
            "connection.missing.container.state",
            serde_json::json!({}),
            "缺少容器状态",
        ))?;
    let id = container["Id"]
        .as_str()
        .ok_or(crate::localization::in_language(
            language,
            "connection.missing.container.id",
            serde_json::json!({}),
            "缺少容器 ID",
        ))?;
    self::id(language, id)?;
    let args: Vec<&str> = match action {
        "start" if status == "running" => return Ok(None),
        "stop" if matches!(status, "exited" | "created") => return Ok(None),
        "start" => vec!["container", "start", id],
        "stop" => vec!["container", "stop", "--time", "10", id],
        "restart" => vec!["container", "restart", "--time", "10", id],
        "pause" if status == "running" => vec!["container", "pause", id],
        "unpause" if status == "paused" => vec!["container", "unpause", id],
        "remove" if matches!(status, "exited" | "created" | "dead") => vec!["container", "rm", id],
        "pause" | "unpause" | "remove" => {
            return Err(crate::localization::in_language(language,"connection.this.action.is.unavailable.in.the.current.state.refresh.and.retry.only.stopped.containers.can.be.deleted",serde_json::json!({}),"当前状态不允许此操作，请刷新后重试；仅删除已停止的容器").into())
        }
        _ => return Err(crate::localization::in_language(language,"connection.unknown.container.action",serde_json::json!({}),"未知容器操作").into()),
    };
    Ok(Some(args.into_iter().map(str::to_owned).collect()))
}
pub fn text(value: &str, max: usize) -> String {
    if value.len() <= max {
        return value.into();
    }
    let mut end = max;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &value[..end])
}
pub fn operation_name(language: Language, action: &str) -> String {
    match action {
        "start" => crate::localization::in_language(
            language,
            "actions.start",
            serde_json::json!({}),
            "启动",
        ),
        "stop" => crate::localization::in_language(
            language,
            "actions.stop",
            serde_json::json!({}),
            "停止",
        ),
        "restart" => crate::localization::in_language(
            language,
            "actions.restart",
            serde_json::json!({}),
            "重启",
        ),
        "pause" => crate::localization::in_language(
            language,
            "actions.pause",
            serde_json::json!({}),
            "暂停",
        ),
        "unpause" => crate::localization::in_language(
            language,
            "actions.unpause",
            serde_json::json!({}),
            "恢复",
        ),
        "remove" => crate::localization::in_language(
            language,
            "actions.remove",
            serde_json::json!({}),
            "删除",
        ),
        _ => action.into(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use sodeck_plugin_client::encoding::unbase64;
    #[test]
    fn boundary_errors_and_action_names_follow_language_without_changing_commands() {
        assert_eq!(
            id(Language::En, "short").unwrap_err(),
            "A full container ID is required"
        );
        assert_eq!(id(Language::ZhCn, "short").unwrap_err(), "需要完整容器 ID");
        let container = json!({"Id":"a".repeat(64),"State":{"Status":"exited"}});
        assert_eq!(
            action(Language::En, "remove", &container).unwrap(),
            action(Language::ZhCn, "remove", &container).unwrap()
        );
        assert_eq!(operation_name(Language::En, "remove"), "Delete");
        assert_eq!(
            lines(Language::En, b"not json").unwrap_err(),
            "The Docker output format is incompatible"
        );
    }
    #[test]
    fn command_output_rejects_malformed_base64() {
        for input in ["Zg=a", "Zh==", "Zg", "Zg==!", "====", "Zm9v=", "Zg==\n"] {
            assert!(
                unbase64(input).is_err(),
                "accepted malformed output: {input:?}"
            );
        }
    }
    #[test]
    fn boundaries_and_shell() {
        assert!(id(Language::ZhCn, &"a".repeat(64)).is_ok());
        assert!(id(Language::ZhCn, "abcdef").is_err());
        assert_eq!(unbase64("5Lit5paH").unwrap(), "中文".as_bytes());
        assert_eq!(text("中文中文", 7), "中文…");
    }
    #[test]
    fn state_is_checked_before_mutation() {
        let mut v = json!({"Id":"a".repeat(64),"State":{"Status":"running"}});
        assert!(action(Language::ZhCn, "remove", &v).is_err());
        assert!(action(Language::ZhCn, "start", &v).unwrap().is_none());
        v["State"]["Status"] = json!("exited");
        assert_eq!(
            action(Language::ZhCn, "remove", &v).unwrap().unwrap(),
            vec!["container", "rm", &"a".repeat(64)]
        );
        assert!(action(Language::ZhCn, "--force", &v).is_err());
    }
}
