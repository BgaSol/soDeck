//! In-memory physical socket and plugin payload totals. Local view replay is excluded.
use crate::{resource_owner::Owner, AppCore};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{atomic::Ordering, Arc, Mutex},
    time::{Duration, Instant},
};

const WINDOW: Duration = Duration::from_secs(3);
const SOCKET_INTERVAL: Duration = Duration::from_millis(500);
const PAYLOAD_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Metrics {
    entries: Mutex<HashMap<(String, String), Total>>,
    transport: Mutex<HashMap<String, Physical>>,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_transports_remain_in_run_totals_and_idle_rates_expire() {
        let root = std::env::temp_dir().join(format!("sodeck-metrics-{}", std::process::id()));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        let change = serde_json::from_value(json!({"op":"saveServer","draft":{
            "name":"Test","host":"test.invalid","port":22,"username":"ops","route":[],
            "authentication":{"type":"password","secret":{"action":"clear"}}
        }}))
        .unwrap();
        let saved = core
            .change_catalog(core.server_catalog()["revision"].as_u64().unwrap(), change)
            .unwrap();
        let id = saved["selectedId"].as_str().unwrap();
        let first = Arc::new(crate::connections::io::Counters::default());
        core.network_metrics.register_transport(id, first.clone());
        first.sent.store(100, Ordering::Relaxed);
        first.received.store(200, Ordering::Relaxed);
        let next = Arc::new(crate::connections::io::Counters::default());
        core.network_metrics.register_transport(id, next.clone());
        next.sent.store(30, Ordering::Relaxed);
        let owner = Owner {
            plugin: "files".into(),
            instance: "one".into(),
            view: "view".into(),
            context: crate::workspaces::Context {
                workspace_id: "w".into(),
                server_id: id.into(),
                connection_id: "c".into(),
                generation: 1,
            },
        };
        core.record_business(&owner, 25, 75);
        let mut older = owner.clone();
        older.instance = "two".into();
        core.record_business(&older, 5, 10);
        for t in core.network_metrics.entries.lock().unwrap().values_mut() {
            for s in &mut t.samples {
                s.0 = Instant::now() - std::time::Duration::from_secs(4);
            }
        }
        for t in core.network_metrics.transport.lock().unwrap().values_mut() {
            t.samples.clear();
        }
        let snapshot = core.network_snapshot();
        assert_eq!(snapshot["servers"][0]["name"], "Test");
        assert!(snapshot["connections"].is_array());
        assert!(snapshot["note"].is_string());
        assert_eq!(snapshot["servers"][0]["sent"], "130");
        assert_eq!(snapshot["servers"][0]["received"], "200");
        assert_eq!(snapshot["plugins"][0]["sent"], "30");
        assert_eq!(snapshot["plugins"][0]["received"], "85");
        assert_eq!(snapshot["plugins"][0]["sentPerSecond"], 0.0);
        assert_eq!(snapshot["servers"][0]["ratePending"], true);
        let sample = core.network_sample();
        assert_eq!(sample.as_object().unwrap().len(), 2);
        assert!(sample["servers"][0].get("name").is_none());
        assert_eq!(sample["servers"][0]["serverId"], id);
        assert_eq!(sample["servers"][0]["sent"], "130");
        assert_eq!(sample["plugins"], snapshot["plugins"]);
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn windows_share_one_rate_history_and_resume_from_the_first_fresh_sample() {
        let start = Instant::now();
        let mut socket = Physical {
            current: Arc::default(),
            retired: (10, 20),
            samples: VecDeque::from([(start, 10, 20)]),
        };
        socket.current.sent.store(30, Ordering::Relaxed);
        socket.current.received.store(50, Ordering::Relaxed);
        for _ in 0..10 {
            assert_eq!(
                socket.read(start + Duration::from_secs(1)).rates,
                Some((30., 50.))
            );
        }
        assert_eq!(socket.samples.len(), 2);
        let resume = start + Duration::from_secs(10);
        socket.current.sent.store(1000, Ordering::Relaxed);
        assert_eq!(socket.read(resume).rates, None);
        assert_eq!(socket.read(resume + Duration::from_millis(20)).rates, None);
        assert_eq!(socket.samples.len(), 1);
        socket.current.sent.store(1050, Ordering::Relaxed);
        let next = socket.read(resume + Duration::from_secs(1));
        assert_eq!(next.sent, 1060);
        assert_eq!(next.rates, Some((50., 0.)));
        assert_eq!(
            socket.read(resume + Duration::from_secs(4)).rates,
            Some((0., 0.))
        );
    }
}
type Sample = (Instant, u64, u64);

fn record(samples: &mut VecDeque<Sample>, sample: Sample, interval: Duration) {
    let now = sample.0;
    while samples
        .front()
        .is_some_and(|s| now.duration_since(s.0) > WINDOW)
    {
        samples.pop_front();
    }
    if samples
        .back()
        .is_none_or(|s| now.duration_since(s.0) >= interval)
    {
        samples.push_back(sample);
    }
}

struct Reading {
    sent: u64,
    received: u64,
    rates: Option<(f64, f64)>,
}
impl Reading {
    fn wire(self, server: String, plugin: Option<String>) -> Value {
        let (up, down) = self.rates.unwrap_or_default();
        let mut row = json!({
            "sent":self.sent.to_string(), "received":self.received.to_string(),
            "sentPerSecond":up, "receivedPerSecond":down,
            "quality":if plugin.is_some() { "payload" } else { "socket" },
        });
        row["serverId"] = Value::String(server);
        if let Some(id) = plugin {
            row["pluginId"] = Value::String(id);
        }
        if self.rates.is_none() {
            row["ratePending"] = Value::Bool(true);
        }
        row
    }
}

fn rates(now: Instant, sent: u64, received: u64, sample: &Sample) -> (f64, f64) {
    let seconds = now
        .duration_since(sample.0)
        .max(PAYLOAD_INTERVAL)
        .as_secs_f64();
    (
        sent.saturating_sub(sample.1) as f64 / seconds,
        received.saturating_sub(sample.2) as f64 / seconds,
    )
}

struct Physical {
    current: Arc<crate::connections::io::Counters>,
    retired: (u64, u64),
    samples: VecDeque<Sample>,
}
impl Physical {
    fn totals(&self) -> (u64, u64) {
        let sent = self.current.sent.load(Ordering::Relaxed);
        let received = self.current.received.load(Ordering::Relaxed);
        (
            self.retired.0.saturating_add(sent),
            self.retired.1.saturating_add(received),
        )
    }
    fn read(&mut self, now: Instant) -> Reading {
        let (sent, received) = self.totals();
        record(&mut self.samples, (now, sent, received), SOCKET_INTERVAL);
        // A second window reading immediately after resume still lacks a rate baseline.
        let rates = self
            .samples
            .front()
            .filter(|s| now.duration_since(s.0) >= SOCKET_INTERVAL)
            .map(|s| rates(now, sent, received, s));
        Reading {
            sent,
            received,
            rates,
        }
    }
}
impl Metrics {
    pub(crate) fn register_transport(
        &self,
        server: &str,
        counter: Arc<crate::connections::io::Counters>,
    ) {
        let mut all = self.transport.lock().unwrap();
        if let Some(t) = all.get_mut(server) {
            t.retired = t.totals();
            t.current = counter;
        } else {
            all.insert(
                server.into(),
                Physical {
                    current: counter,
                    retired: (0, 0),
                    samples: VecDeque::from([(Instant::now(), 0, 0)]),
                },
            );
        }
    }
}
#[derive(Default)]
struct Total {
    sent: u64,
    received: u64,
    samples: VecDeque<Sample>,
}
impl Total {
    fn read(&self, now: Instant) -> Reading {
        // Payload history is written on transfer. No recent records means idle.
        let rates = self
            .samples
            .iter()
            .find(|s| now.duration_since(s.0) <= WINDOW)
            .map(|s| rates(now, self.sent, self.received, s))
            .unwrap_or_default();
        Reading {
            sent: self.sent,
            received: self.received,
            rates: Some(rates),
        }
    }
}
impl AppCore {
    pub(crate) fn record_business(&self, owner: &Owner, sent: u64, received: u64) {
        let mut entries = self.network_metrics.entries.lock().unwrap();
        let total = entries
            .entry((owner.context.server_id.clone(), owner.plugin.clone()))
            .or_default();
        record(
            &mut total.samples,
            (Instant::now(), total.sent, total.received),
            PAYLOAD_INTERVAL,
        );
        total.sent = total.sent.saturating_add(sent);
        total.received = total.received.saturating_add(received);
    }
    /// Frequent display samples do not query the connection registry or server catalog.
    pub fn network_sample(&self) -> Value {
        let plugins: Vec<_> = {
            let entries = self.network_metrics.entries.lock().unwrap();
            let now = Instant::now();
            entries
                .iter()
                .map(|(key, t)| (key.clone(), t.read(now)))
                .collect()
        };
        let servers: Vec<_> = {
            let mut sockets = self.network_metrics.transport.lock().unwrap();
            let now = Instant::now();
            sockets
                .iter_mut()
                .map(|(id, t)| (id.clone(), t.read(now)))
                .collect()
        };
        // Build JSON after releasing both locks, particularly the one shared with transfers.
        let mut sample = json!({});
        sample["servers"] = Value::Array(
            servers
                .into_iter()
                .map(|(id, t)| t.wire(id, None))
                .collect(),
        );
        sample["plugins"] = Value::Array(
            plugins
                .into_iter()
                .map(|((id, plugin), t)| t.wire(id, Some(plugin)))
                .collect(),
        );
        sample
    }
    pub fn network_snapshot(&self) -> Value {
        let mut snapshot = self.network_sample();
        let mut names = self.servers.lock().unwrap().workspace_names();
        for server in snapshot["servers"].as_array_mut().unwrap() {
            if let Some(name) = server["serverId"].as_str().and_then(|id| names.remove(id)) {
                server["name"] = Value::String(name);
            }
        }
        snapshot["connections"] = json!(self.connection_views());
        snapshot["windowSeconds"] = json!(WINDOW.as_secs());
        snapshot["allocationQuality"] = json!("unavailable");
        snapshot["note"] = json!("连接传输包含 SSH/SOCKS 封装；插件明细仅计算文件内容、PTY 和网络隧道有效载荷。目录与协议流量保留为核心/未归属，不按 JSON 大小推算。");
        snapshot
    }
}
