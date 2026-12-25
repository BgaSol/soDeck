//! Local projections from an existing logical view. Reads never schedule work.
use super::{App, Family, View, GROUPS};
use serde::Deserialize;
use serde_json::{json, Value};
use sodeck_plugin_client::RpcError;

const READ_BUDGET: usize = 24 * 1024;

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Revision(u64);
impl TryFrom<String> for Revision {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse::<u64>()
            .ok()
            .filter(|n| n.to_string() == s)
            .map(Self)
            .ok_or("invalid revision")
    }
}
#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Query {
    Snapshot {
        known_revision: Option<Revision>,
    },
    List {
        expected_revision: Revision,
        kind: String,
        group: Option<String>,
        #[serde(default)]
        offset: usize,
    },
    History {
        expected_revision: Revision,
        series_key: String,
    },
}

impl App {
    pub fn read(
        &self,
        id: &str,
        context: &Value,
        query: &Value,
    ) -> std::result::Result<Value, RpcError> {
        let text = |key: &str, fallback: &str| {
            crate::localization::in_language(self.language, key, json!({}), fallback)
        };
        let v = self.current_view(id, context)?;
        let check_revision = |expected: Revision| {
            if expected.0 == v.revision {
                Ok(())
            } else {
                Err(RpcError::session(
                    "revisionExpired",
                    text("backend.list.revision.expired", "列表修订已过期"),
                ))
            }
        };
        let invalid = || RpcError::invalid(text("backend.invalidRead", "只读查询参数无效"));
        if query.get("knownRevision").is_some_and(Value::is_null)
            || serde_json::to_vec(query).map_or(true, |bytes| bytes.len() > READ_BUDGET)
        {
            return Err(invalid());
        }
        let data = match Query::deserialize(query).map_err(|_| invalid())? {
            Query::Snapshot { known_revision } => {
                let mut snapshot = self.project(v, known_revision.map(|r| r.0));
                snapshot["changeRevision"] = json!(v.revision.to_string());
                snapshot
            }
            Query::List {
                expected_revision,
                kind,
                group,
                offset,
            } => {
                check_revision(expected_revision)?;
                self.list(v, &kind, group.as_deref(), offset)?
            }
            Query::History {
                expected_revision,
                series_key,
            } => {
                check_revision(expected_revision)?;
                if series_key.is_empty() || series_key.len() > 320 {
                    return Err(RpcError::invalid(text(
                        "backend.invalid.series.identifier",
                        "曲线标识无效",
                    )));
                }
                json!({"revision":v.revision.to_string(), "points": v.history.get(&series_key).cloned().unwrap_or_default()})
            }
        };
        if serde_json::to_vec(&data).map_or(true, |bytes| bytes.len() > READ_BUDGET) {
            return Err(RpcError::session(
                "resourceLimit",
                text(
                    "backend.data.exceeds.the.display.limit",
                    "数据超出单次展示范围",
                ),
            ));
        }
        Ok(data)
    }

    pub fn snapshot(&self, id: &str, known: Option<u64>) -> std::result::Result<Value, String> {
        let v = self.views.get(id).ok_or_else(|| {
            crate::localization::in_language(
                self.language,
                "backend.view.is.closed",
                json!({}),
                "视图已关闭",
            )
        })?;
        Ok(self.project(v, known))
    }

    fn project(&self, v: &View, known: Option<u64>) -> Value {
        // Age changes independently of data revision; a visible page derives fresh/stale locally.
        if known == Some(v.revision) {
            return json!({"revision":v.revision.to_string(),"dataRevision":v.data_revision.to_string(),"unchanged":true});
        }
        let groups: Vec<_> = v
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                json!({
                    "name": GROUPS[i], "observedAt": g.observed, "error": g.error,
                    "quarantined": g.quarantined,
                    "staleAfterMs": match i {1 => self.interval * 2000, 2 => 60000, _ => 120000}
                })
            })
            .collect();
        let mut data = v.data.data();
        let interfaces = if v.family == Some(Family::Windows) {
            &v.data.counter_interfaces
        } else {
            &v.data.interfaces
        };
        data["sources"]["interfaces"] = interfaces.meta();
        let network = selected_device(
            self.language,
            interfaces.value.as_deref().unwrap_or(&[]),
            v.navigation["interfaceId"].as_str(),
            true,
        );
        let disk = selected_device(
            self.language,
            v.data.disks.value.as_deref().unwrap_or(&[]),
            v.navigation["diskId"].as_str(),
            false,
        );
        let rates = |kind: &str, row: &Value| {
            let key = format!("{kind}:{}", row["id"].as_str().unwrap_or(""));
            v.data.rate(&key)
        };
        let filesystems = crate::filesystem::project(&v.data.mounts);
        json!({
            "revision": v.revision.to_string(), "dataRevision": v.data_revision.to_string(), "context": v.context,
            "paused": v.paused, "connected": v.connected, "collecting": v.ticket.is_some(),
            "family": v.family.map(Family::name), "intervalSeconds": self.interval,
            "data": data, "groups": groups, "navigation": v.navigation,
            "network": {"device":network, "rates":rates("net", &network)},
            "disk": {"device":disk, "rates":rates("disk", &disk)},
            "filesystemTotal": filesystems.len(),
            "filesystemSummary": crate::filesystem::summary(&filesystems)
        })
    }

    fn list(
        &self,
        v: &View,
        kind: &str,
        group: Option<&str>,
        start: usize,
    ) -> std::result::Result<Value, RpcError> {
        let language = self.language;
        if !["interfaces", "disks", "filesystems"].contains(&kind) {
            return Err(RpcError::invalid(crate::localization::in_language(
                language,
                "backend.unknown.list",
                json!({}),
                "未知列表",
            )));
        }
        let rows = if let Some(group) = group {
            if kind != "filesystems"
                || !["overview", "primary", "auxiliary", "system"].contains(&group)
            {
                return Err(RpcError::invalid(crate::localization::in_language(
                    language,
                    "backend.unknown.filesystem.group",
                    json!({}),
                    "未知文件系统分组",
                )));
            }
            crate::filesystem::select(crate::filesystem::project(&v.data.mounts), group)
        } else {
            match kind {
                "interfaces" => serde_json::to_value(if v.family == Some(Family::Windows) {
                    &v.data.counter_interfaces.value
                } else {
                    &v.data.interfaces.value
                })
                .unwrap()
                .as_array()
                .cloned()
                .unwrap_or_default(),
                "disks" => serde_json::to_value(&v.data.disks.value)
                    .unwrap()
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
                _ => {
                    let mut rows = v.data.mounts.rows();
                    for row in &mut rows {
                        row.as_object_mut().unwrap().remove("mountIdentity");
                    }
                    rows
                }
            }
        };
        if start > rows.len() {
            return Err(RpcError::session(
                "cursorExpired",
                crate::localization::in_language(
                    language,
                    "backend.list.cursor.expired",
                    json!({}),
                    "列表游标已过期",
                )
                .into(),
            ));
        }
        let mut page = Vec::new();
        let mut bytes = 0;
        for row in rows.iter().skip(start).take(32) {
            let n = serde_json::to_vec(row).unwrap().len();
            if bytes + n > 20000 {
                if page.is_empty() {
                    return Err(RpcError::session(
                        "resourceLimit",
                        crate::localization::in_language(
                            language,
                            "backend.list.item.exceeds.the.response.budget",
                            json!({}),
                            "单项列表超过响应预算",
                        ),
                    ));
                }
                break;
            }
            bytes += n;
            page.push(row.clone());
        }
        let end = start + page.len();
        Ok(json!({
            "revision": v.revision.to_string(), "listRevision": crate::filesystem::revision(&rows),
            "items": page, "total": rows.len(), "offset": start,
            "nextOffset": (end < rows.len()).then_some(end)
        }))
    }
}

fn selected_device(
    language: sodeck_plugin_client::protocol::localization::Language,
    rows: &[crate::model::Device],
    selected: Option<&str>,
    network: bool,
) -> Value {
    if let Some(id) = selected {
        return rows
            .iter()
            .find(|d| d.id == id)
            .map(|d| json!(d))
            .unwrap_or_else(|| json!({"id":id,"name":crate::localization::in_language(language, "backend.deviceRemoved", serde_json::json!({}), "已移除的设备"),"removed":true}));
    }
    let rank = |d: &crate::model::Device| {
        if !network {
            return 0;
        }
        let loopback = matches!(d.name.as_str(), "lo" | "lo0");
        let up = d.state.as_deref() == Some("up");
        let usable = d.addresses.iter().any(|a| {
            let raw = a
                .split('/')
                .next()
                .unwrap_or(a)
                .split('%')
                .next()
                .unwrap_or(a);
            match raw.parse::<std::net::IpAddr>() {
                Ok(std::net::IpAddr::V4(v)) => {
                    !v.is_loopback() && !v.is_link_local() && !v.is_unspecified()
                }
                Ok(std::net::IpAddr::V6(v)) => {
                    !v.is_loopback() && !v.is_unicast_link_local() && !v.is_unspecified()
                }
                _ => false,
            }
        });
        if loopback {
            5
        } else if up && usable {
            0
        } else if up && !d.addresses.is_empty() {
            1
        } else if up {
            2
        } else {
            3
        }
    };
    rows.iter()
        .min_by_key(|d| (rank(d), d.name.as_str()))
        .map(|d| json!(d))
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::{record_history, shrink};
    use std::collections::BTreeMap;

    #[test]
    fn reads_are_context_bound_pure_and_checked_against_one_revision() {
        let mut app = App::new(5);
        let context = json!({"serverId":"s","workspaceId":"w","connectionId":"c","generation":1});
        let root = json!({"action":"snapshot"});
        assert_eq!(
            app.read("v", &context, &root).unwrap_err().data["code"],
            "staleContext"
        );
        assert!(app.views.is_empty());
        app.mount("v", &context).unwrap();
        record_history(
            app.views.get_mut("v").unwrap(),
            1,
            &BTreeMap::from([("cpu".into(), Some(3.5))]),
        );
        let first = app.read("v", &context, &root).unwrap();
        let revision = first["revision"].clone();
        let list = json!({"action":"list","kind":"interfaces","expectedRevision":revision});
        let history = json!({"action":"history","seriesKey":"cpu","expectedRevision":revision});
        let mut other = context.clone();
        other["connectionId"] = json!("other");
        for query in [&root, &list, &history] {
            assert_eq!(
                app.read("v", &other, query).unwrap_err().data["code"],
                "staleContext"
            );
            assert_eq!(
                app.read("v", &context, query).unwrap()["revision"],
                revision
            );
        }
        assert_eq!(
            app.read("v", &context, &history).unwrap()["points"][0]["value"],
            3.5
        );
        for invalid in [
            json!({"action":"pause"}),
            json!({"action":"history","seriesKey":"cpu"}),
            json!({"action":"list","kind":"disks","expectedRevision":1}),
            json!({"action":"list","kind":"disks","expectedRevision":"01"}),
            json!({"action":"list","kind":"interfaces","expectedRevision":revision,"group":"overview"}),
            json!({"action":"snapshot","extra":true}),
            json!({"action":"snapshot","knownRevision":false}),
        ] {
            assert_eq!(
                app.read("v", &context, &invalid).unwrap_err().data["code"],
                "invalidParams"
            );
        }
        assert_eq!(app.read("v", &context, &root).unwrap(), first);
        let v = app.views.get_mut("v").unwrap();
        assert!(v.pending.is_none() && v.ticket.is_none() && !v.manual);
        assert!(shrink(v));
        let trimmed = app.read("v", &context, &root).unwrap();
        assert_ne!(first["dataRevision"], trimmed["dataRevision"]);
        for query in [list, history] {
            assert_eq!(
                app.read("v", &context, &query).unwrap_err().data["code"],
                "revisionExpired"
            );
        }
    }

    #[test]
    fn observed_root_and_side_pages_preserve_exact_decimal_revisions() {
        let mut app = App::new(5);
        let context = json!({"serverId":"s","workspaceId":"w","connectionId":"c","generation":1});
        app.mount("v", &context).unwrap();
        let view = app.views.get_mut("v").unwrap();
        view.revision = u64::MAX - 1;
        view.data_revision = view.revision;
        let root = json!({"action":"snapshot"});
        let snapshot = app.read("v", &context, &root).unwrap();
        let revision = snapshot["revision"].clone();
        assert_eq!(revision, (u64::MAX - 1).to_string());
        assert_eq!(revision, snapshot["changeRevision"]);
        assert_eq!(revision, snapshot["dataRevision"]);
        let reread = json!({"action":"snapshot","knownRevision":revision});
        let unchanged = app.read("v", &context, &reread).unwrap();
        assert_eq!(unchanged["unchanged"], true);
        assert_eq!(unchanged["changeRevision"], revision);
        for invalid in [
            json!(null),
            json!("01"),
            json!("+1"),
            json!(1),
            json!("18446744073709551616"),
        ] {
            assert_eq!(
                app.read(
                    "v",
                    &context,
                    &json!({"action":"snapshot","knownRevision":invalid})
                )
                .unwrap_err()
                .data["code"],
                "invalidParams"
            );
        }
        for page in [
            json!({"action":"list","kind":"interfaces","expectedRevision":revision}),
            json!({"action":"history","seriesKey":"cpu","expectedRevision":revision}),
        ] {
            let result = app.read("v", &context, &page).unwrap();
            assert_eq!(result["revision"], revision);
            assert!(result.get("changeRevision").is_none());
        }
        let control = app.control("v", "pause", &json!({})).unwrap();
        assert_eq!(control["revision"], u64::MAX.to_string());
        let duplicate = app.control("v", "pause", &json!({})).unwrap();
        assert_eq!(duplicate, control);
        assert_eq!(
            app.read("v", &context, &reread).unwrap()["changeRevision"],
            control["revision"]
        );
    }

    #[test]
    fn read_budget_counts_serialized_utf8_bytes_including_escapes() {
        let mut app = App::new(5);
        let context = json!({});
        let query = json!({"action":"snapshot"});
        app.mount("v", &context).unwrap();
        let message = "汉\"".repeat(1024);
        app.views.get_mut("v").unwrap().data.collection_error = Some(message.clone());
        let size = serde_json::to_vec(&app.read("v", &context, &query).unwrap())
            .unwrap()
            .len();
        let exact = message + &"x".repeat(READ_BUDGET - size);
        app.views.get_mut("v").unwrap().data.collection_error = Some(exact.clone());
        assert_eq!(
            serde_json::to_vec(&app.read("v", &context, &query).unwrap())
                .unwrap()
                .len(),
            READ_BUDGET
        );
        app.views.get_mut("v").unwrap().data.collection_error = Some(exact + "x");
        assert_eq!(
            app.read("v", &context, &query).unwrap_err().data["code"],
            "resourceLimit"
        );
    }

    #[test]
    fn list_expiry_codes_do_not_depend_on_display_language() {
        let mut app = App::new(5);
        app.mount("view", &json!({})).unwrap();
        app.language = sodeck_plugin_client::protocol::localization::Language::En;
        let error = app
            .read(
                "view",
                &json!({}),
                &json!({"action":"list","kind":"filesystems","expectedRevision":"0"}),
            )
            .unwrap_err();
        assert_eq!(error.data["code"], "revisionExpired");
        assert_eq!(error.message, "List revision expired");
        let error = app
            .list(&app.views["view"], "filesystems", None, 100)
            .unwrap_err();
        assert_eq!(error.data["code"], "cursorExpired");
        assert_eq!(error.message, "List cursor expired");
        app.language = sodeck_plugin_client::protocol::localization::Language::ZhCn;
        let error = app
            .list(&app.views["view"], "filesystems", None, 100)
            .unwrap_err();
        assert_eq!(error.data["code"], "cursorExpired");
        assert_eq!(error.message, "列表游标已过期");
    }

    #[test]
    fn network_selection_prefers_active_routable_addresses_and_keeps_explicit_identity() {
        use crate::model::Device;
        let rows = vec![
            Device {
                id: "gif".into(),
                name: "gif0".into(),
                state: Some("down".into()),
                ..Device::default()
            },
            Device {
                id: "awdl".into(),
                name: "awdl0".into(),
                state: Some("up".into()),
                addresses: vec!["fe80::1%awdl0/64".into()],
                ..Device::default()
            },
            Device {
                id: "en".into(),
                name: "en0".into(),
                state: Some("up".into()),
                addresses: vec!["192.0.2.1/24".into(), "2001:db8::1/64".into()],
                ..Device::default()
            },
        ];
        assert_eq!(
            selected_device(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &rows,
                None,
                true
            )["id"],
            "en"
        );
        assert_eq!(
            selected_device(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &rows,
                Some("gif"),
                true
            )["id"],
            "gif"
        );
        assert_eq!(
            selected_device(
                sodeck_plugin_client::protocol::localization::Language::ZhCn,
                &rows,
                Some("removed"),
                true
            )["removed"],
            true
        );
    }

    #[test]
    fn filesystem_overview_does_not_warn_on_snap_images() {
        let mut app = App::new(5);
        app.mount("v", &json!({})).unwrap();
        let v = app.views.get_mut("v").unwrap();
        let mut fixture = json!({"filesystems":[{"id":"/dev/sda1","path":"/","total":"1000","used":"200","available":"800"},{"id":"/dev/loop0","path":"/snap/core20/2318","total":"1000","used":"1000","available":"0"}]});
        fixture["mountTopology"]=crate::collectors::test_mounts("1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 7:0 / /snap/core20/2318 ro - squashfs /dev/loop0 ro\n");
        v.data = crate::model::StatusState::fixture(&fixture);
        let overview = app
            .list(&app.views["v"], "filesystems", Some("overview"), 0)
            .unwrap();
        assert_eq!(
            overview["total"], 1,
            "Snap images must not fill the overview"
        );
        assert_eq!(
            app.snapshot("v", None).unwrap()["filesystemSummary"]["warnings"],
            0
        );
    }
    #[test]
    fn filesystem_classification_precedes_pagination_and_cursors_are_bounded() {
        let mut app = App::new(5);
        app.mount("v", &json!({})).unwrap();
        let v = app.views.get_mut("v").unwrap();
        let mut fixture = crate::filesystem::tests::screenshot();
        for i in 0..40 {
            fixture["filesystems"].as_array_mut().unwrap().push(json!({"id":i.to_string(),"path":format!("/mnt/{i:02}"),"total":"1000","used":"900","available":"100"}));
        }
        v.data = crate::model::StatusState::fixture(&fixture);
        let raw = app.list(&app.views["v"], "filesystems", None, 0).unwrap();
        assert_eq!(raw["total"], 54);
        let first = app
            .list(&app.views["v"], "filesystems", Some("overview"), 0)
            .unwrap();
        assert_eq!(first["total"], 41);
        assert_eq!(first["items"].as_array().unwrap().len(), 32);
        assert_eq!(first["nextOffset"], 32);
        let second = app
            .list(&app.views["v"], "filesystems", Some("overview"), 32)
            .unwrap();
        assert_eq!(second["items"].as_array().unwrap().len(), 9);
        assert_eq!(first["listRevision"], second["listRevision"]);
        assert!(second["nextOffset"].is_null());
        assert_eq!(
            app.snapshot("v", None).unwrap()["filesystemSummary"]["warnings"],
            40
        );
        assert!(app
            .list(&app.views["v"], "filesystems", Some("wrong"), 0)
            .is_err());
        assert!(app
            .read(
                "v",
                &json!({}),
                &json!({"action":"list","kind":"filesystems","expectedRevision":"0"})
            )
            .is_err());
        app.views.get_mut("v").unwrap().data = crate::model::StatusState::fixture(
            &json!({"filesystems":(0..6).map(|i|json!({"id":i.to_string(),"path":format!("/{i}{}","x".repeat(4090)),"total":"1000","used":"900","available":"100"})).collect::<Vec<_>>()}),
        );
        let limited = app
            .list(&app.views["v"], "filesystems", Some("primary"), 0)
            .unwrap();
        let n = limited["items"].as_array().unwrap().len();
        assert!(n > 0 && n < 6);
        assert_eq!(limited["nextOffset"], n);
        assert!(serde_json::to_vec(&limited).unwrap().len() < 24 * 1024);
        app.views
            .get_mut("v")
            .unwrap()
            .data
            .mounts
            .entries
            .values_mut()
            .next()
            .unwrap()
            .mount
            .path = "x".repeat(25000);
        assert!(app.list(&app.views["v"], "filesystems", None, 0).is_err());
        app.control(
            "v",
            "navigation",
            &json!({"state":{"expandedGroups":["other-mounts","invalid"]}}),
        )
        .unwrap();
        assert_eq!(
            app.snapshot("v", None).unwrap()["navigation"]["expandedGroups"],
            json!(["other-mounts"])
        );
    }
}
