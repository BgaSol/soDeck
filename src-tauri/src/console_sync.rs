//! Per-document invalidations. Only the current batch and changes since it
//! was sent are retained. No polling or timer per window.
use crate::AppCore;
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct ConsoleSync(Mutex<HashMap<String, Window>>);

#[derive(Default)]
struct Window {
    registration: String,
    sequence: u64,
    pending: BTreeSet<&'static str>,
    sent: BTreeSet<&'static str>,
    deadline: Option<Instant>,
    attempts: usize,
    logs: bool,
}

impl Window {
    fn queue(&mut self, domain: &'static str, now: Instant) -> bool {
        if domain == "logs" && !self.logs {
            return false;
        }
        self.pending.insert(domain);
        if self.deadline.is_some() {
            return false;
        }
        // A change after the retry budget expired starts a fresh batch.
        self.pending.append(&mut self.sent);
        self.deadline = Some(now + Duration::from_millis(120));
        true
    }

    fn ack(&mut self, sequence: u64) -> bool {
        if self.sequence != sequence || self.sent.is_empty() {
            return false;
        }
        self.sent.clear();
        self.deadline = (!self.pending.is_empty()).then(Instant::now);
        self.deadline.is_some()
    }

    fn take_due(&mut self, now: Instant) -> bool {
        if !self.deadline.is_some_and(|at| at <= now) {
            return false;
        }
        if self.sent.is_empty() {
            self.sent = std::mem::take(&mut self.pending);
            self.sequence += 1;
            self.attempts = 0;
        }
        self.deadline = [250, 1000, 3000]
            .get(self.attempts)
            .map(|ms| now + Duration::from_millis(*ms));
        self.attempts += 1;
        true
    }
}

impl AppCore {
    pub fn register_console(&self, window: &str, registration: String) {
        let mut windows = self.console_sync.0.lock().unwrap();
        let host = windows.entry(window.into()).or_default();
        if host.registration != registration {
            *host = Window {
                registration,
                ..Default::default()
            };
        } else if host.deadline.is_none() && !host.sent.is_empty() {
            // Activation after a delivery outage. Reuse the sequence in case
            // the document accepted the batch but its acknowledgement was lost.
            host.attempts = 0;
            host.deadline = Some(Instant::now());
            drop(windows);
            self.wake_monitor();
        }
    }

    pub fn remove_console(&self, window: &str) {
        self.console_sync.0.lock().unwrap().remove(window);
    }

    pub fn console_logs(&self, window: &str, registration: &str, active: bool) {
        if let Some(host) = self.console_sync.0.lock().unwrap().get_mut(window) {
            if host.registration == registration {
                host.logs = active;
            }
        }
    }

    pub fn console_ack(&self, window: &str, registration: &str, sequence: u64) {
        let pending = self
            .console_sync
            .0
            .lock()
            .unwrap()
            .get_mut(window)
            .is_some_and(|host| host.registration == registration && host.ack(sequence));
        if pending {
            self.wake_monitor();
        }
    }

    pub(crate) fn invalidate_console(&self, event: &str) {
        let domain = match event {
            "core-changed" => "application",
            "plugins-changed" | "core-locale-changed" => "plugins",
            "updates-changed" => "updates",
            "logs-changed" => "logs",
            "messages-changed" => "messages",
            _ => return,
        };
        let now = Instant::now();
        let mut wake = false;
        for (window, host) in self.console_sync.0.lock().unwrap().iter_mut() {
            if window == "main" || matches!(domain, "application" | "plugins") {
                wake |= host.queue(domain, now);
            }
        }
        if wake {
            self.wake_monitor();
        }
    }

    pub(crate) fn deliver_console_changes(&self, now: Instant) -> Option<Instant> {
        let mut due = Vec::new();
        let mut windows = self.console_sync.0.lock().unwrap();
        for (window, host) in windows.iter_mut() {
            if host.take_due(now) {
                due.push((
                    host.deadline.is_none(),
                    json!({"windowId":window, "registration":host.registration,
                    "sequence":host.sequence, "domains":host.sent}),
                ));
            }
        }
        let deadline = windows.values().filter_map(|host| host.deadline).min();
        drop(windows);
        for (last, payload) in due {
            if last {
                // A regular log entry could recursively invalidate a log consumer.
                eprintln!(
                    "SoDeck: last console delivery retry for {}, sequence {}",
                    payload["windowId"], payload["sequence"]
                );
            }
            self.event("console-changed", payload);
        }
        deadline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_recovers_exhausted_delivery_and_reload_retires_the_old_document() {
        let root = std::env::temp_dir().join(format!("sodeck-sync-{}", std::process::id()));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        core.register_console("main", "one".into());
        core.register_console("secondary", "two".into());
        core.console_logs("main", "one", true);
        core.invalidate_console("logs-changed");
        {
            let mut windows = core.console_sync.0.lock().unwrap();
            assert!(windows["secondary"].pending.is_empty());
            let host = windows.get_mut("main").unwrap();
            for _ in 0..4 {
                assert!(host.take_due(host.deadline.unwrap()));
            }
            assert!(host.deadline.is_none());
        }
        core.register_console("main", "one".into());
        {
            let mut windows = core.console_sync.0.lock().unwrap();
            let host = windows.get_mut("main").unwrap();
            assert!(host.take_due(host.deadline.unwrap()));
            assert_eq!(host.sequence, 1);
            assert_eq!(host.sent, BTreeSet::from(["logs"]));
        }
        core.register_console("main", "new".into());
        core.invalidate_console("core-changed");
        {
            let mut windows = core.console_sync.0.lock().unwrap();
            let host = windows.get_mut("main").unwrap();
            assert!(!host.logs);
            assert!(host.take_due(host.deadline.unwrap()));
        }
        core.console_ack("main", "one", 1);
        assert!(!core.console_sync.0.lock().unwrap()["main"].sent.is_empty());
        core.remove_console("main");
        core.remove_console("secondary");
        assert!(core.console_sync.0.lock().unwrap().is_empty());
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn final_change_survives_lost_delivery_and_an_old_confirmation() {
        let mut host = Window::default();
        let now = Instant::now();
        assert!(!host.queue("logs", now));
        assert!(host.deadline.is_none());
        assert!(host.queue("updates", now));
        let first = host.deadline.unwrap();
        for _ in 0..20 {
            assert!(!host.queue("updates", now));
        }
        assert!(host.take_due(first));
        assert_eq!(host.sequence, 1);
        assert!(!host.queue("plugins", first));
        assert!(host.take_due(host.deadline.unwrap()));
        assert_eq!(host.sent, BTreeSet::from(["updates"]));
        assert!(host.ack(1));
        assert!(host.take_due(host.deadline.unwrap()));
        assert!(!host.ack(1));
        assert_eq!(host.sent, BTreeSet::from(["plugins"]));
        assert_eq!(host.sequence, 2);
        for _ in 0..3 {
            assert!(host.take_due(host.deadline.unwrap()));
        }
        assert!(host.deadline.is_none());
        assert!(host.queue("messages", now));
        assert!(host.take_due(host.deadline.unwrap()));
        assert_eq!(host.sent, BTreeSet::from(["plugins", "messages"]));
        assert!(!host.ack(3));
        assert!(host.deadline.is_none());
        assert!(host.sent.is_empty());
    }
}
