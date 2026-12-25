use super::*;

pub(super) async fn run(a: Arc<Attempt>, profile: Profile, keys: Arc<host_keys::HostKeys>) {
    let mut authenticated = profile.clone();
    let result = async {
        if let Some(previous) = &a.previous_endpoint {
            let node = profile.nodes.last().unwrap();
            let answer = a
                .ask(|id| Question::TargetChange {
                    id,
                    previous_endpoint: previous.clone(),
                    endpoint: format!("{}@{}", node.username, node.endpoint()),
                })
                .await?;
            if !matches!(answer, Answer::TargetChange { accept: true }) {
                return Err(Error::cancelled());
            }
        }
        route::connect(&mut authenticated, a.clone(), keys).await
    }
    .await;
    let mut connected = false;
    let outcome = match result {
        Ok(session) => {
            let session = Arc::new(session);
            // Reservations are reversible until persistence succeeds. Recheck inside admission
            // as well, since a reservation can arrive after the optimistic read.
            let accepted = loop {
                let Some(core) = a.core.upgrade() else {
                    break Err(Error::cancelled());
                };
                let changes = core.connections.configuration_changed.clone();
                let changed = changes.notified();
                if session.is_closed() || a.cancel.is_cancelled() || core.is_closing() {
                    break Err(Error::cancelled());
                }
                let blocked = core.ui_state().lifecycle.connection_reserved(
                    &profile.server_id,
                    &a.record_ids,
                    a.apply_operation.as_deref(),
                );
                if blocked {
                    drop(core);
                    tokio::select! { _=a.cancel.cancelled()=>{}, _=a.end.wait_end()=>{}, _=changed=>{} }
                    continue;
                }
                let result = core.adopt_connection(&a, &profile, &authenticated, session.clone());
                if result
                    .as_ref()
                    .is_err_and(|error| error.code == "configurationChanging")
                {
                    continue;
                }
                break result;
            };
            drop(profile);
            drop(authenticated);
            match accepted {
                Ok(_) => {
                    connected = true;
                    a.changed();
                    tokio::select! {
                        _=a.cancel.cancelled()=>{},
                        _=a.end.wait_end()=>a.end.closed(),
                    }
                    // The original error callback may follow is_closed(). Collect its actual completion
                    // within the existing close budget before freezing the record.
                    session.close().await;
                    Ok(())
                }
                Err(error) => {
                    session.close().await;
                    Err(error)
                }
            }
        }
        Err(error) => Err(error),
    };
    a.cancel.cancel();
    let session = a.session.lock().unwrap().take();
    drop(session);
    let Some(core) = a.core.upgrade() else {
        a.done.cancel();
        return;
    };
    let context = a.view().context;
    let record = if connected {
        context.clone().and_then(|context| {
            a.end.freeze(
                context,
                &a.route_snapshot,
                a.language(),
                &crate::app_version(),
            )
        })
    } else {
        None
    };
    let mut registry = core.connections.registry.lock().unwrap();
    let current = registry
        .attempt(&a.view().server_id)
        .is_some_and(|current| Arc::ptr_eq(current, &a));
    if current {
        let mut workbench = core.workbench_state();
        if let Some(context) = &context {
            if workbench.workspaces.validate_identity(context).is_ok() {
                let _ = workbench.workspaces.disconnected(context);
                workbench.commands.invalidate_context(
                    context,
                    &a.text("contextDisconnected", &serde_json::json!({}), "连接已断开"),
                );
                let _ =
                    core.shared_state
                        .set_scope_status(context, Some(false), None, Instant::now());
            }
        }
        if let Some(record) = &record {
            registry
                .current
                .get_mut(&record.context.server_id)
                .unwrap()
                .last_disconnection = Some(Arc::new(record.clone()));
        }
    }
    let view = {
        let mut state = a.state.lock().unwrap();
        state.reply = None;
        state.view.question = None;
        state.view.state = if connected {
            "disconnected"
        } else if outcome.as_ref().is_err_and(|e| e.code == "cancelled") {
            "cancelled"
        } else {
            "failed"
        }
        .into();
        state.view.error = if connected {
            record.as_ref().filter(|r| !r.intentional).map(|_| {
                Error::source(
                    "connectionLost",
                    "connectionLost",
                    serde_json::json!({}),
                    "远程连接已断开，可手动重连",
                )
                .localized(a.language())
            })
        } else {
            outcome.err().map(|mut error| {
                if error.stage.is_empty() {
                    error.stage = state.view.stage.clone();
                }
                error.localized(a.language())
            })
        };
        state.view.clone()
    };
    registry.freeze(&view, a.language());
    // A retry cannot be accepted before the old Context is marked disconnected.
    a.done.cancel();
    drop(registry);
    if current {
        core.notify_connection_change(&view.server_id);
        if context.is_some() {
            core.workspace_changed();
        }
    }
    if let Some(record) = &record {
        let message = format!(
            "{} · {} · {} · {}",
            a.text("sessionEnded", &serde_json::json!({}), "远程会话已结束"),
            record.target.name,
            record.target.endpoint,
            record.summary
        );
        core.log(None, if record.intentional {"info"} else {"warn"}, &message,
            Some(serde_json::json!({"serverId":view.server_id,"attemptId":view.attempt_id,"stage":view.stage,"code":view.error.as_ref().map(|e|&e.code),"reason":record.reason,"detectedAt":record.detected_at,"diagnostic":record.diagnostic})));
        if !record.intentional {
            let title = a.text(
                "end.messageTitle",
                &serde_json::json!({"name":record.target.name}),
                "{name} 的连接已断开",
            );
            let _ = core.publish(
                None,
                crate::model::PublishMessage {
                    title,
                    body: record.diagnostic.clone(),
                    level: "warning".into(),
                    notify: false,
                    dedupe_key: None,
                },
            );
        }
    } else {
        core.log(None, if view.state=="failed" {"warn"} else {"info"}, &a.text("attemptFinished",&serde_json::json!({}),"连接尝试已结束"),
            Some(serde_json::json!({"serverId":view.server_id,"attemptId":view.attempt_id,"code":view.error.as_ref().map(|e|&e.code),"stage":view.stage})));
    }
    a.changed();
}
