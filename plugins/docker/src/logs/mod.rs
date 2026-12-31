//! View-owned Docker log sessions. Core resources transport bytes, surfaces render projections.
mod contract;
mod plain;
mod records;
mod source;
mod store;
use crate::runtime;
use contract::*;
use records::Stamp;
use serde_json::{json, Value};
use sodeck_plugin_client::Client;
use source::{Metadata, Purpose, Reader, Selection};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use store::{Budget, Record, Store};
fn cli_error(
    language: sodeck_plugin_client::protocol::localization::Language,
    status: &Value,
) -> Option<String> {
    crate::cli::startup_error(language, status)
}

enum Work {
    Open(Range),
    Earlier(bool),
    Search(Range, Conditions, bool),
    Latest,
    Previous,
    Stop(bool),
}
struct Reading {
    window: store::Bookmark,
    selection: Selection,
    coverage: Value,
    navigation: Value,
}
struct ViewState {
    previous: Option<Reading>,
    pending: Value,
    stopped: bool,
    store: Store,
    meta: Option<Metadata>,
    selection: Option<Selection>,
    error: Option<String>,
    error_is_transient: bool,
    coverage: Value,
    navigation: Value,
    next_intent: u64,
    receipts: VecDeque<(String, Value)>,
    loading: bool,
    active: bool,
    follow: bool,
    closed: bool,
}
impl ViewState {
    fn update_activity(&mut self, active: bool, receiving: bool) {
        self.active = active;
        self.follow = receiving;
        if !active && !self.loading {
            self.pending = Value::Null;
        }
        if receiving {
            self.stopped = false;
        }
    }
    fn bookmark(&self) -> Option<Reading> {
        Some(Reading {
            window: self.store.bookmark(),
            selection: self.selection.clone()?,
            coverage: self.coverage.clone(),
            navigation: self.navigation.clone(),
        })
    }
    fn commit(&mut self, batch: &mut Batch, coverage: Value) {
        if let Some(bookmark) = batch.bookmark.take() {
            self.previous = Some(bookmark);
        }
        self.stopped = false;
        self.selection = Some(batch.selection.clone());
        self.coverage = coverage;
    }
    fn restore(&mut self) -> bool {
        let Some(prev) = self.previous.take() else {
            return false;
        };
        self.store.restore(prev.window);
        self.selection = Some(prev.selection);
        self.coverage = prev.coverage;
        self.navigation = prev.navigation;
        true
    }
}
struct Session {
    state: Mutex<ViewState>,
    sender: mpsc::SyncSender<(u64, Work)>,
    wake: mpsc::SyncSender<()>,
    intent: AtomicU64,
    closed: AtomicBool,
    active: AtomicBool,
}
pub struct Logs {
    workers: crate::Workers,
    sessions: Mutex<BTreeMap<String, Arc<Session>>>,
    app: runtime::Shared,
    client: Client,
    budget: Arc<Budget>,
    ids: Arc<AtomicU64>,
    history: Arc<AtomicUsize>,
}
struct HistoryPermit(Arc<AtomicUsize>);
impl Drop for HistoryPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Batch {
    reader: Reader,
    rows: Vec<Arc<Record>>,
    boundary: Vec<Arc<Record>>,
    bytes: usize,
    selection: Selection,
    bookmark: Option<Reading>,
    last_publish: Instant,
    _permit: HistoryPermit,
    conditions: Option<Conditions>,
    matches: usize,
    context: VecDeque<Arc<Record>>,
    after: usize,
    seen: BTreeSet<u64>,
    segment_end: Stamp,
    segment_start: Stamp,
    started: Instant,
    scanned: u64,
    folded: String,
}
impl Logs {
    pub fn new(client: Client, app: runtime::Shared, workers: crate::Workers) -> Arc<Self> {
        Arc::new(Self {
            workers,
            sessions: Mutex::new(BTreeMap::new()),
            app,
            client,
            budget: Budget::new(TOTAL_BYTES),
            ids: Arc::new(AtomicU64::new(1)),
            history: Arc::new(AtomicUsize::new(0)),
        })
    }
    fn session(self: &Arc<Self>, view: &str) -> Result<Arc<Session>, String> {
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(s) = sessions.get(view) {
            return Ok(s.clone());
        }
        if !self.app.lock().unwrap().views.contains_key(view) {
            return Err(crate::localization::t(
                &self.client,
                "logs.log.page.is.closed",
                json!({}),
                "日志页已关闭",
            )
            .into());
        }
        let (tx, rx) = mpsc::sync_channel(8);
        let (wake, signal) = mpsc::sync_channel(1);
        let session = Arc::new(Session {
            state: Mutex::new(ViewState {
                store: Store::new(self.budget.clone(), self.ids.clone()),
                meta: None,
                selection: None,
                error: None,
                error_is_transient: false,
                coverage: json!({"state":"waiting"}),
                navigation: json!({}),
                next_intent: 1,
                receipts: VecDeque::new(),
                loading: false,
                active: false,
                follow: false,
                closed: false,
                previous: None,
                pending: Value::Null,
                stopped: false,
            }),
            sender: tx,
            wake,
            intent: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            active: AtomicBool::new(false),
        });
        sessions.insert(view.into(), session.clone());
        let service = self.clone();
        let current = session.clone();
        let view = view.to_owned();
        let mut workers = self.workers.lock().unwrap();
        workers.retain(|w| !w.is_finished());
        workers.push(std::thread::spawn(move || {
            service.run(view, current, rx, signal)
        }));
        Ok(session)
    }
    pub fn event(
        self: &Arc<Self>,
        view: &str,
        _target: Value,
        input: &Value,
    ) -> Result<Value, String> {
        let command: Command = serde_json::from_value(input.clone()).map_err(|e| {
            crate::localization::t(
                &self.client,
                "logs.invalidRequest",
                json!({"detail":e.to_string()}),
                "日志请求无效：{detail}",
            )
        })?;
        let session = self.session(view)?;
        let mut state = session.state.lock().unwrap();
        state.store.language = self.client.locale().language;
        let request = match &command {
            Command::Open {
                request_id,
                intent_sequence,
                ..
            }
            | Command::Earlier {
                request_id,
                intent_sequence,
            }
            | Command::Later {
                request_id,
                intent_sequence,
            }
            | Command::Search {
                request_id,
                intent_sequence,
                ..
            } => Some((request_id.clone(), intent_sequence.clone())),
            _ => None,
        };
        let mut next_intent = None;
        if let Some((request, sequence)) = &request {
            if request.is_empty() || request.len() > 128 {
                return Err(crate::localization::t(
                    &self.client,
                    "logs.invalid.log.request.id",
                    json!({}),
                    "日志请求ID无效",
                )
                .into());
            }
            if let Some((_, old)) = state.receipts.iter().find(|(id, _)| id == request) {
                return if old == input {
                    Ok(json!({"accepted":true,"replayed":true}))
                } else {
                    Err(crate::localization::t(
                        &self.client,
                        "logs.parameters.differ.for.the.same.log.request",
                        json!({}),
                        "同一日志请求参数不同",
                    )
                    .into())
                };
            }
            let sequence = sequence.parse::<u64>().map_err(|_| {
                crate::localization::t(
                    &self.client,
                    "logs.invalid.log.request.sequence",
                    json!({}),
                    "日志请求序号无效",
                )
            })?;
            if sequence < state.next_intent {
                return Err(crate::localization::t(
                    &self.client,
                    "logs.original.log.request.expired",
                    json!({}),
                    "旧日志请求已过期",
                )
                .into());
            }
            next_intent = Some(sequence.checked_add(1).ok_or(crate::localization::t(
                &self.client,
                "logs.log.request.sequence.exhausted",
                json!({}),
                "日志请求序号耗尽",
            ))?);
        }
        let work = match command {
            Command::Open { range, .. } => Some(Work::Open(range)),
            Command::Earlier { .. } => Some(Work::Earlier(true)),
            Command::Later { .. } => Some(Work::Earlier(false)),
            Command::Search {
                range,
                mut conditions,
                resume,
                ..
            } => {
                conditions.validate(self.client.locale().language)?;
                if conditions.query.is_empty() {
                    return Err(crate::localization::t(
                        &self.client,
                        "logs.enter.a.history.search.query.first",
                        json!({}),
                        "请先输入历史搜索关键词",
                    )
                    .into());
                }
                conditions.normalize(state.meta.as_ref().is_some_and(|m| m.tty));
                Some(Work::Search(range, conditions, resume))
            }
            Command::Hold { revision } => {
                state.store.hold_at(revision.as_deref())?;
                None
            }
            Command::Latest => Some(Work::Latest),
            Command::Previous => Some(Work::Previous),
            Command::Stop { all } => Some(Work::Stop(all)),
            Command::Query { mut conditions } => {
                conditions.validate(self.client.locale().language)?;
                conditions.normalize(state.meta.as_ref().is_some_and(|m| m.tty));
                if state.coverage["searched"] == true
                    && !state.store.conditions.same_search(&conditions)
                {
                    state.coverage = json!({"state":"retained"});
                }
                state.store.query(conditions);
                None
            }
            Command::Context { record } => {
                state.store.context(&record)?;
                None
            }
            Command::Navigation { state: navigation } => {
                if serde_json::to_vec(&navigation).unwrap().len() > 8192 {
                    return Err(crate::localization::t(
                        &self.client,
                        "logs.log.reading.state.exceeds.the.limit",
                        json!({}),
                        "日志阅读状态超过上限",
                    )
                    .into());
                }
                state.navigation = navigation;
                None
            }
            Command::ExportBegin {
                revision,
                record,
                context,
                header,
            } => {
                if header.len() > 8192 {
                    return Err(crate::localization::t(
                        &self.client,
                        "logs.export.description.exceeds.the.limit",
                        json!({}),
                        "导出说明超过上限",
                    )
                    .into());
                }
                if revision.is_some_and(|r| r != state.store.revision()) {
                    return Err(crate::localization::t(
                        &self.client,
                        "logs.projectionChanged",
                        json!({}),
                        "日志投影已更新，请读取当前版本",
                    )
                    .into());
                }
                state.store.hold();
                state.store.refresh();
                let header = crate::localization::t(&self.client,"logs.exportHeader", json!({"header":header,"identity":
                    state
                        .meta
                        .as_ref()
                        .map(Metadata::value)
                        .unwrap_or(Value::Null),"range":state
                        .selection
                        .as_ref()
                        .map(Selection::value)
                        .unwrap_or(Value::Null),
                    "coverage":state.coverage,"conditions":serde_json::to_string(&state.store.conditions).unwrap()}),"{header}\n身份：{identity}\n时段：{range}\n覆盖：{coverage}\n条件：{conditions}");
                let result = state.store.export_begin(record.as_deref(), context, header);
                let _ = session.wake.try_send(());
                return result;
            }
            Command::ExportEnd { token } => {
                state.store.export_end(&token)?;
                None
            }
        };
        if let Some(work) = work {
            if matches!(work, Work::Earlier(_)) && state.active {
                return Err(crate::localization::t(&self.client,"logs.history.reading.has.not.finished.wait.or.stop.it.before.reading.adjacent.logs",json!({}),"历史读取尚未结束，请等待或停止后补读").into());
            }
            let generation = session
                .intent
                .load(Ordering::Acquire)
                .checked_add(1)
                .ok_or(crate::localization::t(
                    &self.client,
                    "logs.log.task.generation.exhausted",
                    json!({}),
                    "日志任务代次耗尽",
                ))?;
            session.intent.store(generation, Ordering::Release);
            if session.sender.try_send((generation, work)).is_err() {
                let _ = session.intent.compare_exchange(
                    generation,
                    generation - 1,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                return Err(crate::localization::t(
                    &self.client,
                    "logs.log.task.queue.is.full.retry.later",
                    json!({}),
                    "日志任务队列已满，请稍后重试",
                )
                .into());
            }
            if let Some(next) = next_intent {
                state.next_intent = next;
            }
            state.pending = json!({"action":input["action"],"range":input["range"]});
            state.loading = true;
            state.error = None;
            state.error_is_transient = false;
            if let Some((request, _)) = request {
                state.receipts.push_back((request.clone(), input.clone()));
                while state.receipts.len() > 32 {
                    state.receipts.pop_front();
                }
            }
        }
        if state.store.dirty {
            state.store.refresh();
        }
        let _ = session.wake.try_send(());
        Ok(json!({"accepted":true}))
    }

    pub fn read(
        &self,
        view: &str,
        context: &Value,
        query: &Value,
        observe: bool,
    ) -> Result<Value, String> {
        let read: Read = serde_json::from_value(query.clone()).map_err(|e| {
            crate::localization::t(
                &self.client,
                "logs.invalidQuery",
                json!({"detail":e.to_string()}),
                "日志只读查询无效：{detail}",
            )
        })?;
        let session = self.sessions.lock().unwrap().get(view).cloned();
        if matches!(read, Read::Status) {
            // Registration covers both readiness of the target and the session.
            // Never hold App while waiting for a long history operation.
            let state = session.as_ref().map(|s| s.state.lock().unwrap());
            let mut app = self.app.lock().unwrap();
            let target = app
                .views
                .get(view)
                .filter(|v| v.context == *context && v.kind == "logs")
                .ok_or("staleContext")?;
            let mut value=state.as_ref().map(|s|status(s,self.budget.used())).unwrap_or_else(||json!({"version":2,"ready":false,"nextIntent":"1","total":0,"navigation":{}}));
            value["targetState"] = target.data["state"].clone();
            value["targetBusy"] = json!(target.busy);
            value["targetError"] = target.data["error"].clone();
            return app.read_result(&self.client, view, value, true, observe);
        }
        let session = session.ok_or_else(|| {
            crate::localization::t(
                &self.client,
                "logs.log.session.has.not.started",
                json!({}),
                "日志会话尚未开始",
            )
        })?;
        let state = session.state.lock().unwrap();
        match read {
            Read::Status => unreachable!(),
            Read::Window {
                revision,
                start,
                count,
            } => state.store.window(&revision, start, count),
            Read::Layout { revision, start } => state.store.layout(&revision, start),
            Read::Detail { record, offset } => state.store.detail(&record, offset),
            Read::Navigate {
                record,
                direction,
                kind,
            } => state.store.navigate(record.as_deref(), direction, kind),
            Read::LocateTime { at } => state.store.locate_time(&at),
            Read::Export { token, offset } => state.store.export_read(&token, offset),
        }
    }
    pub fn snapshot(&self, view: &str) -> Result<Value, String> {
        let sessions = self.sessions.lock().unwrap();
        Ok(sessions
            .get(view)
            .map(|s| status(&s.state.lock().unwrap(), self.budget.used()))
            .unwrap_or_else(
                || json!({"version":2,"ready":false,"nextIntent":"1","total":0,"navigation":{}}),
            ))
    }
    pub fn dispose(&self, view: &str) {
        if let Some(session) = self.sessions.lock().unwrap().remove(view) {
            session.closed.store(true, Ordering::Release);
            session.intent.fetch_add(1, Ordering::AcqRel);
            let _ = session.wake.try_send(());
        }
    }
    fn permit(&self) -> Result<HistoryPermit, String> {
        self.history
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 2).then_some(n + 1)
            })
            .map_err(|_| {
                crate::localization::t(
                    &self.client,
                    "logs.at.most.two.log.history.tasks.can.run.wait.for.other.pages.to.finish",
                    json!({}),
                    "同时最多读取两个日志历史任务，请等待其他页面完成",
                )
            })?;
        Ok(HistoryPermit(self.history.clone()))
    }
    fn batch(
        &self,
        view: &str,
        meta: &Metadata,
        purpose: Purpose,
        selection: Selection,
        from: Option<Stamp>,
        end: Stamp,
        tail: Option<usize>,
        bookmark: Option<Reading>,
        conditions: Option<Conditions>,
    ) -> Result<Batch, String> {
        let permit = self.permit()?;
        let reader = Reader::open(
            &self.app,
            &self.client,
            view,
            meta,
            purpose,
            from,
            Some(end),
            tail,
        )?;
        Ok(Batch {
            reader,
            rows: vec![],
            boundary: vec![],
            bytes: 0,
            selection,
            bookmark,
            last_publish: Instant::now(),
            _permit: permit,
            folded: conditions
                .as_ref()
                .map(|c| c.query.to_lowercase())
                .unwrap_or_default(),
            conditions,
            matches: 0,
            context: VecDeque::new(),
            after: 0,
            seen: BTreeSet::new(),
            segment_end: end,
            segment_start: from.unwrap_or(Stamp::seconds(0)),
            started: Instant::now(),
            scanned: 0,
        })
    }
    fn advance(
        &self,
        view: &str,
        session: &Session,
        batch: &mut Batch,
        generation: u64,
        meta: &Metadata,
        retired: &mut Vec<Reader>,
    ) -> Result<(bool, bool), String> {
        let mut activity = false;
        for _ in 0..8 {
            let page = batch.reader.poll(&self.client)?;
            activity |= !page.waiting;
            let mut state = session.state.lock().unwrap();
            state.store.language = self.client.locale().language;
            if generation != session.intent.load(Ordering::Acquire)
                || session.closed.load(Ordering::Acquire)
            {
                return Ok((false, false));
            }
            let records = state.store.ingest(page.rows, false)?;
            for record in records {
                if let Some(conditions) = &batch.conditions {
                    let hit = conditions.hit(&record.data, &batch.folded);
                    if hit {
                        batch.matches += 1;
                        for before in &batch.context {
                            if batch.seen.insert(before.id) {
                                batch.bytes += before.cost();
                                batch.rows.push(before.clone());
                            }
                        }
                        batch.after = 11;
                    }
                    if batch.after > 0 {
                        if batch.seen.insert(record.id) {
                            batch.bytes += record.cost();
                            batch.rows.push(record.clone());
                        }
                        batch.after -= 1;
                    }
                    batch.context.push_back(record);
                    if batch.context.len() > 10 {
                        batch.context.pop_front();
                    }
                } else {
                    batch.bytes += record.cost();
                    batch.rows.push(record);
                }
                let tail = batch.reader.tail.is_some();
                let limit = if batch.reader.purpose == Purpose::Preview {
                    2 * 1024 * 1024
                } else {
                    READING_BYTES
                };
                if tail {
                    while batch.rows.len() > 1000 || batch.bytes > limit {
                        batch.bytes -= batch.rows.remove(0).cost();
                        batch.reader.clipped = true;
                    }
                } else if batch.rows.len() > ROW_LIMIT || batch.bytes > READING_BYTES {
                    while batch.rows.len() > ROW_LIMIT || batch.bytes > READING_BYTES {
                        batch.bytes -= batch.rows.pop().unwrap().cost();
                    }
                    return Err(crate::localization::t(
                        &self.client,
                        "logs.reading.results.reached.the.capacity.limit.narrow.the.time.range",
                        json!({}),
                        "当前阅读结果达到容量，请缩小时间范围",
                    )
                    .into());
                }
                if batch.matches >= 500 {
                    return Err(crate::localization::t(
                        &self.client,
                        "logs.history.search.retained.500.matches.search.is.incomplete",
                        json!({}),
                        "历史搜索已保留500条命中，搜索未完成",
                    )
                    .into());
                }
            }
            if batch.matches >= 500
                || batch.scanned + batch.reader.raw_bytes() > SCAN_BYTES
                || batch.started.elapsed() > Duration::from_secs(120)
            {
                return Err(if batch.matches >= 500 {
                    crate::localization::t(
                        &self.client,
                        "logs.history.search.retained.500.matches.search.is.incomplete",
                        json!({}),
                        "历史搜索已保留500条命中，搜索未完成",
                    )
                } else {
                    crate::localization::t(
                        &self.client,
                        "logs.log.scan.reached.its.time.or.byte.limit.reading.is.incomplete",
                        json!({}),
                        "日志扫描达到时间或字节上限，读取未完成",
                    )
                }
                .into());
            }
            if batch.conditions.is_some()
                && batch.last_publish.elapsed() > Duration::from_millis(250)
                && !batch.rows.is_empty()
            {
                let coverage = json!({"state":"reading","searched":true,"from":batch.selection.from.map(Stamp::text),"to":batch.selection.end.text(),"checkedFrom":batch.segment_end.text(),"checkingFrom":batch.segment_start.text(),"matches":batch.matches});
                state.store.set_history(batch.rows.clone(), Mode::Search)?;
                state.store.conditions = batch.conditions.clone().unwrap();
                state.commit(batch, coverage);
                batch.last_publish = Instant::now();
            }
            if !page.finished {
                if page.waiting {
                    return Ok((false, activity));
                }
                continue;
            }
            if !page.complete {
                let reason = page.status["error"]["message"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| cli_error(self.client.locale().language, &page.status))
                    .unwrap_or_else(|| {
                        crate::localization::t(
                            &self.client,
                            "logs.readIncomplete",
                            json!({"code":page.status["exitCode"]}),
                            "日志读取未完成（退出码 {code}）",
                        )
                    });
                return Err(reason);
            }
            match batch.reader.purpose {
                Purpose::BoundaryEarlier | Purpose::BoundaryLater => {
                    let earlier = batch.reader.purpose == Purpose::BoundaryEarlier;
                    let time = batch.reader.from.unwrap();
                    batch.boundary = state.store.reconcile_boundary(
                        time,
                        std::mem::take(&mut batch.rows),
                        earlier,
                    )?;
                    let start = if earlier {
                        batch.selection.lower
                    } else {
                        Some(time.next())
                    };
                    let end = if earlier {
                        time
                    } else {
                        time.add(900).min(batch.selection.upper)
                    };
                    drop(state);
                    let reader = Reader::open(
                        &self.app,
                        &self.client,
                        view,
                        meta,
                        if earlier {
                            Purpose::Earlier
                        } else {
                            Purpose::Later
                        },
                        start,
                        Some(end),
                        if earlier { Some(1000) } else { None },
                    )?;
                    let old = std::mem::replace(&mut batch.reader, reader);
                    retired.push(old);
                    batch.bytes = 0;
                    batch.segment_start = start.unwrap_or(Stamp::seconds(0));
                    batch.segment_end = end;
                    let mut state = session.state.lock().unwrap();
                    if session.intent.load(Ordering::Acquire) != generation {
                        return Ok((false, false));
                    }
                    state.pending = json!({"action":if earlier{"logs.earlier"}else{"logs.later"},"state":"reading","reason":crate::localization::t(&self.client,"logs.reading.adjacent.logs",json!({}),"正在补读相邻日志")});
                    return Ok((false, true));
                }
                Purpose::Search => {
                    batch.scanned += batch.reader.raw_bytes();
                    let start = batch.segment_start;
                    let lower = batch.selection.from.unwrap_or(Stamp::seconds(0));
                    if start > lower {
                        let end = start;
                        let start = end.before(900).max(lower);
                        drop(state);
                        let reader = Reader::open(
                            &self.app,
                            &self.client,
                            view,
                            meta,
                            Purpose::Search,
                            Some(start),
                            Some(end),
                            None,
                        )?;
                        let old = std::mem::replace(&mut batch.reader, reader);
                        retired.push(old);
                        batch.segment_start = start;
                        batch.segment_end = end;
                        batch.context.clear();
                        batch.after = 0;
                        let mut state = session.state.lock().unwrap();
                        if session.intent.load(Ordering::Acquire) != generation {
                            return Ok((false, false));
                        }
                        state.pending = json!({"action":"logs.search","state":"reading","searched":true,"from":lower.text(),"to":batch.selection.end.text(),"checkedFrom":end.text(),"checkingFrom":start.text(),"matches":batch.matches,"resumeBefore":end.text()});
                        return Ok((false, true));
                    }
                    state
                        .store
                        .set_history(std::mem::take(&mut batch.rows), Mode::Search)?;
                    state.store.conditions = batch.conditions.clone().unwrap();
                    let coverage = json!({"state":"complete","searched":true,"from":lower.text(),"to":batch.selection.end.text(),"matches":batch.matches,"scannedBytes":batch.scanned});
                    state.commit(batch, coverage);
                }
                Purpose::Earlier => {
                    let empty = batch.rows.is_empty();
                    state.store.extend_window(
                        std::mem::take(&mut batch.boundary),
                        std::mem::take(&mut batch.rows),
                    )?;
                    state.coverage = json!({"state":"preview","earlierAvailable":!empty,"reason":if empty{crate::localization::t(&self.client,"logs.no.more.readable.logs",json!({}),"没有更多可读日志")}else{crate::localization::t(&self.client,"logs.earlier.content.loaded.the.selected.history.is.not.fully.loaded",json!({}),"已补读更早内容；所选历史尚未全部加载")},"retainedPartial":batch.reader.clipped});
                }
                Purpose::Later => {
                    let empty = batch.rows.is_empty();
                    state.store.extend_window(
                        std::mem::take(&mut batch.boundary),
                        std::mem::take(&mut batch.rows),
                    )?;
                    state.coverage = json!({"state":"preview","laterAvailable":!empty,"reason":if empty{crate::localization::t(&self.client,"logs.no.readable.output.in.adjacent.ranges.try.locating.a.time",json!({}),"相邻时段没有可读输出，可选择时间定位")}else{crate::localization::t(&self.client,"logs.later.content.loaded",json!({}),"已补读更晚内容")}});
                }
                Purpose::Preview => {
                    if batch.selection.live
                        || batch.selection.lower.is_none() && batch.selection.focus.is_none()
                    {
                        state
                            .store
                            .commit_latest(batch.selection.end, std::mem::take(&mut batch.rows));
                    } else {
                        state
                            .store
                            .set_history(std::mem::take(&mut batch.rows), Mode::History)?;
                    }
                    if meta.tty {
                        state.store.conditions.sources.clear();
                    }
                    let coverage = json!({"state":"preview","from":batch.selection.from.map(Stamp::text),"to":batch.selection.end.text(),"reason":crate::localization::t(&self.client,"logs.a.limited.tail.is.shown.earlier.history.has.not.been.read",json!({}),"当前显示有限尾部，尚未读取更早历史"),"retainedPartial":batch.reader.clipped});
                    state.commit(batch, coverage);
                }
                Purpose::Follow => {}
            }
            state.loading = false;
            state.error = None;
            state.error_is_transient = false;
            state.store.refresh();
            return Ok((true, true));
        }
        Ok((false, activity))
    }
    fn keep_partial(&self, session: &Session, batch: &mut Batch, reason: &str) {
        let mut state = session.state.lock().unwrap();
        state.store.language = self.client.locale().language;
        if state
            .store
            .set_history(batch.rows.clone(), Mode::Search)
            .is_err()
        {
            return;
        }
        state.store.conditions = batch.conditions.clone().unwrap();
        state.store.refresh();
        let coverage = json!({"state":"partial","searched":true,"reason":reason,"from":batch.selection.from.map(Stamp::text),"to":batch.selection.end.text(),"checkedFrom":batch.segment_end.text(),"matches":batch.matches,"resumeBefore":if batch.segment_end<batch.selection.end{Some(batch.segment_end.text())}else{None}});
        state.commit(batch, coverage);
    }
    fn run(
        self: Arc<Self>,
        view: String,
        session: Arc<Session>,
        receiver: mpsc::Receiver<(u64, Work)>,
        signal: mpsc::Receiver<()>,
    ) {
        let wake = session.wake.clone();
        let _stop = self.client.on_close(move || {
            let _ = wake.try_send(());
        });
        let mut published = Value::Null;
        let mut dirty = false;
        let mut follow: Option<Reader> = None;
        let mut batch: Option<Batch> = None;
        let mut retired: Vec<Reader> = vec![];
        let mut metadata: Option<Metadata> = None;
        let mut last_meta = Instant::now();
        let mut reconnects = 0usize;
        let mut automatic = true;
        let mut active_generation = 0;
        let mut last_refresh = Instant::now();
        while !self.client.is_closed() && !session.closed.load(Ordering::Acquire) {
            if !self.app.lock().unwrap().views.contains_key(&view) {
                break;
            }
            let mut immediate = false;
            while let Ok((generation, work)) = receiver.try_recv() {
                immediate = true;
                if generation != session.intent.load(Ordering::Acquire) {
                    continue;
                }
                active_generation = generation;
                reconnects = 0;
                automatic = match &work {
                    Work::Open(range) => *range == Range::Latest,
                    Work::Latest => true,
                    Work::Previous => follow.is_some(),
                    Work::Search(..) | Work::Stop(true) => false,
                    Work::Stop(false) | Work::Earlier(_) => automatic,
                };
                if let Some(mut old) = batch.take() {
                    if matches!(work, Work::Stop(_)) && old.conditions.is_some() {
                        self.keep_partial(
                            &session,
                            &mut old,
                            &crate::localization::t(
                                &self.client,
                                "logs.search.stopped",
                                json!({}),
                                "搜索已停止",
                            ),
                        );
                    }
                    old.reader.cancel(&self.client);
                    retired.push(old.reader);
                }
                let result = (|| -> Result<(), String> {
                    match work {
                        Work::Open(range) => {
                            if let Some(mut old) = follow.take() {
                                old.cancel(&self.client);
                                retired.push(old);
                            }
                            let meta = Metadata::read(&self.app, &self.client, &view)?;
                            let selection =
                                meta.selection(self.client.locale().language, &range)?;
                            if selection.live {
                                follow = Some(Reader::open(
                                    &self.app,
                                    &self.client,
                                    &view,
                                    &meta,
                                    Purpose::Follow,
                                    Some(selection.end),
                                    None,
                                    None,
                                )?);
                            }
                            let bookmark = {
                                let state = session.state.lock().unwrap();
                                state
                                    .selection
                                    .as_ref()
                                    .filter(|old| {
                                        old.range != range || state.store.mode == Mode::Search
                                    })
                                    .and_then(|_| state.bookmark())
                            };
                            batch = Some(self.batch(
                                &view,
                                &meta,
                                Purpose::Preview,
                                selection.clone(),
                                selection.from,
                                selection.end,
                                Some(1000),
                                bookmark,
                                None,
                            )?);
                            metadata = Some(meta);
                        }
                        Work::Latest => {
                            let already =
                                (metadata.as_ref().is_some_and(|m| m.status != "running")
                                    && session.state.lock().unwrap().store.has_recent())
                                    || follow.is_some();
                            if already {
                                let mut state = session.state.lock().unwrap();
                                if state.store.mode != Mode::Latest {
                                    state.previous = state.bookmark();
                                    let selected = metadata
                                        .as_ref()
                                        .unwrap()
                                        .selection(self.client.locale().language, &Range::Latest)?;
                                    state.selection = Some(selected);
                                    state.coverage = json!({"state":"preview"});
                                }
                                state.store.latest();
                            } else {
                                let meta = Metadata::read(&self.app, &self.client, &view)?;
                                let selection =
                                    meta.selection(self.client.locale().language, &Range::Latest)?;
                                if selection.live {
                                    follow = Some(Reader::open(
                                        &self.app,
                                        &self.client,
                                        &view,
                                        &meta,
                                        Purpose::Follow,
                                        Some(selection.end),
                                        None,
                                        None,
                                    )?);
                                }
                                let bookmark = {
                                    let state = session.state.lock().unwrap();
                                    if state.store.mode != Mode::Latest {
                                        state.bookmark()
                                    } else {
                                        None
                                    }
                                };
                                batch = Some(self.batch(
                                    &view,
                                    &meta,
                                    Purpose::Preview,
                                    selection.clone(),
                                    None,
                                    selection.end,
                                    Some(1000),
                                    bookmark,
                                    None,
                                )?);
                                metadata = Some(meta);
                            }
                        }
                        Work::Previous => {
                            let mut state = session.state.lock().unwrap();
                            state.store.language = self.client.locale().language;
                            if !state.restore() {
                                return Err(crate::localization::t(
                                    &self.client,
                                    "logs.no.previous.history.position",
                                    json!({}),
                                    "没有可以返回的历史位置",
                                )
                                .into());
                            }
                        }
                        Work::Earlier(earlier) => {
                            let meta = Metadata::read(&self.app, &self.client, &view)?;
                            let mut state = session.state.lock().unwrap();
                            state.store.language = self.client.locale().language;
                            state.store.hold();
                            let selection =
                                state.selection.clone().ok_or(crate::localization::t(
                                    &self.client,
                                    "logs.open.logs.first",
                                    json!({}),
                                    "请先打开日志",
                                ))?;
                            let (first, last) = state.store.bounds();
                            let boundary = if earlier { first } else { last }
                                .ok_or(crate::localization::t(&self.client,"logs.current.content.has.no.reliable.source.time.choose.another.range",json!({}),"当前内容没有可靠的源时间，请选择其他时段"))?;
                            if earlier && selection.lower.is_some_and(|start| boundary <= start) {
                                return Err(crate::localization::t(&self.client,"logs.reached.the.beginning.of.the.selected.range.expand.the.range",json!({}),"已到所选时段起点，请扩大时间范围").into());
                            }
                            if !earlier && boundary >= selection.upper {
                                return Err(crate::localization::t(
                                    &self.client,
                                    "logs.reached.the.end.of.the.selected.range",
                                    json!({}),
                                    "已到所选时段终点",
                                )
                                .into());
                            }
                            drop(state);
                            batch = Some(self.batch(
                                &view,
                                &meta,
                                if earlier {
                                    Purpose::BoundaryEarlier
                                } else {
                                    Purpose::BoundaryLater
                                },
                                selection,
                                Some(boundary),
                                boundary.next(),
                                None,
                                None,
                                None,
                            )?);
                            metadata = Some(meta);
                        }
                        Work::Search(range, mut conditions, resume) => {
                            if let Some(mut old) = follow.take() {
                                old.cancel(&self.client);
                                retired.push(old);
                            }
                            let meta = Metadata::read(&self.app, &self.client, &view)?;
                            let mut state = session.state.lock().unwrap();
                            conditions.normalize(meta.tty);
                            let range = if matches!(range, Range::Latest) {
                                Range::Recent { seconds: 86400 }
                            } else {
                                range
                            };
                            let selection = if resume {
                                state
                                    .selection
                                    .clone()
                                    .filter(|sel| {
                                        sel.range == range
                                            && state.store.conditions.same_search(&conditions)
                                    })
                                    .ok_or_else(|| {
                                        crate::localization::t(
                                            &self.client,
                                            "logs.conditions.changed.before.resuming.search.again",
                                            json!({}),
                                            "继续搜索前条件已改变，请重新搜索",
                                        )
                                    })?
                            } else {
                                meta.selection(self.client.locale().language, &range)?
                            };
                            let end = if resume {
                                state.coverage["resumeBefore"]
                                    .as_str()
                                    .and_then(|t| Stamp::parse(self.client.locale().language, t).ok())
                                    .ok_or(crate::localization::t(&self.client,"logs.no.reliable.search.continuation.position.narrow.the.range.and.search.again",json!({}),"当前搜索没有可靠的继续位置，请缩小时段重新搜索"))?
                            } else {
                                selection.end
                            };
                            let bookmark = if resume { None } else { state.bookmark() };
                            let retained = if resume {
                                state
                                    .store
                                    .all()
                                    .into_iter()
                                    .filter(|r| r.data.time.is_some_and(|t| t >= end))
                                    .collect::<Vec<_>>()
                            } else {
                                vec![]
                            };
                            state.store.hold();
                            drop(state);
                            let start = end
                                .before(900)
                                .max(selection.from.unwrap_or(Stamp::seconds(0)));
                            batch = Some(self.batch(
                                &view,
                                &meta,
                                Purpose::Search,
                                selection,
                                Some(start),
                                end,
                                None,
                                bookmark,
                                Some(conditions),
                            )?);
                            if resume {
                                let batch = batch.as_mut().unwrap();
                                batch.rows = retained;
                                batch.bytes = batch.rows.iter().map(|r| r.cost()).sum();
                                let conditions = batch.conditions.as_ref().unwrap();
                                batch.matches = batch
                                    .rows
                                    .iter()
                                    .filter(|row| conditions.hit(&row.data, &batch.folded))
                                    .count();
                                batch.seen.extend(batch.rows.iter().map(|r| r.id));
                            }
                            metadata = Some(meta);
                        }
                        Work::Stop(all) => {
                            if all {
                                if let Some(mut old) = follow.take() {
                                    old.cancel(&self.client);
                                    retired.push(old);
                                }
                            }
                            let mut state = session.state.lock().unwrap();
                            state.store.language = self.client.locale().language;
                            if all {
                                state.stopped = true;
                            }
                        }
                    }
                    Ok(())
                })();
                let mut state = session.state.lock().unwrap();
                state.store.language = self.client.locale().language;
                state.loading = false;
                state.update_activity(batch.is_some(), follow.is_some());
                if let Some(meta) = &metadata {
                    state.meta = Some(meta.clone());
                }
                if let Err(error) = result {
                    automatic = follow.is_some();
                    state.error_is_transient = false;
                    state.error = Some(error);
                }
                state.store.refresh();
                last_meta = Instant::now();
            }
            let current = session.intent.load(Ordering::Acquire) == active_generation;
            let mut busy = false;
            if let Some(reader) = follow.as_mut() {
                for _ in 0..8 {
                    match reader.poll(&self.client) {
                        Ok(page) => {
                            busy |= !page.waiting;
                            let mut state = session.state.lock().unwrap();
                            state.store.language = self.client.locale().language;
                            dirty |=
                                !page.rows.is_empty() || page.finished || state.error_is_transient;
                            if state.error_is_transient {
                                state.error = None;
                                state.error_is_transient = false;
                            }
                            if !page.rows.is_empty() {
                                match state.store.ingest(page.rows, true) {
                                    Ok(rows) => state.store.append_recent(rows),
                                    Err(error) => {
                                        state.error_is_transient = false;
                                        state.error = Some(error);
                                        reader.cancel(&self.client);
                                    }
                                }
                            }
                            if page.finished {
                                if !page.complete {
                                    state.error = Some(
                                        cli_error(self.client.locale().language, &page.status)
                                            .or_else(|| {
                                                page.status["error"]["message"]
                                                    .as_str()
                                                    .map(str::to_owned)
                                            })
                                            .unwrap_or_else(|| {
                                                crate::localization::t(&self.client,"logs.log.reception.ended.final.result.is.unconfirmed",json!({}),"日志接收已结束，结束结果未确认").into()
                                            }),
                                    );
                                }
                                state.follow = false;
                                drop(state);
                                let old = follow.take().unwrap();
                                retired.push(old);
                                break;
                            }
                            if page.waiting {
                                break;
                            }
                        }
                        Err(error) => {
                            dirty = true;
                            if reader.status_unavailable {
                                let mut state = session.state.lock().unwrap();
                                state.store.language = self.client.locale().language;
                                state.error_is_transient = true;
                                state.error = Some(error);
                                break;
                            }
                            let mut state = session.state.lock().unwrap();
                            state.store.language = self.client.locale().language;
                            state.error_is_transient = false;
                            state.error = Some(error);
                            state.store.count_known = false;
                            reader.cancel(&self.client);
                            let old = follow.take().unwrap();
                            retired.push(old);
                            break;
                        }
                    }
                }
            }
            if current && batch.is_some() {
                dirty = true;
                let result = self.advance(
                    &view,
                    &session,
                    batch.as_mut().unwrap(),
                    active_generation,
                    metadata.as_ref().unwrap(),
                    &mut retired,
                );
                if session.intent.load(Ordering::Acquire) != active_generation {
                    continue;
                }
                match result {
                    Ok((done, activity)) => {
                        busy |= activity;
                        if done {
                            let old = batch.take().unwrap();
                            retired.push(old.reader);
                        }
                    }
                    Err(error)
                        if batch
                            .as_ref()
                            .is_some_and(|batch| batch.reader.status_unavailable) =>
                    {
                        let mut state = session.state.lock().unwrap();
                        state.store.language = self.client.locale().language;
                        state.error_is_transient = true;
                        state.error = Some(error);
                    }
                    Err(error) => {
                        let mut old = batch.take().unwrap();
                        if old.conditions.is_some() {
                            self.keep_partial(&session, &mut old, &error);
                        }
                        old.reader.cancel(&self.client);
                        let mut state = session.state.lock().unwrap();
                        state.store.language = self.client.locale().language;
                        state.error_is_transient = false;
                        state.error = Some(error.clone());

                        retired.push(old.reader);
                    }
                }
            }
            if check_meta(&session, &metadata, automatic, reconnects)
                && last_meta.elapsed() >= Duration::from_secs(5)
                && !session.closed.load(Ordering::Acquire)
            {
                immediate = true;
                let observed = Metadata::read(&self.app, &self.client, &view);
                if let Err(error) = &observed {
                    session.state.lock().unwrap().error = Some(error.clone());
                }
                if let Ok(meta) = observed {
                    let restarted = metadata
                        .as_ref()
                        .is_some_and(|old| old.started != meta.started);
                    let mut state = session.state.lock().unwrap();
                    state.store.language = self.client.locale().language;
                    state.meta = Some(meta.clone());
                    if restarted {
                        state.error = Some(
                            crate::localization::t(
                                &self.client,
                                "logs.container.restarted.current.reading.content.is.kept",
                                json!({}),
                                "容器重新启动；已保留当前阅读内容",
                            )
                            .into(),
                        );
                    }
                    let wants = state.store.mode == Mode::Latest;
                    drop(state);
                    if (restarted || follow.is_none())
                        && meta.status == "running"
                        && wants
                        && batch.is_none()
                        && automatic
                        && reconnects < 3
                    {
                        reconnects += 1;
                        if let Some(mut old) = follow.take() {
                            old.cancel(&self.client);
                            retired.push(old);
                        }
                        let from = metadata.as_ref().map(|m| m.now).unwrap_or(meta.now);
                        match Reader::open(
                            &self.app,
                            &self.client,
                            &view,
                            &meta,
                            Purpose::Follow,
                            Some(from),
                            None,
                            None,
                        ) {
                            Ok(reader) => {
                                follow = Some(reader);
                                let mut state = session.state.lock().unwrap();
                                state.store.language = self.client.locale().language;
                                state.error =
                                    Some(crate::localization::t(&self.client,"logs.log.reception.resumed.the.disconnected.interval.may.have.gaps.or.duplicates",json!({}),"日志接收已恢复；断开区间可能存在缺口或重复").into());
                                state.store.count_known = false;
                            }
                            Err(error) => session.state.lock().unwrap().error = Some(error),
                        }
                    }
                    metadata = Some(meta);
                }
                last_meta = Instant::now();
            }
            // A held reader still needs the unseen-count change. Body revisions
            // alone do not cover receipts, coverage, loading, or end of stream.
            const MERGE: Duration = Duration::from_millis(120);
            let ended = session.active.load(Ordering::Acquire) != batch.is_some()
                || session.state.lock().unwrap().follow != follow.is_some();
            if immediate || ended || dirty && last_refresh.elapsed() >= MERGE {
                let mut state = session.state.lock().unwrap();
                state.store.language = self.client.locale().language;
                state.store.refresh();
                state.update_activity(batch.is_some(), follow.is_some());
                session.active.store(state.active, Ordering::Release);
                let mut next = status(&state, 0);
                if let Some(engine) = next["source"]["engine"].as_object_mut() {
                    engine.remove("systemTime");
                }
                if next != published && !session.closed.load(Ordering::Acquire) {
                    let mut app = self.app.lock().unwrap();
                    if let Some(v) = app.views.get_mut(&view) {
                        v.progress(if ended || immediate || !state.follow && !state.active {
                            Duration::ZERO
                        } else {
                            Duration::from_millis(60)
                        });
                    }
                    published = next;
                }
                dirty = false;
                last_refresh = Instant::now();
            }
            retired.retain_mut(|reader| !reader.release(&self.client));
            if busy {
                continue;
            }
            let mut deadline = (follow.is_some() || batch.is_some() || !retired.is_empty())
                .then(|| Instant::now() + Duration::from_millis(25));
            if dirty {
                deadline =
                    Some(deadline.map_or(last_refresh + MERGE, |at| at.min(last_refresh + MERGE)));
            }
            if check_meta(&session, &metadata, automatic, reconnects) {
                let at = last_meta + Duration::from_secs(5);
                deadline = Some(deadline.map_or(at, |d| d.min(at)));
            }
            let woke = if let Some(at) = deadline {
                signal
                    .recv_timeout(at.saturating_duration_since(Instant::now()))
                    .is_ok()
            } else {
                signal.recv().is_ok()
            };
            // Hold, query, context and export commands update the store directly.
            dirty |= woke;
        }
        if let Some(mut reader) = follow {
            reader.cancel(&self.client);
            retired.push(reader);
        }
        if let Some(mut old) = batch {
            old.reader.cancel(&self.client);
            retired.push(old.reader);
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while !retired.is_empty() && !self.client.is_closed() && Instant::now() < deadline {
            retired.retain_mut(|reader| !reader.release(&self.client));
            if !retired.is_empty() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        session.state.lock().unwrap().closed = true;
    }
}
fn check_meta(
    session: &Session,
    metadata: &Option<Metadata>,
    automatic: bool,
    reconnects: usize,
) -> bool {
    if !automatic || metadata.is_none() {
        return false;
    }
    let state = session.state.lock().unwrap();
    state.follow || state.store.mode == Mode::Latest && reconnects < 3
}
fn status(state: &ViewState, budget: usize) -> Value {
    let mut value = state.store.status();
    value["version"] = json!(2);
    value["ready"] = json!(true);
    value["source"] = state
        .meta
        .as_ref()
        .map(Metadata::value)
        .unwrap_or(Value::Null);
    value["nextIntent"] = json!(state.next_intent.to_string());
    value["loading"] = json!(state.loading);
    value["active"] = json!(state.active);
    value["receiving"] = json!(state.follow);
    value["error"] = json!(state.error);
    value["coverage"] = state.coverage.clone();
    value["selection"] = state
        .selection
        .as_ref()
        .map(Selection::value)
        .unwrap_or(Value::Null);
    value["navigation"] = state.navigation.clone();
    value["budgetBytes"] = json!(budget);
    value["hasPrevious"] = json!(state.previous.is_some());
    value["pending"] = state.pending.clone();
    value["stopped"] = json!(state.stopped);
    value["focusTime"] = json!(state
        .selection
        .as_ref()
        .and_then(|s| s.focus)
        .map(Stamp::text));
    value
}
