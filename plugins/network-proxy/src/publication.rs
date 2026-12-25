use crate::{
    rules::Rule,
    service::{now, Service},
};
use serde_json::{json, Value};
use sodeck_plugin_client::{shared_state, Client};
use std::{
    collections::HashMap,
    sync::{mpsc::Receiver, Arc},
    time::{Duration, Instant},
};
pub const SERVICE: &str = "network.tunnelService.v1";
pub const RULES: &str = "network.tunnelRules.v1";
const MERGE: Duration = Duration::from_millis(150);
const HEARTBEAT: Duration = Duration::from_secs(5);
struct Published {
    revision: String,
    value: Value,
}
struct Provider {
    context: Value,
    cache: HashMap<(&'static str, String), Option<Published>>,
    heartbeat: u64,
    next: Instant,
    failures: usize,
}

impl Provider {
    // Null means an obsolete rule. After any uncertain CAS, read the original
    // key back, including tombstones, before deciding whether a retry is due.
    fn sync(
        &mut self,
        client: &Client,
        view: &str,
        topic: &'static str,
        key: &str,
        value: Value,
    ) -> bool {
        let identity = (topic, key.to_owned());
        // None keeps the original key pending if both the write and readback
        // replies are lost. An intervening deletion must still reconcile it.
        if !matches!(self.cache.get(&identity), Some(None)) {
            let previous = self.cache.get(&identity).and_then(Option::as_ref);
            if previous.is_some_and(|p| p.value == value) {
                return true;
            }
            let mut request = json!({"topic":topic,"key":key,"expectedRevision":previous.map_or("0",|p|p.revision.as_str())});
            let op = if value.is_null() {
                "remove"
            } else {
                request["value"] = value.clone();
                "put"
            };
            if let Ok(reply) = shared_state::request(client, view, &self.context, op, request) {
                if let Some(revision) = reply["revision"].as_str() {
                    self.cache.insert(
                        identity,
                        Some(Published {
                            revision: revision.into(),
                            value,
                        }),
                    );
                    return true;
                }
            }
            self.cache.insert(identity.clone(), None);
        }
        let Ok(current) = shared_state::request(
            client,
            view,
            &self.context,
            "get",
            json!({"topic":topic,"key":key}),
        ) else {
            return false;
        };
        let record = &current["record"];
        let Some(revision) = record["revision"].as_str() else {
            return false;
        };
        let observed = record["value"].clone();
        if record["present"] != !observed.is_null() {
            return false;
        }
        let confirmed = observed == value;
        self.cache.insert(
            identity,
            Some(Published {
                revision: revision.into(),
                value: observed,
            }),
        );
        confirmed
    }
}
fn summary(value: &Value) -> Value {
    let mut value = value.clone();
    if let Some(failure) = value.get_mut("failure").and_then(Value::as_object_mut) {
        failure.remove("diagnostic");
    }
    if let Some(object) = value.as_object_mut() {
        object.remove("diagnostic");
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_failures_keep_recovery_facts_without_raw_diagnostics() {
        let value = json!({"ok":false,"target":{"host":"127.0.0.1","port":8080},"failure":{"code":"forwardingDenied","message":"拒绝转发","hint":"检查策略","diagnostic":"raw remote error"}});
        let result = summary(&value);
        assert!(result["failure"].get("diagnostic").is_none());
        assert_eq!(result["failure"]["hint"], value["failure"]["hint"]);
        assert_eq!(result["target"], value["target"]);
        assert!(value["failure"].get("diagnostic").is_some());
    }
}

fn publish(service: &Service, client: &Client, view: &str, provider: &mut Provider) -> bool {
    let (error, rows, creation) = {
        let a = service.state.lock().unwrap();
        let Some(v) = a
            .views
            .get(view)
            .filter(|v| v.kind == "manager" && v.context == provider.context)
        else {
            return true;
        };
        let rows=a.rules.items.iter().filter(|r|r.server==v.server).map(|rule|{
                    let run=a.runs.get(&rule.id).map(|r|{
                        let elsewhere=r.request["expectedContext"]!=v.context;
                        json!({"runId":r.request["operationId"],"lastError":r.last_error.as_ref().map(summary),"ruleRevision":r.rule.revision,"rule":r.rule.value(),"ownedElsewhere":elsewhere,"canStart":r.snapshot["cleanupComplete"]==true&&r.released&&r.query_error.is_none(),"released":r.released,"stopRequested":r.stop_requested,"queryError":r.query_error.as_ref().map(|s|s.chars().take(1024).collect::<String>()),"observedAt":r.observed_at.map(|s|s*1000),"snapshot":{"state":r.snapshot["state"],"cleanupComplete":r.snapshot["cleanupComplete"],"address":if elsewhere{Value::Null}else{r.snapshot["address"].clone()},"error":r.snapshot["error"]["message"].as_str().map(|s|s.chars().take(1024).collect::<String>()),"failure":r.snapshot.get("failure").map(summary)}})
                    });
                    (rule.id.clone(),json!({"version":1,"rule":Rule::value(rule),"run":run,"check":a.checks.get(&rule.id).map(summary)}))
                }).collect::<Vec<_>>();
        (
            a.rules.error.clone(),
            rows,
            a.creation
                .as_ref()
                .filter(|s| s.context == v.context)
                .map(|s| s.summary()),
        )
    };
    let obsolete = provider
        .cache
        .keys()
        .filter(|(topic, key)| *topic == RULES && !rows.iter().any(|(id, _)| id == key))
        .map(|(_, key)| key.clone())
        .collect::<Vec<_>>();
    let mut synced = true;
    for key in obsolete {
        if provider.sync(client, view, RULES, &key, Value::Null) {
            provider.cache.remove(&(RULES, key));
        } else {
            synced = false;
        }
    }
    for (id, value) in rows {
        if !provider.sync(client, view, RULES, &id, value) {
            synced = false;
            break;
        }
    }
    let heartbeat = if synced
        && (provider.heartbeat == 0 || Instant::now() >= provider.next || provider.failures != 0)
    {
        now()
    } else {
        provider.heartbeat
    };
    let status = json!({"version":1,"ready":true,"publishState":if synced{"synced"}else{"limited"},
        "storageError":error,"observedAt":heartbeat,"capabilities":{"tcpEnsure":[1,2],"ruleCheck":[1]},"creation":creation});
    if !provider.sync(client, view, SERVICE, "current", status) || !synced {
        return false;
    }
    if provider.heartbeat != heartbeat || Instant::now() >= provider.next {
        provider.heartbeat = heartbeat;
        provider.next = Instant::now() + HEARTBEAT;
    }
    true
}

pub fn start(
    service: Arc<Service>,
    client: Client,
    receive: Receiver<()>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut providers = HashMap::<String, Provider>::new();
        let mut merge = None;
        while !client.is_closed() {
            let deadline = providers.values().map(|p| p.next).chain(merge).min();
            let changed = match deadline {
                None => receive.recv().is_ok(),
                Some(due) if due <= Instant::now() => false,
                Some(due) => receive
                    .recv_timeout(due.saturating_duration_since(Instant::now()))
                    .is_ok(),
            };
            if client.is_closed() {
                break;
            }
            if changed {
                merge.get_or_insert(Instant::now() + MERGE);
                continue;
            }
            let time = Instant::now();
            let dirty = merge.is_some_and(|due| due <= time);
            if dirty {
                merge = None;
            }
            {
                let a = service.state.lock().unwrap();
                providers.retain(|id, p| {
                    a.views
                        .get(id)
                        .is_some_and(|v| v.context == p.context && v.kind == "manager")
                });
                for (id, v) in a.views.iter().filter(|(_, v)| v.kind == "manager") {
                    providers.entry(id.clone()).or_insert_with(|| Provider {
                        context: v.context.clone(),
                        cache: HashMap::new(),
                        heartbeat: 0,
                        next: time,
                        failures: 0,
                    });
                }
            }
            for (id, p) in &mut providers {
                if p.next > time && (!dirty || p.failures != 0) {
                    continue;
                }
                if publish(&service, &client, id, p) {
                    p.failures = 0;
                } else {
                    let delay = [250, 1000, 3000][p.failures.min(2)];
                    p.failures += 1;
                    p.next = Instant::now() + Duration::from_millis(delay);
                }
            }
        }
    })
}
