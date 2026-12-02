//! Temporary, bounded recovery bytes. The terminal plugin owns display interpretation.
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
};
const SEGMENT: u64 = 1024 * 1024;
const LIMIT: usize = 128 * 1024 * 1024;
const GLOBAL: usize = 1024 * 1024 * 1024;
static USED: AtomicUsize = AtomicUsize::new(0);
pub(crate) struct JournalError {
    key: &'static str,
    args: serde_json::Value,
    fallback: &'static str,
}
impl JournalError {
    pub(crate) fn render(&self, language: crate::localization::Language) -> String {
        crate::terminal::localization::text(language, self.key, &self.args, self.fallback)
    }
}
pub(crate) fn reserve_source(bytes: usize) -> Result<(), JournalError> {
    USED.try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
        n.checked_add(bytes).filter(|v| *v <= GLOBAL)
    })
    .map(|_| ())
    .map_err(|_| JournalError {
        key: "recoveryGlobalLimit",
        args: serde_json::json!({}),
        fallback: "终端恢复资源总额度已用完",
    })
}
pub(crate) fn release(bytes: usize) {
    USED.fetch_sub(bytes, Ordering::AcqRel);
}

pub(crate) struct Journal {
    root: PathBuf,
    segments: BTreeMap<u64, usize>,
    size: usize,
    writer: Option<(u64, File)>,
    reader: Mutex<Option<(u64, File)>>,
}
impl Journal {
    pub(crate) fn new_source(root: PathBuf) -> Result<Self, JournalError> {
        fs::create_dir_all(&root).map_err(|e| JournalError {
            key: "recoveryDirectory",
            args: serde_json::json!({"error":e.to_string()}),
            fallback: "无法创建终端恢复目录：{error}",
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).map_err(|e| {
                JournalError {
                    key: "recoveryDirectory",
                    args: serde_json::json!({"error":e.to_string()}),
                    fallback: "无法创建终端恢复目录：{error}",
                }
            })?;
        }
        Ok(Self {
            root,
            segments: BTreeMap::new(),
            size: 0,
            writer: None,
            reader: Mutex::new(None),
        })
    }
    pub(crate) fn append_source(&mut self, offset: u64, bytes: &[u8]) -> Result<(), JournalError> {
        for (start, data) in split(offset, bytes) {
            let segment = start / SEGMENT;
            let previous = *self.segments.get(&segment).unwrap_or(&0);
            let next = previous.max((start % SEGMENT) as usize + data.len());
            let extra = next - previous;
            if self.size + extra > LIMIT
                || USED
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                        n.checked_add(extra).filter(|v| *v <= GLOBAL)
                    })
                    .is_err()
            {
                return Err(JournalError {
                    key: "recoveryStorageLimit",
                    args: serde_json::json!({}),
                    fallback: "终端恢复存储额度已用完",
                });
            }
            let result = (|| {
                let mut options = OpenOptions::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                if self.writer.as_ref().is_none_or(|(key, _)| *key != segment) {
                    self.writer = Some((
                        segment,
                        options
                            .create(true)
                            .truncate(false)
                            .write(true)
                            .open(self.root.join(segment.to_string()))?,
                    ));
                }
                let file = &mut self.writer.as_mut().unwrap().1;
                file.seek(SeekFrom::Start(start % SEGMENT))?;
                file.write_all(data)
            })();
            if let Err(e) = result {
                let actual = fs::metadata(self.root.join(segment.to_string()))
                    .map(|m| m.len() as usize)
                    .unwrap_or(previous)
                    .min(next);
                let retained = actual.saturating_sub(previous);
                self.size += retained;
                if actual > 0 {
                    self.segments.insert(segment, actual);
                }
                USED.fetch_sub(extra - retained, Ordering::AcqRel);
                return Err(JournalError {
                    key: "recoveryWrite",
                    args: serde_json::json!({"error":e.to_string()}),
                    fallback: "无法写入终端恢复数据：{error}",
                });
            }
            self.segments.insert(segment, next);
            self.size += extra;
        }
        Ok(())
    }
    pub(crate) fn read(&self, offset: u64, length: usize) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0; length];
        let mut position = 0;
        let mut cached = self.reader.lock().unwrap();
        while position < length {
            let start = offset + position as u64;
            let amount = (length - position).min((SEGMENT - start % SEGMENT) as usize);
            let key = start / SEGMENT;
            if cached.as_ref().is_none_or(|(segment, _)| *segment != key) {
                *cached = Some((
                    key,
                    OpenOptions::new()
                        .read(true)
                        .open(self.root.join(key.to_string()))
                        .map_err(|e| e.to_string())?,
                ));
            }
            let file = &mut cached.as_mut().unwrap().1;
            file.seek(SeekFrom::Start(start % SEGMENT))
                .map_err(|e| e.to_string())?;
            file.read_exact(&mut bytes[position..position + amount])
                .map_err(|e| e.to_string())?;
            position += amount;
        }
        Ok(bytes)
    }
    pub(super) fn prune(&mut self, offset: u64) {
        let old: Vec<_> = self
            .segments
            .keys()
            .copied()
            .take_while(|n| (n + 1) * SEGMENT <= offset)
            .collect();
        for key in old {
            self.close_segment(key);
            if fs::remove_file(self.root.join(key.to_string())).is_ok() {
                if let Some(size) = self.segments.remove(&key) {
                    self.size -= size;
                    USED.fetch_sub(size, Ordering::AcqRel);
                }
            }
        }
    }
    pub(crate) fn retain_ranges(&mut self, ranges: &[(u64, u64)]) {
        let old: Vec<_> = self
            .segments
            .keys()
            .copied()
            .filter(|segment| {
                let start = segment * SEGMENT;
                !ranges
                    .iter()
                    .any(|(a, b)| *a < start + SEGMENT && *b > start)
            })
            .collect();
        for key in old {
            self.close_segment(key);
            if fs::remove_file(self.root.join(key.to_string())).is_ok() {
                if let Some(size) = self.segments.remove(&key) {
                    self.size -= size;
                    USED.fetch_sub(size, Ordering::AcqRel);
                }
            }
        }
    }
    fn close_segment(&mut self, key: u64) {
        if self
            .writer
            .as_ref()
            .is_some_and(|(segment, _)| *segment == key)
        {
            self.writer = None;
        }
        let reader = self.reader.get_mut().unwrap();
        if reader.as_ref().is_some_and(|(segment, _)| *segment == key) {
            *reader = None;
        }
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        self.writer = None;
        self.reader
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let _ = fs::remove_dir_all(&self.root);
        USED.fetch_sub(self.size, Ordering::AcqRel);
    }
}
fn split(mut offset: u64, mut bytes: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        let length = bytes.len().min((SEGMENT - offset % SEGMENT) as usize);
        let item = (offset, &bytes[..length]);
        offset += length as u64;
        bytes = &bytes[length..];
        Some(item)
    })
}
