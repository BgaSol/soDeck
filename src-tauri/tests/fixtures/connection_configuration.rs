fn configuration_draft(f: &Fixture, server: &str, port: u16) -> Value {
    let mut draft = f.core.server_catalog()["servers"].as_array().unwrap().iter().find(|s| s["id"] == server).unwrap().clone();
    draft["port"] = json!(port);
    draft["authentication"] = json!({"type":"password","secret":{"action":"keep","remember":true}});
    json!({"op":"saveServer","draft":draft})
}

async fn apply_configuration(f: &Fixture, change: Value, decision: &str) -> sodeck::lifecycle::Operation {
    let revision = f.core.server_catalog()["revision"].as_u64().unwrap();
    let preview = f.core.preview_catalog_change(revision, serde_json::from_value(change.clone()).unwrap()).unwrap();
    let result = f.core.apply_connection_configuration("main", &format!("apply-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)), revision,
        serde_json::from_value(change).unwrap(), serde_json::from_value(preview["targets"].clone()).unwrap()).unwrap();
    let id = result["operation"]["id"].as_str().unwrap().to_owned();
    let op = f.core.close_status("main", &id).unwrap();
    for window in op.inputs.keys() { f.core.close_report_inputs(window, &id, op.input_round, json!({"surfaces":op.surfaces.get(window).cloned().unwrap_or_default()})).unwrap(); }
    until(|| f.core.close_status("main", &id).unwrap().phase == sodeck::lifecycle::Phase::Deciding).await;
    let op = f.core.close_status("main", &id).unwrap();
    f.core.close_decide("main", &id, op.decision_revision, decision).unwrap();
    let op = f.core.close_status("main", &id).unwrap();
    for window in op.inputs.keys() { f.core.close_report_inputs(window, &id, op.input_round, json!({})).unwrap(); }
    let mut answered = HashSet::new();
    until(|| {
        for v in f.core.connection_views() {
            if let Some(Question::HostKey { id, .. }) = &v.question {
                if answered.insert(id.clone()) { f.core.answer_connection(&v.window_id, &v.attempt_id, id, Answer::HostKey { accept:true }).unwrap(); }
            }
        }
        let op = f.core.close_status("main", &id).unwrap();
        matches!(op.phase, sodeck::lifecycle::Phase::Completed | sodeck::lifecycle::Phase::Failed | sodeck::lifecycle::Phase::Aborted) || op.phase == sodeck::lifecycle::Phase::Deciding && op.error.is_some() && op.decision.is_none()
    }).await;
    f.core.close_status("main", &id).unwrap()
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_save_replaces_actual_session_and_rejects_old_operations() {
    let f = Fixture::new();
    let a = SshServer::new().await;
    let b = SshServer::new().await;
    let id = f.server("127.0.0.1", a.addr.port(), json!([]));
    let old = connected(&f, &id).await.context.unwrap();
    let change = configuration_draft(&f, &id, b.addr.port());
    assert!(f.core.change_catalog(f.core.server_catalog()["revision"].as_u64().unwrap(), serde_json::from_value(change.clone()).unwrap()).is_err());
    assert!(f.core.workspace_projection("main").unwrap().workspaces[0].connected);
    let op = apply_configuration(&f, change, "discard").await;
    assert_eq!(op.phase, sodeck::lifecycle::Phase::Completed, "{:?}", op.error);
    assert!(op.configuration_apply.unwrap().saved);
    let current = f.core.connection_views().into_iter().find(|v| v.server_id == id).unwrap().context.unwrap();
    assert_eq!(current.generation, old.generation + 1);
    assert!(f.core.connection_probe(&old, "old-marker").await.is_err());
    f.core.connection_probe(&current, "new-marker").await.unwrap();
    assert!(!a.state.executions.lock().unwrap().iter().any(|command| command == b"new-marker"));
    assert!(b.state.executions.lock().unwrap().iter().any(|command| command == b"new-marker"));
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_cancel_keeps_old_config_and_connection() {
    let f = Fixture::new(); let a = SshServer::new().await;
    let id = f.server("127.0.0.1", a.addr.port(), json!([]));
    let old = connected(&f, &id).await.context.unwrap();
    let op = apply_configuration(&f, configuration_draft(&f, &id, 1), "cancel").await;
    assert_eq!(op.phase, sodeck::lifecycle::Phase::Aborted);
    assert!(!op.configuration_apply.unwrap().saved);
    assert_eq!(f.core.server_catalog()["servers"][0]["port"], a.addr.port());
    f.core.connection_probe(&old, "still-old").await.unwrap();
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_failure_retains_new_config_without_fallback() {
    let f = Fixture::new(); let a = SshServer::new().await;
    let id = f.server("127.0.0.1", a.addr.port(), json!([]));
    let old = connected(&f, &id).await.context.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap(); let port=listener.local_addr().unwrap().port(); drop(listener);
    let op = apply_configuration(&f, configuration_draft(&f, &id, port), "discard").await;
    assert_eq!(op.phase, sodeck::lifecycle::Phase::Completed, "{:?}",op.error);
    assert_eq!(op.configuration_apply.unwrap().targets[0].state, "failed");
    assert_eq!(f.core.server_catalog()["servers"][0]["port"], port);
    assert!(!f.core.workspace_projection("main").unwrap().workspaces[0].connected);
    assert!(f.core.connection_probe(&old,"must-not-send").await.is_err());
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_write_failure_never_stops_the_original_session() {
    let f = Fixture::new(); let a=SshServer::new().await; let b=SshServer::new().await;
    let id=f.server("127.0.0.1",a.addr.port(),json!([])); let context=connected(&f,&id).await.context.unwrap();
    let Some(block)=write_failure::block(f.path.join("servers.json")) else { return; };
    let op=apply_configuration(&f,configuration_draft(&f,&id,b.addr.port()),"discard").await;
    assert!(!op.configuration_apply.as_ref().unwrap().saved); assert!(op.error.is_some());
    drop(block);
    f.core.close_decide("main",&op.id,op.decision_revision,"cancel").unwrap();
    until(|| f.core.close_status("main",&op.id).unwrap().phase==sodeck::lifecycle::Phase::Aborted).await;
    assert_eq!(f.core.server_catalog()["servers"][0]["port"],a.addr.port());
    f.core.connection_probe(&context,"original-kept").await.unwrap();
    assert_eq!(b.state.auth.load(Ordering::Relaxed),0);
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_metadata_and_remember_changes_have_no_connection_impact() {
    let f=Fixture::new();let a=SshServer::new().await;let id=f.server("127.0.0.1",a.addr.port(),json!([]));
    let context=connected(&f,&id).await.context.unwrap();
    let revision=f.core.server_catalog()["revision"].as_u64().unwrap();
    let unchanged=configuration_draft(&f,&id,a.addr.port());
    assert_eq!(f.core.preview_catalog_change(revision,serde_json::from_value(unchanged.clone()).unwrap()).unwrap()["unchanged"],true);
    f.change(unchanged);assert_eq!(f.core.server_catalog()["revision"],revision);
    let mut remember=configuration_draft(&f,&id,a.addr.port());remember["draft"]["name"]=json!("new display name");remember["draft"]["authentication"]["secret"]["remember"]=json!(false);
    let preview=f.core.preview_catalog_change(revision,serde_json::from_value(remember.clone()).unwrap()).unwrap();assert_eq!(preview["targets"],json!([]));
    f.change(remember);assert_eq!(f.core.connection_views()[0].context.as_ref(),Some(&context));
    assert_eq!(f.disk()["servers"][0]["authentication"]["savedPassword"],Value::Null);
    f.core.connection_probe(&context,"metadata-still-live").await.unwrap();
    let mut password=configuration_draft(&f,&id,a.addr.port());password["draft"]["authentication"]["secret"]=json!({"action":"replace","value":"different","remember":false});
    let preview=f.core.preview_catalog_change(f.core.server_catalog()["revision"].as_u64().unwrap(),serde_json::from_value(password).unwrap()).unwrap();
    assert_eq!(preview["targets"][0]["serverId"],id);assert!(!preview.to_string().contains("different"));
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_shared_jump_affects_only_actual_route_users() {
    let f=Fixture::new();let jump=SshServer::new().await;let alternate=SshServer::new().await;let a=SshServer::new().await;let b=SshServer::new().await;let direct=SshServer::new().await;
    let j=f.server("127.0.0.1",jump.addr.port(),json!([]));
    let route=json!([{"kind":"ssh","id":"","serverId":j}]);
    let aid=f.server("127.0.0.1",a.addr.port(),route.clone());let bid=f.server("127.0.0.1",b.addr.port(),route);let did=f.server("127.0.0.1",direct.addr.port(),json!([]));
    let ac=connected(&f,&aid).await.context.unwrap();let bc=connected(&f,&bid).await.context.unwrap();let dc=connected(&f,&did).await.context.unwrap();
    let op=apply_configuration(&f,configuration_draft(&f,&j,alternate.addr.port()),"discard").await;
    assert_eq!(op.phase,sodeck::lifecycle::Phase::Completed,"{:?}",op.error);assert_eq!(op.configuration_apply.unwrap().targets.len(),2);
    assert_eq!(f.core.connection_views().iter().find(|v|v.server_id==did).unwrap().context.as_ref(),Some(&dc));
    for old in [&ac,&bc] { assert!(f.core.connection_probe(old,"stale").await.is_err()); }
    assert_eq!(alternate.state.auth.load(Ordering::Relaxed),2);
    let mut own_route=configuration_draft(&f,&j,alternate.addr.port());own_route["draft"]["route"]=json!([{"kind":"ssh","id":"","serverId":did}]);
    assert_eq!(f.core.preview_catalog_change(f.core.server_catalog()["revision"].as_u64().unwrap(),serde_json::from_value(own_route).unwrap()).unwrap()["targets"],json!([]));
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_retains_terminal_output_without_rebinding_its_owner() {
    let f=Fixture::new();let a=SshServer::new().await;let b=SshServer::new().await;let id=f.server("127.0.0.1",a.addr.port(),json!([]));
    let old=connected(&f,&id).await.context.unwrap();let (view,token,terminal)=terminal_fixture(&f);
    let mut output=subscribe(&f.core,"main",&token,&terminal).await;
    data_until(&f.core,"main",&token,&terminal,&mut output,"shell-1").await;
    let op=apply_configuration(&f,configuration_draft(&f,&id,b.addr.port()),"discard").await;
    assert_eq!(op.phase,sodeck::lifecycle::Phase::Completed,"{:?}",op.error);
    let state=f.core.ui_snapshot("main").unwrap();let retained=state["workspaces"][&old.workspace_id]["views"].as_array().unwrap().iter().find(|v|v["id"]==view).unwrap();
    assert_eq!(retained["context"],json!(old));assert_eq!(retained["endedTarget"]["port"],a.addr.port());
    assert!(td(&f.core,"main",&token,json!({"op":"write","id":terminal,"sequence":0,"data":b"must-not-send\r"})).await.is_err());
    let mounted=f.core.ui_attach("main",&view).unwrap();let next_token=mounted["surfaceId"].as_str().unwrap();f.core.ui_surface_ready("main",next_token).unwrap();
    let mut replay=subscribe(&f.core,"main",next_token,&terminal).await;
    data_until(&f.core,"main",next_token,&terminal,&mut replay,"shell-1").await;
    assert_eq!(b.state.shells.load(Ordering::Relaxed),0,"no old PTY is recreated on the new target");
    let facts=f.core.ui_event("main",next_token,json!({"rpc":"session.target.describe","params":{"expectedContext":old}})).unwrap(); assert_eq!(facts["target"]["port"],a.addr.port(),"{facts}");
    let c=SshServer::new().await;
    let op=apply_configuration(&f,configuration_draft(&f,&id,c.addr.port()),"discard").await;
    assert_eq!(op.phase,sodeck::lifecycle::Phase::Completed,"{:?}",op.error);
    let mounted=f.core.ui_attach("main",&view).unwrap();let token=mounted["surfaceId"].as_str().unwrap();f.core.ui_surface_ready("main",token).unwrap();
    let mut replay=subscribe(&f.core,"main",token,&terminal).await;
    data_until(&f.core,"main",token,&terminal,&mut replay,"shell-1").await;
    close_terminal_views(&f);
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_reconnect_keeps_secondary_owner_and_uses_initiator_for_questions() {
    let f=Fixture::new();let a=SshServer::new().await;let b=SshServer::new().await;let id=f.server("127.0.0.1",a.addr.port(),json!([]));
    f.core.workspace_state().register("secondary").unwrap();
    let old=connected_in(&f,&id,"secondary").await.context.unwrap();
    let op=apply_configuration(&f,configuration_draft(&f,&id,b.addr.port()),"discard").await;
    assert_eq!(op.phase,sodeck::lifecycle::Phase::Completed,"{:?}",op.error);
    let current=f.core.connection_views()[0].context.clone().unwrap();assert_eq!(current.workspace_id,old.workspace_id);assert_eq!(current.generation,2);
    assert!(f.core.workspace_projection("main").unwrap().workspaces.is_empty());
    assert_eq!(f.core.workspace_projection("secondary").unwrap().workspaces[0].context,current);
    assert_eq!(b.state.auth.load(Ordering::Relaxed),1);
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_partial_failure_can_retry_only_failed_server() {
    let f=Fixture::new();let jump=SshServer::new().await;let replacement=SshServer::new().await;let a=SshServer::new().await;let b=SshServer::new().await;
    for(host,destination)in [("a.internal",a.addr),("b.internal",b.addr)]{jump.state.routes.lock().unwrap().insert(host.into(),destination);}
    replacement.state.routes.lock().unwrap().insert("a.internal".into(),a.addr);
    let gateway=f.server("127.0.0.1",jump.addr.port(),json!([]));let route=json!([{"kind":"ssh","id":"","serverId":gateway}]);
    let aid=f.server("a.internal",22,route.clone());let bid=f.server("b.internal",22,route);
    connected(&f,&aid).await;connected(&f,&bid).await;
    let op=apply_configuration(&f,configuration_draft(&f,&gateway,replacement.addr.port()),"discard").await;
    assert_eq!(op.phase,sodeck::lifecycle::Phase::Completed,"{:?}",op.error);
    let targets=op.configuration_apply.unwrap().targets;assert_eq!(targets.iter().filter(|t|t.state=="connected").count(),1);assert_eq!(targets.iter().filter(|t|t.state=="failed").count(),1);
    let successful=f.core.connection_views().into_iter().find(|v|v.server_id==aid).unwrap().context.unwrap();
    replacement.state.routes.lock().unwrap().insert("b.internal".into(),b.addr);
    connected(&f,&bid).await;
    assert_eq!(f.core.connection_views().iter().find(|v|v.server_id==aid).unwrap().context.as_ref(),Some(&successful));
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_request_replay_keeps_exact_input_and_changed_impact_requires_review() {
    let f=Fixture::new();let a=SshServer::new().await;let b=SshServer::new().await;let id=f.server("127.0.0.1",a.addr.port(),json!([]));let context=connected(&f,&id).await.context.unwrap();
    let change=configuration_draft(&f,&id,b.addr.port());let revision=f.core.server_catalog()["revision"].as_u64().unwrap();
    let preview=f.core.preview_catalog_change(revision,serde_json::from_value(change.clone()).unwrap()).unwrap();
    let stale=f.core.apply_connection_configuration("main","stale",revision,serde_json::from_value(change.clone()).unwrap(),vec![]).unwrap();assert_eq!(stale["state"],"requiresReview");
    assert!(f.core.connection_configuration_request("main","stale").is_none());
    let apply=||f.core.apply_connection_configuration("main","same-request",revision,serde_json::from_value(change.clone()).unwrap(),serde_json::from_value(preview["targets"].clone()).unwrap());
    let accepted=apply().unwrap();assert_eq!(apply().unwrap()["operation"]["id"],accepted["operation"]["id"]);
    let changed=configuration_draft(&f,&id,1);assert!(f.core.apply_connection_configuration("main","same-request",revision,serde_json::from_value(changed).unwrap(),serde_json::from_value(preview["targets"].clone()).unwrap()).is_err());
    let op=f.core.connection_configuration_request("main","same-request").unwrap();f.core.close_decide("main",&op.id,op.decision_revision,"cancel").unwrap();
    until(||f.core.close_status("main",&op.id).unwrap().phase==sodeck::lifecycle::Phase::Aborted).await;
    f.core.connection_probe(&context,"unchanged").await.unwrap();
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_workspace_close_cancels_pending_new_connection_without_resurrection() {
    let f=Fixture::new();let a=SshServer::new().await;let b=SshServer::new().await;let id=f.server("127.0.0.1",a.addr.port(),json!([]));let old=connected(&f,&id).await.context.unwrap();
    let change=configuration_draft(&f,&id,b.addr.port());let revision=f.core.server_catalog()["revision"].as_u64().unwrap();
    let preview=f.core.preview_catalog_change(revision,serde_json::from_value(change.clone()).unwrap()).unwrap();
    let result=f.core.apply_connection_configuration("main","close-during-change",revision,serde_json::from_value(change).unwrap(),serde_json::from_value(preview["targets"].clone()).unwrap()).unwrap();
    let operation=result["operation"]["id"].as_str().unwrap();let op=f.core.close_status("main",operation).unwrap();
    for window in op.inputs.keys(){f.core.close_report_inputs(window,operation,op.input_round,json!({})).unwrap();}
    until(||f.core.close_status("main",operation).unwrap().phase==sodeck::lifecycle::Phase::Deciding).await;
    let op=f.core.close_status("main",operation).unwrap();f.core.close_decide("main",operation,op.decision_revision,"discard").unwrap();let op=f.core.close_status("main",operation).unwrap();
    for window in op.inputs.keys(){f.core.close_report_inputs(window,operation,op.input_round,json!({})).unwrap();}
    until(|| f.core.connection_views()[0].question.as_ref().is_some_and(|q|matches!(q,Question::HostKey{..}))).await;
    let close=f.core.close_fixture_prepare("main",sodeck::lifecycle::Target::Workspace{id:old.workspace_id.clone()}).unwrap();
    f.core.ui_close_finish(close["token"].as_str().unwrap(),serde_json::from_value(close["views"].clone()).unwrap(),"discard").unwrap();
    assert!(f.core.workspace_projection("main").unwrap().workspaces.is_empty());
    assert_eq!(f.core.server_catalog()["servers"][0]["port"],b.addr.port());assert_eq!(b.state.auth.load(Ordering::Relaxed),0);
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn configuration_requires_supported_views_and_confirmed_inputs_before_saving() {
    let f=Fixture::new();let a=SshServer::new().await;let b=SshServer::new().await;
    let id=f.server("127.0.0.1",a.addr.port(),json!([]));let old=connected(&f,&id).await.context.unwrap();
    let (_view,_token,_terminal)=terminal_fixture(&f);
    let change=configuration_draft(&f,&id,b.addr.port());let revision=f.core.server_catalog()["revision"].as_u64().unwrap();
    let preview=f.core.preview_catalog_change(revision,serde_json::from_value(change.clone()).unwrap()).unwrap();
    f.core.ui_state().definitions.get_mut("test.terminal:terminal").unwrap().definition.connection_change=None;
    let apply=|request|f.core.apply_connection_configuration("main",request,revision,serde_json::from_value(change.clone()).unwrap(),serde_json::from_value(preview["targets"].clone()).unwrap());
    assert!(apply("unsupported-view").is_err());
    assert!(f.core.connection_configuration_request("main","unsupported-view").is_none());
    f.core.connection_probe(&old,"unsupported-view-kept-old").await.unwrap();
    f.core.ui_state().definitions.get_mut("test.terminal:terminal").unwrap().definition.connection_change=Some("retain".into());
    let result=apply("unconfirmed-input").unwrap();let operation=result["operation"]["id"].as_str().unwrap();
    let op=f.core.close_status("main",operation).unwrap();
    f.core.close_report_inputs("main",operation,op.input_round,json!({"error":"last input unavailable","unconfirmed":true})).unwrap();
    until(||f.core.close_status("main",operation).unwrap().phase==sodeck::lifecycle::Phase::Deciding).await;
    let op=f.core.close_status("main",operation).unwrap();assert!(op.error.is_some());
    assert!(f.core.close_decide("main",operation,op.decision_revision,"discard").is_err());
    assert!(!f.core.close_status("main",operation).unwrap().configuration_apply.unwrap().saved);
    f.core.close_decide("main",operation,op.decision_revision,"cancel").unwrap();
    until(||f.core.close_status("main",operation).unwrap().phase==sodeck::lifecycle::Phase::Aborted).await;
    assert_eq!(f.core.server_catalog()["servers"][0]["port"],a.addr.port());
    f.core.connection_probe(&old,"unconfirmed-input-kept-old").await.unwrap();
    assert_eq!(b.state.auth.load(Ordering::Relaxed),0);
    close_terminal_views(&f);
}
