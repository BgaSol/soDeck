//! Bounded commands and environment probes on the common remote runner.
use crate::{
    execution_output::MemoryOutput,
    remote_execution::{self, Execution, ExecutionIo, Launch, Options},
    resource_owner::Owner,
    resource_tasks::Tasks,
    workspaces::Context,
    AppCore,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
#[derive(Default)]
pub(crate) struct Executions(Mutex<Registry>);
#[derive(Default)]
struct Registry {
    tasks: HashMap<String, Arc<Task>>,
    watermarks: HashMap<String, (Owner, u64)>,
}
struct Task {
    owner: Owner,
    request: Start,
    cancel: CancellationToken,
    started: Instant,
    output: Mutex<Arc<Mutex<MemoryOutput>>>,
    current: Mutex<Option<Arc<Execution>>>,
    tasks: Arc<Tasks>,
    finished: AtomicBool,
    released: AtomicBool,
    ended: Mutex<Option<Instant>>,
    domain_error: Mutex<Value>,
    environment_ready: AtomicBool,
}
#[derive(Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    view_id: String,
    expected_context: Context,
    operation_id: String,
    sequence: String,
    command: String,
    timeout_ms: u64,
    #[serde(default = "output_budget")]
    max_output_bytes: usize,
    #[serde(default)]
    program_output: Option<String>,
    #[serde(skip)]
    environment_keys: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnvironmentStart {
    view_id: String,
    expected_context: Context,
    operation_id: String,
    sequence: String,
    timeout_ms: u64,
    #[serde(default)]
    keys: Vec<String>,
}
fn output_budget() -> usize {
    256 * 1024
}
#[derive(Debug)]
pub(crate) struct Error {
    pub code: &'static str,
    pub message: String,
}
fn error(code: &'static str, message: impl Into<String>) -> Error {
    Error {
        code,
        message: message.into(),
    }
}

fn watermark(owner: &Owner) -> String {
    format!(
        "{}/{}/{}/{}",
        owner.instance, owner.view, owner.context.connection_id, owner.context.generation
    )
}
impl Task {
    fn new(owner: Owner, request: Start) -> Self {
        let output = MemoryOutput::new(request.max_output_bytes, request.program_output.is_some());
        Self {
            owner,
            request,
            cancel: CancellationToken::new(),
            started: Instant::now(),
            output: Mutex::new(Arc::new(Mutex::new(output))),
            current: Mutex::new(None),
            tasks: Arc::new(Tasks::default()),
            finished: AtomicBool::new(false),
            released: AtomicBool::new(false),
            ended: Mutex::new(None),
            domain_error: Mutex::new(Value::Null),
            environment_ready: AtomicBool::new(false),
        }
    }

    fn stop(&self) {
        self.cancel.cancel();
        if let Some(ex) = self.current.lock().unwrap().as_ref() {
            ex.cancel.cancel();
        }
    }
    fn facts(&self) -> (Value, bool) {
        // The worker can still switch probes or replace the final output until
        // it publishes finished. Use one observation for state and pagination.
        let done = self.finished.load(Ordering::Acquire);
        let mut value = self
            .current
            .lock()
            .unwrap()
            .as_ref()
            .map(|ex| ex.snapshot())
            .unwrap_or_else(
                || json!({"execSent":false,"launchQueued":false,"remoteExitConfirmed":false}),
            );
        value["execSent"] = value["launchQueued"].clone();
        if !done {
            value["state"] = json!("running");
            value["error"] = Value::Null;
        } else {
            let domain = self.domain_error.lock().unwrap().clone();
            if !domain.is_null() {
                value["state"] = json!(match domain["code"].as_str() {
                    Some("cancelled") => "cancelled",
                    Some("timedOut" | "deadlineExceeded") => "timedOut",
                    _ => "failed",
                });
                value["error"] = domain;
            }
            if value["error"]["code"] == "deadlineExceeded" {
                value["error"]["code"] = json!("timedOut");
                value["state"] = json!("timedOut");
            }
        }
        if self.request.environment_keys.is_some()
            && !self.environment_ready.load(Ordering::Acquire)
        {
            value["exitCode"] = Value::Null;
            value["exitSignal"] = Value::Null;
            value["remoteExitConfirmed"] = json!(false);
        }
        (value, done)
    }
}
impl Executions {
    pub(crate) fn pending(&self, matches: impl Fn(&Owner) -> bool) -> usize {
        self.0
            .lock()
            .unwrap()
            .tasks
            .values()
            .filter(|t| matches(&t.owner) && t.tasks.active() > 0)
            .count()
    }
    pub(crate) fn reap(&self, now: Instant) -> Option<Instant> {
        reap(&mut self.0.lock().unwrap(), now)
    }
    pub(crate) fn stop(&self, matches: impl Fn(&Owner) -> bool) {
        for task in self
            .0
            .lock()
            .unwrap()
            .tasks
            .values()
            .filter(|task| matches(&task.owner))
        {
            task.stop();
        }
    }
    pub(crate) fn cancel(&self, matches: impl Fn(&Owner) -> bool) {
        let mut registry = self.0.lock().unwrap();
        registry.watermarks.retain(|_, (owner, _)| !matches(owner));
        registry.tasks.retain(|_, task| {
            if matches(&task.owner) {
                task.stop();
                task.released.store(true, Ordering::Release);
                task.tasks.close();
            }
            task.tasks.active() > 0 || !matches(&task.owner)
        });
    }
}
impl AppCore {
    pub(crate) fn session_request(
        self: &Arc<Self>,
        plugin: &str,
        instance: &str,
        method: &str,
        p: &Value,
    ) -> Result<Value, Error> {
        let text = |name: &str| {
            p[name]
                .as_str()
                .ok_or_else(|| error("invalidParams", format!("缺少 {name}")))
        };
        match method {
            "session.target.describe" => return self.describe_target(plugin, instance, p),
            "session.program.prepare" => return self.prepare_program(plugin, instance, p),
            _ => {}
        }
        if matches!(method, "session.exec.start" | "session.environment.start") {
            let request: Start = if method == "session.environment.start" {
                let r: EnvironmentStart = serde_json::from_value(p.clone())
                    .map_err(|e| error("invalidParams", e.to_string()))?;
                crate::remote_program::validate_keys(&r.keys)?;
                Start {
                    view_id: r.view_id,
                    expected_context: r.expected_context,
                    operation_id: r.operation_id,
                    sequence: r.sequence,
                    command: crate::remote_program::probe(&r.keys, true),
                    timeout_ms: r.timeout_ms,
                    max_output_bytes: crate::remote_program::ENVIRONMENT_OUTPUT_BUDGET,
                    program_output: None,
                    environment_keys: Some(r.keys),
                }
            } else {
                serde_json::from_value(p.clone())
                    .map_err(|e| error("invalidParams", e.to_string()))?
            };
            let sequence = decimal(&request.sequence)?;
            if request.command.is_empty()
                || request.command.len() > 16 * 1024
                || request.command.contains('\0')
                || request.operation_id.is_empty()
                || request.operation_id.len() > 128
                || !(1000..=30000).contains(&request.timeout_ms)
                || !(1..=1024 * 1024).contains(&request.max_output_bytes)
                || request
                    .program_output
                    .as_deref()
                    .is_some_and(|s| s != "startup-v1")
            {
                return Err(error("invalidParams", "命令任务参数超出范围"));
            }
            let owner = self
                .resource_owner(plugin, instance, &request.view_id)
                .map_err(|e| error("workspaceClosing", e))?;
            if owner.context != request.expected_context {
                return Err(error(
                    "staleContext",
                    crate::terminal::localization::text(
                        self.locale().language,
                        "staleContext",
                        &json!({}),
                        "连接代次已改变",
                    ),
                ));
            }
            let session = self
                .connection_session(&owner.context)
                .map_err(|e| error("staleContext", e))?;
            let admission = self
                .resource_admission(&owner)
                .map_err(|e| error("workspaceClosing", e))?;
            let mut registry = self.executions.0.lock().unwrap();
            reap(&mut registry, Instant::now());
            let key = watermark(&owner);
            for (id, task) in &registry.tasks {
                if watermark(&task.owner) == key
                    && task.request.operation_id == request.operation_id
                {
                    if task.request != request {
                        return Err(error(
                            "operationConflict",
                            crate::terminal::localization::text(
                                self.locale().language,
                                "operationConflict",
                                &json!({}),
                                "同一票据参数不同",
                            ),
                        ));
                    }
                    return Ok(json!({"taskId":id,"state":task.facts().0["state"]}));
                }
            }
            if registry
                .watermarks
                .get(&key)
                .is_some_and(|(_, n)| sequence <= *n)
            {
                return Err(error(
                    "operationExpired",
                    crate::terminal::localization::text(
                        self.locale().language,
                        "operationExpired",
                        &json!({}),
                        "旧任务票据已回收",
                    ),
                ));
            }
            let own: Vec<_> = registry
                .tasks
                .values()
                .filter(|t| t.owner.instance == instance)
                .collect();
            if registry
                .tasks
                .values()
                .filter(|t| !t.finished.load(Ordering::Acquire))
                .count()
                >= 8
                || own
                    .iter()
                    .filter(|t| !t.finished.load(Ordering::Acquire))
                    .count()
                    >= 4
                || own.len() >= 64
                || registry
                    .tasks
                    .values()
                    .map(|t| t.request.max_output_bytes)
                    .sum::<usize>()
                    + request.max_output_bytes
                    > 16 * 1024 * 1024
                || own
                    .iter()
                    .map(|t| t.request.max_output_bytes)
                    .sum::<usize>()
                    + request.max_output_bytes
                    > 8 * 1024 * 1024
            {
                return Err(error(
                    "resourceBusy",
                    crate::terminal::localization::text(
                        self.locale().language,
                        "taskLimit",
                        &json!({}),
                        "命令任务资源已满",
                    ),
                ));
            }
            if registry.watermarks.len() >= 4096 && !registry.watermarks.contains_key(&key) {
                return Err(error(
                    "resourceBusy",
                    crate::terminal::localization::text(
                        self.locale().language,
                        "viewLimit",
                        &json!({}),
                        "命令视图数量已满",
                    ),
                ));
            }
            let task = Arc::new(Task::new(owner, request));
            let guard = task
                .tasks
                .enter()
                .map_err(|e| error("workspaceClosing", e))?;
            let id = self.next_id();
            registry
                .watermarks
                .insert(key, (task.owner.clone(), sequence));
            registry.tasks.insert(id.clone(), task.clone());
            drop(registry);
            drop(admission);
            if self
                .resource_owner(plugin, instance, &task.owner.view)
                .is_err()
                || self.connection_session(&task.owner.context).is_err()
            {
                task.stop();
            }
            let core = Arc::downgrade(self);
            tauri::async_runtime::spawn(async move {
                run_commands(core.clone(), &task, session).await;
                *task.ended.lock().unwrap() = Some(Instant::now());
                drop(guard);
                task.finished.store(true, Ordering::Release);
                if let Some(core) = core.upgrade() {
                    core.wake_background();
                }
            });
            return Ok(json!({"taskId":id,"state":"running"}));
        }
        let task = {
            let mut registry = self.executions.0.lock().unwrap();
            reap(&mut registry, Instant::now());
            registry
                .tasks
                .get(text("taskId")?)
                .cloned()
                .ok_or_else(|| {
                    error(
                        "taskExpired",
                        crate::terminal::localization::text(
                            self.locale().language,
                            "taskReclaimed",
                            &json!({}),
                            "命令任务已回收",
                        ),
                    )
                })?
        };
        if task.owner.plugin != plugin || task.owner.instance != instance {
            return Err(error(
                "staleContext",
                crate::terminal::localization::text(
                    self.locale().language,
                    "taskOwned",
                    &json!({}),
                    "任务不属于此实例",
                ),
            ));
        }
        if task.released.load(Ordering::Acquire) {
            return Err(error(
                "taskExpired",
                crate::terminal::localization::text(
                    self.locale().language,
                    "taskReleased",
                    &json!({}),
                    "命令任务已释放",
                ),
            ));
        }
        match method {
            "session.exec.cancel" => {
                task.stop();
                Ok(json!({"state":task.facts().0["state"]}))
            }
            "session.exec.release" => {
                task.stop();
                task.released.store(true, Ordering::Release);
                self.wake_background();
                Ok(json!({"released":true}))
            }
            "session.exec.poll" => {
                let a = decimal(text("stdoutOffset")?)? as usize;
                let b = decimal(text("stderrOffset")?)? as usize;
                let (native, done) = task.facts();
                let output = task.output.lock().unwrap().clone();
                let output = output.lock().unwrap();
                let visible = task.request.environment_keys.is_none()
                    || task.environment_ready.load(Ordering::Acquire);
                let stdout = if visible {
                    output.stdout.as_slice()
                } else {
                    &[]
                };
                let stderr = if visible {
                    output.stderr.as_slice()
                } else {
                    &[]
                };
                if a > stdout.len() || b > stderr.len() {
                    return Err(error("invalidOffset", "输出偏移无效"));
                }
                let ae = (a + 8192).min(stdout.len());
                let be = (b + 8192).min(stderr.len());
                let mut value = json!({"state":native["state"],"stdout":{"dataBase64":STANDARD.encode(&stdout[a..ae]),"nextOffset":ae.to_string()},"stderr":{"dataBase64":STANDARD.encode(&stderr[b..be]),"nextOffset":be.to_string()},"outputComplete":done&&ae==stdout.len()&&be==stderr.len(),"exitCode":native["exitCode"],"exitSignal":native["exitSignal"],"error":native["error"],"remoteExitConfirmed":native["remoteExitConfirmed"],"execSent":native["execSent"],"elapsedMs":task.ended.lock().unwrap().unwrap_or_else(Instant::now).duration_since(task.started).as_millis() as u64,"outputLimitExceeded":native["error"]["code"]=="outputLimit"});
                value
                    .as_object_mut()
                    .unwrap()
                    .extend(output.startup().as_object().unwrap().clone());
                Ok(value)
            }
            _ => Err(error("unsupported", "未知会话方法")),
        }
    }
}
fn decimal(input: &str) -> Result<u64, Error> {
    if input.is_empty() || input.len() > 20 || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err(error("invalidParams", "序号必须是十进制整数"));
    }
    input
        .parse()
        .map_err(|_| error("invalidParams", "整数超出范围"))
}
fn reap(registry: &mut Registry, now: Instant) -> Option<Instant> {
    let mut next = None;
    registry.tasks.retain(|_, task| {
        if !task.finished.load(Ordering::Acquire) {
            return true;
        }
        if task.released.load(Ordering::Acquire) {
            return false;
        }
        let Some(ended) = *task.ended.lock().unwrap() else {
            return false;
        };
        let deadline = ended + Duration::from_secs(30);
        if deadline <= now {
            return false;
        }
        next = Some(next.map_or(deadline, |at: Instant| at.min(deadline)));
        true
    });
    next
}
async fn run_commands(
    core: std::sync::Weak<AppCore>,
    task: &Task,
    session: Arc<crate::connections::Session>,
) {
    let l = crate::terminal::localization::Localizer(core.clone());
    let commands = task
        .request
        .environment_keys
        .as_ref()
        .map(|keys| {
            vec![
                crate::remote_program::probe(keys, true),
                crate::remote_program::probe(keys, false),
            ]
        })
        .unwrap_or_else(|| vec![task.request.command.clone()]);
    for command in commands {
        if task.cancel.is_cancelled() {
            *task.domain_error.lock().unwrap() = json!({"code":"cancelled","message":l.text("commandCancelled", &json!({}), "命令已取消")});
            break;
        }
        let output = Arc::new(Mutex::new(MemoryOutput::new(
            task.request.max_output_bytes,
            task.request.program_output.is_some(),
        )));
        *task.output.lock().unwrap() = output.clone();
        let (execution, rx) = Execution::create_localized(task.owner.clone(), core.clone());
        *task.current.lock().unwrap() = Some(execution.clone());
        if task.cancel.is_cancelled() {
            execution.cancel.cancel();
        }
        let guard = match task.tasks.enter_localized(l.language()) {
            Ok(guard) => guard,
            Err(e) => {
                *task.domain_error.lock().unwrap() = json!({"code":"cancelled","message":e});
                break;
            }
        };
        let options = Options {
            launch: Launch::Command(command),
            io: ExecutionIo::default(),
            started: task.started,
            deadline: Some(task.started + Duration::from_millis(task.request.timeout_ms)),
        };
        let completion = remote_execution::collect(
            core.clone(),
            execution.clone(),
            rx,
            session.clone(),
            options,
            output.clone(),
            guard,
        )
        .await;
        if completion.error.is_some() {
            break;
        }
        let Some(keys) = &task.request.environment_keys else {
            return;
        };
        let mut output = output.lock().unwrap();
        if output.stderr.is_empty() {
            if let Some(code) = completion.exit_code {
                match crate::remote_program::parse_environment_localized(
                    l.language(),
                    &output.stdout,
                    keys,
                    code,
                ) {
                    Ok(value) => {
                        output.stdout = serde_json::to_vec(&value).unwrap();
                        output.stderr.clear();
                        task.environment_ready.store(true, Ordering::Release);
                        return;
                    }
                    Err(e) if e.starts_with("outputLimit:") => {
                        *task.domain_error.lock().unwrap() =
                            json!({"code":"outputLimit","message":e});
                        return;
                    }
                    Err(_) => {}
                }
            }
        }
        if completion.exit_signal.is_some() {
            *task.domain_error.lock().unwrap() = json!({"code":"unsupportedEnvironment","message":l.text("environmentExited", &json!({}), "环境探测异常退出")});
            return;
        }
    }
    if task.request.environment_keys.is_some()
        && task.domain_error.lock().unwrap().is_null()
        && task
            .current
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|ex| ex.snapshot()["error"].is_null())
    {
        *task.domain_error.lock().unwrap() = json!({"code":"unsupportedEnvironment","message":l.text("environmentUnsupported", &json!({}), "远端缺少受支持的程序启动环境")});
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn task() -> Arc<Task> {
        let owner = Owner {
            plugin: "plugin".into(),
            instance: "instance".into(),
            view: "view".into(),
            context: Context {
                workspace_id: "workspace".into(),
                server_id: "server".into(),
                connection_id: "connection".into(),
                generation: 1,
            },
        };
        let request = serde_json::from_value(json!({
            "viewId":owner.view, "expectedContext":owner.context,
            "operationId":"operation", "sequence":"1", "command":"test", "timeoutMs":100
        }))
        .unwrap();
        Arc::new(Task::new(owner, request))
    }

    #[test]
    fn probe_failure_and_output_completion_are_published_together() {
        let task = task();
        *task.domain_error.lock().unwrap() = json!({"code":"outputLimit"});
        let (pending, done) = task.facts();
        assert!(!done);
        assert_eq!(pending["state"], "running");
        assert!(pending["error"].is_null());

        task.finished.store(true, Ordering::Release);
        let (result, done) = task.facts();
        assert!(done);
        assert_eq!(result["state"], "failed");
        assert_eq!(result["error"]["code"], "outputLimit");
    }

    #[test]
    fn retention_waits_for_completion_and_releases_at_the_first_real_deadline() {
        let start = Instant::now();
        let mut registry = Registry::default();
        let running = task();
        registry.tasks.insert("running".into(), running.clone());
        running.released.store(true, Ordering::Release);
        assert_eq!(reap(&mut registry, start), None);
        assert!(registry.tasks.contains_key("running"));
        for (id, end) in [("older", 0), ("newer", 7)] {
            let finished = task();
            *finished.ended.lock().unwrap() = Some(start + Duration::from_secs(end));
            finished.finished.store(true, Ordering::Release);
            registry.tasks.insert(id.into(), finished);
        }
        let first = start + Duration::from_secs(30);
        let second = start + Duration::from_secs(37);
        assert_eq!(
            reap(&mut registry, start + Duration::from_secs(10)),
            Some(first)
        );
        running.finished.store(true, Ordering::Release);
        assert_eq!(reap(&mut registry, first), Some(second));
        assert_eq!(registry.tasks.len(), 1);
        assert!(registry.tasks.contains_key("newer"));
        registry.tasks["newer"]
            .released
            .store(true, Ordering::Release);
        assert_eq!(reap(&mut registry, first), None);
        assert!(registry.tasks.is_empty());
    }

    #[test]
    fn decimal_and_binary_output() {
        assert!(decimal("-1").is_err());
        assert!(decimal("18446744073709551616").is_err());
        assert_eq!(decimal("18446744073709551615").unwrap(), u64::MAX);
        assert_eq!(STANDARD.encode(b"fo"), "Zm8=");
        assert_eq!(STANDARD.encode([0, 255, 128]), "AP+A");
    }
}
