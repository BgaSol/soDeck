//! One wake queue for state commits and process replies. The subscription owns
//! the current attempt, so a late reply cannot acknowledge a replacement.
use super::*;
use crate::{plugins::Reply, AppCore};
use std::time::Duration;

#[cfg(test)]
mod tests;

const MAX_PENDING: usize = 64;
const PER_INSTANCE: usize = 4;
const FRAME_TIMEOUT: Duration = sodeck_plugin_protocol::REQUEST_TIMEOUT;

#[derive(Default)]
pub(super) struct Progress {
    attempts: u8,
    deadline: Option<Instant>,
    reply: Option<mpsc::Receiver<Result<Value, sodeck_plugin_protocol::ApiError>>>,
}

impl Subscription {
    fn collect(&mut self, now: Instant) {
        let Some(deadline) = self.delivery.deadline else {
            return;
        };
        let reply = self.delivery.reply.as_ref().map(|rx| rx.try_recv());
        if matches!(reply, None | Some(Err(mpsc::TryRecvError::Empty))) && now < deadline {
            return;
        }
        self.delivery.reply = None;
        self.delivery.deadline = None;
        if self.phase == Phase::ResetRequired {
            // Reset is a one-shot notice, not a batch with an ACK.
            return;
        }
        if let (Some(Ok(Ok(value))), Some(batch)) = (reply, &self.batch) {
            if value["accepted"] == true
                && value["batchId"] == batch.id
                && value["part"] == batch.part
            {
                let (id, part) = (batch.id.clone(), batch.part);
                let applied = value.get("appliedRevision").map(parse_revision).transpose();
                if applied
                    .and_then(|revision| self.ack(&id, part, revision))
                    .is_err()
                {
                    self.reset();
                }
                return;
            }
        }
        if self.delivery.attempts >= 3 {
            self.reset();
        } else if now < deadline {
            // An early rejection or closed pipe. The attempt no longer uses
            // a process slot; the next attempt must wait for its backoff.
            self.delivery.deadline = Some(
                now + Duration::from_millis(if self.delivery.attempts == 1 {
                    100
                } else {
                    500
                }),
            );
        }
    }
}

struct Dispatch {
    subscription: String,
    reply: Option<Reply>,
}

impl StateHub {
    fn plan(
        self: &Arc<Self>,
        now: Instant,
        cursor: &mut usize,
    ) -> (Vec<Dispatch>, Option<Instant>) {
        let mut store = self.inner.lock().unwrap();
        store.expire(now);
        let mut active = 0;
        let mut per_instance = HashMap::new();
        let mut next = store.snapshots.values().map(|s| s.deadline).min();
        for sub in store.subscriptions.values_mut() {
            sub.collect(now);
            let due = sub
                .delivery
                .deadline
                .unwrap_or(sub.deadline)
                .min(sub.deadline);
            next = Some(next.map_or(due, |d| d.min(due)));
            if sub.delivery.deadline.is_some() {
                active += 1;
                if let DeliveryTarget::Process { instance_id, .. } = &sub.owner.target {
                    if sub.delivery.reply.is_some() {
                        *per_instance.entry(instance_id.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
        store.prepare_batches();
        // Expiry and batch preparation are already covered by this pass.
        store.delivery_changed = false;
        let mut jobs = Vec::new();
        let count = store.subscriptions.len();
        if count == 0 || active >= MAX_PENDING {
            return (jobs, next);
        }
        // Rotate the starting point so a stream of promptly acknowledged
        // frames cannot monopolize either the global or per-process quota.
        let mut subs: Vec<_> = store.subscriptions.values_mut().collect();
        let start = *cursor % count;
        subs.rotate_left(start);
        for (offset, sub) in subs.into_iter().enumerate() {
            if sub.delivery.deadline.is_some()
                || (sub.phase == Phase::ResetRequired && sub.delivery.attempts > 0)
                || (sub.phase != Phase::ResetRequired && sub.batch.is_none())
            {
                continue;
            }
            let reply = if let DeliveryTarget::Process { instance_id, .. } = &sub.owner.target {
                let slots = per_instance.entry(instance_id.clone()).or_default();
                if *slots >= PER_INSTANCE {
                    continue;
                }
                *slots += 1;
                let (tx, rx) = Reply::channel(Some(self));
                sub.delivery.reply = Some(rx);
                Some(tx)
            } else {
                None
            };
            sub.delivery.attempts += 1;
            if sub.phase != Phase::ResetRequired || reply.is_some() {
                active += 1;
                let due = now + FRAME_TIMEOUT;
                sub.delivery.deadline = Some(due);
                next = Some(next.map_or(due, |d| d.min(due)));
            }
            jobs.push(Dispatch {
                subscription: sub.id.clone(),
                reply,
            });
            if jobs.len() == 1 || active == MAX_PENDING {
                *cursor = (start + offset + 1) % count;
            }
            if active == MAX_PENDING {
                break;
            }
            if jobs.len() == MAX_PENDING && offset + 1 < count {
                // One-shot surface resets consume no ACK slots. Continue
                // immediately once this bounded group has been dispatched.
                next = Some(now);
                break;
            }
        }
        (jobs, next)
    }

    // Only the delivery thread starts attempts. Between planning and sending,
    // a commit can remove this ID or clear its attempt via ACK/reset.
    fn pending_frame(&self, id: &str) -> Option<(Producer, Delivery)> {
        let store = self.inner.lock().unwrap();
        let sub = store.subscriptions.get(id)?;
        if sub.delivery.attempts == 0 {
            return None;
        }
        Some((sub.owner.producer.clone(), sub.frame()?))
    }
}

pub(crate) fn start(core: &Arc<AppCore>, wake: mpsc::Receiver<()>) {
    let weak = Arc::downgrade(core);
    std::thread::spawn(move || {
        let mut cursor = 0;
        while let Some(core) = weak.upgrade() {
            let (jobs, next) = core.shared_state.plan(Instant::now(), &mut cursor);
            for Dispatch {
                subscription,
                reply,
            } in jobs
            {
                let Some((producer, frame)) = core.shared_state.pending_frame(&subscription) else {
                    continue;
                };
                match (frame.target, producer, reply) {
                    (
                        DeliveryTarget::Process { instance_id, .. },
                        Producer::Plugin { plugin_id, .. },
                        Some(reply),
                    ) => {
                        if let Some(instance) = core.plugin_instance(&plugin_id, &instance_id) {
                            let _ = instance.enqueue_state(frame.frame, reply);
                        }
                    }
                    (
                        DeliveryTarget::Surface {
                            window_id,
                            surface_id,
                        },
                        _,
                        None,
                    ) => core.event(
                        "component-state-changed",
                        json!({"windowId":window_id,"surfaceId":surface_id,"data":frame.frame}),
                    ),
                    _ => {}
                }
            }
            drop(core);
            match next {
                Some(at) => {
                    if let Err(mpsc::RecvTimeoutError::Disconnected) =
                        wake.recv_timeout(at.saturating_duration_since(Instant::now()))
                    {
                        break;
                    }
                }
                None if wake.recv().is_err() => break,
                None => {}
            }
        }
    });
}
