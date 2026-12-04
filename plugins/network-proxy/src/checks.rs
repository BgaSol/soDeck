use crate::{failure, socks5};
use serde_json::{json, Value};
use socker::socks5::{
    Address, AuthenticationMethod, ClientGreeting, CommandType, Request, Response, ServerChoice,
    VERSION,
};
use sodeck_plugin_client::protocol::localization::Language;
use sodeck_plugin_client::protocol::network::{FailureStage, NetworkFailure};
use sodeck_plugin_client::protocol::requests as api;
use sodeck_plugin_client::Client;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};
pub fn check(
    c: &Client,
    listener: &str,
    snapshot: &Value,
    rule: &Value,
    target: &Value,
) -> Result<Value, NetworkFailure> {
    check_until(
        c,
        listener,
        snapshot,
        rule,
        target,
        Instant::now() + Duration::from_secs(11),
    )
}
pub(crate) fn check_until(
    c: &Client,
    listener: &str,
    snapshot: &Value,
    rule: &Value,
    target: &Value,
    deadline: Instant,
) -> Result<Value, NetworkFailure> {
    let language = || c.locale().language;
    if rule["type"] == "tcpForward" {
        let probe = format!(
            "check-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        serde_json::from_value::<api::ListenerProbe>(
            json!({"listenerId":listener,"operationId":probe}),
        )
        .map_err(|_| {
            sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                language(),
                "params.core",
                &serde_json::json!({}),
                "核心请求参数无效",
            ))
        })
        .and_then(|params| c.request(api::call::ListenerProbe(params)))
        .map_err(|error| failure::rpc(language(), error))?;
        while Instant::now() < deadline {
            let s = c
                .request(api::call::ListenerSnapshot(api::Listener {
                    listener_id: listener.to_string(),
                }))
                .map_err(|error| failure::rpc(language(), error))?;
            if s["state"] != "running" {
                return Err(failure::cancelled(language(), FailureStage::Check));
            }
            if let Some(client) = s["clients"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|v| v["probeId"] == probe)
            {
                match client["target"]["state"].as_str() {
                    // Wait until the plugin has handed off both streams before
                    // closing the probe, so cleanup cannot race its splice.
                    Some("relaying" | "closed") => {
                        let _ = serde_json::from_value::<api::Resource>(json!({"id":client["id"]}))
                            .map_err(|_| {
                                sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                                    language(),
                                    "params.core",
                                    &serde_json::json!({}),
                                    "核心请求参数无效",
                                ))
                            })
                            .and_then(|params| c.request(api::call::StreamClose(params)))
                            .map_err(|e| e.message);
                        return Ok(
                            json!({"ok":true,"message":crate::localization::text(language(), "check.targetReachable", &serde_json::json!({}), "目标 TCP 可达"),"listenerId":listener}),
                        );
                    }
                    Some("failed") => {
                        let status = c
                            .request(api::call::StreamStatus(api::Stream {
                                stream_id: format!(
                                    "{}:target",
                                    client["id"].as_str().unwrap_or_default()
                                ),
                            }))
                            .map_err(|error| failure::rpc(language(), error))?;
                        let error = failure::read(language(), &status);
                        let _ = serde_json::from_value::<api::Resource>(json!({"id":client["id"]}))
                            .map_err(|_| {
                                sodeck_plugin_client::RpcError::invalid(crate::localization::text(
                                    language(),
                                    "params.core",
                                    &serde_json::json!({}),
                                    "核心请求参数无效",
                                ))
                            })
                            .and_then(|params| c.request(api::call::StreamClose(params)))
                            .map_err(|e| e.message);
                        return Err(error);
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        return Err(NetworkFailure::timeout(
            FailureStage::Check,
            &crate::localization::text(
                language(),
                "check.entryTimeout",
                &serde_json::json!({}),
                "实际入口检查超时",
            ),
        ));
    }
    let mut ip = snapshot["address"]["host"]
        .as_str()
        .ok_or_else(|| {
            failure::protocol(crate::localization::text(
                language(),
                "check.entryNotReady",
                &serde_json::json!({}),
                "入口未就绪",
            ))
        })?
        .parse::<std::net::IpAddr>()
        .map_err(|_| {
            failure::protocol(crate::localization::text(
                language(),
                "check.entryInvalid",
                &serde_json::json!({}),
                "入口无效",
            ))
        })?;
    if ip.is_unspecified() {
        ip = if ip.is_ipv4() {
            "127.0.0.1".parse().unwrap()
        } else {
            "::1".parse().unwrap()
        }
    }
    let port = snapshot["address"]["port"].as_u64().ok_or_else(|| {
        failure::protocol(crate::localization::text(
            language(),
            "check.entryNotReady",
            &serde_json::json!({}),
            "入口未就绪",
        ))
    })? as u16;
    let host = target["host"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 253)
        .ok_or_else(|| {
            failure::protocol(crate::localization::text(
                language(),
                "check.hostRequired",
                &serde_json::json!({}),
                "请输入检查目标主机",
            ))
        })?;
    let target_port = target["port"]
        .as_u64()
        .filter(|p| *p > 0 && *p <= 65535)
        .ok_or_else(|| {
            failure::protocol(crate::localization::text(
                language(),
                "check.portRequired",
                &serde_json::json!({}),
                "请输入检查目标端口",
            ))
        })? as u16;
    let mut socket = TcpStream::connect_timeout(&SocketAddr::new(ip, port), Duration::from_secs(2))
        .map_err(|e| failure::io(language(), e, FailureStage::Check))?;
    socket
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| failure::io(language(), e, FailureStage::Check))?;
    negotiate(
        &language,
        &mut socket,
        host,
        target_port,
        Duration::from_secs(12),
    )?;
    Ok(
        json!({"ok":true,"message":crate::localization::text(language(), "check.socksReachable", &serde_json::json!({}), "SOCKS5 入口与目标 TCP 可达"),"listenerId":listener}),
    )
}
fn read_frame(
    language: &dyn Fn() -> Language,
    socket: &mut TcpStream,
    bytes: &mut Vec<u8>,
    total: usize,
    deadline: Instant,
) -> Result<(), NetworkFailure> {
    let mut offset = bytes.len();
    bytes.resize(total, 0);
    while offset < total {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| {
                NetworkFailure::timeout(
                    FailureStage::Check,
                    &crate::localization::text(
                        language(),
                        "check.socksTimeout",
                        &serde_json::json!({}),
                        "SOCKS5 检查超时",
                    ),
                )
            })?;
        socket
            .set_read_timeout(Some(remaining))
            .map_err(|e| failure::io(language(), e, FailureStage::Check))?;
        match socket.read(&mut bytes[offset..]) {
            Ok(0) => {
                return Err(failure::protocol(crate::localization::text(
                    language(),
                    "check.socksResponseEnded",
                    &serde_json::json!({}),
                    "SOCKS5 响应提前结束",
                )))
            }
            Ok(n) => offset += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(NetworkFailure::timeout(
                    FailureStage::Check,
                    &crate::localization::text(
                        language(),
                        "check.socksTimeout",
                        &serde_json::json!({}),
                        "SOCKS5 检查超时",
                    ),
                ))
            }
            Err(e) => return Err(failure::io(language(), e, FailureStage::Check)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn serve(reply: Vec<u8>, interval: Duration) -> (TcpStream, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let task = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut greeting = [0; 3];
            peer.read_exact(&mut greeting).unwrap();
            assert_eq!(greeting, [5, 1, 0]);
            peer.write_all(&[5, 0]).unwrap();
            let mut request = [0; 12];
            peer.read_exact(&mut request).unwrap();
            assert_eq!(&request, b"\x05\x01\x00\x03\x05probe\x00\x50");
            for byte in reply {
                if !interval.is_zero() {
                    std::thread::sleep(interval);
                }
                if peer.write_all(&[byte]).is_err() {
                    break;
                }
            }
        });
        (socket, task)
    }
    #[test]
    fn reads_variable_binding_frames_without_consuming_body() {
        for frame in [
            vec![5, 0, 0, 1, 0, 0, 0, 0, 0, 0],
            [vec![5, 0, 0, 4], vec![0; 18]].concat(),
            vec![5, 0, 0, 3, 3, b'b', b'n', b'd', 0, 0],
        ] {
            let (mut socket, task) = serve([frame, b"tail".to_vec()].concat(), Duration::ZERO);
            negotiate(
                &|| Language::ZhCn,
                &mut socket,
                "probe",
                80,
                Duration::from_secs(1),
            )
            .unwrap();
            let mut tail = [0; 4];
            socket.read_exact(&mut tail).unwrap();
            assert_eq!(&tail, b"tail");
            task.join().unwrap();
        }
    }
    #[test]
    fn rejects_malformed_refused_and_truncated_responses() {
        for frame in [
            vec![4, 0, 0, 1],
            vec![5, 0, 1, 1],
            vec![5, 0, 0, 9],
            vec![5, 0, 0, 4, 0],
            vec![5, 5, 0, 1],
        ] {
            let (mut socket, task) = serve(frame.clone(), Duration::ZERO);
            let error = negotiate(
                &|| Language::ZhCn,
                &mut socket,
                "probe",
                80,
                Duration::from_secs(1),
            )
            .unwrap_err();
            if frame[1] == 5 {
                assert_eq!(
                    error.code,
                    sodeck_plugin_client::protocol::network::FailureCode::ConnectionRefused
                );
            }
            task.join().unwrap();
        }
    }
    #[test]
    fn check_failures_keep_the_source_cause_in_both_languages() {
        for (frame, en, zh) in [
            (
                vec![4, 0, 0, 1],
                "The SOCKS5 proxy response is invalid",
                "SOCKS5 代理响应无效",
            ),
            (
                vec![5, 0, 0, 9],
                "The SOCKS5 address type is invalid",
                "SOCKS5 地址类型无效",
            ),
            (
                vec![5, 0, 0, 4, 0],
                "The SOCKS5 response ended early",
                "SOCKS5 响应提前结束",
            ),
            (
                vec![5, 3, 0, 1],
                "The SOCKS5 proxy cannot reach the target network",
                "SOCKS5 代理无法到达目标网络",
            ),
        ] {
            for (language, expected) in [(Language::En, en), (Language::ZhCn, zh)] {
                let (mut socket, task) = serve(frame.clone(), Duration::ZERO);
                let error = negotiate(
                    &|| language,
                    &mut socket,
                    "probe",
                    80,
                    Duration::from_secs(1),
                )
                .unwrap_err();
                assert_eq!(error.message, expected);
                assert_eq!(
                    error.diagnostic,
                    (frame[1] == 3).then(|| "SOCKS5 REP 3".to_owned())
                );
                task.join().unwrap();
            }
        }
    }
    #[test]
    fn error_uses_the_current_language_after_waiting_for_the_peer() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let english = Arc::new(AtomicBool::new(false));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let switched = english.clone();
        let task = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            peer.read_exact(&mut [0; 3]).unwrap();
            switched.store(true, Ordering::SeqCst);
            peer.write_all(&[5, 255]).unwrap();
        });
        let language = || {
            if english.load(Ordering::SeqCst) {
                Language::En
            } else {
                Language::ZhCn
            }
        };
        let error =
            negotiate(&language, &mut socket, "probe", 80, Duration::from_secs(1)).unwrap_err();
        assert_eq!(error.message, "SOCKS5 authentication negotiation failed");
        assert_eq!(
            error.code,
            sodeck_plugin_client::protocol::network::FailureCode::ProtocolError
        );
        assert_eq!(error.stage, FailureStage::Negotiation);
        assert_eq!(error.diagnostic, None);
        task.join().unwrap();
    }
    #[test]
    fn drip_feed_does_not_reset_the_logical_response_deadline() {
        let (mut socket, task) = serve(
            [vec![5, 0, 0, 4], vec![0; 18]].concat(),
            Duration::from_millis(30),
        );
        let start = Instant::now();
        let error = negotiate(
            &|| Language::ZhCn,
            &mut socket,
            "probe",
            80,
            Duration::from_millis(180),
        )
        .unwrap_err();
        assert_eq!(
            error.code,
            sodeck_plugin_client::protocol::network::FailureCode::Timeout
        );
        assert!(
            start.elapsed() < Duration::from_millis(450),
            "deadline reset on partial read"
        );
        drop(socket);
        task.join().unwrap();
    }
}
fn negotiate(
    language: &dyn Fn() -> Language,
    socket: &mut TcpStream,
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<(), NetworkFailure> {
    let method = AuthenticationMethod::NO_AUTHENTICATION;
    socket
        .write_all(
            &socks5::encode(
                language(),
                ClientGreeting {
                    methods: vec![method].into_boxed_slice(),
                },
            )
            .map_err(failure::protocol)?,
        )
        .map_err(|e| failure::io(language(), e, FailureStage::Check))?;
    let mut bytes = Vec::new();
    read_frame(language, socket, &mut bytes, 2, Instant::now() + timeout)?;
    if socks5::decode::<ServerChoice>(language(), &bytes)
        .map_err(failure::protocol)?
        .method
        != method
    {
        return Err(failure::protocol(crate::localization::text(
            language(),
            "check.socksNegotiation",
            &serde_json::json!({}),
            "SOCKS5 协商失败",
        )));
    }
    let address = host
        .parse::<std::net::IpAddr>()
        .map(Address::from)
        .unwrap_or_else(|_| Address::from(host));
    socket
        .write_all(
            &socks5::encode(
                language(),
                Request {
                    command: CommandType::CONNECT,
                    address,
                    port,
                },
            )
            .map_err(failure::protocol)?,
        )
        .map_err(|e| failure::io(language(), e, FailureStage::Check))?;
    bytes.clear();
    let deadline = Instant::now() + timeout;
    read_frame(language, socket, &mut bytes, 4, deadline)?;
    if bytes[0] != VERSION || bytes[2] != 0 {
        return Err(failure::protocol(crate::localization::text(
            language(),
            "check.socksResponseInvalid",
            &serde_json::json!({}),
            "SOCKS5 代理响应无效",
        )));
    }
    if bytes[1] != 0 {
        return Err(failure::socks_failure(language(), bytes[1]));
    }
    let first = socks5::frame_len(language(), &bytes).map_err(failure::protocol)?;
    read_frame(language, socket, &mut bytes, first, deadline)?;
    let total = socks5::frame_len(language(), &bytes).map_err(failure::protocol)?;
    read_frame(language, socket, &mut bytes, total, deadline)?;
    socks5::decode::<Response>(language(), &bytes).map_err(failure::protocol)?;
    Ok(())
}
