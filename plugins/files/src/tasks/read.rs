//! Versioned task summaries and local, committed result pages.
//! The queue lock serializes state edits, revision changes and snapshot capture.
use super::*;
use sodeck_plugin_client::{protocol::localization::Language, RpcError, ViewObserver};
use std::time::Instant;

const MAX_PAGE: usize = 24 * 1024;
const MAX_CACHE: usize = 4 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(30);
const MAX_DIRECTORIES: usize = 128;
const DIRECTORY_BYTES: usize = 12 * 1024;

fn error(language: Language, code: &str) -> RpcError {
    let (key, fallback) = match code {
        "staleContext" => ("tasks.staleContext", "视图或连接已更换"),
        "cursorExpired" => ("tasks.cursorExpired", "任务页已过期，请重新读取"),
        "resourceLimit" => ("tasks.readLimit", "单项任务超出展示上限"),
        _ => ("tasks.invalidRead", "只读任务查询参数无效"),
    };
    let text = crate::localization::text(language, key, &json!({}), fallback);
    if code == "invalidParams" {
        RpcError::invalid(text)
    } else {
        RpcError::session(code, text)
    }
}

#[derive(Default)]
pub(super) struct Projections {
    sequence: u64,
    scopes: HashMap<String, Scope>,
    pages: VecDeque<Snapshot>,
}

struct Scope {
    context: Value,
    views: HashMap<String, BoundView>,
    revision: u64,
    // The queue admits one worker for each workspace. Hold its actual write
    // destinations until review or completion, independent of batch retention.
    touched: HashSet<String>,
    overflow: bool,
    directories: VecDeque<(String, u64)>,
    directory_revision: u64,
    floor: u64,
}

struct BoundView {
    file_tree: bool,
    observer: ViewObserver,
}

impl Scope {
    fn touch(&mut self, operation: &Value) {
        let endpoint = if operation["kind"] == "copyFile" {
            &operation["destination"]
        } else {
            &operation["endpoint"]
        };
        if endpoint["side"] != "remote" {
            return;
        }
        let Some(path) = endpoint["path"].as_str() else {
            return;
        };
        let Some((parent, _)) = path.trim_end_matches('/').rsplit_once('/') else {
            return;
        };
        let parent = if parent.is_empty() { "/" } else { parent };
        if self.touched.len() >= MAX_DIRECTORIES && !self.touched.contains(parent) {
            self.overflow = true;
        } else {
            self.touched.insert(parent.into());
        }
    }

    fn publish_directories(&mut self, finished: bool) {
        if self.touched.is_empty() && !self.overflow {
            return;
        }
        self.directory_revision = self.revision;
        self.directories
            .retain(|(path, _)| !self.touched.contains(path));
        self.directories
            .extend(self.touched.iter().map(|p| (p.clone(), self.revision)));
        if self.overflow {
            self.floor = self.revision;
        }
        // Retain a conservative bound even when JSON escaping expands path bytes.
        let mut bytes: usize = self
            .directories
            .iter()
            .map(|(path, _)| path_size(path))
            .sum();
        while bytes > DIRECTORY_BYTES || self.directories.len() > MAX_DIRECTORIES {
            let (path, revision) = self.directories.pop_front().unwrap();
            bytes -= path_size(&path);
            self.floor = self.floor.max(revision);
        }
        if finished {
            self.touched.clear();
            self.overflow = false;
        }
    }

    fn root(&self) -> Value {
        json!({
            "revision": self.revision.to_string(),
            "changeRevision": self.revision.to_string(),
            "directoryRevision": self.directory_revision.to_string(),
            "directoryFloor": self.floor.to_string(),
            "directories": self.directories.iter().map(|(path, revision)| json!({
                "path": path, "revision": revision.to_string()
            })).collect::<Vec<_>>(),
        })
    }
}

fn path_size(path: &str) -> usize {
    json!(path).to_string().len() + 48
}

fn workspace_id(context: &Value) -> &str {
    context["workspaceId"].as_str().unwrap_or("")
}

impl Projections {
    fn observe(&mut self, view: &str, context: &Value, file_tree: bool) {
        let binding = || BoundView {
            file_tree,
            observer: ViewObserver::default(),
        };
        let workspace = workspace_id(context);
        if let Some(scope) = self.scopes.get_mut(workspace) {
            if scope.context == *context {
                scope.views.entry(view.into()).or_insert_with(binding);
                return;
            }
            if context["generation"].as_u64() <= scope.context["generation"].as_u64() {
                return;
            }
            self.pages.retain(|s| s.workspace != workspace);
        }
        self.sequence += 1;
        self.scopes.insert(
            workspace.into(),
            Scope {
                context: context.clone(),
                views: HashMap::from([(view.into(), binding())]),
                revision: self.sequence,
                touched: HashSet::new(),
                overflow: false,
                directories: VecDeque::new(),
                directory_revision: 0,
                floor: 0,
            },
        );
    }

    fn forget(&mut self, view: &str) {
        self.scopes.retain(|_, scope| {
            scope.views.remove(view);
            !scope.views.is_empty()
        });
        self.pages
            .retain(|s| self.scopes.contains_key(&s.workspace));
    }

    fn scope(&self, context: &Value) -> Option<&Scope> {
        self.scopes
            .get(workspace_id(context))
            .filter(|s| s.context == *context)
    }

    pub(super) fn bound(&self, view: &str, context: &Value) -> bool {
        self.scope(context)
            .is_some_and(|s| s.views.contains_key(view))
    }

    pub(super) fn touch(&mut self, context: &Value, operation: &Value) {
        if let Some(scope) = self
            .scopes
            .get_mut(workspace_id(context))
            .filter(|s| s.context == *context)
        {
            scope.touch(operation);
        }
    }

    pub(super) fn changed(&mut self, context: &Value, state: Option<&Value>) {
        self.publish(context, state, Duration::ZERO)
    }

    pub(super) fn publish(&mut self, context: &Value, state: Option<&Value>, delay: Duration) {
        let Some(scope) = self
            .scopes
            .get_mut(workspace_id(context))
            .filter(|scope| same_workspace(&scope.context, context))
        else {
            return;
        };
        self.sequence += 1;
        scope.revision = self.sequence;
        if let Some(s) = state.filter(|_| scope.context == *context) {
            if terminal(s) || s["state"] == "needsReview" {
                scope.publish_directories(terminal(s));
            }
        }
        for binding in scope.views.values() {
            binding.observer.changed(scope.revision, delay);
        }
    }

    fn list(
        &mut self,
        batches: &HashMap<String, Arc<Batch>>,
        context: &Value,
        query: &Value,
        now: Instant,
        language: Language,
    ) -> Result<Value, RpcError> {
        self.pages.retain(|s| now.duration_since(s.used) < TTL);
        let workspace = workspace_id(context);
        let scope = &self.scopes[workspace];
        let revision = scope.revision;
        let invalid = || error(language, "invalidParams");
        if let Some(cursor) = query.get("cursor") {
            if query.get("knownRevision").is_some() {
                return Err(invalid());
            }
            let (key, offset) = cursor
                .as_str()
                .and_then(|s| s.split_once(':'))
                .ok_or_else(invalid)?;
            let key = key.parse::<u64>().map_err(|_| invalid())?;
            let offset = offset.parse::<usize>().map_err(|_| invalid())?;
            let index = self
                .pages
                .iter()
                .position(|p| {
                    p.workspace == workspace
                        && p.revision == key
                        && offset > 0
                        && offset < p.rows.len()
                })
                .ok_or_else(|| error(language, "cursorExpired"))?;
            let mut page = self.pages.remove(index).unwrap();
            page.used = now;
            let answer = page.page(offset, json!({"revision":key.to_string()}), language);
            self.pages.push_back(page);
            return answer;
        }
        if let Some(known) = query.get("knownRevision") {
            let value = known
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| n.to_string() == *known)
                .ok_or_else(invalid)?;
            if value == revision {
                return Ok(
                    json!({"unchanged":true,"revision":revision.to_string(),"changeRevision":revision.to_string(),"directoryRevision":scope.directory_revision.to_string()}),
                );
            }
        }
        let root = scope.root();
        if let Some(page) = self.pages.iter_mut().find(|p| p.revision == revision) {
            page.used = now;
            return page.page(0, root, language);
        }
        let snapshot = Snapshot::capture(context, revision, batches, now);
        let first = snapshot.page(0, root, language)?;
        // Keep even a single page for sibling trees and editors, but no
        // empty snapshots. The common unchanged case returns above.
        if !snapshot.rows.is_empty() {
            if snapshot.bytes > MAX_CACHE {
                return Err(error(language, "resourceLimit"));
            }
            let mut bytes = self.pages.iter().map(|p| p.bytes).sum::<usize>() + snapshot.bytes;
            while bytes > MAX_CACHE {
                bytes -= self.pages.pop_front().unwrap().bytes;
            }
            self.pages.push_back(snapshot);
        }
        Ok(first)
    }
}

// Store the compact encoded projection, never the unbounded journal or live state.
struct Snapshot {
    workspace: String,
    revision: u64,
    rows: Vec<Box<str>>,
    bytes: usize,
    used: Instant,
}
impl Snapshot {
    fn capture(
        context: &Value,
        revision: u64,
        batches: &HashMap<String, Arc<Batch>>,
        used: Instant,
    ) -> Self {
        let workspace = workspace_id(context);
        let mut members: Vec<_> = batches
            .values()
            .filter(|b| same_workspace(&b.context, context))
            .collect();
        members.sort_by(|a, b| b.id.cmp(&a.id));
        let rows: Vec<_> = members
            .into_iter()
            .map(|batch| {
                let mut row = batch.state.lock().unwrap().clone();
                for key in ["error", "lastError", "warning", "current"] {
                    if let Some(text) = row[key].as_str() {
                        row[key] = json!(text
                            .chars()
                            .take(if key == "current" { 512 } else { 256 })
                            .collect::<String>());
                    }
                }
                if let Some(conflict) = row["conflict"].as_object_mut() {
                    conflict.remove("target");
                    if let Some(name) = conflict.get("name").and_then(Value::as_str) {
                        conflict.insert(
                            "name".into(),
                            json!(name.chars().take(256).collect::<String>()),
                        );
                    }
                }
                row.to_string().into_boxed_str()
            })
            .collect();
        let bytes = rows.iter().map(|r| r.len()).sum::<usize>()
            + rows.capacity() * std::mem::size_of::<Box<str>>()
            + workspace.len()
            + std::mem::size_of::<Self>();
        Self {
            workspace: workspace.to_owned(),
            revision,
            rows,
            bytes,
            used,
        }
    }

    fn page(
        &self,
        offset: usize,
        mut result: Value,
        language: Language,
    ) -> Result<Value, RpcError> {
        let mut tasks = Vec::new();
        let mut size = result.to_string().len() + 80; // tasks, next and a pair of decimal u64s
        for row in self.rows.iter().skip(offset).take(24) {
            size += row.len() + 1;
            if size > MAX_PAGE {
                if tasks.is_empty() {
                    return Err(error(language, "resourceLimit"));
                }
                break;
            }
            tasks.push(serde_json::from_str::<Value>(row).unwrap());
        }
        let end = offset + tasks.len();
        result["tasks"] = Value::Array(tasks);
        result["next"] = json!((end < self.rows.len()).then(|| format!("{}:{end}", self.revision)));
        Ok(result)
    }
}

impl Tasks {
    pub fn observe_view(&self, view: &str, context: &Value, file_tree: bool) {
        let mut queue = self.inner.queue.lock().unwrap();
        queue.projections.observe(view, context, file_tree);
        let retired: Vec<_> = queue
            .batches
            .values()
            .filter(|b| b.view == view && b.context != *context)
            .cloned()
            .collect();
        drop(queue);
        for batch in retired {
            batch.wake(true);
        }
    }

    pub fn tree_bound(&self, view: &str, context: &Value) -> bool {
        self.inner
            .queue
            .lock()
            .unwrap()
            .projections
            .scope(context)
            .and_then(|scope| scope.views.get(view))
            .is_some_and(|binding| binding.file_tree)
    }

    pub fn forget_view(&self, view: &str) {
        let mut queue = self.inner.queue.lock().unwrap();
        queue.projections.forget(view);
        let retired: Vec<_> = queue
            .batches
            .values()
            .filter(|b| b.view == view)
            .cloned()
            .collect();
        drop(queue);
        for batch in retired {
            batch.wake(true);
        }
    }

    pub fn directory_revision(&self, context: &Value) -> String {
        self.inner
            .queue
            .lock()
            .unwrap()
            .projections
            .scope(context)
            .map_or(0, |s| s.directory_revision)
            .to_string()
    }

    pub fn read(&self, view: &str, context: &Value, data: &Value) -> Result<Value, RpcError> {
        let query = &data["read"];
        let language = self.inner.client.locale().language;
        let invalid = || error(language, "invalidParams");
        let fields = query.as_object().ok_or_else(invalid)?;
        if query.to_string().len() > MAX_PAGE {
            return Err(invalid());
        }
        let batch = {
            let mut queue = self.inner.queue.lock().unwrap();
            let Queue {
                batches,
                projections,
                ..
            } = &mut *queue;
            if !projections.bound(view, context) {
                return Err(error(language, "staleContext"));
            }
            let allowed = |keys: &[&str]| fields.keys().all(|key| keys.contains(&key.as_str()));
            match query["action"].as_str() {
                Some("readTasks") if allowed(&["action", "cursor", "knownRevision"]) => {
                    let page =
                        projections.list(batches, context, query, Instant::now(), language)?;
                    // Capture, validate the response budget and register
                    // against that same revision before unlocking the queue.
                    if data["observe"] == true && query.get("cursor").is_none() {
                        let scope = projections.scopes.get_mut(workspace_id(context)).unwrap();
                        scope.views.get_mut(view).unwrap().observer.observe(
                            &self.inner.client,
                            view,
                            context,
                            scope.revision,
                        )?;
                    }
                    return Ok(page);
                }
                Some("readItems") if allowed(&["action", "batchId", "offset"]) => {
                    let id = query["batchId"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(invalid)?;
                    batches
                        .get(id)
                        .filter(|b| same_workspace(&b.context, context))
                        .cloned()
                        .ok_or_else(|| error(language, "cursorExpired"))?
                }
                _ => return Err(invalid()),
            }
        };
        let offset = match query.get("offset") {
            Some(value) => value.as_u64().ok_or_else(invalid)?,
            None => 0,
        };
        let end = batch.committed.load(Ordering::Acquire);
        let page = journal_page(&batch.journal, offset, end, language)?;
        let queue = self.inner.queue.lock().unwrap();
        if !queue.projections.bound(view, context) {
            return Err(error(language, "staleContext"));
        }
        if !queue
            .batches
            .get(&batch.id)
            .is_some_and(|b| Arc::ptr_eq(b, &batch))
        {
            return Err(error(language, "cursorExpired"));
        }
        Ok(page)
    }
}

fn journal_page(
    path: &std::path::Path,
    offset: u64,
    end: u64,
    language: Language,
) -> Result<Value, RpcError> {
    let expired = || error(language, "cursorExpired");
    if offset > end {
        return Err(expired());
    }
    if end == 0 {
        return Ok(json!({"entries":[],"offset":0,"hasMore":false}));
    }
    let file = File::open(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            expired()
        } else {
            RpcError::execution(err.to_string())
        }
    })?;
    let mut reader = BufReader::new(file);
    reader
        .seek(SeekFrom::Start(offset.saturating_sub(1)))
        .map_err(|e| RpcError::execution(e.to_string()))?;
    if offset > 0 {
        let mut boundary = [0u8];
        reader.read_exact(&mut boundary).map_err(|_| expired())?;
        if boundary[0] != b'\n' {
            return Err(expired());
        }
    }
    let mut entries = Vec::new();
    let mut next = offset;
    let mut size = 80;
    let mut committed = reader.take(end - offset);
    while next < end && entries.len() < 100 {
        let mut line = String::new();
        let length = committed
            .read_line(&mut line)
            .map_err(|e| RpcError::execution(e.to_string()))?;
        if !line.ends_with('\n') {
            return Err(expired());
        }
        let row: Value = serde_json::from_str(&line).map_err(|_| expired())?;
        let entry = json!({
            "failure":row["failure"], "state":row["state"],
            "copy":{"transfer":{"commitState":row["copy"]["transfer"]["commitState"],"phase":row["copy"]["transfer"]["phase"]}},
            "error":row["error"].as_str().map(|e|e.chars().take(512).collect::<String>()),
            "item":{
                "name":row["item"]["name"].as_str().unwrap_or("").chars().take(256).collect::<String>(),
                "source":endpoint_label(&row["item"]["source"]),
                "destination":endpoint_label(&row["item"]["destination"])
            }
        });
        size += entry.to_string().len() + 1;
        if size > MAX_PAGE {
            if entries.is_empty() {
                return Err(error(language, "resourceLimit"));
            }
            break;
        }
        next += length as u64;
        entries.push(entry);
    }
    Ok(json!({"entries":entries,"offset":next,"hasMore":next<end}))
}

#[cfg(test)]
mod tests;
