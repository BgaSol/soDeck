mod exit;
use super::{
    dispatch::Dispatcher,
    rpc::{self, queue_frame, spawn_reader, RpcError},
    Control, Instance, Output,
};
use crate::{
    core::{now, AppCore},
    model::PluginStatus,
    platform, API_VERSION,
};
use serde_json::json;
use std::{
    sync::{
        mpsc::{self, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

type Outbound = (
    Instant,
    Option<super::Reply>,
    Option<crate::resource_tasks::Task>,
    super::Observation,
    bool,
);

fn outbound_deadline<'a>(requests: impl Iterator<Item = &'a Outbound>) -> Option<Instant> {
    requests
        .filter_map(|(deadline, reply, _, _, expire)| {
            // A timed-out user call retains its task and receipt, not its timer.
            (reply.is_some() || *expire).then_some(*deadline)
        })
        .min()
}

pub(crate) fn supervise(
    core: Arc<AppCore>,
    instance: Arc<Instance>,
    control: Control,
    ready: Sender<Result<(), String>>,
) {
    let localizer = instance.localizer.clone();
    let initial = instance.view();
    let id = initial.manifest.id.as_str();
    let instance_id = initial.instance_id.as_deref().unwrap();
    core.log(
        Some((id, instance_id)),
        "info",
        &localizer.text("process.starting", &json!({}), "Starting plugin"),
        None,
    );
    let entry = initial.directory.join(&initial.manifest.entry);
    // Process creation is part of initialization. In particular, Windows may spend
    // seconds starting a newly built executable before the protocol loop begins.
    let init_deadline = Instant::now() + Duration::from_secs(5);
    let started = platform::spawn(&entry, &initial.directory).map_err(|error| {
        localizer.text(
            "process.spawn",
            &json!({"error":error.to_string()}),
            "Unable to start the plugin program",
        )
    });
    let (mut child, group) = match started {
        Ok(value) => value,
        Err(error) => {
            instance.update(&core, |v| {
                v.status = PluginStatus::Failed;
                v.error = Some(error.clone());
                v.cleanup_complete = true;
            });
            core.plugin_failure(id, instance_id, &error);
            let _ = ready.send(Err(error));
            return;
        }
    };
    instance.update(&core, |v| {
        v.pid = Some(child.id());
        v.started_at = Some(now());
    });
    let output_tx = &instance.output;
    spawn_reader(
        child.stdout.take().unwrap(),
        output_tx.clone(),
        false,
        localizer.clone(),
    );
    spawn_reader(
        child.stderr.take().unwrap(),
        output_tx.clone(),
        true,
        localizer.clone(),
    );
    let writer = rpc::spawn_writer(
        child.stdin.take().unwrap(),
        localizer.clone(),
        output_tx.clone(),
    );
    let mut child = exit::Watch::start(child, output_tx.clone());
    let mut dispatcher = Dispatcher::new(
        Arc::downgrade(&core),
        id.into(),
        instance_id.into(),
        output_tx.clone(),
    );
    let supports_locale = sodeck_plugin_protocol::compatible(&initial.manifest.api_version, "2.3");
    let initial_locale = core.locale();
    let mut failure = core.plugin_data(id).and_then(|path| {
        let mut params = json!({"coreApiVersion":API_VERSION,"coreVersion":core.version(),"dataDirectory":path,"settings":core.settings_index(id)});
        if supports_locale { params["locale"] = json!(initial_locale); }
        queue_frame(&writer, json!({
        "jsonrpc":"2.0", "id":"initialize", "method":"initialize", "params":params
    }))}).err();
    let mut ready = Some(ready);
    let mut initialized = false;
    let mut stop_deadline = None;
    let mut stop_waiters = Vec::new();
    let mut forced = false;
    let mut drain_started: Option<Instant> = None;
    let mut sequence = 0_u64;
    let mut locale_applied = initial_locale.revision;
    let mut locale_pending: Option<(String, String, Instant)> = None;
    let mut requests = std::collections::HashMap::<String, Outbound>::new();
    loop {
        if initialized && supports_locale && stop_deadline.is_none() && drain_started.is_none() {
            let current = core.locale();
            if locale_pending
                .as_ref()
                .is_some_and(|(_, revision, deadline)| {
                    *revision != current.revision || Instant::now() >= *deadline
                })
            {
                locale_pending = None;
            }
            if locale_pending.is_none() && locale_applied != current.revision {
                sequence += 1;
                let request_id = format!("locale-{sequence}");
                // A full normal writer queue retries on the same deadline as a missing ACK.
                let _ = queue_frame(
                    &writer,
                    json!({"jsonrpc":"2.0","id":request_id,"method":"locale.changed","params":current}),
                );
                locale_pending = Some((
                    request_id,
                    current.revision,
                    Instant::now() + Duration::from_secs(2),
                ));
            }
        }
        while let Ok(waiter) = control.stops.try_recv() {
            stop_waiters.push(waiter);
            if stop_deadline.is_none() {
                stop_deadline = Some(Instant::now() + Duration::from_secs(3));
                core.stop_connection_requests(id, instance_id);
                core.workbench_state()
                    .commands
                    .stop_instance(id, instance_id);
                core.shared_state
                    .stop_instance(id, instance_id, now(), Instant::now());
                for (_, reply, _, _, _) in requests.values_mut() {
                    if let Some(reply) = reply.take() {
                        reply.send(Err(sodeck_plugin_protocol::ApiError::local(
                            localizer.text(
                                "request.stopping",
                                &json!({}),
                                "插件正在停止；原请求结果待确认",
                            ),
                        )));
                    }
                }
                core.log(
                    Some((id, instance_id)),
                    "info",
                    &localizer.text("process.stopping", &json!({}), "Stopping plugin"),
                    None,
                );
                if let Err(error) = queue_frame(
                    &writer,
                    json!({"jsonrpc":"2.0","id":"shutdown","method":"shutdown","params":{}}),
                ) {
                    failure = Some(error);
                }
            }
        }
        for _ in 0..64 {
            let Ok(call) = control.calls.try_recv() else {
                break;
            };
            let super::Call {
                method,
                params,
                reply,
                deadline,
                task,
                mut observation,
                expire_at_deadline,
            } = call;
            if Instant::now() >= deadline {
                reply.send(Err(sodeck_plugin_protocol::ApiError::not_sent(
                    localizer.text("request.notSentTimeout", &json!({}), "插件请求已超时"),
                )));
            } else if stop_deadline.is_some()
                || drain_started.is_some()
                || !initialized
                || requests.len() >= 64
                || observation
                    .command
                    .as_ref()
                    .is_some_and(|command| !command.allowed(&core))
            {
                reply.send(Err(sodeck_plugin_protocol::ApiError::not_sent(
                    localizer.text("request.busyOrStopping", &json!({}), "插件忙碌或正在停止"),
                )));
            } else {
                sequence += 1;
                let key = format!("ui-{sequence}");
                match queue_frame(
                    &writer,
                    json!({"jsonrpc":"2.0","id":key,"method":method,"params":params}),
                ) {
                    Ok(()) => {
                        observation.sent();
                        requests.insert(
                            key,
                            (deadline, Some(reply), task, observation, expire_at_deadline),
                        );
                    }
                    Err(e) => {
                        reply.send(Err(sodeck_plugin_protocol::ApiError::not_sent(e)));
                    }
                }
            }
        }
        for frame in dispatcher.drain() {
            if let Err(error) = queue_frame(&writer, frame) {
                failure = Some(error);
            }
        }
        for (deadline, reply, _, _, _) in requests.values_mut() {
            if Instant::now() >= *deadline {
                if let Some(reply) = reply.take() {
                    reply.send(Err(localizer.timeout()));
                }
            }
        }
        requests.retain(|_, (deadline, _, _, _, expire)| !*expire || Instant::now() < *deadline);
        if !initialized && stop_deadline.is_none() && Instant::now() >= init_deadline {
            failure = Some(
                localizer
                    .text(
                        "process.initializeTimeout",
                        &json!({}),
                        "插件初始化超过 5 秒",
                    )
                    .into(),
            );
        }
        if let Some(result) = child.poll() {
            match result {
                Ok(status) => {
                    drain_started.get_or_insert_with(Instant::now);
                    if stop_deadline.is_none() && failure.is_none() {
                        failure = Some(localizer.text(
                            "process.unexpectedExit",
                            &json!({"status":status}),
                            "The plugin exited unexpectedly",
                        ));
                    }
                }
                Err(error) => {
                    failure = Some(localizer.text(
                        "process.exitStatus",
                        &json!({"error":error.to_string()}),
                        "Unable to read the plugin exit status",
                    ))
                }
            }
        }
        let expired = stop_deadline.is_some_and(|deadline| Instant::now() >= deadline);
        // Allow the pipe readers to deliver final diagnostics after process exit.
        let drain_complete =
            drain_started.is_none_or(|at| at.elapsed() >= Duration::from_millis(150));
        if (failure.is_some() || drain_started.is_some() || expired) && drain_complete {
            instance.update(&core, |v| v.status = PluginStatus::Stopping);
            core.stop_connection_requests(id, instance_id);
            core.workbench_state()
                .commands
                .stop_instance(id, instance_id);
            core.network
                .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
            core.terminals
                .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
            core.files
                .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
            core.command_processes
                .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
            core.content_exports
                .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
            core.executions
                .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
            core.shared_state
                .stop_instance(id, instance_id, now(), Instant::now());
            for (_, reply, _, _, _) in requests.values_mut() {
                if let Some(reply) = reply.take() {
                    reply.send(Err(sodeck_plugin_protocol::ApiError::local(
                        localizer.text(
                            "request.stoppedUnconfirmed",
                            &json!({}),
                            "插件通信已停止；原请求结果待确认",
                        ),
                    )));
                }
            }
            if expired && drain_started.is_none() {
                forced = true;
            }
            let cleanup = group.terminate();
            // Group termination must precede reaping on Unix to prevent PID reuse.
            if cleanup.is_ok() && child.reap(Duration::from_secs(2)) {
                requests.clear();
                let outcome = if let Some(reason) = &failure {
                    instance.update(&core, |v| {
                        v.status = PluginStatus::Failed;
                        v.error = Some(reason.clone());
                        v.cleanup_complete = true;
                        v.pid = None;
                    });
                    core.plugin_failure(id, instance_id, reason);
                    Err(reason.clone())
                } else {
                    instance.update(&core, |v| {
                        v.status = PluginStatus::Unloaded;
                        v.error = None;
                        v.cleanup_complete = true;
                        v.pid = None;
                    });
                    core.log(
                        Some((id, instance_id)),
                        if forced { "warn" } else { "info" },
                        &localizer.text(
                            if forced {
                                "process.forcedStop"
                            } else {
                                "process.stopped"
                            },
                            &json!({}),
                            "Plugin stopped",
                        ),
                        None,
                    );
                    Ok(())
                };
                // Fence resources created by a worker that raced the initial exit cleanup.
                core.network
                    .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
                core.terminals
                    .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
                core.files
                    .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
                core.command_processes
                    .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
                core.content_exports
                    .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
                core.executions
                    .cancel(|owner| owner.plugin == id && owner.instance == instance_id);
                if let Some(sender) = ready.take() {
                    let _ = sender.send(
                        outcome.clone().and(Err(localizer
                            .text(
                                "process.stoppedBeforeInitialize",
                                &json!({}),
                                "插件在初始化完成前已停止",
                            )
                            .into())),
                    );
                }
                for waiter in stop_waiters.drain(..) {
                    let _ = waiter.send(if failure.is_some() && stop_deadline.is_none() {
                        Ok(())
                    } else {
                        outcome.clone()
                    });
                }
                return;
            }
            let reason = localizer.text("process.exitUnconfirmed", &json!({"error":cleanup.err().map_or_else(|| localizer.text("process.stillExiting", &json!({}), "The process is still exiting"), |e| e.to_string())}), "The plugin exit is unconfirmed. Reload is blocked");
            instance.update(&core, |v| {
                v.status = PluginStatus::Failed;
                v.error = Some(reason.clone());
            });
            if let Some(sender) = ready.take() {
                let _ = sender.send(Err(reason.clone()));
            }
            for waiter in stop_waiters.drain(..) {
                let _ = waiter.send(Err(reason.clone()));
            }
            // Retain ownership until a subsequent stop or OS exit makes cleanup possible.
            failure = None;
            stop_deadline = Some(Instant::now() + Duration::from_secs(3));
            drain_started = None;
            continue;
        }
        // During the final drain, the exit deadline supersedes initialization,
        // locale, and shutdown. Retain deadlines for both directions of live RPC.
        let lifecycle = drain_started
            .map(|at| at + Duration::from_millis(150))
            .or(stop_deadline)
            .or((!initialized).then_some(init_deadline));
        let locale = locale_pending
            .as_ref()
            .filter(|_| stop_deadline.is_none() && drain_started.is_none())
            .map(|(_, _, at)| *at);
        let outbound = outbound_deadline(requests.values());
        let deadline = [lifecycle, locale, outbound, dispatcher.deadline()]
            .into_iter()
            .flatten()
            .min();
        let output = match deadline {
            Some(at) => control
                .output
                .recv_timeout(at.saturating_duration_since(Instant::now())),
            None => control.output.recv().map_err(Into::into),
        };
        match output {
            Err(mpsc::RecvTimeoutError::Timeout) | Ok(Output::Wake) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                failure = Some(localizer.text(
                    "rpc.outputDisconnected",
                    &json!({}),
                    "插件输出管道已断开",
                ));
            }
            Ok(Output::Diagnostic(text)) => {
                let _ = core.plugin_log(
                    id,
                    instance_id,
                    "info",
                    &text,
                    Some(json!({"stream":"stderr"})),
                );
            }
            Ok(Output::Broken(reason)) => {
                if stop_deadline.is_none() && failure.is_none() {
                    // The stdout reader may report EOF before the exit waiter.
                    // Give stderr the same bounded opportunity to flush in either order.
                    drain_started.get_or_insert_with(Instant::now);
                    failure = Some(reason);
                }
            }
            Ok(Output::Frame(frame)) => {
                if frame["jsonrpc"] != "2.0" {
                    failure = Some(
                        localizer
                            .text("rpc.version", &json!({}), "插件 RPC 必须使用 JSON-RPC 2.0")
                            .into(),
                    );
                    continue;
                }
                if frame.get("method").is_some() {
                    if !frame["method"].is_string()
                        || frame
                            .get("id")
                            .is_some_and(|id| !id.is_string() && !id.is_number())
                    {
                        failure = Some(
                            localizer
                                .text("rpc.method", &json!({}), "插件请求方法或请求 ID 无效")
                                .into(),
                        );
                        continue;
                    }
                    let request_id = frame.get("id").cloned();
                    let result = if initialized || frame["method"] == "settings.get" {
                        dispatcher.submit(frame)
                    } else {
                        Err(RpcError::execution(localizer.text(
                            "process.notInitialized",
                            &json!({}),
                            "插件尚未完成初始化",
                        )))
                    };
                    if let (Some(request_id), Err(error)) = (request_id, result) {
                        if let Err(error) = queue_frame(&writer, error.response(request_id)) {
                            if stop_deadline.is_none() {
                                failure = Some(error);
                            }
                        }
                    }
                } else if let Some((_, reply, _task, mut observation, _)) =
                    frame["id"].as_str().and_then(|key| requests.remove(key))
                {
                    observation.frame(&core, &frame);
                    let result = if frame.get("error").is_some() {
                        Err(serde_json::from_value::<sodeck_plugin_protocol::ApiError>(
                            frame["error"].clone(),
                        )
                        .unwrap_or_else(|_| {
                            sodeck_plugin_protocol::ApiError::local(localizer.text(
                                "rpc.invalidError",
                                &json!({}),
                                "Invalid RPC error response",
                            ))
                        }))
                    } else {
                        Ok(frame["result"].clone())
                    };
                    observation.complete(&result);
                    if let Some(reply) = reply {
                        reply.send(result);
                    }
                } else if locale_pending
                    .as_ref()
                    .is_some_and(|(id, _, _)| frame["id"] == *id)
                {
                    if frame.get("error").is_none() {
                        locale_applied = locale_pending.take().unwrap().1;
                    }
                } else if frame["id"] == "initialize" && !initialized {
                    if frame.get("error").is_some() {
                        failure = Some(localizer.text(
                            "process.initializeFailed",
                            &json!({"error":frame["error"]}),
                            "Plugin initialization failed",
                        ));
                    } else if frame["result"]["apiVersion"] != initial.manifest.api_version {
                        failure = Some(
                            localizer
                                .text(
                                    "process.apiMismatch",
                                    &json!({}),
                                    "插件初始化响应的 API 版本不匹配",
                                )
                                .into(),
                        );
                    } else if let Err(error) = crate::commands::confirm(
                        &initial.manifest,
                        &frame["result"],
                        localizer.language(),
                    ) {
                        failure = Some(error);
                    } else {
                        initialized = true;
                        if stop_deadline.is_none() {
                            if let Err(error) = core.shared_state.activate_instance(id, instance_id)
                            {
                                failure = Some(error.to_string());
                                continue;
                            }
                            instance.update(&core, |v| v.status = PluginStatus::Running);
                        }
                        core.log(
                            Some((id, instance_id)),
                            "info",
                            &localizer.text(
                                "process.initialized",
                                &json!({}),
                                "Plugin initialized",
                            ),
                            None,
                        );
                        if let Some(sender) = ready.take() {
                            let _ = sender.send(Ok(()));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{localization::Localizer, Observation, Reply};

    #[test]
    fn late_receipt_has_no_deadline_after_the_caller_is_released() {
        let now = Instant::now();
        let call = |at, expire| {
            (
                at,
                Some(Reply::default()),
                None,
                Observation {
                    localizer: Localizer(std::sync::Weak::new()),
                    completion: None,
                    command: None,
                },
                expire,
            )
        };
        let mut requests = vec![call(now, false)];
        assert_eq!(outbound_deadline(requests.iter()), Some(now));
        requests[0].1.take();
        assert_eq!(outbound_deadline(requests.iter()), None);
        let next = now + Duration::from_secs(1);
        requests.push(call(next, true));
        requests[1].1.take();
        assert_eq!(outbound_deadline(requests.iter()), Some(next));
    }

    #[test]
    fn calls_locale_and_stop_wake_the_same_idle_supervisor() {
        let root = tempfile::tempdir().unwrap();
        let core = AppCore::open(root.path().to_owned(), "test".into()).unwrap();
        let record=serde_json::from_value(json!({"directory":root.path(),"manifest":{
            "id":"test.wake","name":"wake","version":"1.0.0","apiVersion":API_VERSION,"entry":"test","target":"test"}})).unwrap();
        let (instance, control, _, _) =
            Instance::new(record, "first".into(), Arc::downgrade(&core));
        instance.view.lock().unwrap().status = PluginStatus::Running;
        core.instances
            .lock()
            .unwrap()
            .insert("test.wake".into(), instance.clone());
        let wake = || {
            assert!(matches!(
                control.output.recv_timeout(Duration::from_secs(1)),
                Ok(Output::Wake)
            ))
        };
        instance.enqueue_connection_change(json!({})).unwrap();
        wake();
        assert_eq!(
            control.calls.try_recv().unwrap().method,
            "connections.changed"
        );
        core.set_language("zh-CN").unwrap();
        wake();
        let _receiver = instance.stop().unwrap();
        wake();
        assert!(control.stops.try_recv().is_ok());
        assert!(control.output.try_recv().is_err());
        core.instances.lock().unwrap().clear();
    }
}
