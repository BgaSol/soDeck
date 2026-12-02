//! One target connection budget, including remote lookup and late-open cleanup.
use super::*;
use std::net::IpAddr;
use std::sync::atomic::AtomicBool;

pub(super) async fn run(
    l: Arc<Listener>,
    s: Arc<TcpStream>,
    rx: mpsc::Receiver<Command>,
    host: String,
    port: u16,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let addresses = match host.parse::<IpAddr>() {
        Ok(ip) => Ok(vec![ip]),
        Err(_) => {
            super::resolve::lookup(
                &l,
                &s,
                host.clone(),
                deadline.min(Instant::now() + Duration::from_secs(3)),
            )
            .await
        }
    };
    let result = match addresses {
        Ok(addresses) => {
            let numeric = host.parse::<IpAddr>().is_ok();
            let mut result = Err(NetworkFailure::new(
                FailureCode::TargetConnectFailed,
                FailureStage::TargetConnect,
                &l.text("network.addressesEmpty", &json!({}), "没有可连接的目标地址"),
            ));
            for ip in addresses.into_iter().take(2) {
                let until = if numeric {
                    deadline
                } else {
                    deadline.min(Instant::now() + Duration::from_secs(3))
                };
                result = open(&l, &s, ip, port, until).await;
                if result.is_ok()
                    || result.as_ref().is_err_and(|e| {
                        !matches!(
                            e.code,
                            FailureCode::TargetConnectFailed | FailureCode::ConnectionRefused
                        )
                    })
                {
                    break;
                }
            }
            result
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(stream) if !s.cancel.is_cancelled() && !l.session.is_closed() => {
            s.state.lock().unwrap().state = "ready";
            super::runtime::serve(
                s,
                rx,
                Box::new(super::relay::Metered {
                    inner: stream,
                    listener: l,
                }),
                None,
            )
            .await;
        }
        Ok(_) => fail(&s, cancelled(l.language(), FailureStage::TargetConnect)),
        Err(error) => fail(&s, error),
    }
}

fn fail(s: &TcpStream, error: NetworkFailure) {
    let mut state = s.state.lock().unwrap();
    if state.state == "connecting" {
        state.state = "failed";
        state.failure = Some(error);
    }
}

async fn open(
    l: &Arc<Listener>,
    s: &TcpStream,
    ip: IpAddr,
    port: u16,
    deadline: Instant,
) -> Result<Stream, NetworkFailure> {
    let parent = l.session.cancellation();
    let started = AtomicBool::new(false);
    let opening = async {
        started.store(true, Ordering::Relaxed);
        l.session.open_tcp_ip(ip, port).await
    };
    tokio::pin!(opening);
    let failure = tokio::select! {biased;
        _=s.cancel.cancelled()=>cancelled(l.language(),FailureStage::TargetConnect),
        _=parent.cancelled()=>return Err(session_lost(l.language(),FailureStage::TargetConnect)),
        _=tokio::time::sleep_until(deadline.into())=>NetworkFailure::timeout(FailureStage::TargetConnect,&l.text("network.tcpTimeout",&json!({}),"目标 TCP 连接超时")),
        result=&mut opening=>return result.map(|c|Box::new(c.into_stream()) as Stream),
    };
    fail(s, failure.clone());
    // Retain an initiated open until its late channel is closed by both peers.
    if started.load(Ordering::Relaxed) {
        if let Ok(channel) = tokio::select! {biased;_=parent.cancelled()=>return Err(failure),result=&mut opening=>result}
        {
            l.session.close_unused_channel(channel).await;
        }
    }
    Err(failure)
}
