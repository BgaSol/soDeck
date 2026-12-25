//! Evidence belongs to the original connection, never to a later retry or a plugin resource.
use super::{localization, Error};
use crate::{
    core::now, localization::Language, servers::connection_profile::Profile, workspaces::Context,
};
use serde::Serialize;
use std::{collections::HashSet, sync::Mutex};
use tokio::sync::Notify;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum StopIntent {
    Manual,
    ConfigurationChanged,
    Lifecycle,
    Attempt,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Failure {
    pub code: &'static str,
    pub node_index: Option<usize>,
    pub system_code: Option<i32>,
    pub system_kind: Option<String>,
    pub ssh_code: Option<u32>,
    pub detail: Option<String>,
}
impl Failure {
    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            node_index: None,
            system_code: None,
            system_kind: None,
            ssh_code: None,
            detail: None,
        }
    }
    pub fn io(error: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let code = match error.kind() {
            K::ConnectionReset => "connectionReset",
            K::TimedOut => "networkTimeout",
            K::UnexpectedEof | K::BrokenPipe => "transportClosed",
            _ => "networkInterrupted",
        };
        Self {
            system_code: error.raw_os_error(),
            system_kind: Some(format!("{:?}", error.kind())),
            ..Self::new(code)
        }
    }
    pub fn ssh(error: &russh::Error) -> Option<Self> {
        Some(match error {
            russh::Error::KeepaliveTimeout => Self::new("keepaliveTimeout"),
            russh::Error::ConnectionTimeout | russh::Error::InactivityTimeout => {
                Self::new("networkTimeout")
            }
            russh::Error::IO(error) => Self::io(error),
            // These also occur when SoDeck closes the shared transport during cleanup.
            russh::Error::Disconnect | russh::Error::SendError => return None,
            russh::Error::HUP => Self::new("transportClosed"),
            russh::Error::Kex
            | russh::Error::PacketAuth
            | russh::Error::Version
            | russh::Error::Inconsistent
            | russh::Error::WrongServerSig
            | russh::Error::PacketSize(_)
            | russh::Error::DecryptionError
            | russh::Error::StrictKeyExchangeViolation { .. } => Self::new("protocolError"),
            russh::Error::Join(_) | russh::Error::IndexOutOfBounds => Self::new("internalError"),
            _ => Self::new("unknown"),
        })
    }
    fn specific(&self) -> bool {
        !matches!(self.code, "unknown" | "transportClosed")
    }
}

/// Limit at a UTF-8 boundary, strip control characters, and make omission explicit.
pub(super) fn text(value: &str, budget: usize) -> String {
    bounded(value, budget, false)
}
fn bounded(value: &str, budget: usize, lines: bool) -> String {
    let mut result = String::new();
    for c in value
        .chars()
        .filter(|c| !c.is_control() || (lines && *c == '\n'))
    {
        if result.len() + c.len_utf8() > budget {
            result.push('…');
            break;
        }
        result.push(c);
    }
    result
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteNode {
    pub index: usize,
    pub name: String,
    pub protocol: String,
    pub endpoint: String,
    pub username: Option<String>,
}
#[derive(Clone, Debug)]
pub(super) struct RouteSnapshot {
    pub target: RouteNode,
    pub nodes: Vec<RouteNode>,
    pub omitted_nodes: usize,
}
impl RouteSnapshot {
    pub fn from_profile(profile: &Profile) -> Self {
        let node = |index, n: &crate::servers::connection_profile::Node| RouteNode {
            index,
            name: text(&n.name, 256),
            protocol: if n.is_ssh() { "ssh" } else { "socks5" }.into(),
            endpoint: text(&n.endpoint(), 512),
            username: n.is_ssh().then(|| text(&n.username, 128)),
        };
        let target = node(
            profile.nodes.len() - 1,
            profile.nodes.last().expect("validated target"),
        );
        let mut nodes = Vec::new();
        let mut bytes = 0;
        for (index, n) in profile.nodes[..profile.nodes.len() - 1].iter().enumerate() {
            let safe = node(index, n);
            let size = serde_json::to_vec(&safe).expect("safe route node").len();
            if bytes + size > 6 * 1024 {
                break;
            }
            bytes += size;
            nodes.push(safe);
        }
        let omitted_nodes = profile.nodes.len() - 1 - nodes.len();
        nodes.push(target.clone());
        Self {
            target,
            nodes,
            omitted_nodes,
        }
    }
}

#[derive(Default)]
struct State {
    first: Option<(u64, Option<StopIntent>)>,
    evidence: Vec<Failure>,
    completed: HashSet<usize>,
    frozen: bool,
    omitted_evidence: usize,
}
#[derive(Default)]
pub(super) struct EndTracker {
    state: Mutex<State>,
    changed: Notify,
}
impl EndTracker {
    pub fn request_stop(&self, intent: StopIntent) {
        let mut state = self.state.lock().unwrap();
        if state.first.is_none() && !state.frozen {
            state.first = Some((now(), Some(intent)));
        }
    }
    pub fn observe(&self, mut failure: Failure, node: Option<usize>) {
        let mut state = self.state.lock().unwrap();
        if state.frozen || state.first.is_some_and(|(_, intent)| intent.is_some()) {
            return;
        }
        state.first.get_or_insert((now(), None));
        failure.node_index = node;
        if let Some(previous) = state.evidence.iter_mut().find(|f| f.node_index == node) {
            if !previous.specific() && failure.specific() {
                *previous = failure;
            }
        } else {
            if state.evidence.len() < 8 {
                state.evidence.push(failure);
            } else {
                state.omitted_evidence += 1;
            }
        }
    }
    pub fn closed(&self) {
        let mut state = self.state.lock().unwrap();
        if !state.frozen {
            state.first.get_or_insert((now(), None));
        }
    }
    pub fn complete(&self, node: usize) {
        self.state.lock().unwrap().completed.insert(node);
        self.changed.notify_waiters();
    }
    // One Client per SSH hop. disconnected and Drop both mark completion.
    // A diagnostic alone is not proof that a hop has stopped.
    pub fn ended(&self) -> bool {
        !self.state.lock().unwrap().completed.is_empty()
    }
    pub async fn wait_end(&self) {
        loop {
            let wake = self.changed.notified();
            if self.ended() {
                return;
            }
            wake.await;
        }
    }
    pub async fn completed(&self, node: usize) {
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.state.lock().unwrap().completed.contains(&node) {
                return;
            }
            notified.await;
        }
    }
    pub fn freeze(
        &self,
        context: Context,
        route: &RouteSnapshot,
        language: Language,
        version: &str,
    ) -> Option<DisconnectionRecord> {
        let mut state = self.state.lock().unwrap();
        if state.frozen {
            return None;
        }
        state.frozen = true;
        let (detected_at, intent) = state.first.unwrap_or_else(|| (now(), None));
        let reason = if let Some(intent) = intent {
            Failure::new(if intent == StopIntent::Manual {
                "manualDisconnect"
            } else if intent == StopIntent::ConfigurationChanged {
                "configurationChanged"
            } else {
                "applicationClosed"
            })
        } else {
            state
                .evidence
                .iter()
                .filter(|f| f.specific())
                .min_by_key(|f| f.node_index.unwrap_or(0))
                .cloned()
                .or_else(|| state.evidence.first().cloned())
                .unwrap_or_else(|| Failure::new("unknown"))
        };
        let evidence = state.evidence.clone();
        let omitted_evidence = state.omitted_evidence;
        drop(state);
        let t = |suffix: &str| {
            localization::text(
                language,
                &format!("end.{}.{}", reason.code, suffix),
                &serde_json::json!({}),
                suffix,
            )
        };
        let detected_node = reason
            .node_index
            .and_then(|index| route.nodes.iter().find(|node| node.index == index))
            .cloned();
        let mut record = DisconnectionRecord {
            event_id: context.connection_id.clone(),
            context,
            detected_at,
            intentional: intent.is_some(),
            summary: t("summary"),
            explanation: t("explanation"),
            hint: t("hint"),
            reason,
            detected_node,
            target: route.target.clone(),
            route: route.nodes.clone(),
            omitted_nodes: route.omitted_nodes,
            evidence,
            omitted_evidence,
            diagnostic: String::new(),
        };
        record.diagnostic = record.diagnostic_text(version);
        // The bound includes JSON escaping, not just the unescaped strings.
        while serde_json::to_vec(&record).expect("safe record").len() > 32 * 1024 {
            if !record.evidence.is_empty() {
                record.evidence.pop();
                record.omitted_evidence += 1;
                record.diagnostic = record.diagnostic_text(version);
            } else if record.route.len() > 1 {
                record.route.remove(record.route.len() - 2);
                record.omitted_nodes += 1;
                record.diagnostic = record.diagnostic_text(version);
            } else {
                record.diagnostic = bounded(&record.diagnostic, 4 * 1024, true);
            }
        }
        Some(record)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisconnectionSummary {
    pub event_id: String,
    pub context: Context,
    pub detected_at: u64,
    pub intentional: bool,
    pub summary: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisconnectionRecord {
    pub event_id: String,
    pub context: Context,
    pub detected_at: u64,
    pub intentional: bool,
    pub summary: String,
    pub explanation: String,
    pub hint: String,
    pub(super) reason: Failure,
    pub detected_node: Option<RouteNode>,
    pub target: RouteNode,
    pub route: Vec<RouteNode>,
    pub omitted_nodes: usize,
    pub(super) evidence: Vec<Failure>,
    pub omitted_evidence: usize,
    pub diagnostic: String,
}
impl DisconnectionRecord {
    pub fn summary(&self) -> DisconnectionSummary {
        DisconnectionSummary {
            event_id: self.event_id.clone(),
            context: self.context.clone(),
            detected_at: self.detected_at,
            intentional: self.intentional,
            summary: self.summary.clone(),
        }
    }
    fn diagnostic_text(&self, version: &str) -> String {
        let timestamp = time::OffsetDateTime::from_unix_timestamp_nanos(
            i128::from(self.detected_at) * 1_000_000,
        )
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| self.detected_at.to_string());
        let path = self
            .route
            .iter()
            .map(|n| format!("{} ({} {})", n.name, n.protocol, n.endpoint))
            .collect::<Vec<_>>()
            .join(" → ");
        bounded(&format!("SoDeck connection diagnostic v1\nCore: {version}\nTarget: {} ({})\nDetected: {timestamp}\nReason: {} ({})\n{}\n{}\nDetected peer: {}\nContext: {}\nReason details: {}\nEvidence: {}\nOmitted evidence: {}\nOmitted route nodes: {}\nRoute: {path}",
            self.target.name, self.target.endpoint, self.summary, self.reason.code, self.explanation, self.hint,
            serde_json::to_string(&self.detected_node).unwrap(),serde_json::to_string(&self.context).unwrap(),serde_json::to_string(&self.reason).unwrap(), serde_json::to_string(&self.evidence).unwrap(),self.omitted_evidence,self.omitted_nodes), 8 * 1024, true)
    }
}

impl Error {
    pub(super) fn end_failure(&self) -> Option<Failure> {
        if self.code == "hostChanged" {
            return Some(Failure::new("hostIdentityChanged"));
        }
        self.transport_failure.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context() -> Context {
        Context {
            workspace_id: "w".into(),
            server_id: "s".into(),
            connection_id: "c".into(),
            generation: 1,
        }
    }
    fn route() -> RouteSnapshot {
        let n = RouteNode {
            index: 0,
            name: "server".into(),
            protocol: "ssh".into(),
            endpoint: "host:22".into(),
            username: Some("ops".into()),
        };
        RouteSnapshot {
            target: n.clone(),
            nodes: vec![n],
            omitted_nodes: 0,
        }
    }
    #[tokio::test]
    async fn a_completed_jump_wakes_admission_and_survives_early_delivery() {
        let end = EndTracker::default();
        end.request_stop(StopIntent::Manual);
        assert!(!end.ended());
        let waiting = end.wait_end();
        tokio::pin!(waiting);
        tokio::select! {biased; _=&mut waiting=>panic!("intent is not completion"), _=tokio::task::yield_now()=>{}}
        end.complete(1);
        tokio::time::timeout(std::time::Duration::from_secs(1), waiting)
            .await
            .unwrap();
        end.wait_end().await;
    }
    #[test]
    fn stop_order_and_cleanup_cannot_rewrite_the_original_end() {
        for fault_first in [true, false] {
            let tracker = EndTracker::default();
            if fault_first {
                tracker.observe(Failure::new("keepaliveTimeout"), Some(0));
            }
            tracker.request_stop(StopIntent::Manual);
            tracker.observe(Failure::new("connectionReset"), None);
            let r = tracker
                .freeze(context(), &route(), Language::En, "test")
                .unwrap();
            assert_eq!(r.intentional, !fault_first);
            assert_eq!(
                r.reason.code,
                if fault_first {
                    "keepaliveTimeout"
                } else {
                    "manualDisconnect"
                }
            );
            assert!(tracker
                .freeze(context(), &route(), Language::En, "test")
                .is_none());
        }
    }
    #[test]
    fn explicit_reason_supersedes_cascade_eof_and_unknown_is_honest() {
        let tracker = EndTracker::default();
        tracker.observe(Failure::new("transportClosed"), Some(1));
        tracker.observe(Failure::new("remoteDisconnect"), Some(0));
        let r = tracker
            .freeze(context(), &route(), Language::En, "test")
            .unwrap();
        assert_eq!(r.reason.code, "remoteDisconnect");
        assert_eq!(
            EndTracker::default()
                .freeze(context(), &route(), Language::En, "test")
                .unwrap()
                .reason
                .code,
            "unknown"
        );
    }
    #[test]
    fn diagnostics_are_bounded_without_control_characters_or_split_utf8() {
        let result = text(&"密\u{1b}\0".repeat(3000), 1024);
        assert!(result.len() <= 1027);
        assert!(!result.chars().any(char::is_control));
        assert!(result.ends_with('…'));
    }
    #[test]
    fn late_callbacks_and_escaped_evidence_cannot_expand_or_rewrite_a_frozen_record() {
        let tracker = EndTracker::default();
        let mut route = route();
        route.nodes = (0..100)
            .map(|index| RouteNode {
                index,
                name: "\"".repeat(256),
                endpoint: "\"".repeat(512),
                protocol: "ssh".into(),
                username: None,
            })
            .collect();
        for index in 0..100 {
            tracker.observe(
                Failure {
                    detail: Some(text(&"\"".repeat(3000), 1024)),
                    ..Failure::new("remoteDisconnect")
                },
                Some(index),
            );
        }
        let record = tracker
            .freeze(context(), &route, Language::En, "test")
            .unwrap();
        assert!(serde_json::to_vec(&record).unwrap().len() <= 32 * 1024);
        assert!(record.diagnostic.len() <= 8 * 1024 + 3);
        assert!(record.omitted_evidence > 0);
        let original = serde_json::to_value(&record).unwrap();
        tracker.observe(Failure::new("connectionReset"), None);
        assert_eq!(serde_json::to_value(&record).unwrap(), original);
        assert!(record.diagnostic.contains('\n'));
    }
}
