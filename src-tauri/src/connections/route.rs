use super::{
    host_keys::HostKeys,
    io::{Socket, Stream},
    ssh, Attempt, Error,
};
use crate::servers::connection_profile::{Auth, Profile};
use crate::workspaces::ConnectionTarget;
use sodeck_plugin_protocol::network::{FailureStage, NetworkFailure};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::net::TcpStream;
use tokio::sync::{OnceCell, Semaphore};
use tokio_util::sync::CancellationToken;

pub(crate) struct Session {
    core: Weak<crate::AppCore>,
    pub(super) chain: Vec<russh::client::Handle<ssh::Client>>,
    hop_indices: Vec<usize>,
    end: Arc<super::EndTracker>,
    cancel: CancellationToken,
    pub(crate) path: serde_json::Value,
    pub(crate) target: ConnectionTarget,
    pub(crate) resolve_slots: Arc<Semaphore>,
    pub(crate) resolver: OnceCell<Option<crate::remote_program::resolve::Adapter>>,
}
impl Session {
    fn language(&self) -> crate::localization::Language {
        self.core
            .upgrade()
            .map(|core| core.locale().language)
            .unwrap_or(crate::localization::Language::En)
    }
    fn text(&self, key: &str, fallback: &str) -> String {
        super::localization::text(self.language(), key, &serde_json::json!({}), fallback)
    }
    pub(crate) fn cancellation(&self) -> CancellationToken {
        self.cancel.clone()
    }
    pub(crate) async fn open_channel(&self) -> Result<russh::Channel<russh::client::Msg>, String> {
        if self.is_closed() {
            return Err(self.text("disconnected", "服务器连接已断开"));
        }
        self.chain
            .last()
            .ok_or_else(|| self.text("sshSessionMissing", "SSH 会话不存在"))?
            .channel_open_session()
            .await
            .map_err(|e| match e {
                russh::Error::ChannelOpenFailure(russh::ChannelOpenFailure::ResourceShortage) => {
                    format!(
                        "resourceLimit:{}",
                        self.text("sshChannelLimit", "SSH 通道资源不足")
                    )
                }
                e => e.to_string(),
            })
    }
    pub(crate) async fn open_tcp_ip(
        &self,
        ip: std::net::IpAddr,
        port: u16,
    ) -> Result<russh::Channel<russh::client::Msg>, NetworkFailure> {
        if self.is_closed() {
            return Err(NetworkFailure::new(
                sodeck_plugin_protocol::network::FailureCode::SessionLost,
                FailureStage::TargetConnect,
                &self.text("disconnected", "服务器连接已断开"),
            ));
        }
        self.chain
            .last()
            .ok_or_else(|| {
                NetworkFailure::new(
                    sodeck_plugin_protocol::network::FailureCode::SessionLost,
                    FailureStage::TargetConnect,
                    &self.text("disconnected", "服务器连接已断开"),
                )
            })?
            .channel_open_direct_tcpip(ip.to_string(), port as u32, "127.0.0.1", 0)
            .await
            .map_err(|error| ssh::tcp_failure(error, self.language()))
    }
    pub(crate) async fn close_unused_channel(&self, channel: russh::Channel<russh::client::Msg>) {
        let closing = async {
            channel.close().await?;
            // russh removes locally closed channels before delivering their peer's CLOSE.
            // An ordered SSH round trip confirms receipt without waiting on that reader.
            self.chain
                .last()
                .ok_or(russh::Error::Disconnect)?
                .send_ping()
                .await
        };
        tokio::select! {biased;_=self.cancel.cancelled()=>{},result=closing=>{
            if result.is_err() { self.cancel.cancelled().await; }
        }}
    }
    pub fn is_closed(&self) -> bool {
        self.cancel.is_cancelled() || self.end.ended() || self.chain.iter().any(|s| s.is_closed())
    }
    pub async fn close(&self) {
        // Bounded best effort; socket cancellation is the unconditional cleanup path.
        for (s, index) in self.chain.iter().zip(&self.hop_indices).rev() {
            let _ = tokio::time::timeout(Duration::from_millis(200), async {
                if !s.is_closed() {
                    let _ = s
                        .disconnect(russh::Disconnect::ByApplication, "SoDeck closed", "en")
                        .await;
                }
                self.end.completed(*index).await;
            })
            .await;
        }
        self.cancel.cancel();
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) async fn connect(
    profile: &mut Profile,
    a: Arc<Attempt>,
    keys: Arc<HostKeys>,
) -> Result<Session, Error> {
    // Complete missing credentials without putting secrets in a projection or event.
    for (index, node) in profile.nodes.iter_mut().enumerate() {
        a.credentials(node, index).await?;
    }
    let first = &profile.nodes[0];
    let addresses = a
        .wait("dns", 0, async {
            let addresses = tokio::net::lookup_host((first.host.as_str(), first.port))
                .await
                .map_err(|_| {
                    Error::source(
                        "dnsFailed",
                        "dnsFailed",
                        serde_json::json!({}),
                        "第一站地址无法解析，请检查主机名或本机 DNS",
                    )
                })?
                .collect::<Vec<_>>();
            if addresses.is_empty() {
                return Err(Error::source(
                    "dnsFailed",
                    "dnsEmpty",
                    serde_json::json!({}),
                    "第一站地址没有可用的 IP",
                ));
            }
            Ok(addresses)
        })
        .await?;
    let socket = a
        .wait("tcp", 0, async {
            TcpStream::connect(addresses.as_slice())
                .await
                .map_err(Error::io)
        })
        .await?;
    let _ = socket.set_nodelay(true);
    let mut stream: Option<Stream> = Some(Box::new(
        Socket::new(socket, a.cancel.clone(), a.counters.clone()).observe(a.end.clone()),
    ));
    let target = profile
        .nodes
        .last()
        .ok_or_else(|| Error::source("route", "routeEmpty", serde_json::json!({}), "连接链为空"))?;
    let mut session = Session {
        core: a.core.clone(),
        resolve_slots: Arc::new(Semaphore::new(2)),
        resolver: OnceCell::new(),
        chain: vec![],
        hop_indices: vec![],
        end: a.end.clone(),
        path: serde_json::json!(profile.nodes.iter().map(|n|serde_json::json!({"kind":if n.is_ssh(){"ssh"}else{"socks5"},"host":n.host,"port":n.port})).collect::<Vec<_>>()),
        cancel: a.cancel.clone(),
        target: ConnectionTarget {
            name: target.name.clone(),
            protocol: "ssh".into(),
            host: target.host.clone(),
            port: target.port,
            username: Some(target.username.clone()),
        },
    };
    for index in 0..profile.nodes.len() {
        let next = profile
            .nodes
            .get(index + 1)
            .map(|n| (n.host.clone(), n.port));
        let node = &mut profile.nodes[index];
        if node.is_ssh() {
            let handle =
                ssh::connect(stream.take().unwrap(), node, index, a.clone(), keys.clone()).await?;
            session.chain.push(handle);
            session.hop_indices.push(index);
            if let Some((host, port)) = next {
                let channel = a
                    .wait("sshTunnel", index, async {
                        session
                            .chain
                            .last()
                            .unwrap()
                            .channel_open_direct_tcpip(host, port as u32, "127.0.0.1", 0)
                            .await
                            .map_err(Error::from)
                    })
                    .await?;
                stream = Some(Box::new(channel.into_stream()));
            }
        } else {
            let (host, port) = next.ok_or_else(|| {
                Error::source(
                    "route",
                    "routeLastHop",
                    serde_json::json!({}),
                    "连接链最后一站必须为 SSH",
                )
            })?;
            let credentials = match &node.auth {
                Auth::Socks {
                    username: Some(u),
                    password: Some(p),
                } => Some((u.as_str(), p.as_str())),
                Auth::Socks { username: None, .. } => None,
                _ => {
                    return Err(Error::source(
                        "credentials",
                        "socksCredentialsMissing",
                        serde_json::json!({}),
                        "缺少 SOCKS5 认证资料",
                    ))
                }
            };
            a.wait(
                "socks5",
                index,
                super::socks5::connect(stream.as_mut().unwrap(), &host, port, credentials),
            )
            .await?;
        }
    }
    Ok(session)
}
