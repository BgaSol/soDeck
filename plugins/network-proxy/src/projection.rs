//! One page and one observer per manager. Capture the root and arm it under
//! the same App lock. Continuations keep the original bytes even during traffic.
use crate::{
    runtime::{App, View},
    service::Service,
};
use serde_json::{json, Value};
use sodeck_plugin_client::{Client, RpcError, ViewObserver};
use std::time::Duration;

const LIMIT: usize = 24 * 1024;
#[derive(Default)]
pub struct Page {
    revision: u64,
    observer: ViewObserver,
    pending: Option<Snapshot>,
    pub receipt: Value,
}
impl Page {
    pub fn changed(&mut self, delay: Duration) {
        self.revision = self.revision.saturating_add(1);
        self.observer.changed(self.revision, delay);
    }
}
struct Snapshot {
    revision: String,
    json: String,
    offset: usize,
}
impl Snapshot {
    fn cursor(&self) -> Value {
        json!({"revision":self.revision,"offset":self.offset})
    }
    fn next(&mut self) -> Value {
        // JSON encoded as a string can double in size due to quotes and slashes.
        let mut end = (self.offset + 11 * 1024).min(self.json.len());
        while !self.json.is_char_boundary(end) {
            end -= 1;
        }
        let part = &self.json[self.offset..end];
        self.offset = end;
        let next = (end < self.json.len()).then(|| self.cursor());
        json!({"revision":self.revision,"changeRevision":self.revision,"part":part,"next":next})
    }
}
impl App {
    fn display(&self, id: &str, v: &View) -> Value {
        let revision = v.page.revision.to_string();
        json!({
            "revision":revision,"changeRevision":revision,"kind":v.kind,
            "draft":v.draft,"draftRevision":v.draft_revision.to_string(),
            "navigation":v.navigation,"navigationRevision":v.navigation_revision.to_string(),
            "dirty":v.dirty,"writePending":self.write_view.as_deref()==Some(id),
            "saveReceipt":v.page.receipt,
            "catalog":self.snapshot(&v.server,v.navigation["offset"].as_u64().unwrap_or(0) as usize),
            "creation":self.creation.as_ref().filter(|s|s.manager==id&&s.context==v.context).map(|s|s.summary())
        })
    }
}
impl Service {
    pub fn response(&self, id: &str) -> Result<Value, String> {
        let a = self.state.lock().unwrap();
        let v = a.views.get(id).ok_or_else(|| {
            crate::localization::text((self.language)(), "view.closed", &json!({}), "视图已关闭")
        })?;
        let mut data = a.display(id, v);
        if serde_json::to_vec(&data).map_err(|e| e.to_string())?.len() > LIMIT {
            data.as_object_mut().unwrap().remove("catalog");
            data["incomplete"] = json!(true);
        }
        Ok(
            json!({"data":data,"metadata":{"dirty":v.dirty,"busy":a.write_view.as_deref()==Some(id)}}),
        )
    }

    pub fn read(&self, client: &Client, id: &str, p: &Value) -> Result<Value, RpcError> {
        let language = (self.language)();
        let invalid = || {
            RpcError::invalid(crate::localization::text(
                language,
                "read.invalid",
                &json!({}),
                "无效的隧道查询",
            ))
        };
        let query = &p["data"]["read"];
        if query["action"] != "snapshot"
            || query.as_object().is_none_or(|o| {
                o.keys()
                    .any(|key| !matches!(key.as_str(), "action" | "cursor" | "knownRevision"))
            })
            || serde_json::to_vec(query)
                .map_err(|e| RpcError::invalid(e.to_string()))?
                .len()
                > LIMIT
        {
            return Err(invalid());
        }
        let mut app = self.state.lock().unwrap();
        let v = app
            .views
            .get(id)
            .filter(|v| v.context == p["context"] && v.kind == "manager" && p["viewType"] == v.kind)
            .ok_or_else(|| {
                RpcError::session(
                    "staleContext",
                    crate::localization::text(
                        language,
                        "read.stale",
                        &json!({}),
                        "视图或连接已更换",
                    ),
                )
            })?;
        let result = if let Some(cursor) = query.get("cursor") {
            if query.get("knownRevision").is_some() {
                return Err(invalid());
            }
            let page = &mut app.views.get_mut(id).unwrap().page;
            let snapshot = page
                .pending
                .as_mut()
                .filter(|s| s.cursor() == *cursor)
                .ok_or_else(|| {
                    RpcError::session(
                        "cursorExpired",
                        crate::localization::text(
                            language,
                            "read.expired",
                            &json!({}),
                            "规则页已过期，请重新读取",
                        ),
                    )
                })?;
            let result = snapshot.next();
            if result["next"].is_null() {
                page.pending = None;
            }
            result
        } else {
            let revision = v.page.revision;
            let known = query
                .get("knownRevision")
                .map(|value| {
                    let text = value.as_str().ok_or_else(invalid)?;
                    text.parse::<u64>()
                        .ok()
                        .filter(|n| n.to_string() == text)
                        .ok_or_else(invalid)
                })
                .transpose()?;
            let mut pending = None;
            let result = if known == Some(revision) {
                json!({"revision":revision.to_string(),"changeRevision":revision.to_string(),"unchanged":true})
            } else {
                let value = app.display(id, v);
                let json = value.to_string();
                if json.len() <= LIMIT {
                    value
                } else {
                    let mut snapshot = Snapshot {
                        revision: revision.to_string(),
                        json,
                        offset: 0,
                    };
                    let part = snapshot.next();
                    pending = Some(snapshot);
                    part
                }
            };
            let v = app.views.get_mut(id).unwrap();
            if p["data"]["observe"] == true {
                v.page.observer.observe(client, id, &v.context, revision)?;
            }
            v.page.pending = pending;
            result
        };
        if serde_json::to_vec(&result)
            .map_err(|e| RpcError::invalid(e.to_string()))?
            .len()
            > LIMIT
        {
            return Err(invalid());
        }
        Ok(json!({"data":result}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunks_preserve_escaped_diagnostics_and_multibyte_paths() {
        let json = json!({"diagnostic":"\"\\\n\t".repeat(25000),"path":"服务器/😀".repeat(5000)})
            .to_string();
        let mut snapshot = Snapshot {
            json: json.clone(),
            revision: u64::MAX.to_string(),
            offset: 0,
        };
        let mut collected = String::new();
        loop {
            let part = snapshot.next();
            assert!(part.to_string().len() <= LIMIT);
            collected.push_str(part["part"].as_str().unwrap());
            if part["next"].is_null() {
                break;
            }
            assert_eq!(part["next"], snapshot.cursor());
        }
        assert_eq!(collected, json);
    }
}
