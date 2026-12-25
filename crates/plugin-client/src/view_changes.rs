//! A successful root read arms one notification for its logical view.
//! Business state and revisions remain owned by the plugin.
use super::{Client, Context, Inner, RpcError};
use serde_json::{json, Value};
use sodeck_plugin_protocol::requests as api;
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

// The acknowledgement only confirms admission. Bound how long a missing
// reply can delay sibling views; business RPCs retain their normal timeout.
const ACK_TIMEOUT: Duration = Duration::from_secs(1);

/// Keep one per view and exact context. Drop it on disposal or rebind.
/// Observe and mark changes under the same lock as the plugin's snapshot.
#[derive(Default)]
pub struct ViewObserver {
    binding: Option<(Arc<Dispatcher>, Arc<Target>)>,
}

struct Target {
    view: String,
    context: Context,
}

#[derive(Default)]
pub(super) struct Dispatcher {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    worker: Option<JoinHandle<()>>,
    stopped: bool,
    views: HashMap<String, Entry>,
}

struct Entry {
    target: Arc<Target>,
    armed: Option<u64>,
    pending: Option<Pending>,
}

struct Pending {
    revision: u64,
    due: Instant,
    retries: usize,
}

impl ViewObserver {
    /// Call only for an accepted root read with observe=true, including unchanged.
    pub fn observe(
        &mut self,
        client: &Client,
        view: &str,
        context: &Value,
        revision: u64,
    ) -> Result<(), RpcError> {
        let dispatcher = &client.inner.changes;
        let context: Context = serde_json::from_value(context.clone())
            .map_err(|e| RpcError::invalid(e.to_string()))?;
        let mut state = dispatcher.state.lock().unwrap();
        if state.stopped || client.is_closed() {
            return Err(client.closed_error());
        }
        if let Some((_, target)) = &self.binding {
            let entry = state
                .current(target)
                .filter(|_| target.view == view && target.context == context)
                .ok_or_else(|| {
                    RpcError::session(
                        "staleContext",
                        client.message("viewChangeExpired", "View registration expired"),
                    )
                })?;
            entry.armed = Some(revision);
            return Ok(());
        }
        let target = Arc::new(Target {
            view: view.into(),
            context,
        });
        if state.worker.is_none() {
            let sender = dispatcher.clone();
            let client = Arc::downgrade(&client.inner);
            state.worker = Some(
                thread::Builder::new()
                    .name("view-changes".into())
                    .spawn(move || sender.run(client))
                    .map_err(|err| RpcError::local(err.to_string()))?,
            );
        }
        state.views.insert(
            view.into(),
            Entry {
                target: target.clone(),
                armed: Some(revision),
                pending: None,
            },
        );
        self.binding = Some((dispatcher.clone(), target));
        Ok(())
    }

    /// Coalesce progress from the first change. A zero delay expedites final
    /// states without waiting for the progress deadline.
    pub fn changed(&self, revision: u64, delay: Duration) {
        let Some((dispatcher, target)) = &self.binding else {
            return;
        };
        let mut state = dispatcher.state.lock().unwrap();
        if let Some(entry) = state.current(target) {
            if entry.change(revision, Instant::now() + delay) {
                dispatcher.wake.notify_one();
            }
        }
    }
}

impl Drop for ViewObserver {
    fn drop(&mut self) {
        let Some((dispatcher, target)) = self.binding.take() else {
            return;
        };
        let mut state = dispatcher.state.lock().unwrap();
        if state.current(&target).is_some() {
            state.views.remove(&target.view);
            dispatcher.wake.notify_one();
        }
    }
}

impl Entry {
    fn change(&mut self, revision: u64, due: Instant) -> bool {
        let armed = self.armed.is_some_and(|r| revision > r);
        if armed {
            self.armed = None;
        }
        if let Some(job) = &mut self.pending {
            // A retry keeps its original identity unless another read has
            // armed a newer notification. Unsent changes share one deadline.
            if job.retries > 0 {
                if !armed {
                    return false;
                }
                job.retries = 0;
            }
            job.revision = job.revision.max(revision);
            let earlier = due < job.due;
            job.due = job.due.min(due);
            return earlier;
        }
        if armed {
            self.pending = Some(Pending {
                revision,
                due,
                retries: 0,
            });
        }
        armed
    }

    fn retry(&mut self, mut job: Pending, now: Instant) -> bool {
        if self.pending.is_some() {
            return false; // already superseded by a newer observation
        }
        let Some(&delay) = [250, 1000, 3000].get(job.retries) else {
            return true;
        };
        job.retries += 1;
        job.due = now + Duration::from_millis(delay);
        self.pending = Some(job);
        false
    }
}

impl State {
    fn current(&mut self, target: &Arc<Target>) -> Option<&mut Entry> {
        self.views
            .get_mut(&target.view)
            .filter(|e| Arc::ptr_eq(&e.target, target))
    }
    // Use the first deadline, not the latest revision or the insertion order.
    // A hot view cannot move ahead of an already due sibling by rearming.
    fn next(&mut self) -> Option<&mut Entry> {
        self.views
            .values_mut()
            .filter(|e| e.pending.is_some())
            .min_by_key(|e| e.pending.as_ref().unwrap().due)
    }
}

impl Dispatcher {
    pub(super) fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        state.stopped = true;
        state.views.clear();
        self.wake.notify_one();
    }

    pub(super) fn join(&self) {
        let worker = self.state.lock().unwrap().worker.take();
        if let Some(worker) = worker {
            let _ = worker.join();
        }
    }

    fn wait(&self) -> Option<(Arc<Target>, Pending)> {
        let mut state = self.state.lock().unwrap();
        while !state.stopped {
            let Some(entry) = state.next() else {
                state = self.wake.wait(state).unwrap();
                continue;
            };
            let due = entry.pending.as_ref().unwrap().due;
            let now = Instant::now();
            if due <= now {
                return Some((entry.target.clone(), entry.pending.take().unwrap()));
            }
            state = self.wake.wait_timeout(state, due - now).unwrap().0;
        }
        None
    }

    // One process-wide sender. It holds neither a business lock nor the
    // dispatcher lock during I/O and no strong client reference while idle.
    fn run(&self, owner: Weak<Inner>) {
        while let Some((target, job)) = self.wait() {
            let Some(inner) = owner.upgrade() else { return };
            let client = Client { inner };
            let revision = job.revision.to_string();
            let response = client.request_with_timeout(
                api::call::ViewChanged(api::ViewChanged {
                    view_id: target.view.clone(),
                    expected_context: target.context.clone(),
                    revision: revision.clone(),
                }),
                ACK_TIMEOUT,
            );
            match response {
                Ok(r) if r["accepted"] == true && r["revision"] == revision => continue,
                Err(e)
                    if matches!(
                        e.data["code"].as_str(),
                        Some(
                            "staleContext"
                                | "surfaceClosed"
                                | "viewClosed"
                                | "invalidParams"
                                | "methodNotFound"
                        )
                    ) =>
                {
                    continue
                }
                _ => {}
            }
            let exhausted = self
                .state
                .lock()
                .unwrap()
                .current(&target)
                .is_some_and(|entry| entry.retry(job, Instant::now()));
            if exhausted {
                let message = client.message(
                    "viewChangeFailed",
                    "The core did not confirm the view update. Refresh to check the latest state.",
                );
                let _ = client.request_with_timeout(
                    api::call::Log(api::Log {
                        level: "warn".into(),
                        message,
                        fields: Some(json!({"viewId":target.view,"revision":revision})),
                    }),
                    ACK_TIMEOUT,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
