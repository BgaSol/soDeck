//! Read newest files first, but never reverse the lines of a file: a bad
//! frame terminates that file, and timestamps do not determine disk order.
use super::{LogFilter, LogRecord, Store, LOG_FILES};
use std::{
    collections::{HashSet, VecDeque},
    fs::File,
    io::BufReader,
    path::Path,
    sync::Mutex,
};

const PAGE: usize = 500;

pub(crate) fn page(store: &Mutex<Store>, filter: &LogFilter) -> Option<Vec<LogRecord>> {
    read_consistent(store, |root, memory| query_logs(root, memory, filter, PAGE))
}

fn read_consistent(
    store: &Mutex<Store>,
    mut read: impl FnMut(&Path, &[&LogRecord]) -> Vec<LogRecord>,
) -> Option<Vec<LogRecord>> {
    for _ in 0..2 {
        let (root, recent, rotation) = {
            let store = store.lock().unwrap();
            (store.root.clone(), store.recent.clone(), store.rotation)
        };
        let memory: Vec<_> = recent.iter().map(AsRef::as_ref).collect();
        let result = read(&root, &memory);
        if store.lock().unwrap().rotation == rotation {
            return Some(result);
        }
    }
    None
}

pub(crate) fn recent_only(store: &Mutex<Store>, filter: &LogFilter) -> Vec<LogRecord> {
    let recent = store.lock().unwrap().recent.clone();
    let matches = filter.predicate();
    finish(
        recent
            .iter()
            .filter(|r| matches(r))
            .map(|r| (**r).clone())
            .collect(),
        PAGE,
    )
}

fn finish(mut result: Vec<LogRecord>, limit: usize) -> Vec<LogRecord> {
    result.sort_by_key(|r| r.received_at);
    result.drain(..result.len().saturating_sub(limit));
    result
}

pub(super) fn query_logs(
    root: &Path,
    memory: &[&LogRecord],
    filter: &LogFilter,
    limit: usize,
) -> Vec<LogRecord> {
    let directory = root.join("logs");
    scan(memory, filter, limit, |index| {
        let name = if index == 0 {
            "current.jsonl".into()
        } else {
            format!("{index}.jsonl")
        };
        File::open(directory.join(name)).ok()
    })
}

fn scan(
    memory: &[&LogRecord],
    filter: &LogFilter,
    limit: usize,
    mut open: impl FnMut(usize) -> Option<File>,
) -> Vec<LogRecord> {
    let matches = filter.predicate();
    let fallback: Vec<_> = memory.iter().copied().filter(|r| matches(r)).collect();
    let mut missing: HashSet<_> = fallback.iter().map(|r| r.id.as_str()).collect();
    let mut disk = VecDeque::new();
    for index in 0..LOG_FILES {
        if disk.len() == limit && missing.is_empty() {
            break;
        }
        let Some(file) = open(index) else { continue };
        let mut reader = BufReader::new(file);
        let keep = limit - disk.len();
        let mut tail = VecDeque::new();
        while let Ok(Some(bytes)) = crate::plugins::read_frame(&mut reader, 16 * 1024) {
            let Ok(record) = serde_json::from_slice::<LogRecord>(&bytes) else {
                continue;
            };
            if matches(&record) {
                // Even a hit outside the disk window suppresses its fallback.
                missing.remove(record.id.as_str());
                if keep > 0 {
                    if tail.len() == keep {
                        tail.pop_front();
                    }
                    tail.push_back(record);
                }
            }
        }
        for record in tail.into_iter().rev() {
            disk.push_front(record)
        }
    }
    let mut records: Vec<_> = disk.into();
    records.extend(
        fallback
            .into_iter()
            .filter(|r| missing.contains(r.id.as_str()))
            .cloned(),
    );
    finish(records, limit)
}

#[cfg(test)]
mod tests {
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
            let rows = scan(fallback, &LogFilter::default(), limit, |index| {
                opened.push(index);
                (index == 0).then(|| File::open(&path).unwrap())
            });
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
        let result = read_consistent(&store, |root, memory| {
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
        let failed = read_consistent(&store, |_, _| {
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
        let got = page(&store, &LogFilter::default()).unwrap();
        assert_eq!(
            got.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["r1", "r3", "r4", "r5"]
        );
    }
}
