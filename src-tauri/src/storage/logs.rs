//! Read newest files first, but never reverse the lines of a file: a bad
//! frame terminates that file, and timestamps do not determine disk order.
use super::{LogFilter, LogRecord, Store, LOG_FILES};
use std::{
    collections::{HashSet, VecDeque},
    fs::File,
    io::{self, BufReader},
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

const PAGE: usize = 500;

// Owned by one active main-window subscription. An outstanding read can
// finish after unsubscribe, but cannot publish to the next subscription.
pub(crate) type Subscription = Arc<Mutex<Option<History>>>;

pub(crate) struct History {
    filter: LogFilter,
    stamp: Stamp,
    rows: Vec<LogRecord>,
}

#[derive(PartialEq)]
struct Stamp {
    generation: (u64, u64),
    files: Vec<Option<(u64, SystemTime, Option<SystemTime>)>>,
}

pub(crate) fn page(
    store: &Mutex<Store>,
    filter: &LogFilter,
    subscription: Option<Subscription>,
) -> Option<Vec<LogRecord>> {
    let eligible = subscription.is_some()
        && filter.plugin_id.len() + filter.level.len() + filter.query.len() <= 4096;
    let mut saved = subscription
        .as_ref()
        .and_then(|slot| slot.lock().unwrap().take());
    let result = read_consistent(store, |root, memory, generation| {
        let mut scan = Scan::new(memory, filter, PAGE);
        let directory = root.join("logs");
        let current = File::open(directory.join("current.jsonl"));
        let valid = current.is_ok() && eligible;
        let complete = scan.file(current);
        saved = scan.history(
            &directory,
            generation.filter(|_| valid && complete),
            saved.take(),
        );
        scan.finish()
    });
    if result.is_some() {
        if let Some(slot) = subscription {
            *slot.lock().unwrap() = saved;
        }
    }
    result
}

impl Stamp {
    fn read(
        open: &mut impl FnMut(usize) -> io::Result<File>,
        generation: (u64, u64),
    ) -> Option<Self> {
        let mut files = Vec::new();
        for index in 1..LOG_FILES {
            files.push(match open(index) {
                Ok(file) => {
                    let meta = file.metadata().ok()?;
                    if !meta.is_file() {
                        return None;
                    }
                    Some((meta.len(), meta.modified().ok()?, meta.created().ok()))
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(_) => return None,
            });
        }
        Some(Self { generation, files })
    }
}

fn read_consistent(
    store: &Mutex<Store>,
    mut read: impl FnMut(&Path, &[&LogRecord], Option<(u64, u64)>) -> Vec<LogRecord>,
) -> Option<Vec<LogRecord>> {
    for _ in 0..2 {
        let (root, recent, rotation, generation) = {
            let store = store.lock().unwrap();
            (
                store.root.clone(),
                store.recent.clone(),
                store.rotation,
                store.errors[3]
                    .is_none()
                    .then_some((store.rotation, store.log_failures)),
            )
        };
        let memory: Vec<_> = recent.iter().map(AsRef::as_ref).collect();
        let result = read(&root, &memory, generation);
        if store.lock().unwrap().rotation == rotation {
            return Some(result);
        }
    }
    None
}

pub(crate) fn recent_only(store: &Mutex<Store>, filter: &LogFilter) -> Vec<LogRecord> {
    let recent = store.lock().unwrap().recent.clone();
    let memory: Vec<_> = recent.iter().map(AsRef::as_ref).collect();
    Scan::new(&memory, filter, PAGE).finish()
}

pub(super) fn query_logs(
    root: &Path,
    memory: &[&LogRecord],
    filter: &LogFilter,
    limit: usize,
) -> Vec<LogRecord> {
    let directory = root.join("logs");
    let mut scan = Scan::new(memory, filter, limit);
    scan.file(File::open(directory.join("current.jsonl")));
    scan.older(&mut |i| File::open(directory.join(format!("{i}.jsonl"))));
    scan.finish()
}

struct Scan<'a> {
    filter: &'a LogFilter,
    query: String,
    fallback: Vec<&'a LogRecord>,
    missing: HashSet<&'a str>,
    disk: VecDeque<LogRecord>,
    limit: usize,
}

impl<'a> Scan<'a> {
    fn new(memory: &[&'a LogRecord], filter: &'a LogFilter, limit: usize) -> Self {
        let query = filter.query.to_lowercase();
        let fallback: Vec<_> = memory
            .iter()
            .copied()
            .filter(|r| filter.matches(r, &query))
            .collect();
        let missing = fallback.iter().map(|r| r.id.as_str()).collect();
        Self {
            filter,
            query,
            fallback,
            missing,
            disk: VecDeque::new(),
            limit,
        }
    }
    fn done(&self) -> bool {
        self.disk.len() == self.limit && self.missing.is_empty()
    }

    fn history(
        &mut self,
        directory: &Path,
        generation: Option<(u64, u64)>,
        previous: Option<History>,
    ) -> Option<History> {
        if self.done() {
            return None;
        }
        let mut open = |index| File::open(directory.join(format!("{index}.jsonl")));
        let stamp = generation.and_then(|g| Stamp::read(&mut open, g));
        if let Some(history) =
            previous.filter(|h| &h.filter == self.filter && Some(&h.stamp) == stamp.as_ref())
        {
            self.prepend(history.rows.iter().cloned());
            return Some(history);
        }

        let current = self.disk.len();
        // Cache only complete, sparse history. Even a single omitted match
        // could suppress a later memory fallback with the same ID.
        if !self.older(&mut open) || self.disk.len() == self.limit {
            return None;
        }
        let stamp = stamp?;
        if Stamp::read(&mut open, stamp.generation)? != stamp {
            return None;
        }
        Some(History {
            filter: self.filter.clone(),
            stamp,
            rows: self
                .disk
                .iter()
                .take(self.disk.len() - current)
                .cloned()
                .collect(),
        })
    }

    fn older(&mut self, open: &mut impl FnMut(usize) -> io::Result<File>) -> bool {
        let mut complete = true;
        for index in 1..LOG_FILES {
            if self.done() {
                return false;
            }
            complete &= self.file(open(index));
        }
        complete
    }

    fn prepend(&mut self, rows: impl DoubleEndedIterator<Item = LogRecord>) {
        for record in rows.rev() {
            self.missing.remove(record.id.as_str());
            if self.disk.len() < self.limit {
                self.disk.push_front(record)
            }
        }
    }

    fn file(&mut self, file: io::Result<File>) -> bool {
        let file = match file {
            Ok(file) => file,
            Err(e) => return e.kind() == io::ErrorKind::NotFound,
        };
        let mut reader = BufReader::new(file);
        let keep = self.limit - self.disk.len();
        let mut tail = VecDeque::new();
        let mut complete = true;
        loop {
            let bytes = match crate::plugins::read_frame(&mut reader, 16 * 1024) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => break,
                Err(_) => {
                    complete = false;
                    break;
                }
            };
            let Ok(record) = serde_json::from_slice::<LogRecord>(&bytes) else {
                complete = false;
                continue;
            };
            if self.filter.matches(&record, &self.query) {
                // Even a hit outside the disk window suppresses its fallback.
                self.missing.remove(record.id.as_str());
                if keep > 0 {
                    if tail.len() == keep {
                        tail.pop_front();
                    }
                    tail.push_back(record);
                }
            }
        }
        for record in tail.into_iter().rev() {
            self.disk.push_front(record)
        }
        complete
    }

    fn finish(self) -> Vec<LogRecord> {
        let mut result: Vec<_> = self.disk.into();
        result.extend(
            self.fallback
                .into_iter()
                .filter(|r| self.missing.contains(r.id.as_str()))
                .cloned(),
        );
        result.sort_by_key(|r| r.received_at);
        result.drain(..result.len().saturating_sub(self.limit));
        result
    }
}

#[cfg(test)]
mod tests;
