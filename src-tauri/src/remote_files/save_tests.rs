//! Controlled SFTP wire replies at the irreversible commit boundary.
use super::wire_tests::{packet, send, status};
use super::*;
use tokio::io::AsyncReadExt;

#[test]
fn ssh_strings_encode_byte_lengths_independently_of_character_count() {
    for text in ["", "/中文/🧪", &"x".repeat(4096)] {
        let mut bytes = Vec::new();
        ssh_string(&mut bytes, text).unwrap();
        assert_eq!(&bytes[..4], &(text.len() as u32).to_be_bytes());
        assert_eq!(&bytes[4..], text.as_bytes());
    }
}

#[test]
fn digest_hex_preserves_lowercase_and_leading_zeroes() {
    assert_eq!(
        digest(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        digest(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        digest(b"286"),
        "00328ce57bbc14b33bd6695bc8eb32cdf2fb5f3a7d89ec14a42825e15d39df60"
    );
}

async fn commit_reply_in(
    language: &str,
    code: Option<StatusCode>,
) -> Result<Option<FileAttributes>, SaveFailure> {
    let (_root, core) = wire_tests::test_core(language);
    let (client, mut server) = tokio::io::duplex(4096);
    let (arrived_tx, arrived_rx) = tokio::sync::oneshot::channel();
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    let peer = tokio::spawn(async move {
        assert_eq!(packet(&mut server).await[0], 1);
        send(&mut server, &[2, 0, 0, 0, 3]).await;
        let commit = packet(&mut server).await;
        assert_eq!(commit[0], 200);
        let mut expected = vec![];
        ssh_string(&mut expected, "posix-rename@openssh.com").unwrap();
        ssh_string(&mut expected, "/temporary").unwrap();
        ssh_string(&mut expected, "/destination").unwrap();
        assert_eq!(&commit[5..], expected);
        arrived_tx.send(()).unwrap();
        reply_rx.await.unwrap();
        let Some(code) = code else { return };
        status(&mut server, &commit, code).await;
        if code == StatusCode::Ok {
            let stat = packet(&mut server).await;
            assert_eq!(stat[0], 17);
            status(&mut server, &stat, StatusCode::Failure).await;
        } else if code == StatusCode::PermissionDenied {
            let remove = packet(&mut server).await;
            assert_eq!(remove[0], 13);
            let mut expected = vec![];
            ssh_string(&mut expected, "/temporary").unwrap();
            assert_eq!(
                &remove[5..],
                expected,
                "Only this job's temporary file may be removed"
            );
            status(&mut server, &remove, StatusCode::Ok).await;
        }
        // A disconnect/uncertain response must not trigger another rename or cleanup.
        let mut trailing = vec![];
        server.read_to_end(&mut trailing).await.unwrap();
        assert!(
            trailing.is_empty(),
            "Unexpected follow-up mutation: {trailing:?}"
        );
    });
    let raw = RawSftpSession::new_with_config(
        client,
        russh_sftp::client::Config {
            request_timeout_secs: 2,
            ..Default::default()
        },
    );
    raw.init().await.unwrap();
    let work = tokio::spawn(async move {
        let result = commit_file(&core, &raw, "/temporary", "/destination").await;
        let _ = raw.close_session();
        result
    });
    arrived_rx.await.unwrap();
    assert!(
        !work.is_finished(),
        "Sending the commit is not a completion receipt"
    );
    reply_tx.send(()).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), work)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), peer)
        .await
        .unwrap()
        .unwrap();
    result
}
async fn commit_reply(code: Option<StatusCode>) -> Result<Option<FileAttributes>, SaveFailure> {
    commit_reply_in("zh-CN", code).await
}

#[tokio::test]
async fn bilingual_commit_failures_keep_uncertainty_and_server_detail() {
    let english = commit_reply_in("en", Some(StatusCode::PermissionDenied))
        .await
        .unwrap_err();
    let chinese = commit_reply_in("zh-CN", Some(StatusCode::PermissionDenied))
        .await
        .unwrap_err();
    assert!(!english.unknown && !chinese.unknown);
    assert_eq!(english.message, "The server rejected the save: injected");
    assert_eq!(chinese.message, "服务器拒绝保存：injected");
    let english = commit_reply_in("en", None).await.unwrap_err();
    assert!(english.unknown);
    assert!(english.message.starts_with("The commit result is unknown. Check the server; the draft is preserved and must not be retried directly: "));
}

#[tokio::test]
async fn acknowledged_commit_survives_followup_stat_failure() {
    assert!(commit_reply(Some(StatusCode::Ok)).await.unwrap().is_none());
}
#[tokio::test]
async fn lost_commit_reply_is_unknown_and_never_retried() {
    assert!(commit_reply(None).await.unwrap_err().unknown);
    assert!(
        commit_reply(Some(StatusCode::ConnectionLost))
            .await
            .unwrap_err()
            .unknown
    );
}
#[tokio::test]
async fn explicit_commit_rejection_only_cleans_its_temporary_file() {
    assert!(
        !commit_reply(Some(StatusCode::PermissionDenied))
            .await
            .unwrap_err()
            .unknown
    );
}
