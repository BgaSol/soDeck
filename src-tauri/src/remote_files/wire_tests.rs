//! Controlled wire peers exercise application code with opaque handles and failures.
use super::*;
use tokio::io::{AsyncReadExt, DuplexStream};
pub(super) fn test_core(language: &str) -> (tempfile::TempDir, Arc<AppCore>) {
    let root = tempfile::tempdir().unwrap();
    let core = AppCore::open(root.path().join("data"), "0.0.0".into()).unwrap();
    core.set_language(language).unwrap();
    (root, core)
}
pub(super) const HANDLE: &[u8] = b"\0\xff\x80opaque";
pub(super) fn context() -> Context {
    Context {
        workspace_id: "workspace".into(),
        server_id: "server".into(),
        connection_id: "connection".into(),
        generation: 1,
    }
}
pub(super) async fn packet(stream: &mut DuplexStream) -> Vec<u8> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let n = stream.read_u32().await.unwrap() as usize;
        assert!(n <= 256 * 1024);
        let mut bytes = vec![0; n];
        stream.read_exact(&mut bytes).await.unwrap();
        bytes
    })
    .await
    .unwrap()
}
pub(super) async fn send(stream: &mut DuplexStream, bytes: &[u8]) {
    stream.write_u32(bytes.len() as u32).await.unwrap();
    stream.write_all(bytes).await.unwrap();
}
pub(super) fn string(bytes: &mut Vec<u8>, value: &[u8]) {
    bytes.extend_from_slice(&(value.len() as u32).to_be_bytes());
    bytes.extend_from_slice(value);
}
pub(super) async fn status(stream: &mut DuplexStream, request: &[u8], code: StatusCode) {
    let mut bytes = vec![101];
    bytes.extend_from_slice(&request[1..5]);
    bytes.extend_from_slice(&(code as u32).to_be_bytes());
    string(&mut bytes, b"injected");
    string(&mut bytes, b"en");
    send(stream, &bytes).await;
}
pub(super) async fn session() -> (Arc<Sftp>, DuplexStream) {
    let (client, mut server) = tokio::io::duplex(256 * 1024);
    let raw = RawSftpSession::new_with_config(
        client,
        russh_sftp::client::Config {
            request_timeout_secs: 1,
            ..Default::default()
        },
    );
    let (result, _) = tokio::join!(raw.init(), async {
        assert_eq!(packet(&mut server).await[0], 1);
        send(&mut server, &[2, 0, 0, 0, 3]).await;
    });
    result.unwrap();
    (
        Arc::new(Sftp {
            raw,
            context: context(),
            atomic: true,
        }),
        server,
    )
}
pub(super) fn assert_handle(request: &[u8], kind: u8, handle: &[u8]) {
    assert_eq!(request[0], kind);
    let length = u32::from_be_bytes(request[5..9].try_into().unwrap()) as usize;
    assert_eq!(&request[9..9 + length], handle);
}
pub(super) async fn closed(stream: &mut DuplexStream) {
    let mut remaining = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut remaining))
        .await
        .unwrap()
        .unwrap();
    assert!(
        remaining.is_empty(),
        "unexpected request after cleanup: {remaining:?}"
    );
}
pub(super) async fn name(stream: &mut DuplexStream, request: &[u8], count: u32, extended: bool) {
    let mut bytes = vec![104];
    bytes.extend_from_slice(&request[1..5]);
    bytes.extend_from_slice(&count.to_be_bytes());
    for n in 0..count {
        let filename = format!("file-{n}");
        string(&mut bytes, filename.as_bytes());
        string(&mut bytes, b"");
        bytes.extend_from_slice(&(if extended { 0x80000004u32 } else { 4 }).to_be_bytes());
        bytes.extend_from_slice(&0o100644u32.to_be_bytes());
        if extended {
            bytes.extend_from_slice(&1u32.to_be_bytes());
            string(&mut bytes, b"extension");
            string(&mut bytes, b"value");
        }
    }
    send(stream, &bytes).await;
}
#[tokio::test]
async fn read_failure_uses_language_at_receipt_and_preserves_recorded_result() {
    let (_root, core) = test_core("zh-CN");
    let (session, mut server) = session().await;
    let switched = core.clone();
    let peer = tokio::spawn(async move {
        let open = packet(&mut server).await;
        let mut bytes = vec![102];
        bytes.extend_from_slice(&open[1..5]);
        string(&mut bytes, HANDLE);
        send(&mut server, &bytes).await;
        let read = packet(&mut server).await;
        switched.set_language("en").unwrap();
        let mut bytes = vec![103];
        bytes.extend_from_slice(&read[1..5]);
        string(&mut bytes, b"");
        send(&mut server, &bytes).await;
        let close = packet(&mut server).await;
        assert_handle(&close, 4, HANDLE);
        status(&mut server, &close, StatusCode::Ok).await;
        closed(&mut server).await;
    });
    let failure = read_small(
        &core,
        &session.raw,
        "/literal 中文",
        &FileAttributes::default(),
        |_| {},
    )
    .await
    .unwrap_err();
    assert_eq!(
        failure,
        "The server returned an empty block before the file ended."
    );
    core.set_language("zh-CN").unwrap();
    assert_eq!(
        failure,
        "The server returned an empty block before the file ended."
    );
    let attrs = FileAttributes {
        size: Some((LIMIT + 1) as u64),
        ..Default::default()
    };
    assert_eq!(
        read_small(&core, &session.raw, "/literal 中文", &attrs, |_| {})
            .await
            .unwrap_err(),
        "文件超过 1 MiB，请下载后查看"
    );
    drop(session);
    peer.await.unwrap();
}
#[tokio::test]
async fn expired_browser_cursor_is_localized_without_discarding_directory_state() {
    let (_root, core) = test_core("en");
    let (session, mut server) = session().await;
    let mut state = State {
        session: Some(session),
        ..Default::default()
    };
    let params = json!({"next":true,"cursor":"expired"});
    let english = core
        .list_directory(&mut state, &params, &context())
        .await
        .unwrap_err();
    assert_eq!(
        english,
        "The directory cursor expired. Refresh this directory."
    );
    assert!(state.session.is_some());
    core.set_language("zh-CN").unwrap();
    assert_eq!(
        core.list_directory(&mut state, &params, &context())
            .await
            .unwrap_err(),
        "目录游标已失效，请刷新此目录"
    );
    assert_eq!(
        english,
        "The directory cursor expired. Refresh this directory."
    );
    drop(state);
    closed(&mut server).await;
}
#[tokio::test]
async fn small_read_keeps_binary_handle_and_closes_after_eof() {
    let (_root, core) = test_core("zh-CN");
    let (session, mut server) = session().await;
    let peer = tokio::spawn(async move {
        let open = packet(&mut server).await;
        assert_eq!(open[0], 3);
        let mut bytes = vec![102];
        bytes.extend_from_slice(&open[1..5]);
        string(&mut bytes, HANDLE);
        send(&mut server, &bytes).await;
        let read = packet(&mut server).await;
        assert_handle(&read, 5, HANDLE);
        let mut bytes = vec![103];
        bytes.extend_from_slice(&read[1..5]);
        string(&mut bytes, b"text");
        send(&mut server, &bytes).await;
        let read = packet(&mut server).await;
        assert_handle(&read, 5, HANDLE);
        status(&mut server, &read, StatusCode::Eof).await;
        let stat = packet(&mut server).await;
        assert_eq!(stat[0], 17);
        let mut bytes = vec![105];
        bytes.extend_from_slice(&stat[1..5]);
        bytes.extend_from_slice(&0u32.to_be_bytes());
        send(&mut server, &bytes).await;
        let close = packet(&mut server).await;
        assert_handle(&close, 4, HANDLE);
        status(&mut server, &close, StatusCode::Ok).await;
        closed(&mut server).await;
    });
    assert_eq!(
        read_small(
            &core,
            &session.raw,
            "/file",
            &FileAttributes::default(),
            |_| {}
        )
        .await
        .unwrap(),
        b"text"
    );
    drop(session);
    peer.await.unwrap();
}
#[tokio::test]
async fn browser_pages_keep_extended_entries_and_close_handle_once() {
    let root = tempfile::tempdir().unwrap();
    let core = AppCore::open(root.path().join("data"), "0.0.0".into()).unwrap();
    let (session, mut server) = session().await;
    let mut state = State {
        session: Some(session),
        ..State::default()
    };
    state.directories.insert(
        "cursor".into(),
        Directory {
            path: "/".into(),
            handle: Some(HANDLE.to_vec().into()),
            pending: VecDeque::new(),
        },
    );
    let peer = tokio::spawn(async move {
        let request = packet(&mut server).await;
        assert_handle(&request, 12, HANDLE);
        name(&mut server, &request, 101, true).await;
        let request = packet(&mut server).await;
        assert_handle(&request, 12, HANDLE);
        status(&mut server, &request, StatusCode::Eof).await;
        let request = packet(&mut server).await;
        assert_handle(&request, 4, HANDLE);
        status(&mut server, &request, StatusCode::Ok).await;
        closed(&mut server).await;
    });
    let params = json!({"next":true,"cursor":"cursor"});
    let first = core
        .list_directory(&mut state, &params, &context())
        .await
        .unwrap();
    assert_eq!(first["entries"].as_array().unwrap().len(), 100);
    assert_eq!(first["more"], true);
    let last = core
        .list_directory(&mut state, &params, &context())
        .await
        .unwrap();
    assert_eq!(last["entries"][0]["name"], "file-100");
    assert_eq!(last["entries"][0]["attrs"]["kind"], "file");
    assert_eq!(last["more"], false);
    assert!(state.directories.is_empty());
    drop(state);
    peer.await.unwrap();
}
#[test]
fn attributes_do_not_treat_special_types_as_files_or_directories() {
    for (mode, kind) in [
        (0o040000, "directory"),
        (0o100000, "file"),
        (0o120000, "link"),
        (0o140000, "other"),
        (0o010000, "other"),
        (0o020000, "other"),
        (0o060000, "other"),
    ] {
        let a = FileAttributes {
            permissions: Some(mode | 0o644),
            ..Default::default()
        };
        assert_eq!(attrs(&a)["kind"], kind, "mode {mode:o}");
    }
    assert_eq!(attrs(&FileAttributes::default())["kind"], "other");
}
#[tokio::test]
async fn read_failure_closes_opaque_handle_without_hiding_primary_error() {
    let (_root, core) = test_core("zh-CN");
    let (session, mut server) = session().await;
    let peer = tokio::spawn(async move {
        let open = packet(&mut server).await;
        let mut bytes = vec![102];
        bytes.extend_from_slice(&open[1..5]);
        string(&mut bytes, HANDLE);
        send(&mut server, &bytes).await;
        let read = packet(&mut server).await;
        assert_handle(&read, 5, HANDLE);
        status(&mut server, &read, StatusCode::PermissionDenied).await;
        let close = packet(&mut server).await;
        assert_handle(&close, 4, HANDLE);
        status(&mut server, &close, StatusCode::Failure).await;
        closed(&mut server).await;
    });
    let result = read_small(
        &core,
        &session.raw,
        "/file",
        &FileAttributes::default(),
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(result.contains("Permission denied"), "{result}");
    drop(session);
    peer.await.unwrap();
}
#[tokio::test]
async fn directory_close_is_idempotent_and_does_not_close_shared_session() {
    let (session, mut server) = session().await;
    let peer = tokio::spawn(async move {
        let close = packet(&mut server).await;
        assert_handle(&close, 4, HANDLE);
        status(&mut server, &close, StatusCode::Ok).await;
        let stat = packet(&mut server).await;
        assert_eq!(stat[0], 17);
        status(&mut server, &stat, StatusCode::NoSuchFile).await;
        closed(&mut server).await;
    });
    let mut directory = Directory {
        path: "/".into(),
        handle: Some(HANDLE.to_vec().into()),
        pending: VecDeque::new(),
    };
    directory.close(&session.raw).await;
    directory.close(&session.raw).await;
    assert!(
        matches!(session.raw.stat("/other").await,Err(Error::Status(s))if s.status_code==StatusCode::NoSuchFile)
    );
    drop(session);
    peer.await.unwrap();
}
#[tokio::test]
async fn read_side_disconnect_and_request_timeout_release_transport_tasks() {
    for disconnect in [true, false] {
        let tasks = Arc::new(crate::resource_tasks::Tasks::default());
        let (client, mut server) = tokio::io::duplex(64);
        let raw = RawSftpSession::new_with_config(
            crate::resource_tasks::TrackedStream {
                stream: client,
                _task: tasks.enter().unwrap(),
            },
            russh_sftp::client::Config {
                request_timeout_secs: 1,
                ..Default::default()
            },
        );
        let (request, _) = tokio::join!(raw.stat("/file"), async {
            assert_eq!(packet(&mut server).await[0], 17);
            if disconnect {
                server.shutdown().await.unwrap();
            }
        });
        assert!(request.is_err());
        if disconnect {
            assert!(raw.stat("/new").await.is_err());
        }
        raw.close_session().unwrap_or(());
        drop(raw);
        drop(server);
        tasks.close();
        tokio::time::timeout(Duration::from_secs(3), async {
            while !tasks.finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
}
