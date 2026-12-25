use super::{
    host_keys::{HostKeys, Key},
    io::Stream,
    Answer, Attempt, Error, Question,
};
use crate::servers::connection_profile::{Auth, Node};
use russh::{
    client,
    keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate},
};
use std::sync::{Arc, Weak};

pub(crate) struct Client {
    attempt: Weak<Attempt>,
    name: String,
    endpoint: String,
    trust_scope: String,
    index: usize,
    keys: Arc<HostKeys>,
    end: Arc<super::EndTracker>,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.end.complete(self.index);
    }
}
pub(super) fn tcp_failure(
    error: russh::Error,
    language: crate::localization::Language,
) -> sodeck_plugin_protocol::network::NetworkFailure {
    use russh::{ChannelOpenFailure as Reason, Error};
    use sodeck_plugin_protocol::network::{
        FailureCode as Code, FailureStage as Stage, NetworkFailure,
    };
    let t =
        |key, fallback| super::localization::text(language, key, &serde_json::json!({}), fallback);
    if let Error::IO(error) = error {
        let (code, key, fallback) = match error.kind() {
            std::io::ErrorKind::ConnectionRefused => (
                Code::ConnectionRefused,
                "connectionRefused",
                "连接被拒绝，请检查地址、端口和服务",
            ),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                (Code::Timeout, "operationTimeout", "网络操作超时")
            }
            _ => (Code::IoFailed, "ioFailed", "网络读写失败"),
        };
        return NetworkFailure::new(code, Stage::TargetConnect, &t(key, fallback))
            .with_diagnostic(error);
    }
    let failure = match &error {
        Error::ChannelOpenFailure(Reason::AdministrativelyProhibited) => NetworkFailure::new(Code::ForwardingDenied, Stage::TargetConnect, &t("forwardingDenied","SSH 服务器拒绝端口转发"))
            .with_hint(&t("forwardingDeniedHint","请检查服务器转发策略，例如 AllowTcpForwarding、DisableForwarding、PermitOpen 或登录密钥限制。")),
        Error::ChannelOpenFailure(Reason::ConnectFailed) => NetworkFailure::new(Code::TargetConnectFailed, Stage::TargetConnect, &t("targetConnectFailed","SSH 服务器未能连接目标"))
            .with_hint(&t("targetConnectHint","请从远端服务器核对目标地址、端口、服务及域名解析。")),
        Error::ChannelOpenFailure(Reason::UnknownChannelType) => NetworkFailure::new(Code::ForwardingUnsupported, Stage::TargetConnect, &t("forwardingUnsupported","SSH 服务器不支持此转发通道")),
        Error::ChannelOpenFailure(Reason::ResourceShortage) => NetworkFailure::new(Code::ResourceLimit, Stage::TargetConnect, &t("channelResources","SSH 服务器通道资源不足")),
        Error::Disconnect | Error::HUP => NetworkFailure::new(Code::SessionLost, Stage::TargetConnect,&t("disconnected","服务器连接已断开")),
        Error::ConnectionTimeout => NetworkFailure::timeout(Stage::TargetConnect, &t("targetTimeout","目标连接超时")),
        _ => NetworkFailure::new(Code::Unknown, Stage::TargetConnect, &t("tcpChannelFailed","无法建立远端 TCP 通道")),
    };
    failure.with_diagnostic(error)
}

#[cfg(test)]
mod tcp_failure_tests {
    use sodeck_plugin_protocol::network::FailureCode;
    fn tcp_failure(error: russh::Error) -> sodeck_plugin_protocol::network::NetworkFailure {
        super::tcp_failure(error, crate::localization::Language::ZhCn)
    }
    #[test]
    fn channel_rejections_keep_their_actual_meaning() {
        use russh::ChannelOpenFailure as R;
        for (reason, code) in [
            (R::AdministrativelyProhibited, FailureCode::ForwardingDenied),
            (R::ConnectFailed, FailureCode::TargetConnectFailed),
            (R::UnknownChannelType, FailureCode::ForwardingUnsupported),
            (R::ResourceShortage, FailureCode::ResourceLimit),
            (
                R::Other {
                    code: 80,
                    reason: "refused 超时".into(),
                },
                FailureCode::Unknown,
            ),
        ] {
            let failure = tcp_failure(russh::Error::ChannelOpenFailure(reason));
            assert_eq!(failure.code, code);
            assert!(failure.diagnostic.is_some());
        }
        let refused = tcp_failure(russh::Error::IO(
            std::io::ErrorKind::ConnectionRefused.into(),
        ));
        assert_eq!(refused.code, FailureCode::ConnectionRefused);
        assert_eq!(
            tcp_failure(russh::Error::ConnectionTimeout).code,
            FailureCode::Timeout
        );
        assert_eq!(
            tcp_failure(russh::Error::HUP).code,
            FailureCode::SessionLost
        );
        let english = super::tcp_failure(
            russh::Error::ChannelOpenFailure(R::AdministrativelyProhibited),
            crate::localization::Language::En,
        );
        assert_eq!(english.code, FailureCode::ForwardingDenied);
        assert_eq!(english.message, "The SSH server rejected port forwarding");
        assert!(english.hint.unwrap().contains("AllowTcpForwarding"));
    }
}
impl client::Handler for Client {
    type Error = Error;
    async fn disconnected(&mut self, reason: client::DisconnectReason<Error>) -> Result<(), Error> {
        match reason {
            client::DisconnectReason::ReceivedDisconnect(info) => {
                self.end.observe(
                    super::Failure {
                        ssh_code: Some(info.reason_code as u32),
                        detail: Some(super::termination::text(&info.message, 1024)),
                        ..super::Failure::new("remoteDisconnect")
                    },
                    Some(self.index),
                );
            }
            client::DisconnectReason::Error(error) => {
                if let Some(failure) = error.transport_failure {
                    self.end.observe(failure, Some(self.index));
                }
            }
        }
        self.end.complete(self.index);
        Ok(())
    }
    async fn check_server_key(&mut self, public: &PublicKeyOrCertificate) -> Result<bool, Error> {
        let public = match public {
            PublicKeyOrCertificate::PublicKey { key, .. } => key,
            _ => {
                return Err(Error::source(
                    "hostCertificate",
                    "hostCertificate",
                    serde_json::json!({}),
                    "当前版本尚不支持 SSH 主机证书，请使用普通主机密钥",
                ))
            }
        };
        let key = Key {
            algorithm: public.algorithm().to_string(),
            public_key: public.to_openssh().map_err(|_| {
                Error::source(
                    "hostKey",
                    "hostKeyEncoding",
                    serde_json::json!({}),
                    "无法编码 SSH 主机密钥",
                )
            })?,
            fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        };
        let Some(pending) = self.keys.check(&self.trust_scope, key)? else {
            return Ok(true);
        };
        let attempt = self.attempt.upgrade().ok_or_else(Error::cancelled)?;
        // russh currently checks only the initial exchange. Never prompt inside a live session.
        if attempt.view().state != "connecting" {
            let mut error = Error::source(
                "hostChanged",
                "hostRekeyChanged",
                serde_json::json!({}),
                "已连接服务器在密钥重协商时更换身份，连接已停止",
            );
            error.transport_failure = Some(super::Failure::new("hostIdentityChanged"));
            return Err(error);
        }
        let reply = attempt
            .ask(|id| Question::HostKey {
                id,
                node_index: self.index,
                name: self.name.clone(),
                endpoint: self.endpoint.clone(),
                algorithm: pending.key.algorithm.clone(),
                fingerprint: pending.key.fingerprint.clone(),
                previous_fingerprint: pending.previous.as_ref().map(|k| k.fingerprint.clone()),
            })
            .await?;
        if !matches!(reply, Answer::HostKey { accept: true }) {
            return Err(Error::source(
                "hostRejected",
                "hostRejected",
                serde_json::json!({}),
                "未信任此 SSH 主机密钥，连接已停止",
            ));
        }
        if attempt.cancel.is_cancelled() {
            return Err(Error::cancelled());
        }
        pending.confirm()?;
        Ok(true)
    }
}
pub(super) async fn connect(
    stream: Stream,
    node: &mut Node,
    index: usize,
    a: Arc<Attempt>,
    keys: Arc<HostKeys>,
) -> Result<client::Handle<Client>, Error> {
    let config = client::Config {
        keepalive_interval: Some(a.keepalive_interval()),
        keepalive_max: 3,
        ..Default::default()
    };
    let handler = Client {
        attempt: Arc::downgrade(&a),
        name: node.name.clone(),
        endpoint: node.endpoint(),
        trust_scope: node.trust_scope.clone(),
        index,
        keys,
        end: a.end.clone(),
    };
    let mut handle = a
        .wait("sshHandshake", index, async {
            client::connect_stream(Arc::new(config), stream, handler).await
        })
        .await?;
    loop {
        let result = match &node.auth {
            Auth::Password(Some(password)) => {
                a.wait("authentication", index, async {
                    handle
                        .authenticate_password(&node.username, password)
                        .await
                        .map_err(Error::from)
                })
                .await?
            }
            Auth::Key { .. } => {
                let parsed = a.wait("privateKey", index, load_key(node)).await;
                if let Err(error) = &parsed {
                    if error.code == "keyEncrypted" || error.code == "keyPassphrase" {
                        a.fill_credentials(node, index, "privateKey", Some(&error.message))
                            .await?;
                        continue;
                    }
                }
                let key = parsed?;
                a.wait("authentication", index, async {
                    let hash = handle
                        .best_supported_rsa_hash()
                        .await
                        .map_err(Error::from)?
                        .flatten();
                    handle
                        .authenticate_publickey(
                            &node.username,
                            PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                        )
                        .await
                        .map_err(Error::from)
                })
                .await?
            }
            _ => {
                return Err(Error::source(
                    "credentials",
                    "sshCredentialsMissing",
                    serde_json::json!({}),
                    "缺少 SSH 认证资料",
                ))
            }
        };
        if result.success() {
            return Ok(handle);
        }
        let authentication = if matches!(node.auth, Auth::Key { .. }) {
            "privateKey"
        } else {
            "password"
        };
        a.fill_credentials(
            node,
            index,
            authentication,
            Some(&a.text(
                "sshAuthenticationFailed",
                &serde_json::json!({}),
                "SSH 认证失败，请检查用户名并重新输入凭据。",
            )),
        )
        .await?;
    }
}
async fn load_key(node: &Node) -> Result<russh::keys::PrivateKey, Error> {
    let Auth::Key { path, passphrase } = &node.auth else {
        unreachable!()
    };
    let path = path.clone().ok_or_else(|| {
        Error::source(
            "keyPath",
            "keyPath",
            serde_json::json!({}),
            "请选择私钥文件",
        )
    })?;
    let passphrase = passphrase.clone();
    tokio::task::spawn_blocking(move || {
        let bytes = super::private_key::read(std::path::Path::new(&path)).map_err(|_| {
            Error::source(
                "keyRead",
                "keyRead",
                serde_json::json!({}),
                "无法读取私钥文件或文件超过 1 MiB",
            )
        })?;
        let encrypted =
            russh::keys::PrivateKey::from_openssh(&bytes).is_ok_and(|k| k.is_encrypted());
        if passphrase.as_ref().is_none_or(|p| p.is_empty()) && encrypted {
            return Err(Error::source(
                "keyEncrypted",
                "keyEncrypted",
                serde_json::json!({}),
                "私钥已加密，请提供口令",
            ));
        }
        russh::keys::decode_secret_key(&bytes, passphrase.as_deref().filter(|p| !p.is_empty()))
            .map_err(|e| match e {
                russh::keys::Error::KeyIsEncrypted => Error::source(
                    "keyEncrypted",
                    "keyEncrypted",
                    serde_json::json!({}),
                    "私钥已加密，请提供口令",
                ),
                _ if encrypted => Error::source(
                    "keyPassphrase",
                    "keyPassphrase",
                    serde_json::json!({}),
                    "私钥口令错误，请重新输入",
                ),
                _ => Error::source(
                    "keyParse",
                    "keyParse",
                    serde_json::json!({}),
                    "私钥格式无效、不支持或口令错误",
                ),
            })
    })
    .await
    .map_err(|_| {
        Error::source(
            "keyRead",
            "keyTask",
            serde_json::json!({}),
            "私钥读取任务失败",
        )
    })?
}
