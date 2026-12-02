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
    sequence: AtomicU64,
}
impl Client {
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
        let frame = serde_json::to_value(request.into_request())
            .map_err(|e| RpcError::invalid(e.to_string()))?;
        R::decode_reply(
            self.send_request(frame["method"].as_str().unwrap(), frame["params"].clone())?,
        )
    }
    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::Acquire)
    }
    fn send(&self, frame: Value) -> Result<(), RpcError> {
        if self.inner.closed.load(Ordering::Acquire) {
            return Err(RpcError::not_sent(
                self.message("closed", "Core communication has ended"),
            ));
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
        out.write_all(&bytes)
            .and_then(|_| out.flush())
            .map_err(|e| RpcError::local(e.to_string()))
    }
    fn send_request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = format!(
            "plugin-{}",
            self.inner.sequence.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut pending = self.inner.pending.lock().unwrap();
            if pending.len() >= 32 {
                return Err(self.busy());
            }
            pending.insert(id.clone(), tx);
        }
        let result = self
            .send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .and_then(|_| {
                rx.recv_timeout(sodeck_plugin_protocol::REQUEST_TIMEOUT)
                    .map_err(|error| match error {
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
    let client = Arc::new(Client {
        inner: Arc::new(Inner {
            closed: AtomicBool::new(false),
            initialized: AtomicU8::new(0),
            writer: Mutex::new(io::stdout()),
            pending: Mutex::new(HashMap::new()),
            sequence: AtomicU64::new(0),
            state: shared_state::Inbox::default(),
            locale: Mutex::new(sodeck_plugin_protocol::localization::LocaleState::initial()),
        }),
    });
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
                            client.message("apiMismatch", "Core API mismatch; API 2.3 is required"),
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
    let mut input = io::stdin().lock();
    loop {
        let line = read_control_line(&mut input)?;
        if line.is_empty() {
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
            if let Some(reply) = client.inner.pending.lock().unwrap().remove(id) {
                let result = if frame.get("error").is_some() {
                    Err(RpcError::from_frame(&frame["error"]))
                } else {
                    Ok(frame["result"].clone())
                };
                let _ = reply.send(result);
            }
        }
    }
    client.inner.closed.store(true, Ordering::Release);
    for (_, reply) in client.inner.pending.lock().unwrap().drain() {
        let _ = reply.send(Err(RpcError::local(
            client.message("closed", "Core communication has ended"),
        )));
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
    fn locally_rejected_requests_never_claim_an_unknown_effect() {
        let client = Client {
            inner: Arc::new(Inner {
                state: shared_state::Inbox::default(),
                locale: Mutex::new(sodeck_plugin_protocol::localization::LocaleState::initial()),
                closed: AtomicBool::new(false),
                initialized: AtomicU8::new(2),
                writer: Mutex::new(io::stdout()),
                pending: Mutex::new(HashMap::new()),
                sequence: AtomicU64::new(1),
            }),
        };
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
        let client = Client {
            inner: Arc::new(Inner {
                state: shared_state::Inbox::default(),
                locale: Mutex::new(sodeck_plugin_protocol::localization::LocaleState::initial()),
                closed: AtomicBool::new(false),
                initialized: AtomicU8::new(2),
                writer: Mutex::new(io::stdout()),
                pending: Mutex::new(HashMap::new()),
                sequence: AtomicU64::new(0),
            }),
        };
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
