//! External plugin processes and their versioned control channel.
use sodeck_plugin_protocol::ApiError;
mod dispatch;
pub(crate) mod localization;
use localization::Localizer;
mod manifest;
mod process;
mod rpc;

pub(crate) use manifest::read_manifest_localized;
pub(crate) use process::supervise;
pub(crate) use rpc::read_frame;

use crate::{
    core::AppCore,
    model::{PluginRecord, PluginStatus, PluginView},
};
use serde_json::{json, Value};
use std::{
    sync::{
        mpsc::{self, Receiver, Sender, SyncSender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

type Response = Result<Value, ApiError>;

/// The delivery worker must see a reply or a disconnected sender *before*
/// the wake, including when a queued call is rejected or the process exits.
#[derive(Default)]
pub(crate) struct Reply {
    tx: Option<Sender<Response>>,
    wake: Option<std::sync::Weak<crate::shared_state::StateHub>>,
}
impl Reply {
    pub(crate) fn channel(
        hub: Option<&Arc<crate::shared_state::StateHub>>,
    ) -> (Self, Receiver<Response>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                tx: Some(tx),
                wake: hub.map(Arc::downgrade),
            },
            rx,
        )
    }
    pub(crate) fn send(mut self, result: Response) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(result);
        }
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(hub) = self.wake.as_ref().and_then(std::sync::Weak::upgrade) {
            hub.wake();
        }
    }
}

pub(crate) struct Call {
    method: String,
    params: Value,
    reply: Reply,
    deadline: Instant,
    task: Option<crate::resource_tasks::Task>,
    observation: Observation,
    expire_at_deadline: bool,
}
pub(crate) type Receipt = Arc<Mutex<Option<Result<Value, ApiError>>>>;
/// A timed-out caller keeps its receipt until the real reply or process cleanup.
struct Observation {
    localizer: Localizer,
    completion: Option<Receipt>,
    command: Option<crate::commands::Delivery>,
}
impl Observation {
    fn sent(&mut self) {
        if let Some(command) = &mut self.command {
            command.sent();
        }
    }
    fn frame(&mut self, core: &AppCore, frame: &Value) {
        if let Some(command) = &mut self.command {
            command.complete(frame);
            command.log(core);
        }
    }
    fn complete(&self, result: &Result<Value, ApiError>) {
        if let Some(receipt) = &self.completion {
            *receipt.lock().unwrap() = Some(result.clone());
        }
    }
}
impl Drop for Observation {
    fn drop(&mut self) {
        if let Some(receipt) = &self.completion {
            receipt.lock().unwrap().get_or_insert_with(|| {
                Err(ApiError::local(self.localizer.text(
                    "request.ended",
                    &json!({}),
                    "The request was not sent or the plugin process ended",
                )))
            });
        }
    }
}
pub(crate) struct Control {
    calls: Receiver<Call>,
    stops: Receiver<Sender<Result<(), String>>>,
    output: Receiver<Output>,
}
enum Output {
    Wake,
    Frame(Value),
    Diagnostic(String),
    Broken(String),
}

pub(crate) struct Instance {
    localizer: Localizer,
    view: Mutex<PluginView>,
    calls: SyncSender<Call>,
    stops: SyncSender<Sender<Result<(), String>>>,
    output: SyncSender<Output>,
}

impl Instance {
    pub fn request(&self, method: &str, params: Value) -> Result<Value, ApiError> {
        self.request_tracked(method, params, None)
    }
    pub(crate) fn request_tracked(
        &self,
        method: &str,
        params: Value,
        task: Option<crate::resource_tasks::Task>,
    ) -> Result<Value, ApiError> {
        self.request_observed(method, params, task, None, rpc::REQUEST_TIMEOUT)
    }
    pub(crate) fn request_observed(
        &self,
        method: &str,
        params: Value,
        task: Option<crate::resource_tasks::Task>,
        receipt: Option<Receipt>,
        timeout: Duration,
    ) -> Result<Value, ApiError> {
        let (reply, rx) = Reply::channel(None);
        self.enqueue(Call {
            method: method.into(),
            params,
            task,
            reply,
            observation: Observation {
                localizer: self.localizer.clone(),
                completion: receipt,
                command: None,
            },
            deadline: Instant::now() + timeout,
            expire_at_deadline: false,
        })?;
        rx.recv_timeout(timeout + Duration::from_millis(100))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => self.localizer.timeout(),
                mpsc::RecvTimeoutError::Disconnected => ApiError::local(self.localizer.text(
                    "request.stopped",
                    &json!({}),
                    "Plugin communication stopped",
                )),
            })?
    }
    pub(crate) fn enqueue_state(&self, params: Value, reply: Reply) -> Result<(), ApiError> {
        self.enqueue_notification("state.changed", params, reply)
    }
    pub(crate) fn enqueue_connection_change(&self, params: Value) -> Result<(), ApiError> {
        self.enqueue_notification("connections.changed", params, Reply::default())
    }
    fn enqueue_notification(
        &self,
        method: &str,
        params: Value,
        reply: Reply,
    ) -> Result<(), ApiError> {
        self.enqueue(Call {
            method: method.into(),
            params,
            task: None,
            reply,
            observation: Observation {
                localizer: self.localizer.clone(),
                completion: None,
                command: None,
            },
            deadline: Instant::now() + rpc::REQUEST_TIMEOUT,
            expire_at_deadline: true,
        })
    }
    pub(crate) fn enqueue_command(
        &self,
        method: &str,
        params: Value,
        task: crate::resource_tasks::Task,
        delivery: crate::commands::Delivery,
    ) -> Result<(), ApiError> {
        self.enqueue(Call {
            method: method.into(),
            params,
            task: Some(task),
            reply: Reply::default(),
            observation: Observation {
                localizer: self.localizer.clone(),
                completion: None,
                command: Some(delivery),
            },
            deadline: Instant::now() + rpc::REQUEST_TIMEOUT,
            expire_at_deadline: false,
        })
    }
    fn enqueue(&self, call: Call) -> Result<(), ApiError> {
        if self.view().status != PluginStatus::Running {
            return Err(ApiError::not_sent(self.localizer.text(
                "request.unavailable",
                &json!({}),
                "The plugin is currently unavailable",
            )));
        }
        rpc::encode(
            &json!({"jsonrpc":"2.0","id":"ui-18446744073709551615","method":call.method,"params":call.params}),
            &self.localizer,
        ).map_err(ApiError::not_sent)?;
        let result = self.calls.try_send(call).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => self.localizer.busy(),
            mpsc::TrySendError::Disconnected(_) => ApiError::not_sent(self.localizer.text(
                "request.stopped",
                &json!({}),
                "Plugin communication stopped",
            )),
        });
        if result.is_ok() {
            self.wake();
        }
        result
    }
    pub fn new(
        record: PluginRecord,
        instance: String,
        core: std::sync::Weak<AppCore>,
    ) -> (
        Arc<Self>,
        Control,
        Sender<Result<(), String>>,
        Receiver<Result<(), String>>,
    ) {
        let (calls, call_rx) = mpsc::sync_channel(64);
        let (stops, stop_rx) = mpsc::sync_channel(16);
        let (output, output_rx) = mpsc::sync_channel(256);
        let (ready, ready_rx) = mpsc::channel();
        (
            Arc::new(Self {
                localizer: Localizer(core),
                view: Mutex::new(PluginView {
                    directory: record.directory,
                    manifest: record.manifest,
                    status: PluginStatus::Starting,
                    instance_id: Some(instance),
                    pid: None,
                    started_at: None,
                    error: None,
                    cleanup_complete: false,
                    enabled: record.enabled,
                    pending_restart: false,
                    pending_version: None,
                    update_error: record.update_error,
                }),
                calls,
                stops,
                output,
            }),
            Control {
                calls: call_rx,
                stops: stop_rx,
                output: output_rx,
            },
            ready,
            ready_rx,
        )
    }
    pub fn view(&self) -> PluginView {
        self.view.lock().unwrap().clone()
    }
    pub fn stop(&self) -> Result<Receiver<Result<(), String>>, String> {
        let (sender, receiver) = mpsc::channel();
        let mut view = self.view.lock().unwrap();
        if view.cleanup_complete {
            let _ = sender.send(Ok(()));
            return Ok(receiver);
        }
        self.stops.try_send(sender).map_err(|_| {
            self.localizer.text(
                "request.stopQueue",
                &json!({}),
                "The plugin stop queue is full or its supervisor is unavailable. Check the logs",
            )
        })?;
        self.wake();
        view.status = PluginStatus::Stopping;
        Ok(receiver)
    }
    pub(crate) fn wake(&self) {
        // Always enqueue before waking. A full pipe already guarantees another pass.
        let _ = self.output.try_send(Output::Wake);
    }
    fn update(&self, core: &AppCore, action: impl FnOnce(&mut PluginView)) {
        action(&mut self.view.lock().unwrap());
        core.plugins_changed();
    }
}

impl AppCore {
    pub(crate) fn plugin_instance(
        &self,
        plugin: &str,
        instance: &str,
    ) -> Option<Arc<crate::plugins::Instance>> {
        self.instances
            .lock()
            .unwrap()
            .get(plugin)
            .cloned()
            .filter(|p| {
                let v = p.view();
                v.instance_id.as_deref() == Some(instance)
                    && v.status == crate::model::PluginStatus::Running
            })
    }
}
