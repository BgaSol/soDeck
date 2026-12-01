//! Owned, bounded remote name lookups on the existing authenticated session.
use super::*;
use crate::{
    execution_output::MemoryOutput,
    remote_execution::{self, Execution, ExecutionIo, Launch, Options},
    remote_program::resolve::{self, Adapter, ResultFrame},
};
use std::net::IpAddr;

fn failure(code: FailureCode, message: &str) -> NetworkFailure {
    NetworkFailure::new(code, FailureStage::TargetConnect, message)
}
pub(super) async fn lookup(
    l: &Arc<Listener>,
    s: &Arc<TcpStream>,
    host: String,
    deadline: Instant,
) -> Result<Vec<IpAddr>, NetworkFailure> {
    let permit = l
        .session
        .resolve_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| failure(FailureCode::ResourceLimit, "域名解析繁忙，请稍后重试"))?;
    let guard = l
        .tasks
        .enter()
        .map_err(|_| NetworkFailure::cancelled(FailureStage::TargetConnect))?;
    let cancel = s.cancel.child_token();
    let worker_cancel = cancel.clone();
    let listener = l.clone();
    let lease = s.lease.lock().unwrap().upgrade();
    let mut worker = tokio::spawn(async move {
        let (_guard, _permit, _lease) = (guard, permit, lease);
        lookup_owned(&listener, &host, deadline, &worker_cancel).await
    });
    let parent = l.session.cancellation();
    tokio::select! {biased;
        _=s.cancel.cancelled()=>{cancel.cancel();Err(NetworkFailure::cancelled(FailureStage::TargetConnect))},
        _=parent.cancelled()=>{cancel.cancel();Err(NetworkFailure::session_lost(FailureStage::TargetConnect))},
        _=tokio::time::sleep_until(deadline.into())=>{cancel.cancel();Err(failure(FailureCode::Timeout,"远端域名解析超时"))},
        result=&mut worker=>result.unwrap_or_else(|e|Err(failure(FailureCode::IoFailed,"解析任务异常结束").with_diagnostic(e))),
    }
}

async fn lookup_owned(
    l: &Arc<Listener>,
    host: &str,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<Vec<IpAddr>, NetworkFailure> {
    let adapter = l
        .session
        .resolver
        .get_or_try_init(|| async {
            for adapter in [Adapter::Posix, Adapter::Windows] {
                let result = execute(l, resolve::probe(adapter), deadline, cancel).await?;
                if matches!(resolve::decode(&result.0, result.1), Ok(ResultFrame::Ready)) {
                    return Ok(Some(adapter));
                }
            }
            Ok::<_, NetworkFailure>(None)
        })
        .await?;
    let adapter = adapter.ok_or_else(|| {
        failure(
            FailureCode::ForwardingUnsupported,
            "此服务器暂不支持限时域名解析；可使用目标 IP",
        )
    })?;
    let (bytes, code) = execute(l, resolve::command(adapter, host), deadline, cancel).await?;
    match resolve::decode(&bytes, code).map_err(|e| {
        failure(FailureCode::ProtocolError, "远端域名解析返回无效结果").with_diagnostic(e)
    })? {
        ResultFrame::Addresses(addresses) => Ok(addresses),
        ResultFrame::Timeout => Err(failure(FailureCode::Timeout, "远端域名解析超时")),
        ResultFrame::NotFound => Err(failure(
            FailureCode::TargetConnectFailed,
            "远端无法解析此域名",
        )),
        ResultFrame::Ready => Err(failure(
            FailureCode::ProtocolError,
            "远端域名解析返回无效状态",
        )),
    }
}

async fn execute(
    l: &Arc<Listener>,
    command: String,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<(Vec<u8>, u32), NetworkFailure> {
    if cancel.is_cancelled() || Instant::now() >= deadline {
        return Err(failure(FailureCode::Timeout, "远端域名解析超时"));
    }
    let (execution, input) = Execution::create_control(l.owner.clone(), cancel.child_token());
    let output = Arc::new(Mutex::new(MemoryOutput::new(resolve::LIMIT, false)));
    let guard = l
        .tasks
        .enter()
        .map_err(|_| NetworkFailure::cancelled(FailureStage::TargetConnect))?;
    let completion = remote_execution::collect(
        l.core.clone(),
        execution,
        input,
        l.session.clone(),
        Options {
            launch: Launch::Command(command),
            io: ExecutionIo::default(),
            started: Instant::now(),
            deadline: Some(deadline),
        },
        output.clone(),
        guard,
    )
    .await;
    if !completion.remote_ended() {
        // Unknown remote cleanup retains this lookup's permit and listener guard.
        l.session.cancellation().cancelled().await;
        return Err(NetworkFailure::session_lost(FailureStage::TargetConnect));
    }
    if let Some(error) = completion.error {
        let code = error.split(':').next().unwrap_or_default();
        let (code, message) = match code {
            "deadlineExceeded" => (FailureCode::Timeout, "远端域名解析超时"),
            "cancelled" => (FailureCode::Cancelled, "域名解析已取消"),
            "outputLimit" => (FailureCode::ProtocolError, "远端域名解析输出超限"),
            "resourceLimit" => (FailureCode::ResourceLimit, "SSH 通道资源不足"),
            _ => (
                FailureCode::ForwardingUnsupported,
                "此服务器暂不支持限时域名解析；可使用目标 IP",
            ),
        };
        return Err(failure(code, message).with_diagnostic(error));
    }
    let out = output.lock().unwrap();
    Ok((out.stdout.clone(), completion.exit_code.unwrap_or(u32::MAX)))
}
