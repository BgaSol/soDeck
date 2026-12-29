use super::*;

#[cfg(feature = "test-fixtures")]
#[path = "../../tests/fixtures/sftp_commit.rs"]
mod sftp_commit;

pub(super) struct Sftp {
    pub(super) raw: RawSftpSession,
    pub(super) context: Context,
    pub(super) atomic: bool,
}
impl Drop for Sftp {
    fn drop(&mut self) {
        let _ = self.raw.close_session();
    }
}

impl Sftp {
    pub(super) async fn open(
        core: &AppCore,
        context: &Context,
        transports: &Arc<crate::resource_tasks::Tasks>,
    ) -> Result<Arc<Self>, String> {
        let session = core.connection_session(context)?;
        let channel = session.open_channel().await?;
        channel.request_subsystem(true, "sftp").await.map_err(err)?;
        let stream = crate::resource_tasks::TrackedStream {
            stream: channel.into_stream(),
            _task: transports.enter_localized(core.locale().language)?,
        };
        #[cfg(feature = "test-fixtures")]
        let stream = sftp_commit::observe(stream);
        let raw = RawSftpSession::new_with_config(
            stream,
            russh_sftp::client::Config {
                max_packet_len: 256 * 1024,
                max_concurrent_reads: 1,
                max_concurrent_writes: 1,
                request_timeout_secs: 20,
                ..Default::default()
            },
        );
        let init = raw.init().await.map_err(|e| {
            localization::text(
                core.locale().language,
                "session.sftpUnavailable",
                &json!({"detail":e.to_string()}),
                "服务器未提供可用 SFTP：{detail}",
            )
        })?;
        let atomic = init
            .extensions
            .get("posix-rename@openssh.com")
            .is_some_and(|v| v == "1");
        Ok(Arc::new(Self {
            raw,
            context: context.clone(),
            atomic,
        }))
    }
}
