//! Parse remote text only; library records never leave this Linux adapter.
use super::*;
use procfs_core::{net::InterfaceDeviceStatus, process::MountInfo, DiskStats, FromBufRead};

pub(super) fn network(
    language: Language,
    text: &str,
    interfaces: &[Device],
) -> Result<Vec<Counter>, String> {
    let mut parsed = InterfaceDeviceStatus::from_buf_read(text.as_bytes())
        .map_err(|e| {
            t(
                language,
                "collector.networkFormat",
                json!({"e":e.to_string()}),
                "网卡计数格式无效：{e}",
            )
        })?
        .0;
    let mut rows = Vec::new();
    // The library returns a HashMap; source order determines the initial interface choice.
    for line in text.lines().skip(2) {
        let name = line
            .split_whitespace()
            .next()
            .and_then(|s| s.strip_suffix(':'))
            .ok_or(t(
                language,
                "collector.networkNameMissing",
                json!({}),
                "网卡计数缺少接口名",
            ))?;
        let record = parsed.remove(name).ok_or(t(
            language,
            "collector.networkMismatch",
            json!({}),
            "网卡计数接口重复或不一致",
        ))?;
        let device = interfaces
            .iter()
            .find(|v| v.name == name)
            .cloned()
            .unwrap_or_else(|| Device {
                id: name.into(),
                name: name.into(),
                ..Device::default()
            });
        rows.push(Counter {
            device,
            first: record.recv_bytes,
            second: record.sent_bytes,
            clock: None,
        });
        if rows.len() > 256 {
            return Err(t(
                language,
                "collector.networkCounterBudget",
                json!({}),
                "网络计数超过预算",
            ));
        }
    }
    if !parsed.is_empty() {
        return Err(t(
            language,
            "collector.networkInconsistent",
            json!({}),
            "网卡计数接口不一致",
        ));
    }
    Ok(rows)
}

pub(super) fn disks(language: Language, text: &str) -> Result<Vec<Counter>, String> {
    let records = DiskStats::from_buf_read(text.as_bytes()).map_err(|e| {
        t(
            language,
            "collector.diskFormat",
            json!({"e":e.to_string()}),
            "磁盘计数格式无效：{e}",
        )
    })?;
    let mut rows = Vec::new();
    for record in records.0 {
        if record.major < 0 || record.minor < 0 {
            return Err(t(
                language,
                "collector.diskIdInvalid",
                json!({}),
                "磁盘设备编号无效",
            ));
        }
        if record.name.starts_with("loop") || record.name.starts_with("ram") {
            continue;
        }
        rows.push(Counter {
            device: Device {
                id: format!("{}:{}", record.major, record.minor),
                name: limited(&record.name, 128),
                ..Device::default()
            },
            first: record.sectors_read.checked_mul(512).ok_or(t(
                language,
                "collector.diskOverflow",
                json!({}),
                "磁盘计数溢出",
            ))?,
            second: record.sectors_written.checked_mul(512).ok_or(t(
                language,
                "collector.diskOverflow",
                json!({}),
                "磁盘计数溢出",
            ))?,
            clock: None,
        });
        if rows.len() > 256 {
            return Err(t(
                language,
                "collector.diskBudget",
                json!({}),
                "磁盘设备超过预算",
            ));
        }
    }
    Ok(rows)
}

pub(crate) fn mounts(language: Language, text: &str) -> MountScan {
    let mut complete = !text.is_empty();
    let mut rows = Vec::new();
    for line in text.lines() {
        let parsed = (|| {
            let record = MountInfo::from_line(line).ok()?;
            if record.mnt_id < 0 {
                return None;
            }
            // procfs-core retains kernel escapes; treat these as remote POSIX strings on every client OS.
            let path = decode_escape(record.mount_point.to_str()?)?;
            let root = decode_escape(&record.root)?;
            let device = decode_escape(record.mount_source.as_deref().unwrap_or("none"))?;
            if !path.starts_with('/') || path.len() > 4096 {
                return None;
            }
            Some(Mount {
                identity: format!(
                    "{}:{}:{root}:{path}:{}:{device}",
                    record.mnt_id, record.majmin, record.fs_type
                ),
                path,
                device: device.clone(),
                capacity_identity: device,
                eligible: eligible(&record.fs_type),
                kind: Some(record.fs_type),
                read_only: Some(record.mount_options.contains_key("ro")),
                windows: false,
                system: false,
            })
        })();
        if let Some(record) = parsed {
            if rows.len() < 512 {
                rows.push(record);
            } else {
                complete = false;
            }
        } else {
            complete = false;
        }
    }
    MountScan {
        rows,
        complete,
        reason: (!complete).then(|| {
            t(
                language,
                "collector.mountinfoPartial",
                json!({}),
                "mountinfo 缺项、截断、编号越界或超过预算",
            )
        }),
    }
}

fn decode_escape(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            let digits = b.get(i + 1..i + 4)?;
            let n = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok()?;
            out.push(n);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    let value = String::from_utf8(out).ok()?;
    (!value.contains('\0')).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kernel_paths_are_decoded_once_without_client_path_normalization() {
        let scan = mounts(Language::ZhCn, "1 0 8:1 /root\\040dir /data\\134040\\040中文 ro shared:2 - ext4 /dev/a\\040b rw\n2 1 0:1 / /tmp rw - tmpfs none rw");
        assert!(scan.complete);
        assert_eq!(scan.rows[0].path, "/data\\040 中文");
        assert_eq!(
            scan.rows[0].identity,
            "1:8:1:/root dir:/data\\040 中文:ext4:/dev/a b"
        );
        assert_eq!(scan.rows[0].read_only, Some(true));
        assert_eq!(scan.rows[1].device, "none");
        for path in ["/bad\\xx", "/bad\\000", "/bad\\777", "relative"] {
            assert!(
                !mounts(
                    Language::ZhCn,
                    &format!("1 0 8:1 / {path} rw - ext4 /dev/a rw")
                )
                .complete
            );
        }
        assert!(!mounts(Language::ZhCn, "2147483648 0 8:1 / / rw - ext4 /dev/a rw").complete);
        assert!(!mounts(Language::ZhCn, "").complete);
        let text = (0..513)
            .map(|i| format!("{i} 0 8:1 / /{i} rw - ext4 /dev/a rw\n"))
            .collect::<String>();
        let scan = mounts(Language::ZhCn, &text);
        assert!(!scan.complete);
        assert_eq!(scan.rows.len(), 512);
    }
    #[test]
    fn library_counters_keep_order_units_identity_and_limits() {
        let line = |name: &str| format!("{name}: 100 1 0 0 0 0 0 0 200 1 0 0 0 0 0 0\n");
        let text = format!("header\nheader\n{}{}", line("z0"), line("a0"));
        let rows = network(
            Language::ZhCn,
            &text,
            &[Device {
                id: "confirmed".into(),
                name: "a0".into(),
                ..Device::default()
            }],
        )
        .unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| r.device.id.as_str())
                .collect::<Vec<_>>(),
            ["z0", "confirmed"]
        );
        assert_eq!((rows[0].first, rows[0].second), (100, 200));
        assert!(network(
            Language::ZhCn,
            &format!("header\nheader\n{}{}", line("a0"), line("a0")),
            &[]
        )
        .is_err());
        assert!(network(Language::ZhCn, "header\nheader\na: 1\n", &[]).is_err());
        let text = format!(
            "header\nheader\n{}",
            (0..257)
                .map(|i| line(&format!("eth{i}")))
                .collect::<String>()
        );
        assert!(network(Language::ZhCn, &text, &[]).is_err());
        let rows = disks(
            Language::ZhCn,
            "8 1 sda1 1 0 100 0 1 0 200 0 0 0 0 1 2 3 4 5 6\n7 0 loop0 1 0 1 0 1 0 1 0 0 0 0",
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].device.id, "8:1");
        assert_eq!((rows[0].first, rows[0].second), (51200, 102400));
        assert!(disks(Language::ZhCn, "-1 0 sda 1 0 1 0 1 0 1 0 0 0 0").is_err());
        assert!(disks(
            Language::ZhCn,
            "8 0 sda 1 0 18446744073709551615 0 1 0 1 0 0 0 0"
        )
        .unwrap_err()
        .contains("溢出"));
    }
}
