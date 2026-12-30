use super::*;
use crate::storage::{log_tests::row, LOG_BYTES};
use std::{fs, io::Write};

#[test]
fn stop_only_when_both_window_and_fallback_are_accounted_for() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("current");
    let mut out = File::create(&path).unwrap();
    for i in 0..5000 {
        serde_json::to_writer(&mut out, &row(i)).unwrap();
        writeln!(out).unwrap();
    }
    drop(out);
    let run = |fallback: &[&LogRecord], limit| {
        let mut opened = vec![];
        let filter = LogFilter::default();
        let mut reader = Scan::new(fallback, &filter, limit);
        opened.push(0);
        reader.file(File::open(&path));
        reader.older(&mut |i| {
            opened.push(i);
            Err(io::ErrorKind::NotFound.into())
        });
        let rows = reader.finish();
        assert_eq!(rows.len(), limit);
        opened
    };
    assert_eq!(run(&[&row(0), &row(4999)], PAGE), [0]);
    assert_eq!(run(&[], 5000), [0]);
    assert_eq!(run(&[&row(5001)], PAGE), [0, 1, 2, 3, 4]);
}

#[test]
fn rotation_restarts_once_even_when_a_rename_failed() {
    let root = tempfile::tempdir().unwrap();
    let logs = root.path().join("logs");
    let store = Mutex::new(Store::open(root.path().into()).unwrap());
    let rotate = |i| {
        File::create(logs.join("current.jsonl"))
            .unwrap()
            .set_len(LOG_BYTES)
            .unwrap();
        store.try_lock().unwrap().append_log(row(i));
    };
    let mut attempts = 0;
    let result = read_consistent(&store, |root, memory, _| {
        attempts += 1;
        if attempts == 1 {
            rotate(1);
        }
        query_logs(root, memory, &LogFilter::default(), PAGE)
    })
    .unwrap();
    assert_eq!(attempts, 2);
    assert_eq!(result[0].id, "r1");
    // A directory at the last file reliably fails remove_file.
    fs::create_dir(logs.join("4.jsonl")).unwrap();
    let failed = read_consistent(&store, |_, _, _| {
        attempts += 1;
        rotate(attempts);
        vec![]
    });
    assert!(failed.is_none());
    assert_eq!(attempts, 4);
    assert!(store.lock().unwrap().errors[3].is_some());
    fs::remove_dir(logs.join("4.jsonl")).unwrap();
    rotate(5);
    assert!(store.lock().unwrap().errors[3].is_none());
    let got = page(&store, &LogFilter::default(), None).unwrap();
    assert_eq!(
        got.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["r1", "r3", "r4", "r5"]
    );
}

fn write_rows(path: &Path, range: std::ops::Range<usize>) {
    let mut out = std::io::BufWriter::new(File::create(path).unwrap());
    for i in range {
        serde_json::to_writer(&mut out, &row(i)).unwrap();
        writeln!(out).unwrap();
    }
}

#[test]
fn reuse_rechecks_memory_current_file_and_complete_history() {
    let root = tempfile::tempdir().unwrap();
    let store = Mutex::new(Store::open(root.path().into()).unwrap());
    let logs = root.path().join("logs");
    let current = logs.join("current.jsonl");
    let old = logs.join("1.jsonl");
    let filter = LogFilter::default();
    let slot = Subscription::default();
    let check = |filter: &LogFilter, cached: Option<usize>| {
        let result = page(&store, filter, Some(slot.clone())).unwrap();
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            serde_json::to_value(page(&store, filter, None).unwrap()).unwrap()
        );
        assert_eq!(slot.lock().unwrap().as_ref().map(|h| h.rows.len()), cached);
        result
    };
    write_rows(&old, 0..30);
    write_rows(&current, 30..35);
    check(&filter, Some(30));
    // Keep an early duplicate which would otherwise displace a visible row.
    let mut duplicate = row(1);
    duplicate.received_at = u64::MAX;
    store.lock().unwrap().recent.push_back(Arc::new(duplicate));
    store.lock().unwrap().append_log(row(35));
    assert_eq!(check(&filter, Some(30)).len(), 36);
    write_rows(&current, 30..522);
    assert_eq!(check(&filter, Some(30)).len(), 500);
    write_rows(&old, 0..5);
    assert_eq!(check(&filter, Some(5)).len(), 497);
    check(
        &LogFilter {
            level: "warn".into(),
            ..Default::default()
        },
        Some(1),
    );
    check(
        &LogFilter {
            query: "x".repeat(4097),
            ..Default::default()
        },
        None,
    );
    fs::remove_file(&old).unwrap();
    check(&filter, Some(0));
    write_rows(&old, 0..501);
    check(&filter, None);
    fs::write(&old, b"invalid\n").unwrap();
    check(&filter, None);
    fs::write(&old, vec![b'x'; 16385]).unwrap();
    check(&filter, None);
    fs::remove_file(&current).unwrap();
    fs::remove_file(&old).unwrap();
    check(&filter, None);
    fs::create_dir(&current).unwrap();
    store.lock().unwrap().append_log(row(523));
    assert!(check(&filter, None).iter().any(|r| r.id == "r523"));
    fs::remove_dir(&current).unwrap();
    store.lock().unwrap().append_log(row(524));
    assert_eq!(check(&filter, Some(0)).len(), 4);
}

#[test]
fn append_during_query_does_not_block_or_restart_the_scan() {
    let root = tempfile::tempdir().unwrap();
    let store = Mutex::new(Store::open(root.path().into()).unwrap());
    let mut attempts = 0;
    let result = read_consistent(&store, |root, memory, _| {
        attempts += 1;
        store.try_lock().unwrap().append_log(row(1));
        query_logs(root, memory, &LogFilter::default(), PAGE)
    })
    .unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].id, "r1");
}
