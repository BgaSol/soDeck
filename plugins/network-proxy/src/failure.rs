use serde_json::Value;
use socker::socks5::Reply;
use sodeck_plugin_client::{
    protocol::localization::Language,
    protocol::network::{FailureCode as Code, FailureStage as Stage, NetworkFailure},
    RpcError,
};

pub fn cancelled(language: Language, stage: Stage) -> NetworkFailure {
    NetworkFailure::new(
        Code::Cancelled,
        stage,
        &crate::localization::text(
            language,
            "failure.cancelled",
            &serde_json::json!({}),
            "操作已取消",
        ),
    )
}

pub fn io(language: Language, error: std::io::Error, stage: Stage) -> NetworkFailure {
    use std::io::ErrorKind;
    let (code, key, fallback) = match error.kind() {
        ErrorKind::ConnectionRefused => (
            Code::ConnectionRefused,
            "failure.ioRefused",
            "连接被拒绝，请检查地址、端口和服务",
        ),
        ErrorKind::TimedOut | ErrorKind::WouldBlock => {
            (Code::Timeout, "failure.timeout", "网络操作超时")
        }
        _ => (Code::IoFailed, "failure.ioFailed", "网络读写失败"),
    };
    NetworkFailure::new(
        code,
        stage,
        &crate::localization::text(language, key, &serde_json::json!({}), fallback),
    )
    .with_diagnostic(error)
}

pub fn protocol(message: impl AsRef<str>) -> NetworkFailure {
    NetworkFailure::new(Code::ProtocolError, Stage::Negotiation, message.as_ref())
}
pub fn rpc(
    language: sodeck_plugin_client::protocol::localization::Language,
    error: RpcError,
) -> NetworkFailure {
    NetworkFailure::new(
        Code::Unknown,
        Stage::Negotiation,
        &crate::localization::text(
            language,
            "failure.coreUnconfirmed",
            &serde_json::json!({}),
            "核心网络请求未能确认结果",
        ),
    )
    .with_diagnostic(
        serde_json::json!({"code":error.code,"message":error.message,"data":error.data}),
    )
}
pub fn read(
    language: sodeck_plugin_client::protocol::localization::Language,
    value: &Value,
) -> NetworkFailure {
    serde_json::from_value(value["failure"].clone()).unwrap_or_else(|error| {
        protocol(crate::localization::text(
            language,
            "failure.invalidCoreReply",
            &serde_json::json!({}),
            "核心网络故障回执无效，无法确认具体原因",
        ))
        .with_diagnostic(error)
    })
}
pub fn socks_reply(failure: &NetworkFailure) -> Reply {
    match failure.code {
        Code::ForwardingDenied => Reply::from(2),
        Code::ConnectionRefused => Reply::CONNECTION_REFUSED,
        Code::Timeout => Reply::TTL_EXPIRED,
        _ => Reply::GENERAL_FAILURE,
    }
}
pub fn socks_failure(
    language: sodeck_plugin_client::protocol::localization::Language,
    rep: u8,
) -> NetworkFailure {
    let (code, key, message) = match rep {
        2 => (
            Code::ForwardingDenied,
            "failure.socksDenied",
            "SOCKS5 代理拒绝访问此目标",
        ),
        3 => (
            Code::TargetConnectFailed,
            "failure.socksNetworkUnreachable",
            "SOCKS5 代理无法到达目标网络",
        ),
        4 => (
            Code::TargetConnectFailed,
            "failure.socksHostUnreachable",
            "SOCKS5 代理无法到达目标主机",
        ),
        5 => (
            Code::ConnectionRefused,
            "failure.socksRefused",
            "目标连接被拒绝",
        ),
        6 => (Code::Timeout, "failure.socksTimeout", "SOCKS5 目标连接超时"),
        7 => (
            Code::ForwardingUnsupported,
            "failure.socksCommandUnsupported",
            "SOCKS5 代理不支持此命令",
        ),
        8 => (
            Code::ProtocolError,
            "failure.socksAddressUnsupported",
            "SOCKS5 代理不支持此地址类型",
        ),
        _ => (
            Code::Unknown,
            "failure.socksTargetFailed",
            "SOCKS5 目标连接失败",
        ),
    };
    NetworkFailure::new(
        code,
        Stage::Check,
        &crate::localization::text(language, key, &serde_json::json!({}), message),
    )
    .with_hint(&crate::localization::text(
        language,
        "failure.socksHint",
        &serde_json::json!({}),
        "请检查代理策略和从远端访问目标的连通性；SOCKS5 回复不能确定具体的 SSH 配置。",
    ))
    .with_diagnostic(format!("SOCKS5 REP {rep}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn socks_failures_keep_specific_causes_and_localized_hints() {
        for (rep, message) in [
            (2, "The SOCKS5 proxy denied access to this target"),
            (3, "The SOCKS5 proxy cannot reach the target network"),
            (4, "The SOCKS5 proxy cannot reach the target host"),
            (5, "The target connection was refused"),
            (6, "The SOCKS5 target connection timed out"),
            (7, "The SOCKS5 proxy does not support this command"),
            (8, "The SOCKS5 proxy does not support this address type"),
        ] {
            let en = socks_failure(Language::En, rep);
            let zh = socks_failure(Language::ZhCn, rep);
            assert_eq!(en.message, message);
            assert_ne!(en.message, zh.message);
            assert_eq!(en.code, zh.code);
            assert_eq!(en.stage, zh.stage);
            assert_eq!(en.diagnostic, Some(format!("SOCKS5 REP {rep}")));
            assert_eq!(en.diagnostic, zh.diagnostic);
            assert!(en.hint.unwrap().starts_with("Check the proxy policy"));
            assert!(zh.hint.unwrap().starts_with("请检查代理策略"));
        }
    }
    #[test]
    fn locale_never_rewrites_received_failures_or_raw_diagnostics() {
        let recorded = NetworkFailure::new(
            Code::TargetConnectFailed,
            Stage::TargetConnect,
            "远端原始结果 literal",
        )
        .with_hint("literal 建议")
        .with_diagnostic("SSH detail: 中文错误");
        for language in [Language::En, Language::ZhCn] {
            assert_eq!(
                read(language, &serde_json::json!({"failure":recorded})),
                recorded
            );
            let raw = "OS literal 错误";
            let io = io(
                language,
                std::io::Error::new(std::io::ErrorKind::ConnectionRefused, raw),
                Stage::Check,
            );
            assert_eq!(io.code, Code::ConnectionRefused);
            assert_eq!(io.stage, Stage::Check);
            assert_eq!(io.diagnostic.as_deref(), Some(raw));
            assert_ne!(io.message, raw);
            let rpc = rpc(language, RpcError::invalid(raw));
            let detail: Value = serde_json::from_str(rpc.diagnostic.as_ref().unwrap()).unwrap();
            assert_eq!(detail["message"], raw);
            assert_eq!(detail["code"], -32602);
            assert_eq!(detail["data"], serde_json::json!({"code":"invalidParams"}));
        }
    }
    #[test]
    fn socks_codes_do_not_depend_on_error_words() {
        for (code, rep) in [
            (Code::ForwardingDenied, 2),
            (Code::ConnectionRefused, 5),
            (Code::Timeout, 6),
            (Code::TargetConnectFailed, 1),
            (Code::Unknown, 1),
        ] {
            let failure = NetworkFailure::new(code, Stage::TargetConnect, "refused 超时");
            assert_eq!(u8::from(socks_reply(&failure)), rep);
        }
        let failure = socks_failure(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            2,
        );
        assert_eq!(failure.code, Code::ForwardingDenied);
        assert!(!failure.message.contains("SSH"));
        assert_eq!(
            read(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &serde_json::json!({"error":"AdministrativelyProhibited"})
            )
            .code,
            Code::ProtocolError
        );
    }
}
