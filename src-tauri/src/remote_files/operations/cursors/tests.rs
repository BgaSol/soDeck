use super::*;
use crate::remote_files::wire_tests::*;

fn cursor(session: Arc<Sftp>) -> Cursor {
    Cursor {
        batch: "batch".into(),
        context: context(),
        page: tokio::sync::Mutex::new(Page {
            reader: Reader::Remote {
                session,
                handle: HANDLE.to_vec().into(),
            },
            pending: VecDeque::new(),
            eof: false,
            touched: Instant::now(),
        }),
    }
}
fn operations() -> Operations {
    let ops = Operations::default();
    ops.batches
        .lock()
        .unwrap()
        .insert("batch".into(), context());
    ops
}
#[tokio::test]
async fn batch_end_removes_busy_cursor_and_rejects_late_registration() {
    let (_root, core) = test_core("zh-CN");
    let (session, mut server) = session().await;
    let ops = operations();
    ops.register_cursor(
        &core,
        "cursor".into(),
        cursor(session.clone()),
        &CancellationToken::new(),
    )
    .unwrap();
    let held = ops.cursors.lock().unwrap()["cursor"].clone();
    let page = held.page.lock().await;
    ops.end_batch("batch");
    assert!(
        ops.cursors.lock().unwrap().is_empty(),
        "busy pages must not leave a registration behind"
    );
    assert!(ops
        .register_cursor(
            &core,
            "late".into(),
            cursor(session.clone()),
            &CancellationToken::new()
        )
        .is_err());
    drop(page);
    drop(held);
    drop(session);
    closed(&mut server).await;
}
#[tokio::test]
async fn ending_batch_during_readdir_retires_original_channel_without_resurrection() {
    let (_root, core) = test_core("zh-CN");
    let (session, mut server) = session().await;
    let ops = Arc::new(operations());
    ops.register_cursor(
        &core,
        "cursor".into(),
        cursor(session.clone()),
        &CancellationToken::new(),
    )
    .unwrap();
    drop(session);
    let (arrived_tx, arrived_rx) = tokio::sync::oneshot::channel();
    let (resume_tx, resume_rx) = tokio::sync::oneshot::channel();
    let peer = tokio::spawn(async move {
        let request = packet(&mut server).await;
        assert_handle(&request, 12, HANDLE);
        arrived_tx.send(()).unwrap();
        resume_rx.await.unwrap();
        name(&mut server, &request, 101, false).await;
        closed(&mut server).await;
    });
    let worker_ops = ops.clone();
    let worker = tokio::spawn(async move {
        action(
            &core,
            &worker_ops,
            &context(),
            "batch",
            &json!({"kind":"next","cursor":"cursor"}),
        )
        .await
    });
    arrived_rx.await.unwrap();
    ops.end_batch("batch");
    resume_tx.send(()).unwrap();
    assert_eq!(worker.await.unwrap().unwrap_err().code, "expired");
    assert!(ops.cursors.lock().unwrap().is_empty());
    peer.await.unwrap();
}
#[tokio::test]
async fn cursor_error_expiry_and_close_release_only_owned_cursor() {
    let (_root, core) = test_core("zh-CN");
    for mode in ["error", "expiry", "close", "wrongBatch"] {
        let (session, mut server) = session().await;
        let ops = operations();
        let value = cursor(session.clone());
        if mode == "expiry" {
            value.page.lock().await.touched -= Duration::from_secs(121);
        }
        ops.register_cursor(&core, "cursor".into(), value, &CancellationToken::new())
            .unwrap();
        drop(session);
        let peer = tokio::spawn(async move {
            if mode == "error" {
                let request = packet(&mut server).await;
                assert_handle(&request, 12, HANDLE);
                status(&mut server, &request, StatusCode::Failure).await;
            }
            closed(&mut server).await;
        });
        let result = action(&core, &ops, &context(), if mode == "wrongBatch" {"other"} else {"batch"}, &json!({"kind":if mode == "close" || mode == "wrongBatch" {"closeCursor"}else{"next"},"cursor":"cursor"})).await;
        if mode == "wrongBatch" {
            assert!(ops.cursors.lock().unwrap().contains_key("cursor"));
            ops.retire_cursor("cursor", "batch", &context());
        } else {
            assert_eq!(result.is_ok(), mode == "close");
            assert!(ops.cursors.lock().unwrap().is_empty());
        }
        peer.await.unwrap();
    }
}
