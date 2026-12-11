#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_records_the_remote_reason_without_replaying_requests() {
    let f = Fixture::new();
    let ssh = SshServer::new().await;
    let server = f.server("127.0.0.1", ssh.addr.port(), json!([]));
    let established = connected(&f, &server).await;
    ssh.stop.cancel();
    until(|| f.core.connection_views()[0].state == "disconnected").await;
    until(|| f.core.messages().len() == 1).await;
    let lines = std::fs::read_to_string(f.path.join("logs/current.jsonl")).unwrap();
    let ended = lines.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|record| record["fields"]["attemptId"] == established.attempt_id
            && record["fields"]["stage"] == "connected").unwrap();
    assert_eq!(ended["fields"]["reason"]["code"], "remoteDisconnect",
        "the server's explicit SSH disconnect must survive the core's end-to-end pipeline");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_survives_failed_retry_and_is_recorded_only_once() {
    let f = Fixture::new();
    let ssh = SshServer::new().await;
    let server = f.server("127.0.0.1", ssh.addr.port(), json!([]));
    let context = connected(&f, &server).await.context.unwrap();
    ssh.stop.cancel();
    until(|| f.core.connection_views()[0].state == "disconnected").await;
    until(|| f.core.messages().len() == 1).await;
    let original = serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap();
    assert_eq!(original["reason"]["code"], "remoteDisconnect");
    assert_eq!(original["route"][0]["endpoint"], format!("127.0.0.1:{}",ssh.addr.port()));
    assert!(!original.to_string().contains("secret"));
    f.core.reconnect_connection("main", &context).unwrap();
    until(|| f.core.connection_views()[0].state == "failed").await;
    for _ in 0..5 {
        assert_eq!(serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap(),original);
        assert_eq!(f.core.desktop_connection_views()[0].last_disconnection.as_ref().unwrap().context,context);
    }
    assert_eq!(f.core.messages().len(),1);
    assert_eq!(f.core.messages()[0].count,1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_manual_stop_and_reconnection_do_not_emit_a_fault() {
    let f = Fixture::new();
    let ssh = SshServer::new().await;
    let server = f.server("127.0.0.1", ssh.addr.port(), json!([]));
    let context = connected(&f, &server).await.context.unwrap();
    f.core.disconnect_connection("main", &context).unwrap();
    until(|| f.core.connection_views()[0].state == "disconnected").await;
    let record = serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap();
    assert_eq!(record["reason"]["code"],"manualDisconnect");
    assert_eq!(record["intentional"],true);
    assert!(f.core.messages().is_empty());
    let second = connected(&f, &server).await.context.unwrap();
    assert_eq!(second.generation,2);
    assert!(f.core.connection_disconnection(&context).is_err());
    assert!(f.core.reconnect_connection("main", &context).is_err());
    assert_eq!(f.core.connection_views()[0].context,Some(second));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_on_an_ssh_hop_retains_its_original_route() {
    let f = Fixture::new();
    let hop = SshServer::new().await;
    let target = SshServer::new().await;
    let first = f.server("127.0.0.1", hop.addr.port(), json!([]));
    let server = f.server("127.0.0.1", target.addr.port(), json!([{"kind":"ssh","serverId":first,"id":"hop"}]));
    let context = connected(&f, &server).await.context.unwrap();
    let handle = hop.state.handles.lock().unwrap()[0].clone();
    handle.disconnect(russh::Disconnect::ByApplication,"maintenance".into(),"en".into()).await.unwrap();
    until(|| f.core.connection_views().iter().any(|v|v.server_id==server&&v.state=="disconnected")).await;
    let record = serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap();
    assert_eq!(record["reason"]["code"],"remoteDisconnect");
    assert_eq!(record["reason"]["nodeIndex"],0);
    assert_eq!(record["reason"]["detail"],"maintenance");
    assert_eq!(record["route"].as_array().unwrap().len(),2);
    assert_eq!(record["target"]["endpoint"],format!("127.0.0.1:{}",target.addr.port()));
    until(|| hop.state.live.load(Ordering::Relaxed)==0&&target.state.live.load(Ordering::Relaxed)==0).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_captures_eof_reset_and_keepalive_through_the_real_transport() {
    for mode in [1,2,3] {
        let f=Fixture::new();
        let ssh=SshServer::new().await;
        f.core.connection_fixture_keepalive(Duration::from_millis(80));
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port=listener.local_addr().unwrap().port();
        let target=ssh.addr;
        let (stop,mut stopping)=tokio::sync::oneshot::channel::<()>();
        let (finish,finished)=tokio::sync::oneshot::channel();
        let relay=tokio::spawn(async move {
            let (mut local,_)=listener.accept().await.unwrap();
            let mut remote=TcpStream::connect(target).await.unwrap();
            tokio::select! {r=tokio::io::copy_bidirectional(&mut local,&mut remote)=>{r.unwrap();},_= &mut stopping=>{}}
            if mode==3 {
                // Preserve both sockets but stop delivering all packets after authentication.
                // A real SSH keepalive timeout must travel through Error::from and Handler.
                let mut bytes=[0;4096];
                loop { if local.read(&mut bytes).await.unwrap_or(0)==0 {break;} }
            } else if mode==2 {
                #[allow(deprecated)]
                local.set_linger(Some(Duration::ZERO)).unwrap();
            }
            drop(local);drop(remote);let _=finish.send(());
        });
        let server=f.server("127.0.0.1",port,json!([]));
        let context=connected(&f,&server).await.context.unwrap();
        stop.send(()).unwrap();
        until(||f.core.connection_views()[0].state=="disconnected").await;
        let record=serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap();
        assert_eq!(record["reason"]["code"],match mode{1=>"transportClosed",2=>"connectionReset",_=>"keepaliveTimeout"},"mode {mode}: {record}");
        if mode==2 {assert!(record["reason"]["systemCode"].is_number());}
        until(||f.core.messages().len()==1).await;
        finished.await.unwrap();relay.await.unwrap();
        until(||ssh.state.live.load(Ordering::Relaxed)==0).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_closed_workspace_cannot_be_reopened_by_a_stale_retry() {
    let f=Fixture::new();let ssh=SshServer::new().await;
    let server=f.server("127.0.0.1",ssh.addr.port(),json!([]));
    let context=connected(&f,&server).await.context.unwrap();
    f.core.disconnect_connection("main",&context).unwrap();
    until(||f.core.connection_views()[0].state=="disconnected").await;
    f.core.workspace_state().close("main",&context.workspace_id).unwrap();
    f.core.workspace_changed();
    assert!(f.core.connection_disconnection(&context).is_err());
    assert!(f.core.reconnect_connection("main",&context).is_err());
    assert!(f.core.workspace_projection("main").unwrap().workspaces.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_of_two_socks_routes_does_not_accuse_the_proxy() {
    let f=Fixture::new();let ssh=SshServer::new().await;
    let proxy=Socks::independent(ssh.addr,false).await;
    let proxy_id=f.proxy("127.0.0.1",proxy.addr.port(),false);
    let mut contexts=Vec::new();
    for name in ["first.invalid","second.invalid"] {
        let server=f.server(name,22,json!([{"kind":"socks5","id":"proxy","proxyId":proxy_id}]));
        contexts.push(connected(&f,&server).await.context.unwrap());
    }
    proxy.stop.cancel();
    until(||f.core.connection_views().iter().all(|v|v.state=="disconnected")).await;
    until(||f.core.messages().len()==2).await;
    for context in contexts {
        let record=serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap();
        assert!(matches!(record["reason"]["code"].as_str(),Some("transportClosed"|"connectionReset")),"{record}");
        assert_eq!(record["route"][0]["protocol"],"socks5");
        assert_eq!(record["reason"]["nodeIndex"],Value::Null);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_records_survive_result_cache_pressure_and_release_after_workspace_close() {
    let f=Fixture::new();let ssh=SshServer::new().await;let mut contexts=Vec::new();
    for _ in 0..66 {
        let server=f.server("127.0.0.1",ssh.addr.port(),json!([]));
        let context=connected(&f,&server).await.context.unwrap();
        f.core.disconnect_connection("main",&context).unwrap();
        until(||f.core.connection_views().iter().find(|v|v.server_id==server).unwrap().state=="disconnected").await;
        contexts.push(context);
    }
    for context in &contexts {assert!(f.core.connection_disconnection(context).is_ok());}
    for context in &contexts {f.core.workspace_state().close("main",&context.workspace_id).unwrap();}
    f.core.workspace_changed();
    assert!(contexts.iter().all(|context|f.core.connection_disconnection(context).is_err()));
    assert!(f.core.desktop_connection_views().len()<=64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnection_message_write_failure_does_not_block_end_or_diagnostics() {
    let f=Fixture::new();let ssh=SshServer::new().await;
    let server=f.server("127.0.0.1",ssh.addr.port(),json!([]));
    let context=connected(&f,&server).await.context.unwrap();
    let Some(_block)=write_failure::block(f.path.join("messages.json")) else {return;};
    ssh.stop.cancel();
    until(||f.core.connection_views()[0].state=="disconnected").await;
    let record=serde_json::to_value(f.core.connection_disconnection(&context).unwrap()).unwrap();
    assert_eq!(record["reason"]["code"],"remoteDisconnect");
    until(||ssh.state.live.load(Ordering::Relaxed)==0).await;
    assert!(!record["diagnostic"].as_str().unwrap().is_empty());
}
