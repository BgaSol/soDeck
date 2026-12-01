//! Private remote system-name lookup protocol. No local DNS or persistent remote helper.
use super::{posix, windows};
use std::net::IpAddr;

pub(crate) const HEADER: &str = "SODECK_RESOLVE_V1";
pub(crate) const LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Adapter {
    Posix,
    Windows,
}

pub(crate) fn probe(adapter: Adapter) -> String {
    match adapter {
        Adapter::Posix => format!("sh -c {}", posix::quote(r#"
case "$(uname -s)" in
 Linux) command -v getent >/dev/null || exit 125;;
 Darwin) command -v dscacheutil >/dev/null || exit 125;;
 *) exit 125;;
esac
for tool in mktemp sleep awk; do command -v "$tool" >/dev/null || exit 125; done
printf 'SODECK_RESOLVE_V1\nready\nEND\n'
"#)),
        Adapter::Windows => windows::encoded("powershell.exe", "[Console]::WriteLine('SODECK_RESOLVE_V1');[Console]::WriteLine('ready');[Console]::WriteLine('END');exit 0"),
    }
}

pub(crate) fn command(adapter: Adapter, host: &str) -> String {
    match adapter {
        Adapter::Posix => {
            let script = include_str!("resolve.sh").replace("__HOST__", &posix::quote(host));
            format!("sh -c {}", posix::quote(&script))
        }
        Adapter::Windows => {
            use base64::{engine::general_purpose::STANDARD, Engine};
            let script = include_str!("resolve.ps1").replace("__HOST__", &STANDARD.encode(host));
            windows::encoded("powershell.exe", &script)
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum ResultFrame {
    Ready,
    Addresses(Vec<IpAddr>),
    Timeout,
    NotFound,
}

pub(crate) fn decode(bytes: &[u8], exit_code: u32) -> Result<ResultFrame, &'static str> {
    if bytes.len() > LIMIT || exit_code != 0 {
        return Err("解析程序未正常结束");
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "解析结果不是 UTF-8")?;
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err("解析结果版本无效");
    }
    let status = lines.next().ok_or("缺少解析状态")?;
    let mut addresses = Vec::new();
    loop {
        match lines.next() {
            Some("END") => break,
            Some(line) if status == "ok" && addresses.len() < 8 => {
                let ip = line.parse::<IpAddr>().map_err(|_| "解析结果不是数字 IP")?;
                if addresses.contains(&ip) {
                    return Err("解析结果包含重复 IP");
                }
                addresses.push(ip);
            }
            _ => return Err("解析结果不完整或超出范围"),
        }
    }
    if lines.next().is_some() {
        return Err("解析结果包含额外内容");
    }
    match status {
        "ready" => Ok(ResultFrame::Ready),
        "timeout" => Ok(ResultFrame::Timeout),
        "notFound" => Ok(ResultFrame::NotFound),
        "ok" if !addresses.is_empty() => Ok(ResultFrame::Addresses(addresses)),
        _ => Err("解析状态无效"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_result_frames_preserve_both_address_families() {
        assert_eq!(
            decode(b"SODECK_RESOLVE_V1\nok\n127.0.0.1\n::1\nEND\n", 0).unwrap(),
            ResultFrame::Addresses(vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()])
        );
        for bytes in [
            "banner\nSODECK_RESOLVE_V1\nready\nEND\n",
            "SODECK_RESOLVE_V1\nok\nEND\n",
            "SODECK_RESOLVE_V1\nok\nname.invalid\nEND\n",
            "SODECK_RESOLVE_V1\nready\n",
            "SODECK_RESOLVE_V1\nok\n::1\n::1\nEND\n",
            "SODECK_RESOLVE_V1\nready\nEND\nextra\n",
        ] {
            assert!(decode(bytes.as_bytes(), 0).is_err(), "{bytes}");
        }
        assert!(decode(b"SODECK_RESOLVE_V1\nready\nEND\n", 1).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn native_posix_controller_reaps_slow_queries_and_preserves_arguments() {
        use std::{
            os::unix::fs::PermissionsExt,
            process::Command,
            time::{Duration, Instant},
        };
        let directory = tempfile::tempdir().unwrap();
        let tool = directory.path().join(if cfg!(target_os = "macos") {
            "dscacheutil"
        } else {
            "getent"
        });
        let script = r#"#!/bin/sh
for name; do :; done
printf '%s' "$$" > "$SODECK_RESOLVER_PID"
case "$name" in
 slow) exec sleep 30;;
 'quotes'*) printf '%s' "$name" > "$SODECK_RESOLVER_ARGUMENT";;
esac
printf '127.0.0.1 STREAM\n127.0.0.1 DGRAM\nipv6_address: ::1\n'
"#;
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let pid = directory.path().join("pid");
        let argument = directory.path().join("argument");
        let path = std::env::join_paths(
            std::iter::once(directory.path().to_path_buf())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let invoke = |host| {
            Command::new("sh")
                .args(["-c", &command(Adapter::Posix, host)])
                .env("PATH", &path)
                .env("SODECK_RESOLVER_PID", &pid)
                .env("SODECK_RESOLVER_ARGUMENT", &argument)
                .output()
                .unwrap()
        };
        let malicious = "quotes'; $(touch should-not-exist); \"$HOME";
        let out = invoke(malicious);
        assert_eq!(
            decode(&out.stdout, out.status.code().unwrap() as u32).unwrap(),
            ResultFrame::Addresses(vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()])
        );
        assert_eq!(std::fs::read_to_string(&argument).unwrap(), malicious);
        let start = Instant::now();
        let out = invoke("slow");
        assert_eq!(
            decode(&out.stdout, out.status.code().unwrap() as u32).unwrap(),
            ResultFrame::Timeout
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        let pid = std::fs::read_to_string(pid).unwrap();
        assert!(
            !Command::new("kill")
                .args(["-0", &pid])
                .status()
                .unwrap()
                .success(),
            "resolver survived controller exit"
        );
    }

    #[cfg(windows)]
    #[test]
    fn native_windows_controller_times_out_and_reaps_its_child() {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        let directory = tempfile::tempdir().unwrap();
        for program in [
            probe(Adapter::Windows),
            command(Adapter::Windows, "localhost"),
        ] {
            let output = Command::new("powershell.exe")
                .args(["-NoLogo", "-NoProfile", "-Command", &program])
                .creation_flags(0x08000000)
                .output()
                .unwrap();
            let frame = decode(&output.stdout, output.status.code().unwrap() as u32)
                .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stderr)));
            assert!(matches!(
                frame,
                ResultFrame::Ready | ResultFrame::Addresses(_)
            ));
        }
        let pid = directory.path().join("child-pid");
        let child = format!(
            "[IO.File]::WriteAllText('{}',[string]$PID);Start-Sleep -Seconds 30",
            pid.display().to_string().replace('\'', "''")
        );
        let script = include_str!("resolve.ps1")
            .lines()
            .map(|line| {
                if line.starts_with("$childScript=") {
                    format!("$childScript='{}'", child.replace('\'', "''"))
                } else {
                    line.into()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let output = Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-Command",
                &windows::encoded("powershell.exe", &script),
            ])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert_eq!(
            decode(&output.stdout, output.status.code().unwrap() as u32).unwrap(),
            ResultFrame::Timeout,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let pid = std::fs::read_to_string(pid).unwrap();
        let status = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                &format!("if(Get-Process -Id {pid} -ErrorAction SilentlyContinue){{exit 1}}"),
            ])
            .creation_flags(0x08000000)
            .status()
            .unwrap();
        assert!(status.success(), "resolver survived controller exit");
    }
}
