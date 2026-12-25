//! A change only invalidates the local projection. No view data or user input
//! crosses this path. Retry state belongs to the exact surface receiving it.
use super::*;
use sodeck_plugin_protocol::{requests::ViewChanged, ApiError};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

// An index of pending deadlines only. The monitor releases this lock before
// touching workbench state. No wake sender or strong core reference is retained.
pub(crate) type ViewDeadlines = Arc<Mutex<BTreeSet<(Instant, Arc<str>)>>>;

pub(super) struct Delivery {
    deadlines: ViewDeadlines,
    token: Arc<str>,
    revision: Option<u64>,
    deadline: Option<Instant>,
    attempts: usize,
}

enum Action {
    Send,
    Expired,
}

impl Delivery {
    pub(super) fn new(deadlines: &ViewDeadlines, token: &str) -> Self {
        Self {
            deadlines: deadlines.clone(),
            token: token.into(),
            revision: None,
            deadline: None,
            attempts: 0,
        }
    }

    fn schedule(&mut self, next: Option<Instant>) {
        if self.deadline == next {
            return;
        }
        let mut deadlines = self.deadlines.lock().unwrap();
        if let Some(at) = self.deadline {
            deadlines.remove(&(at, self.token.clone()));
        }
        if let Some(at) = next {
            deadlines.insert((at, self.token.clone()));
        }
        self.deadline = next;
    }

    fn queue(&mut self, revision: u64, now: Instant) -> bool {
        if self.revision.is_some_and(|last| last >= revision) {
            return false;
        }
        self.revision = Some(revision);
        self.schedule(Some(now));
        self.attempts = 0;
        true
    }

    fn ack(&mut self, revision: u64) -> bool {
        if self.revision != Some(revision) || self.attempts == 0 || self.deadline.is_none() {
            return false;
        }
        self.schedule(None);
        true
    }

    fn take_due(&mut self, now: Instant) -> Option<Action> {
        if self.deadline? > now {
            return None;
        }
        // Give the final send time to be acknowledged before reporting the outage.
        let Some(delay) = [250, 1000, 3000, 3000].get(self.attempts) else {
            self.schedule(None);
            return Some(Action::Expired);
        };
        self.schedule(Some(now + Duration::from_millis(*delay)));
        self.attempts += 1;
        Some(Action::Send)
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        self.schedule(None);
    }
}

impl crate::workbench::State {
    fn supports_changes(&self, view: &View) -> bool {
        self.ui
            .definitions
            .get(&view.definition_key)
            .is_some_and(|d| {
                d.available && d.view_changes && d.plugin_instance_id == view.plugin_instance_id
            })
    }

    fn receives_changes(&self, view: &View, surface: &Surface) -> bool {
        surface.ready
            && surface.phase == SurfacePhase::Active
            && !self.ui.lifecycle.view_frozen(&view.id)
            && view.ended_target.is_none()
            && self.workspaces.validate_identity(&view.context).is_ok()
            && self
                .workspaces
                .contains(&surface.window, &view.context.workspace_id)
            && self
                .ui
                .workspaces
                .get(&view.context.workspace_id)
                .and_then(|w| w.hosts.get(&surface.window))
                .is_some_and(|h| h.contains(&view.id))
    }

    pub(super) fn observation_token(&self, view: &View) -> Option<&str> {
        if !self.supports_changes(view) {
            return None;
        }
        let mut active = self
            .ui
            .surfaces
            .iter()
            .filter(|(_, s)| s.view == view.id && s.phase == SurfacePhase::Active);
        let (token, surface) = active.next()?;
        (active.next().is_none() && self.receives_changes(view, surface)).then_some(token)
    }
}

fn revision(value: &Value) -> Result<u64, ApiError> {
    crate::shared_state::parse_revision(value).map_err(|e| ApiError::invalid(e.message))
}

impl AppCore {
    pub(crate) fn ui_process_changed(
        &self,
        plugin: &str,
        instance: &str,
        params: &ViewChanged,
    ) -> Result<Value, ApiError> {
        let revision = revision(&json!(params.revision))?;
        let mut state = self.workbench_state();
        let view = state
            .ui
            .workspaces
            .get(&params.expected_context.workspace_id)
            .and_then(|w| w.views.iter().find(|v| v.id == params.view_id))
            .filter(|v| {
                v.plugin_id == plugin
                    && v.plugin_instance_id == instance
                    && v.context == params.expected_context
                    && state.supports_changes(v)
                    && (v.ended_target.is_some()
                        || state.workspaces.validate_identity(&v.context).is_ok())
            })
            .ok_or_else(|| {
                ApiError::session(
                    "staleContext",
                    self.text(
                        "component.feedback.the.component.context.changed",
                        &json!({}),
                        "组件上下文已改变",
                    ),
                )
            })?;
        // A remount or thaw always starts with a fresh read. Do not leave a
        // backlog for a surface that is absent, frozen or not yet ready.
        if let Some(token) = state.observation_token(view).map(str::to_owned) {
            if state
                .ui
                .surfaces
                .get_mut(&token)
                .unwrap()
                .changes
                .queue(revision, Instant::now())
            {
                drop(state);
                self.wake_monitor();
            }
        }
        Ok(json!({"accepted":true, "revision":params.revision}))
    }

    pub(super) fn ui_view_changed_ack(
        &self,
        window: &str,
        token: &str,
        view_id: &str,
        args: &Value,
    ) -> Result<Value, ApiError> {
        let revision = revision(&args["revision"])?;
        let context: Context = serde_json::from_value(args["context"].clone())
            .map_err(|e| ApiError::invalid(e.to_string()))?;
        let mut state = self.workbench_state();
        let view = state.ui.view(view_id)?;
        // An ACK for a frame sent before a freeze may still retire that frame.
        // It never grants a new observation or changes the close decision.
        if view.context != context
            || !state.supports_changes(view)
            || !state.ui.surfaces.get(token).is_some_and(|s| {
                s.window == window
                    && s.view == view_id
                    && s.ready
                    && s.phase != SurfacePhase::Candidate
            })
        {
            return Err(ApiError::session(
                "surfaceClosed",
                self.text(
                    "component.feedback.the.ui.mount.expired",
                    &json!({}),
                    "界面挂载已失效",
                ),
            ));
        }
        if state
            .ui
            .surfaces
            .get_mut(token)
            .unwrap()
            .changes
            .ack(revision)
        {
            drop(state);
            self.wake_monitor();
        }
        Ok(Value::Null)
    }

    pub(super) fn deliver_view_changes(&self, now: Instant) -> Option<Instant> {
        // Only this monitor consumes deadlines. Revalidate each token just
        // before sending, including after a previous listener changed ownership.
        loop {
            let token = {
                let deadlines = self.view_deadlines.lock().unwrap();
                let (at, token) = deadlines.first()?;
                if *at > now {
                    return Some(*at);
                }
                token.clone()
            };
            let token = token.as_ref();
            let mut state = self.workbench_state();
            let Some(surface) = state.ui.surfaces.get(token) else {
                continue;
            };
            let view = state
                .ui
                .view(&surface.view)
                .ok()
                .filter(|v| state.supports_changes(v) && state.receives_changes(v, surface));
            let Some(view) = view else {
                state
                    .ui
                    .surfaces
                    .get_mut(token)
                    .unwrap()
                    .changes
                    .schedule(None);
                continue;
            };
            let context = view.context.clone();
            let surface = state.ui.surfaces.get_mut(token).unwrap();
            let Some(action) = surface.changes.take_due(now) else {
                continue;
            };
            let revision = surface.changes.revision.unwrap().to_string();
            let id = surface.view.clone();
            let window = surface.window.clone();
            drop(state);
            match action {
                Action::Send => self.event("component-view-changed",
                    json!({"windowId":window,"surfaceId":token,"viewId":id,"context":context,"revision":revision})),
                Action::Expired => self.log(None, "warn", "组件状态变化通知未收到确认",
                    Some(json!({"viewId":id,"revision":revision}))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalescing_and_retries_end_after_one_diagnostic() {
        let deadlines = ViewDeadlines::default();
        let mut d = Delivery::new(&deadlines, "one");
        let mut now = Instant::now();
        assert!(d.queue(0, now));
        assert!(!d.ack(0), "an unsent notification cannot be confirmed");
        assert!(d.queue(1, now));
        assert!(!d.queue(1, now));
        assert_eq!(d.revision, Some(1));
        for delay in [250, 1000, 3000, 3000] {
            assert!(matches!(d.take_due(now), Some(Action::Send)));
            now += Duration::from_millis(delay);
            assert_eq!(d.deadline, Some(now));
            assert!(!d.queue(0, now));
            assert!(!d.ack(0));
            assert!(d.take_due(now - Duration::from_millis(1)).is_none());
        }
        assert!(matches!(d.take_due(now), Some(Action::Expired)));
        assert!(d.deadline.is_none());
        assert!(!d.queue(1, now));
        assert!(d.take_due(now + Duration::from_secs(300)).is_none());
        assert!(d.queue(2, now));
        assert!(matches!(d.take_due(now), Some(Action::Send)));
        assert!(d.ack(2));
        assert!(!d.ack(2));
        assert!(!d.queue(2, now));
        assert!(d.deadline.is_none());
        assert!(deadlines.lock().unwrap().is_empty());
        assert!(d.queue(3, now));
        assert!(d.queue(4, now + Duration::from_millis(1)));
        assert_eq!(deadlines.lock().unwrap().len(), 1);
        drop(d);
        assert!(deadlines.lock().unwrap().is_empty());
    }
}
