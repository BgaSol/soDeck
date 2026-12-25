//! Small synchronous plugin client with a continuously running response reader.
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};
mod localization;
mod view_changes;
pub use view_changes::ViewObserver;
const MAX: usize = sodeck_plugin_protocol::FRAME_LIMIT;
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}
struct Inner {
    state: shared_state::Inbox,
    locale: Mutex<sodeck_plugin_protocol::localization::LocaleState>,
    closed: AtomicBool,
    initialized: AtomicU8,
    writer: Mutex<io::Stdout>,
    pending: Mutex<HashMap<String, mpsc::SyncSender<Result<Value, RpcError>>>>,
    changes: Arc<view_changes::Dispatcher>,
    on_close: Mutex<HashMap<u64, Box<dyn FnOnce() + Send>>>,
    sequence: AtomicU64,
}

/// Keep this guard for the lifetime of an idle worker. Dropping it unregisters
/// the wakeup unless closure has already taken ownership of the callback.
#[must_use]
pub struct CloseRegistration {
    inner: std::sync::Weak<Inner>,
    id: u64,
}
impl Drop for CloseRegistration {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            let callback = inner.on_close.lock().unwrap().remove(&self.id);
            drop(callback);
        }
    }
}
impl Client {
    fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                closed: AtomicBool::new(false),
                initialized: AtomicU8::new(0),
                writer: Mutex::new(io::stdout()),
                pending: Mutex::new(HashMap::new()),
                changes: Arc::default(),
                on_close: Mutex::default(),
                sequence: AtomicU64::new(0),
                state: shared_state::Inbox::default(),
                locale: Mutex::new(sodeck_plugin_protocol::localization::LocaleState::initial()),
            }),
        }
    }
    fn message(&self, key: &str, fallback: &str) -> String {
        localization::text(self.locale().language, key, fallback)
    }
    fn timeout(&self) -> RpcError {
        let mut error = RpcError::timeout();
        error.message = self.message(
            "timeout",
            "The component request timed out; the result is unconfirmed",
        );
        error
    }
    fn busy(&self) -> RpcError {
        let mut error = RpcError::busy();
        error.message = self.message("busy", "The component request queue is full");
        error
    }

    pub fn locale(&self) -> sodeck_plugin_protocol::localization::LocaleState {
        self.inner.locale.lock().unwrap().clone()
    }
    fn apply_locale(
        &self,
        next: sodeck_plugin_protocol::localization::LocaleState,
    ) -> Result<(), RpcError> {
        let revision = next
            .revision_number()
            .ok_or_else(|| RpcError::invalid("Invalid locale revision"))?;
        let mut current = self.inner.locale.lock().unwrap();
        if revision > current.revision_number().unwrap_or(0) {
            *current = next;
        }
        Ok(())
    }
    pub fn request<R: sodeck_plugin_protocol::requests::Call>(
        &self,
        request: R,
    ) -> Result<R::Reply, RpcError> {
        self.request_with_timeout(request, sodeck_plugin_protocol::REQUEST_TIMEOUT)
    }
    fn request_with_timeout<R: sodeck_plugin_protocol::requests::Call>(
        &self,
        request: R,
        timeout: Duration,
    ) -> Result<R::Reply, RpcError> {
        let frame = serde_json::to_value(request.into_request())
            .map_err(|e| RpcError::invalid(e.to_string()))?;
        R::decode_reply(self.send_request(
            frame["method"].as_str().unwrap(),
            frame["params"].clone(),
            timeout,
        )?)
    }
    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::Acquire)
    }
    /// Only signal the worker. Never wait for it or perform RPC here, since a
    /// reader or a failed writer may initiate closure. Capture weak owners.
    pub fn on_close(&self, wake: impl FnOnce() + Send + 'static) -> CloseRegistration {
        let id = self.inner.sequence.fetch_add(1, Ordering::Relaxed);
        let mut callbacks = self.inner.on_close.lock().unwrap();
        if self.is_closed() {
            drop(callbacks);
            wake();
        } else {
            callbacks.insert(id, Box::new(wake));
        }
        CloseRegistration {
            inner: Arc::downgrade(&self.inner),
            id,
        }
    }
    fn closed_error(&self) -> RpcError {
        RpcError::not_sent(self.message("closed", "Core communication has ended"))
    }
    // Serialize closure with request admission. Never wait for replies or
    // call back into the transport while holding the pending or writer lock.
    fn close(&self) {
        let pending = {
            let mut requests = self.inner.pending.lock().unwrap();
            if self.inner.closed.swap(true, Ordering::AcqRel) {
                return;
            }
            std::mem::take(&mut *requests)
        };
        self.inner.changes.stop();
        for reply in pending.into_values() {
            let _ = reply.send(Err(RpcError::local(
                self.message("closed", "Core communication has ended"),
            )));
        }
        let callbacks = std::mem::take(&mut *self.inner.on_close.lock().unwrap());
        for wake in callbacks.into_values() {
            wake();
        }
    }
    fn send(&self, frame: Value) -> Result<(), RpcError> {
        if self.is_closed() {
            return Err(self.closed_error());
        }
        let mut bytes =
            serde_json::to_vec(&frame).map_err(|e| RpcError::not_sent(e.to_string()))?;
        bytes.push(b'\n');
        if bytes.len() > MAX {
            return Err(RpcError::not_sent(
                self.message("frameLimit", "The control frame exceeds 64 KiB"),
            ));
        }
        let mut out = self.inner.writer.lock().unwrap();
        if self.is_closed() {
            return Err(self.closed_error());
        }
        let result = out.write_all(&bytes).and_then(|_| out.flush());
        drop(out);
        result.map_err(|e| {
            self.close();
            RpcError::local(e.to_string())
        })
    }
    fn send_request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        let id = format!(
            "plugin-{}",
            self.inner.sequence.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut pending = self.inner.pending.lock().unwrap();
            if self.is_closed() {
                return Err(self.closed_error());
            }
            if pending.len() >= 32 {
                return Err(self.busy());
            }
            pending.insert(id.clone(), tx);
        }
        let result = self
            .send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .and_then(|_| {
                rx.recv_timeout(timeout).map_err(|error| match error {
                    mpsc::RecvTimeoutError::Timeout => self.timeout(),
                    mpsc::RecvTimeoutError::Disconnected => {
                        RpcError::local(self.message("closed", "Core communication has ended"))
                    }
                })?
            });
        self.inner.pending.lock().unwrap().remove(&id);
        result
    }
}
fn read_control_line(input: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    Read::take(&mut *input, MAX as u64 + 1).read_until(b'\n', &mut line)?;
    Ok(line)
}
pub fn run(
    handler: impl Fn(&Client, sodeck_plugin_protocol::callbacks::Callback) -> Result<Value, RpcError>
        + Send
        + Sync
        + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    run_with_commands(&[], handler)
}
/// Static process-scoped handlers, dispatched by the existing bounded worker set.
pub fn run_with_commands(
    names: &'static [&'static str],
    handler: impl Fn(&Client, sodeck_plugin_protocol::callbacks::Callback) -> Result<Value, RpcError>
        + Send
        + Sync
        + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::new();
    let handler = Arc::new(handler);
    let (tx, rx) = mpsc::sync_channel::<Value>(32);
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..4 {
        let client = client.clone();
        let handler = handler.clone();
        let rx = rx.clone();
        std::thread::spawn(move || loop {
            let frame = { rx.lock().unwrap().recv() };
            let Ok(frame) = frame else { break };
            if client.is_closed() {
                break;
            }
            let method = frame["method"].as_str().unwrap_or_default();
            let result = (|| -> Result<Value, RpcError> {
                let callback = sodeck_plugin_protocol::callbacks::Callback::decode(
                    method,
                    frame["params"].clone(),
                )?;
                if method == "initialize" {
                    let init: sodeck_plugin_protocol::Initialize =
                        serde_json::from_value(frame["params"].clone())
                            .map_err(|e| RpcError::invalid(e.to_string()))?;
                    if !sodeck_plugin_protocol::compatible(&init.core_api_version, API_VERSION) {
                        return Err(RpcError::invalid(
                            client.message("apiMismatch", "Core API mismatch; API 2.5 is required"),
                        ));
                    }
                    client
                        .inner
                        .initialized
                        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                        .map_err(|_| {
                            RpcError::invalid(client.message(
                                "initializing",
                                "Initialization has already started or completed",
                            ))
                        })?;
                    if let Some(locale) = init.locale {
                        client.apply_locale(locale)?;
                    }
                    if let Err(error) = handler(&client, callback) {
                        client.inner.initialized.store(0, Ordering::Release);
                        return Err(error);
                    }
                    client.inner.initialized.store(2, Ordering::Release);
                    return Ok(json!({"apiVersion":API_VERSION,"commandHandlers":names}));
                }
                if client.inner.initialized.load(Ordering::Acquire) != 2 {
                    return Err(RpcError::invalid(
                        client.message("notInitialized", "The plugin has not initialized"),
                    ));
                }
                if method == "commands.handle"
                    && !names.iter().any(|name| frame["params"]["name"] == *name)
                {
                    return Err(RpcError::invalid(client.message(
                        "handlerMissing",
                        "The command handler is not registered",
                    )));
                }
                handler(&client, callback)
            })();
            let response = match result {
                Ok(value) => json!({"jsonrpc":"2.0","id":frame["id"],"result":value}),
                Err(error) => {
                    json!({"jsonrpc":"2.0","id":frame["id"],"error":{"code":error.code,"message":error.message,"data":error.data}})
                }
            };
            let _ = client.send(response);
        });
    }
    run_reader(&client, tx, io::stdin().lock())
}
fn run_reader(
    client: &Client,
    tx: mpsc::SyncSender<Value>,
    input: impl BufRead,
) -> Result<(), Box<dyn std::error::Error>> {
    let result = read_frames(client, tx, input);
    client.close();
    // The dispatcher may be waiting for a reply. Close the pending requests
    // before joining. A writer failure on that thread must never self-join.
    client.inner.changes.join();
    result
}
fn read_frames(
    client: &Client,
    tx: mpsc::SyncSender<Value>,
    mut input: impl BufRead,
) -> Result<(), Box<dyn std::error::Error>> {
    while !client.is_closed() {
        let line = read_control_line(&mut input)?;
        if line.is_empty() || client.is_closed() {
            break;
        }
        if line.len() > MAX {
            return Err(client
                .message("frameLimit", "The control frame exceeds 64 KiB")
                .into());
        }
        let frame: Value = serde_json::from_slice(&line)?;
        if frame["jsonrpc"] != "2.0" {
            return Err(client
                .message("protocol", "JSON-RPC 2.0 is required")
                .into());
        }
        if frame["method"] == "shutdown" {
            client.send(json!({"jsonrpc":"2.0","id":frame["id"],"result":{}}))?;
            break;
        }
        if frame.get("method").is_some() {
            if frame["method"] == "locale.changed" {
                let result = serde_json::from_value(frame["params"].clone())
                    .map_err(|e| RpcError::invalid(format!("Invalid locale: {e}")))
                    .and_then(|locale| client.apply_locale(locale));
                client.send(match result {
                    Ok(()) => json!({"jsonrpc":"2.0","id":frame["id"],"result":{}}),
                    Err(error) => error.response(frame["id"].clone()),
                })?;
                continue;
            }
            if frame["method"] == "state.changed" {
                let result = client.inner.state.receive(&frame["params"]);
                client.send(match result {
                    Ok(value)=>json!({"jsonrpc":"2.0","id":frame["id"],"result":value}),
                    Err(message)=>json!({"jsonrpc":"2.0","id":frame["id"],"error":{"code":-32000,"message":message}}),
                })?;
                continue;
            }
            if let Err(mpsc::TrySendError::Full(frame)) = tx.try_send(frame) {
                client.send(json!({"jsonrpc":"2.0","id":frame["id"],"error":{"code":-32001,"message":client.message("queueFull","The plugin queue is full")}}))?;
            }
        } else if let Some(id) = frame["id"].as_str() {
            let reply = client.inner.pending.lock().unwrap().remove(id);
            if let Some(reply) = reply {
                let result = if frame.get("error").is_some() {
                    Err(RpcError::from_frame(&frame["error"]))
                } else {
                    Ok(frame["result"].clone())
                };
                let _ = reply.send(result);
            }
        }
    }
    Ok(())
}
pub mod commands;
pub mod encoding;
pub mod file_editor;
pub mod program;
pub mod settings;
pub mod shared_state;

pub use sodeck_plugin_protocol::{ApiError as RpcError, Context, API_VERSION};

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, io::BufReader};

    #[test]
    fn close_wakes_current_and_late_workers_once_without_holding_the_registry() {
        let client = Client::new();
        let (tx, rx) = mpsc::channel();
        drop(client.on_close(|| panic!("unregistered worker")));
        let nested = client.clone();
        let guard = client.on_close(move || {
            let _late = nested.on_close(move || tx.send(()).unwrap());
        });
        client.close();
        client.close();
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        drop(guard);
        assert!(client.inner.on_close.lock().unwrap().is_empty());
    }

    #[test]
    fn locally_rejected_requests_never_claim_an_unknown_effect() {
        let client = Client::new();
        let large = json!({"bytes":"x".repeat(MAX)});
        assert_eq!(client.send(large).unwrap_err().data["dispatch"], "notSent");
        client.inner.closed.store(true, Ordering::Release);
        let english = client.send(json!({})).unwrap_err();
        assert_eq!(english.message, "Core communication has ended");
        client
            .apply_locale(sodeck_plugin_protocol::localization::LocaleState {
                preference: sodeck_plugin_protocol::localization::Preference::ZhCn,
                language: sodeck_plugin_protocol::localization::Language::ZhCn,
                revision: "1".into(),
                system_fallback: None,
            })
            .unwrap();
        let chinese = client.send(json!({})).unwrap_err();
        assert_eq!(chinese.message, "核心通信已结束");
        assert_eq!(english.code, chinese.code);
        assert_eq!(english.data, chinese.data);
        assert_eq!(client.timeout().code, RpcError::timeout().code);
        assert_eq!(client.timeout().data, RpcError::timeout().data);
        assert_eq!(client.busy().code, RpcError::busy().code);
        assert_eq!(client.busy().data, RpcError::busy().data);
        assert_eq!(english.message, "Core communication has ended");
        assert_eq!(
            client.send(json!({})).unwrap_err().data["dispatch"],
            "notSent"
        );
        assert_eq!(RpcError::timeout().data["dispatch"], "unknown");
    }

    #[test]
    fn eof_bad_frames_and_input_errors_close_pending_requests_and_refuse_new_work() {
        for (step, ok) in [
            (ReadStep::data(vec![]), true),
            (ReadStep::data(b"{broken\n".as_slice()), false),
            (ReadStep::data(b"{}\n".as_slice()), false),
            (ReadStep::data(vec![b'x'; MAX + 1]), false),
            (ReadStep::Error(io::ErrorKind::BrokenPipe, "closed"), false),
        ] {
            let client = Client::new();
            let (reply, pending) = mpsc::sync_channel(1);
            client
                .inner
                .pending
                .lock()
                .unwrap()
                .insert("already-sent".into(), reply);
            let (tx, _rx) = mpsc::sync_channel(1);
            let input = BufReader::new(ScriptedRead::new([step]));
            assert_eq!(run_reader(&client, tx, input).is_ok(), ok);
            client.close();
            assert!(client.is_closed());
            assert_eq!(
                pending.try_recv().unwrap().unwrap_err().data["dispatch"],
                "unknown"
            );
            assert_eq!(
                client
                    .send_request("test", json!({}), Duration::ZERO)
                    .unwrap_err()
                    .data["dispatch"],
                "notSent"
            );
            assert!(client.inner.pending.lock().unwrap().is_empty());
        }
    }

    enum ReadStep {
        Data(io::Cursor<Vec<u8>>),
        Error(io::ErrorKind, &'static str),
    }
    impl ReadStep {
        fn data(bytes: impl Into<Vec<u8>>) -> Self {
            Self::Data(io::Cursor::new(bytes.into()))
        }
    }
    struct ScriptedRead {
        steps: VecDeque<ReadStep>,
        reads: usize,
        bytes_read: usize,
    }
    impl ScriptedRead {
        fn new(steps: impl IntoIterator<Item = ReadStep>) -> Self {
            Self {
                steps: steps.into_iter().collect(),
                reads: 0,
                bytes_read: 0,
            }
        }
    }
    impl Read for ScriptedRead {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            if output.is_empty() {
                return Ok(0);
            }
            self.reads += 1;
            match self.steps.pop_front() {
                Some(ReadStep::Data(mut data)) => {
                    let count = data.read(output)?;
                    self.bytes_read += count;
                    if data.position() < data.get_ref().len() as u64 {
                        self.steps.push_front(ReadStep::Data(data));
                    }
                    Ok(count)
                }
                Some(ReadStep::Error(kind, message)) => Err(io::Error::new(kind, message)),
                None => Ok(0),
            }
        }
    }

    #[test]
    fn control_line_limit_counts_lf_crlf_and_eof_bytes() {
        for ending in [b"\n".as_slice(), b"\r\n".as_slice(), b"".as_slice()] {
            for length in [MAX - 1, MAX, MAX + 1] {
                for capacity in [7, MAX + 8] {
                    let mut frame = vec![b'x'; length - ending.len()];
                    frame.extend_from_slice(ending);
                    let mut stream = frame.clone();
                    if !ending.is_empty() {
                        stream.extend_from_slice(b"next\n");
                    }
                    let mut input = BufReader::with_capacity(
                        capacity,
                        ScriptedRead::new([ReadStep::data(stream)]),
                    );
                    let line = read_control_line(&mut input).unwrap();
                    assert_eq!(line, frame);
                    assert_eq!(line.len() > MAX, length == MAX + 1);
                    let next = read_control_line(&mut input).unwrap();
                    assert_eq!(
                        next,
                        if ending.is_empty() {
                            b"".as_slice()
                        } else {
                            b"next\n".as_slice()
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn control_line_empty_eof_is_empty() {
        let mut input = BufReader::new(ScriptedRead::new([]));
        assert!(read_control_line(&mut input).unwrap().is_empty());
        assert_eq!(input.get_ref().bytes_read, 0);
    }

    #[test]
    fn oversized_control_line_keeps_its_unread_tail() {
        let mut stream = vec![b'x'; MAX + 1];
        stream.extend_from_slice(b"tail\nnext\n");
        let mut input =
            BufReader::with_capacity(MAX + 32, ScriptedRead::new([ReadStep::data(stream)]));
        assert_eq!(read_control_line(&mut input).unwrap(), vec![b'x'; MAX + 1]);
        assert_eq!(input.buffer(), b"tail\nnext\n");
        assert_eq!(read_control_line(&mut input).unwrap(), b"tail\n");
        assert_eq!(read_control_line(&mut input).unwrap(), b"next\n");
    }

    #[test]
    fn control_line_does_not_observe_errors_after_lf_or_the_limit() {
        for prefix in [b"ok\n".to_vec(), vec![b'x'; MAX + 1]] {
            let expected = prefix.clone();
            let mut input = BufReader::with_capacity(
                MAX + 1,
                ScriptedRead::new([
                    ReadStep::data(prefix),
                    ReadStep::Error(io::ErrorKind::BrokenPipe, "later error"),
                ]),
            );
            assert_eq!(read_control_line(&mut input).unwrap(), expected);
            assert_eq!(input.get_ref().reads, 1);
            assert_eq!(input.get_ref().steps.len(), 1);
            let error = read_control_line(&mut input).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
            assert_eq!(error.to_string(), "later error");
        }
    }

    #[test]
    fn control_line_errors_preserve_kind_message_and_consumed_prefix() {
        for kind in [
            io::ErrorKind::BrokenPipe,
            io::ErrorKind::InvalidData,
            io::ErrorKind::UnexpectedEof,
        ] {
            for prefix in [b"".as_slice(), b"ab".as_slice()] {
                let mut steps = Vec::new();
                if !prefix.is_empty() {
                    steps.push(ReadStep::data(prefix));
                }
                steps.push(ReadStep::Error(kind, "read failed"));
                steps.push(ReadStep::data(b"c\nnext\n".as_slice()));
                let mut input = BufReader::with_capacity(3, ScriptedRead::new(steps));
                let error = read_control_line(&mut input).unwrap_err();
                assert_eq!(error.kind(), kind);
                assert_eq!(error.to_string(), "read failed");
                assert_eq!(input.get_ref().bytes_read, prefix.len());
                assert_eq!(read_control_line(&mut input).unwrap(), b"c\n");
                assert_eq!(read_control_line(&mut input).unwrap(), b"next\n");
            }
        }
    }

    #[test]
    fn control_line_retries_interrupted_without_losing_its_prefix() {
        let mut input = BufReader::with_capacity(
            3,
            ScriptedRead::new([
                ReadStep::Error(io::ErrorKind::Interrupted, "before input"),
                ReadStep::data(b"ab".as_slice()),
                ReadStep::Error(io::ErrorKind::Interrupted, "after prefix"),
                ReadStep::Error(io::ErrorKind::Interrupted, "interrupted again"),
                ReadStep::data(b"c\nnext\n".as_slice()),
            ]),
        );
        assert_eq!(read_control_line(&mut input).unwrap(), b"abc\n");
        assert_eq!(read_control_line(&mut input).unwrap(), b"next\n");
    }

    #[test]
    fn structured_errors_keep_recovery_code_and_message() {
        let e = RpcError::from_frame(
            &json!({"code":-32000,"message":"过期","data":{"code":"staleContext"}}),
        );
        assert_eq!(e.data["code"], "staleContext");
        assert_eq!(e.message, "过期");
    }
    #[test]
    fn locale_inbox_never_accepts_late_or_invalid_revisions() {
        let client = Client::new();
        let next = sodeck_plugin_protocol::localization::LocaleState {
            language: sodeck_plugin_protocol::localization::Language::ZhCn,
            revision: "3".into(),
            ..sodeck_plugin_protocol::localization::LocaleState::initial()
        };
        client.apply_locale(next.clone()).unwrap();
        let mut stale = next.clone();
        stale.revision = "2".into();
        stale.language = sodeck_plugin_protocol::localization::Language::En;
        client.apply_locale(stale).unwrap();
        assert_eq!(client.locale(), next);
        let mut invalid = next;
        invalid.revision = "03".into();
        assert!(client.apply_locale(invalid).is_err());
    }
}

pub use sodeck_plugin_protocol as protocol;
