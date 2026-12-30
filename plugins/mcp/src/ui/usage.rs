//! A manual, bounded measurement. Never open a file or inspect task state.
use crate::{app::App, localization::t, targets::Target, task::now, tasks::failure};
use serde_json::{json, Value};
use std::{
    fs::{self, Metadata, ReadDir},
    io,
    path::Path,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const MAX_ENTRIES: usize = 50_000;
const MAX_TIME: Duration = Duration::from_secs(1);

pub(super) fn read(app: &App, target: &Target) -> Result<Value, Value> {
    let _guard = app.evidence_scan.try_lock().map_err(|_| {
        failure(
            "busy",
            t(
                &app.client,
                "mcp.usageBusy",
                json!({}),
                "正在统计本地证据，请稍后重试。",
            ),
        )
    })?;
    let mut scan = Scan::new(MAX_ENTRIES, MAX_TIME);
    let stopped = || app.shutdown.is_cancelled() || target.closed.load(Ordering::Acquire);
    scan.measure(&app.root, stopped).map_err(|_| {
        failure(
            "unavailable",
            t(
                &app.client,
                "mcp.usageUnavailable",
                json!({}),
                "无法统计本地证据，请稍后重试。",
            ),
        )
    })?;
    Ok(
        json!({"bytes":scan.bytes.to_string(), "files":scan.files, "partial":scan.partial, "measuredAt":now()}),
    )
}

struct Scan {
    bytes: u64,
    files: usize,
    partial: bool,
    remaining: usize,
    deadline: Instant,
}

impl Scan {
    fn new(remaining: usize, budget: Duration) -> Self {
        Self {
            bytes: 0,
            files: 0,
            partial: false,
            remaining,
            deadline: Instant::now() + budget,
        }
    }

    fn measure(&mut self, root: &Path, stopped: impl Fn() -> bool) -> io::Result<()> {
        if stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let evidence = root.canonicalize()?.join("evidence");
        self.visit(open_directory(&evidence)?, 0, &stopped)?;
        check_directory(&evidence)?;
        if stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.partial |= Instant::now() >= self.deadline;
        Ok(())
    }

    fn visit(
        &mut self,
        entries: ReadDir,
        depth: u8,
        stopped: &impl Fn() -> bool,
    ) -> io::Result<()> {
        for entry in entries {
            if stopped() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self.remaining == 0 || Instant::now() >= self.deadline {
                self.partial = true;
                break;
            }
            self.remaining -= 1;
            // DirEntry::metadata does not follow symlinks.
            let Ok((entry, meta)) = entry.and_then(|e| e.metadata().map(|m| (e, m))) else {
                self.partial = true;
                continue;
            };
            if linked(&meta) {
                self.partial = true;
            } else if meta.is_file() {
                self.add(meta.len());
            } else if meta.is_dir() && depth < 2 {
                match open_directory(&entry.path()) {
                    Ok(children) => self.visit(children, depth + 1, stopped)?,
                    Err(_) => self.partial = true,
                }
            } else {
                self.partial = true;
            }
        }
        Ok(())
    }

    fn add(&mut self, length: u64) {
        // File count is bounded by MAX_ENTRIES.
        if let Some(total) = self.bytes.checked_add(length) {
            self.bytes = total;
            self.files += 1;
        } else {
            self.partial = true;
        }
    }
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT also covers directory junctions.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

// The parent path has already been canonicalized. Check before opening and
// again before using the directory stream, including intermediate components.
fn check_directory(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if linked(&meta) || !meta.is_dir() || path.canonicalize()? != path {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn open_directory(path: &Path) -> io::Result<ReadDir> {
    check_directory(path)?;
    let entries = fs::read_dir(path)?;
    check_directory(path)?;
    Ok(entries)
}

#[cfg(test)]
mod tests;
