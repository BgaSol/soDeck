//! Independent forward scan as used before the bounded reader. Do not share
//! windowing, matching or fallback logic with the implementation under test.
use super::*;
use std::{collections::HashSet, io::BufReader};

fn reference(root: &Path, fallback: &[LogRecord], f: &LogFilter, n: usize) -> Vec<LogRecord> {
    let matches = |r: &LogRecord| {
        (f.plugin_id.is_empty()
            || (f.plugin_id == "core" && r.source == "core")
            || r.plugin_id.as_deref() == Some(&f.plugin_id))
            && (f.level.is_empty() || r.level == f.level)
            && f.since.is_none_or(|v| r.received_at >= v)
            && f.until.is_none_or(|v| r.received_at <= v)
            && (f.query.is_empty() || r.message.to_lowercase().contains(&f.query.to_lowercase()))
    };
    let mut seen = HashSet::new();
    let mut result = VecDeque::new();
    for name in ["4", "3", "2", "1", "current"] {
        let Ok(file) = File::open(root.join(format!("logs/{name}.jsonl"))) else {
            continue;
        };
        let mut reader = BufReader::new(file);
        while let Ok(Some(bytes)) = crate::plugins::read_frame(&mut reader, 16384) {
            if let Ok(record) = serde_json::from_slice::<LogRecord>(&bytes) {
                if matches(&record) {
                    seen.insert(record.id.clone());
                    result.push_back(record);
                    if result.len() > n {
                        result.pop_front();
                    }
                }
            }
        }
    }
    result.extend(
        fallback
            .iter()
            .filter(|r| !seen.contains(&r.id) && matches(r))
            .cloned(),
    );
    let mut out = Vec::from(result);
    out.sort_by_key(|r| r.received_at);
    out.drain(..out.len().saturating_sub(n));
    out
}

pub(super) fn row(i: usize) -> LogRecord {
    LogRecord {
        id: format!("r{i}"),
        received_at: (i % 101) as u64,
        source: if i.is_multiple_of(3) {
            "core"
        } else {
            "plugin"
        }
        .into(),
        plugin_id: (!i.is_multiple_of(5)).then(|| "fixture".into()),
        instance_id: Some("test".into()),
        level: if i.is_multiple_of(17) { "warn" } else { "info" }.into(),
        message: format!("ÉDIT 日志 {i}"),
        fields: Some(serde_json::json!({"hidden":i})),
    }
}

fn check(root: &Path, memory: &[LogRecord], filter: &LogFilter, limit: usize) {
    let expected = reference(root, memory, filter, limit);
    let actual = query_logs(root, &memory.iter().collect::<Vec<_>>(), filter, limit);
    assert_eq!(expected.len(), actual.len());
    for (a, b) in expected.iter().zip(actual) {
        assert_eq!(
            serde_json::to_value(a).unwrap(),
            serde_json::to_value(b).unwrap()
        );
    }
}

#[test]
fn log_windows_match_forward_scan_at_both_limits() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    fs::create_dir(&logs).unwrap();
    for count in [0, 499, 500, 501, 4999, 5000, 5001] {
        for (index, name) in ["4", "3", "2", "1", "current"].iter().enumerate() {
            let mut out =
                std::io::BufWriter::new(File::create(logs.join(format!("{name}.jsonl"))).unwrap());
            for i in count * index / 5..count * (index + 1) / 5 {
                let mut record = row(i);
                if i == 5 {
                    record.id = "r4".into();
                }
                serde_json::to_writer(&mut out, &record).unwrap();
                writeln!(out).unwrap();
            }
        }
        for limit in [500, 5000] {
            check(dir.path(), &[], &LogFilter::default(), limit);
        }
    }
    let mut memory = vec![row(0), row(3), row(4), row(5000), row(5001), row(5001)];
    // Same ID, different payload. An early disk hit suppresses fallback
    // even after leaving the disk window, but only if that hit matched.
    memory[0].received_at = 9000;
    memory[0].message = "memory only".into();
    for input in [
        serde_json::json!({}),
        serde_json::json!({"pluginId":"core"}),
        serde_json::json!({"pluginId":"fixture","query":"édit 日"}),
        serde_json::json!({"since":0,"until":0}),
        serde_json::json!({"since":50,"until":99,"level":"warn"}),
        serde_json::json!({"query":"memory only"}),
        serde_json::json!({"query":"hidden"}),
    ] {
        let filter = serde_json::from_value(input).unwrap();
        check(dir.path(), &memory, &filter, 500);
    }
}

#[test]
fn log_window_respects_corrupt_file_boundaries_and_final_line() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    fs::create_dir(&logs).unwrap();
    let mut bytes = serde_json::to_vec(&row(0)).unwrap();
    bytes.resize(16383, b' ');
    bytes.extend_from_slice(b"\nmalformed\n");
    bytes.extend(vec![b'x'; 16384]);
    bytes.push(b'\n');
    bytes.extend(serde_json::to_vec(&row(2)).unwrap());
    fs::write(logs.join("2.jsonl"), bytes).unwrap();
    fs::write(
        logs.join("current.jsonl"),
        serde_json::to_vec(&row(3)).unwrap(),
    )
    .unwrap();
    check(
        dir.path(),
        &[row(0), row(1), row(4)],
        &LogFilter::default(),
        500,
    );
}

// Isolate parsing and selection from WebView IPC and the host's write path.
#[test]
#[ignore = "manual release-mode log benchmark"]
fn benchmark_log_reads() {
    let root = tempfile::tempdir().unwrap();
    let logs = root.path().join("logs");
    fs::create_dir(&logs).unwrap();
    for (index, name) in ["4", "3", "2", "1", "current"].iter().enumerate() {
        let mut file =
            std::io::BufWriter::new(File::create(logs.join(format!("{name}.jsonl"))).unwrap());
        for i in index * 25000..(index + 1) * 25000 {
            let mut bytes = serde_json::to_vec(&row(i)).unwrap();
            bytes.resize(372, b' ');
            bytes.push(b'\n');
            file.write_all(&bytes).unwrap();
        }
    }
    let recent: Vec<_> = (120000..125000).map(row).collect();
    let refs: Vec<_> = recent.iter().collect();
    let filter = LogFilter::default();
    check(root.path(), &recent, &filter, 500);
    let mut samples = [vec![], vec![]];
    for n in 0..=30 {
        for (index, values) in samples.iter_mut().enumerate() {
            let start = std::time::Instant::now();
            let result = if index == 0 {
                reference(root.path(), &recent, &filter, 500)
            } else {
                query_logs(root.path(), &refs, &filter, 500)
            };
            assert_eq!(result.len(), 500);
            if n > 0 {
                values.push(start.elapsed().as_micros());
            }
        }
    }
    for (name, mut values) in ["forward", "bounded"].into_iter().zip(samples) {
        values.sort_unstable();
        println!("{name} median={}us p95={}us", values[14], values[28]);
    }
}
