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
use serde_json::{json, Value};
use std::{
    sync::{
        mpsc::{self, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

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
    let (output_tx, output_rx) = mpsc::sync_channel(256);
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
    let writer = rpc::spawn_writer(child.stdin.take().unwrap(), localizer.clone());
    let mut dispatcher = Dispatcher::new(
        Arc::downgrade(&core),
        id.into(),
        instance_id.into(),
        output_tx,
    );
    let supports_locale = sodeck_plugin_protocol::compatible(&initial.manifest.api_version, "2.3");
    let mut failure = core.plugin_data(id).and_then(|path| {
        let mut params = json!({"coreApiVersion":API_VERSION,"coreVersion":core.version(),"dataDirectory":path,"settings":core.settings_index(id)});
        if supports_locale { params["locale"] = json!(core.locale()); }
        queue_frame(&writer, json!({
        "jsonrpc":"2.0", "id":"initialize", "method":"initialize", "params":params
    }))}).err();
    let mut ready = Some(ready);
    let mut initialized = false;
    let mut stop_deadline = None;
    let mut stop_waiters = Vec::new();
    let mut forced = false;
    let mut exited_at: Option<Instant> = None;
    let mut sequence = 0_u64;
    let mut locale_applied = String::new();
    let mut locale_pending: Option<(String, String, Instant)> = None;
    let mut requests: std::collections::HashMap<
        String,
        (
            Instant,
            Option<Sender<Result<Value, sodeck_plugin_protocol::ApiError>>>,
            Option<crate::resource_tasks::Task>,
            super::Observation,
            bool,
        ),
    > = std::collections::HashMap::new();
    loop {
        if initialized && supports_locale && stop_deadline.is_none() {
            let current = core.locale();
            if locale_pending
                .as_ref()
                .is_some_and(|(_, _, deadline)| Instant::now() >= *deadline)
            {
                locale_pending = None;
            }
            if locale_pending.is_none() && locale_applied != current.revision {
                sequence += 1;
                let request_id = format!("locale-{sequence}");
                if queue_frame(&writer,json!({"jsonrpc":"2.0","id":request_id,"method":"locale.changed","params":current})).is_ok() {
                    locale_pending = Some((request_id,current.revision,Instant::now()+Duration::from_secs(2)));
                }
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
                        let _ = reply.send(Err(sodeck_plugin_protocol::ApiError::local(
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
                let _ = reply.send(Err(sodeck_plugin_protocol::ApiError::not_sent(
                    localizer.text("request.notSentTimeout", &json!({}), "插件请求已超时"),
                )));
            } else if stop_deadline.is_some()
                || !initialized
                || requests.len() >= 64
                || observation
                    .command
                    .as_ref()
                    .is_some_and(|command| !command.allowed(&core))
            {
                let _ = reply.send(Err(sodeck_plugin_protocol::ApiError::not_sent(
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
                        let _ = reply.send(Err(sodeck_plugin_protocol::ApiError::not_sent(e)));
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
                    let _ = reply.send(Err(localizer.timeout()));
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
        let exited = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                failure = Some(localizer.text(
                    "process.exitStatus",
                    &json!({"error":error.to_string()}),
                    "Unable to read the plugin exit status",
                ));
                None
            }
        };
        if let Some(status) = &exited {
            exited_at.get_or_insert_with(Instant::now);
            if stop_deadline.is_none() && failure.is_none() {
                failure = Some(localizer.text(
                    "process.unexpectedExit",
                    &json!({"status":status.to_string()}),
                    "The plugin exited unexpectedly",
                ));
            }
        }
        let expired = stop_deadline.is_some_and(|deadline| Instant::now() >= deadline);
        // Allow the pipe readers to deliver final diagnostics after process exit.
        let drain_complete = exited_at.is_none_or(|at| at.elapsed() >= Duration::from_millis(150));
        if (failure.is_some() || exited.is_some() || expired) && drain_complete {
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
                    let _ = reply.send(Err(sodeck_plugin_protocol::ApiError::local(
                        localizer.text(
                            "request.stoppedUnconfirmed",
                            &json!({}),
                            "插件通信已停止；原请求结果待确认",
                        ),
                    )));
                }
            }
            if expired && exited.is_none() {
                forced = true;
            }
            let cleanup = group.terminate();
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut ended = exited.is_some();
            while !ended && Instant::now() < deadline {
                ended = child.try_wait().is_ok_and(|status| status.is_some());
                if !ended {
                    thread::sleep(Duration::from_millis(10));
                }
            }
            if ended && cleanup.is_ok() {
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
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        match output_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(Output::Wake) => {}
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
                        let _ = reply.send(result);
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
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if stop_deadline.is_none() {
                    failure = Some(
                        localizer
                            .text("rpc.outputDisconnected", &json!({}), "插件输出管道已断开")
                            .into(),
                    );
                }
            }
        }
    }
}
