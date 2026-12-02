use crate::task::{Kind, Phase, Record, Saved, Task};
use serde_json::{json, Value};
use sodeck_plugin_client::encoding::unbase64;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

fn decode(
    language: sodeck_plugin_client::protocol::localization::Language,
    chunk: &Value,
    terminal: bool,
) -> Result<Vec<u8>, String> {
    if (if terminal {
        chunk["v"] != 2 || chunk["source"] != "terminal"
    } else {
        chunk["v"] != 1 || !["stdout", "stderr"].contains(&chunk["source"].as_str().unwrap_or(""))
    }) || chunk["sequence"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .is_none()
        || !chunk["receivedAt"].is_u64()
    {
        return Err(crate::localization::in_language(
            language,
            "mcp.outputEnvelope",
            serde_json::json!({}),
            "输出信封无效",
        ));
    }
    unbase64(
        chunk["dataBase64"]
            .as_str()
            .ok_or(crate::localization::in_language(
                language,
                "mcp.outputEncodingMissing",
                serde_json::json!({}),
                "输出编码缺失",
            ))?,
    )
}

/// Disk schema v3 is independent of the MCP and sidebar presentation contracts.
pub fn task_metadata(task: &Task, r: &Record) -> Value {
    let target = r.target.as_ref().map(|t| json!({"name":t.name,"protocol":t.protocol,"endpoint":t.endpoint,"username":t.username}));
    let mut value = json!({
        "schemaVersion":3,"taskId":task.id,"runId":task.run,"kind":task.kind().name(),
        "targetId":task.target.id,"requestId":task.start_input()["requestId"],"target":target,
        "done":r.phase==Phase::Done,"phase":match r.phase {Phase::Collecting=>"collecting",Phase::Finalizing=>"finalizing",Phase::Done=>"done"},
        "revision":r.revision.to_string(),"cancelRequested":r.cancel_requested,"resourceReleased":r.released,
        "native":r.native,"evidence":{"state":match r.saved {Saved::Collecting=>"collecting",Saved::Finalizing=>"finalizing",Saved::Complete=>"saved",Saved::Incomplete=>"incomplete",Saved::Failed=>"failed"},"complete":matches!(r.saved,Saved::Complete),"error":r.error,"path":r.path},
        "cleanupError":r.cleanup_error,"createdAt":task.created,"finishedAt":r.finished,"observedAt":r.observed,
        "input":task.start_input(),"directory":task.directory,"context":task.target.context,
        "outputInfo":{"savedBytes":if task.kind()==Kind::Exec {json!(r.committed.to_string())}else{Value::Null}}
    });
    if let Some(interaction) = task.interaction(r) {
        value["interaction"] = interaction;
    }
    value
}
pub fn metadata(directory: &Path, value: &Value) -> Result<(), String> {
    let directory = fs::canonicalize(directory).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(&directory).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut file, value).map_err(|e| e.to_string())?;
    file.write_all(b"\n")
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(directory.join("metadata.json"))
        .map(|_| ())
        .map_err(|e| e.to_string())
}
pub struct Output {
    language: sodeck_plugin_client::protocol::localization::Language,
    file: File,
    pub committed: u64,
    terminal: bool,
}
impl Output {
    pub fn new(
        language: sodeck_plugin_client::protocol::localization::Language,
        directory: &Path,
        terminal: bool,
    ) -> Result<Self, String> {
        Ok(Self {
            language,
            file: OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(directory.join("output.jsonl"))
                .map_err(|e| e.to_string())?,
            committed: 0,
            terminal,
        })
    }
    pub fn append(&mut self, chunks: &[Value]) -> Result<(), String> {
        let language = self.language;
        for chunk in chunks {
            decode(self.language, chunk, self.terminal)?;
            let mut bytes = serde_json::to_vec(chunk).map_err(|e| e.to_string())?;
            bytes.push(b'\n');
            if bytes.len() > 16 * 1024 {
                return Err(crate::localization::in_language(
                    language,
                    "mcp.outputChunkLimit",
                    serde_json::json!({}),
                    "核心输出块超限",
                ));
            }
            self.file.write_all(&bytes).map_err(|e| e.to_string())?;
            self.committed += bytes.len() as u64;
        }
        Ok(())
    }
    pub fn sync(&self) -> Result<(), String> {
        self.file.sync_all().map_err(|e| e.to_string())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageFormat {
    Text,
    Full,
}
#[derive(Debug, PartialEq)]
pub enum PageBody {
    Text { stdout: String, stderr: String },
    Terminal { terminal: String },
    Full { chunks: Vec<Value> },
}
#[derive(Debug, PartialEq)]
pub struct Page {
    pub body: PageBody,
    pub next_cursor: u64,
    pub saved_bytes: u64,
    pub has_more: bool,
}
impl Page {
    fn empty(format: PageFormat, terminal: bool) -> Self {
        Self {
            body: match format {
                PageFormat::Text if terminal => PageBody::Terminal {
                    terminal: String::new(),
                },
                PageFormat::Text => PageBody::Text {
                    stdout: String::new(),
                    stderr: String::new(),
                },
                PageFormat::Full => PageBody::Full { chunks: Vec::new() },
            },
            next_cursor: 0,
            saved_bytes: 0,
            has_more: false,
        }
    }
}
#[derive(Debug)]
pub enum ReadError {
    InvalidCursor(String),
    EvidenceReadFailed(String),
}
impl From<std::io::Error> for ReadError {
    fn from(e: std::io::Error) -> Self {
        Self::EvidenceReadFailed(e.to_string())
    }
}
impl From<String> for ReadError {
    fn from(e: String) -> Self {
        Self::EvidenceReadFailed(e)
    }
}
impl From<serde_json::Error> for ReadError {
    fn from(e: serde_json::Error) -> Self {
        Self::EvidenceReadFailed(e.to_string())
    }
}
pub fn page(
    language: sodeck_plugin_client::protocol::localization::Language,
    path: PathBuf,
    committed: u64,
    offset: u64,
    format: PageFormat,
    terminal: bool,
) -> Result<Page, ReadError> {
    if offset > committed {
        return Err(ReadError::InvalidCursor(crate::localization::in_language(
            language,
            "mcp.cursorBeyondEvidence",
            serde_json::json!({}),
            "cursor 超出已保存范围",
        )));
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if committed == 0 && e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Page::empty(format, terminal))
        }
        Err(e) => return Err(e.into()),
    };
    if offset > 0 {
        file.seek(SeekFrom::Start(offset - 1))?;
        let mut previous = [0];
        file.read_exact(&mut previous)?;
        if previous[0] != b'\n' {
            return Err(ReadError::InvalidCursor(crate::localization::in_language(
                language,
                "mcp.cursorBoundary",
                serde_json::json!({}),
                "cursor 不在完整行边界",
            )));
        }
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::new(file.take(committed - offset));
    let mut cursor = offset;
    let mut chunks = Vec::new();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    loop {
        let mut line = Vec::new();
        let size = reader
            .by_ref()
            .take(16 * 1024 + 1)
            .read_until(b'\n', &mut line)?;
        if size == 0 {
            if cursor != committed {
                return Err(ReadError::EvidenceReadFailed(
                    crate::localization::in_language(
                        language,
                        "mcp.evidenceShort",
                        serde_json::json!({}),
                        "证据文件短于已保存水位",
                    ),
                ));
            }
            break;
        }
        if size > 16 * 1024 || !line.ends_with(b"\n") {
            return Err(ReadError::EvidenceReadFailed(
                crate::localization::in_language(
                    language,
                    "mcp.evidenceLineLimit",
                    serde_json::json!({}),
                    "证据行不完整或超限",
                ),
            ));
        }
        if cursor - offset + size as u64 > 16 * 1024 && cursor > offset {
            break;
        }
        let chunk: Value = serde_json::from_slice(&line)?;
        let bytes = decode(language, &chunk, terminal)?;
        match format {
            PageFormat::Text => {
                if chunk["source"] == "stderr" {
                    stderr.extend(bytes);
                } else {
                    stdout.extend(bytes);
                }
            }
            PageFormat::Full => chunks.push(chunk),
        }
        cursor += size as u64;
    }
    Ok(Page {
        body: match format {
            PageFormat::Text if terminal => PageBody::Terminal {
                terminal: String::from_utf8_lossy(&stdout).into(),
            },
            PageFormat::Text => PageBody::Text {
                stdout: String::from_utf8_lossy(&stdout).into(),
                stderr: String::from_utf8_lossy(&stderr).into(),
            },
            PageFormat::Full => PageBody::Full { chunks },
        },
        next_cursor: cursor,
        saved_bytes: committed,
        has_more: cursor < committed,
    })
}
pub fn tail(
    language: sodeck_plugin_client::protocol::localization::Language,
    path: PathBuf,
    committed: u64,
    format: PageFormat,
    terminal: bool,
) -> Result<Page, ReadError> {
    let mut offset = committed.saturating_sub(16 * 1024);
    if offset > 0 {
        let mut file = File::open(&path)?;
        file.seek(SeekFrom::Start(offset - 1))?;
        let mut reader = BufReader::new(file.take(committed - offset + 1));
        let mut skipped = Vec::new();
        let count = reader.read_until(b'\n', &mut skipped)?;
        offset = offset - 1 + count as u64;
    }
    page(language, path, committed, offset, format, terminal)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_replaces_existing_records_and_cleans_failed_staging() {
        let root = tempfile::tempdir().unwrap();
        let directory = fs::canonicalize(root.path())
            .unwrap()
            .join("data".repeat(30))
            .join("data".repeat(30));
        fs::create_dir_all(&directory).unwrap();
        metadata(&directory, &json!({"revision":1})).unwrap();
        metadata(&directory, &json!({"revision":2})).unwrap();
        let target = directory.join("metadata.json");
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&target).unwrap()).unwrap()["revision"],
            2
        );
        fs::rename(&target, directory.join("previous.json")).unwrap();
        fs::create_dir(&target).unwrap();
        assert!(metadata(&directory, &json!({"revision":3})).is_err());
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(directory.join("previous.json")).unwrap())
                .unwrap()["revision"],
            2
        );
    }
    use serde_json::json;
    #[test]
    fn metadata_v3_owns_its_schema_and_serializes_the_given_record() {
        let task = crate::task::fixture(PathBuf::from("evidence-root"));
        let initial = task_metadata(&task, &task.snapshot());
        assert_eq!(initial["schemaVersion"], 3);
        assert!(initial["target"].is_null());
        assert!(initial["finishedAt"].is_null());
        assert!(initial["evidence"]["path"].is_null());
        assert_eq!(initial["outputInfo"]["savedBytes"], "0");
        task.set_target(serde_json::from_value(json!({"name":"original","protocol":"ssh","host":"10.0.0.187","port":22,"endpoint":"10.0.0.187:22","username":"ops"})).unwrap());
        let native = json!({"state":"completed","workerFinished":true,"exitCode":7,"providerExtra":{"bytes":"original"}});
        task.observe(native.clone(), Some(17));
        task.finalizing(true, Value::Null);
        task.cleanup(
            false,
            json!({"code":"cleanup","message":"release failed","details":[{"step":"release"}]}),
        );
        let candidate = task.final_candidate();
        let value = task_metadata(&task, &candidate);
        assert_eq!(
            value["target"],
            json!({"name":"original","protocol":"ssh","endpoint":"10.0.0.187:22","username":"ops"})
        );
        assert_eq!(value["native"], native);
        assert_eq!(value["phase"], "done");
        assert_eq!(value["done"], true);
        assert_eq!(value["evidence"]["state"], "saved");
        assert_eq!(value["evidence"]["complete"], true);
        assert_eq!(value["cleanupError"]["details"][0]["step"], "release");
        assert_eq!(value["context"], json!(task.target.context));
        assert_eq!(value["input"]["command"], "中文\ncommand");
        assert_eq!(value["outputInfo"]["savedBytes"], "17");
        assert_eq!(value["revision"], candidate.revision.to_string());
        task.publish(
            candidate.clone(),
            Some(json!({"code":"disk","message":"final write failed"})),
        );
        assert_eq!(
            task_metadata(&task, &candidate),
            value,
            "serialization cannot recapture a different current Record"
        );
        assert_eq!(
            task_metadata(&task, &task.snapshot())["evidence"]["state"],
            "failed"
        );
    }
    #[test]
    fn pages_preserve_bytes_watermark_and_format_and_classify_failures() {
        let root = std::env::temp_dir().join(format!("mcp-evidence-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        let path = root.join("output.jsonl");
        assert_eq!(
            page(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                path.clone(),
                0,
                0,
                PageFormat::Full,
                false
            )
            .unwrap(),
            Page::empty(PageFormat::Full, false)
        );
        let mut output = Output::new(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            &root,
            false,
        )
        .unwrap();
        let raw = [0, 255, 0xe4, 0xb8];
        output.append(&[json!({"v":1,"sequence":"1","source":"stdout","receivedAt":1,"dataBase64":sodeck_plugin_client::encoding::base64(&raw)})]).unwrap();
        let committed = output.committed;
        output.file.write_all(b"partial").unwrap();
        let a = page(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            path.clone(),
            committed,
            0,
            PageFormat::Full,
            false,
        )
        .unwrap();
        assert_eq!(
            a,
            page(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                path.clone(),
                committed,
                0,
                PageFormat::Full,
                false
            )
            .unwrap()
        );
        let PageBody::Full { chunks } = &a.body else {
            panic!()
        };
        assert_eq!(
            unbase64(chunks[0]["dataBase64"].as_str().unwrap()).unwrap(),
            raw
        );
        let text = page(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            path.clone(),
            committed,
            0,
            PageFormat::Text,
            false,
        )
        .unwrap();
        let PageBody::Text { stdout, stderr } = text.body else {
            panic!()
        };
        assert_eq!(stdout, String::from_utf8_lossy(&raw));
        assert!(stderr.is_empty());
        assert_eq!(a.next_cursor, text.next_cursor);
        assert_eq!(a.saved_bytes, text.saved_bytes);
        assert!(matches!(
            page(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                path.clone(),
                committed,
                1,
                PageFormat::Text,
                false
            ),
            Err(ReadError::InvalidCursor(_))
        ));
        metadata(&root, &json!({"done":false})).unwrap();
        metadata(&root, &json!({"done":true})).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(root.join("metadata.json")).unwrap())
                .unwrap()["done"],
            true
        );
        output.file = File::open(&path).unwrap();
        assert!(output
            .append(&[
                json!({"v":1,"sequence":"2","source":"stdout","receivedAt":2,"dataBase64":"YQ=="})
            ])
            .is_err());
        assert_eq!(output.committed, committed);
        drop(output);
        fs::write(&path, b"").unwrap();
        assert!(matches!(
            page(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                path.clone(),
                committed,
                0,
                PageFormat::Full,
                false
            ),
            Err(ReadError::EvidenceReadFailed(_))
        ));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn tail_uses_recent_complete_envelopes_and_excludes_uncommitted_bytes() {
        let root = std::env::temp_dir().join(format!("mcp-tail-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        let path = root.join("output.jsonl");
        let mut output = Output::new(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            &root,
            false,
        )
        .unwrap();
        for n in 1..=20 {
            let text = format!("line-{n} {}\n", "x".repeat(2000));
            output.append(&[json!({"v":1,"sequence":n.to_string(),"source":"stdout","receivedAt":n,"dataBase64":sodeck_plugin_client::encoding::base64(text.as_bytes())})]).unwrap();
        }
        output.file.write_all(b"uncommitted").unwrap();
        let page = tail(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            path,
            output.committed,
            PageFormat::Text,
            false,
        )
        .unwrap();
        let PageBody::Text { stdout, .. } = page.body else {
            panic!()
        };
        assert!(stdout.contains("line-20 "));
        assert!(!stdout.contains("line-1 "));
        assert!(!stdout.contains("uncommitted"));
        assert_eq!(page.next_cursor, output.committed);
        assert!(!page.has_more);
        drop(output);
        fs::remove_dir_all(root).unwrap();
    }
}
