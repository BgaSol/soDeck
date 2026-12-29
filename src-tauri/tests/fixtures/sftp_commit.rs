//! Test-only SFTP relay in front of the isolated OpenSSH channel. Hold the
//! selected reply after the server has acted. No instrumentation in release builds.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

async fn packet(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    input.read_exact(&mut header).await?;
    let size = u32::from_be_bytes(header) as usize;
    assert!((5..=1024 * 1024).contains(&size));
    let mut bytes = vec![0; 4 + size];
    bytes[..4].copy_from_slice(&header);
    input.read_exact(&mut bytes[4..]).await?;
    Ok(bytes)
}

fn field<'a>(data: &mut &'a [u8]) -> &'a [u8] {
    let size = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
    let (value, rest) = data[4..].split_at(size);
    *data = rest;
    value
}
fn denied(id: &[u8]) -> Vec<u8> {
    // SSH_FXP_STATUS, SSH_FX_PERMISSION_DENIED, empty detail and language.
    let mut bytes = vec![0, 0, 0, 17, 101];
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(&[0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0]);
    bytes
}
async fn hold(file: &Path) -> io::Result<()> {
    fs::write(file.with_extension("ready"), [])?;
    let start = Instant::now();
    while !file.with_extension("resume").exists() {
        if start.elapsed() >= Duration::from_secs(15) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Commit fixture timed out",
            ));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Ok(())
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

pub(super) fn observe<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    stream: S,
) -> impl AsyncRead + AsyncWrite + Unpin + Send {
    let Some(root) = std::env::var_os("SODECK_COMMIT_FIXTURE") else {
        return Box::new(stream) as Box<dyn Stream>;
    };
    let (client, peer) = tokio::io::duplex(256 * 1024);
    tokio::spawn(async move {
        if let Err(e) = relay(Path::new(&root), stream, peer).await {
            eprintln!("SFTP test relay: {e}");
        }
    });
    Box::new(client) as Box<dyn Stream>
}
async fn relay(
    root: &Path,
    mut server: impl AsyncRead + AsyncWrite + Unpin,
    mut client: tokio::io::DuplexStream,
) -> io::Result<()> {
    let mut writing = false;
    let mut committed = None;
    let mut temp = None;
    while let Ok(request) = packet(&mut client).await {
        let kind = request[4];
        let id = &request[5..9];
        let mut data = &request[9..];
        let rename = kind == 18 || (kind == 200 && field(&mut data) == b"posix-rename@openssh.com");
        if kind == 3 {
            let _path = field(&mut data);
            writing = u32::from_be_bytes(data[..4].try_into().unwrap()) & 2 != 0;
        }
        if kind == 13 {
            let name = field(&mut data);
            if let Some((ref source, ref marker)) = temp {
                if source == name {
                    fs::write(marker, [])?;
                }
            }
        }
        let source = rename.then(|| field(&mut data));
        let target = (rename || matches!(kind, 7 | 17)).then(|| {
            let raw = String::from_utf8_lossy(field(&mut data));
            // OpenSSH REALPATH returns /C:/... for a Windows drive.
            #[cfg(windows)]
            let raw = raw.trim_start_matches('/');
            PathBuf::from(raw.to_string())
        });
        let file = target.as_deref().filter(|p| p.parent() == Some(root));
        let mode = file
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("copy-").or_else(|| s.strip_prefix("save-")));
        if let (Some(source), Some(path), Some(_)) = (source, file, mode) {
            writing = false;
            fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(path.with_extension("requests"))?
                .write_all(b"1")?;
            temp = Some((source.to_vec(), path.with_extension("removed")));
            if mode == Some("reject") {
                client.write_all(&denied(id)).await?;
                continue;
            }
        }
        server.write_all(&request).await?;
        server.flush().await?;
        let mut response = packet(&mut server).await?;
        if kind != 1 {
            assert_eq!(&response[5..9], id);
        }
        if let (Some(path), Some(mode)) = (file, mode) {
            if rename {
                assert_eq!(response[4], 101);
                assert_eq!(response[9..13], [0; 4]);
                committed = Some(path.to_owned());
                match mode {
                    "lost" => return Ok(()),
                    "cancel" | "stop" | "switch" | "close" | "disconnect" => hold(path).await?,
                    _ => {}
                }
            } else if matches!(mode, "guard" | "batch") && writing {
                writing = false;
                hold(path).await?;
            } else if mode == "stat" && committed.as_deref() == Some(path) {
                response = denied(id);
            }
        }
        client.write_all(&response).await?;
    }
    Ok(())
}
