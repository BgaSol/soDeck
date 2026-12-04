use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub container_port: u16,
    pub protocol: String,
    pub host_ip: String,
    pub host_port: u16,
}
impl Binding {
    pub fn target(
        &self,
        language: sodeck_plugin_client::protocol::localization::Language,
    ) -> Result<Value, String> {
        if self.protocol != "tcp" {
            return Err(crate::localization::in_language(
                language,
                "ports.tcpOnly",
                serde_json::json!({}),
                "当前快捷隧道仅支持 TCP",
            ));
        }
        if self.container_port == 0 || self.host_port == 0 {
            return Err(crate::localization::in_language(
                language,
                "ports.portInvalid",
                serde_json::json!({}),
                "实际发布端口无效",
            ));
        }
        let ip = if self.host_ip.is_empty() {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            self.host_ip.parse::<IpAddr>().map_err(|_| {
                crate::localization::in_language(
                    language,
                    "ports.ipScope",
                    serde_json::json!({}),
                    "发布 IP 无效或缺少作用域",
                )
            })?
        };
        let ip = match ip {
            IpAddr::V4(v) if v.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(v) if v.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            v => v,
        };
        if ip.is_multicast()
            || matches!(ip,IpAddr::V4(v)if v.is_broadcast())
            || matches!(ip,IpAddr::V6(v)if v.is_unicast_link_local())
        {
            return Err(crate::localization::in_language(
                language,
                "ports.ipUnavailable",
                serde_json::json!({}),
                "发布 IP 无法用于快捷转发",
            ));
        }
        Ok(json!({"host":ip.to_string(),"port":self.host_port}))
    }
}
fn port_key(key: &str) -> Option<(u16, &str)> {
    let (port, protocol) = key.split_once('/')?;
    if port.is_empty() || !port.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let port = port.parse::<u16>().ok().filter(|p| *p > 0)?;
    Some((port, protocol))
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PortGroup {
    key: String,
    container_port: String,
    host_port: Option<u16>,
    address_scope: String,
    bindings: Vec<Binding>,
    targets: Vec<Value>,
    reason: Option<String>,
    reason_code: Option<String>,
}
fn normalized_host(host: &str) -> String {
    if host.is_empty() {
        return "0.0.0.0".into();
    }
    host.parse::<IpAddr>()
        .map(|v| v.to_string())
        .unwrap_or_else(|_| host.into())
}
pub fn catalog(
    language: sodeck_plugin_client::protocol::localization::Language,
    container: &Value,
) -> Value {
    let ports = container["NetworkSettings"]["Ports"].as_object();
    let keys = ports
        .into_iter()
        .flat_map(|p| p.keys())
        .chain(
            container["Config"]["ExposedPorts"]
                .as_object()
                .into_iter()
                .flat_map(|p| p.keys()),
        )
        .collect::<BTreeSet<_>>();
    let mut groups = BTreeMap::<String, PortGroup>::new();
    for key in keys {
        let values = ports.and_then(|p| p.get(key)).and_then(Value::as_array);
        let values = values
            .filter(|a| !a.is_empty())
            .map(|a| a.iter().collect::<Vec<_>>())
            .unwrap_or_else(|| vec![&Value::Null]);
        for published in values {
            let binding = port_key(key).and_then(|(container_port, protocol)| {
                let host_ip = published["HostIp"].as_str()?;
                if host_ip.len() > 128 || protocol.len() > 16 {
                    return None;
                }
                let port = published["HostPort"].as_str()?;
                if port.is_empty() || !port.bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                Some(Binding {
                    container_port,
                    protocol: protocol.into(),
                    host_ip: normalized_host(host_ip),
                    host_port: port.parse::<u16>().ok().filter(|p| *p > 0)?,
                })
            });
            let scope = binding
                .as_ref()
                .map(|b| {
                    if b.host_ip
                        .parse::<IpAddr>()
                        .is_ok_and(|ip| ip.is_unspecified())
                    {
                        "all".to_owned()
                    } else {
                        b.host_ip.clone()
                    }
                })
                .unwrap_or_else(|| {
                    if published.is_null() {
                        "unpublished".into()
                    } else {
                        "invalid".into()
                    }
                });
            let identity = json!([
                key.chars().take(64).collect::<String>(),
                binding.as_ref().map(|b| b.host_port),
                scope
            ])
            .to_string();
            let group = groups.entry(identity.clone()).or_insert_with(|| PortGroup {
                key: identity,
                container_port: key.chars().take(64).collect(),
                host_port: binding.as_ref().map(|b| b.host_port),
                address_scope: scope,
                bindings: vec![],
                targets: vec![],
                reason: None,
                reason_code: None,
            });
            if let Some(binding) = binding {
                if !group.bindings.contains(&binding) {
                    group.bindings.push(binding);
                }
            } else {
                let (code, fallback) = if published.is_null() {
                    (
                        "ports.unpublished",
                        "此端口未发布到服务器，暂不支持快捷创建",
                    )
                } else {
                    ("ports.bindingInvalid", "实际发布绑定无效或不完整")
                };
                group.reason_code = Some(code.into());
                group.reason = Some(crate::localization::in_language(
                    language,
                    code,
                    json!({}),
                    fallback,
                ));
            }
        }
    }
    let mut groups = groups.into_values().collect::<Vec<_>>();
    groups.sort_by_key(|g| {
        (
            g.host_port.is_none(),
            g.host_port.unwrap_or(0),
            port_key(&g.container_port).map(|(p, _)| p).unwrap_or(0),
            g.container_port.clone(),
            g.address_scope.clone(),
        )
    });
    let mut rows = vec![];
    let mut bytes = 0;
    let mut partial = false;
    for mut group in groups {
        group
            .bindings
            .sort_by_key(|b| (b.host_ip.contains(':'), b.host_ip.clone()));
        for binding in &group.bindings {
            match binding.target(language) {
                Ok(target) => {
                    if !group.targets.contains(&target) {
                        group.targets.push(target)
                    }
                }
                Err(reason) => {
                    group.reason_code = Some(
                        if binding.protocol != "tcp" {
                            "ports.tcpOnly"
                        } else if binding.host_ip.parse::<IpAddr>().is_err() {
                            "ports.ipScope"
                        } else {
                            "ports.ipUnavailable"
                        }
                        .into(),
                    );
                    group.reason = Some(reason);
                }
            }
        }
        let row = serde_json::to_value(group).unwrap();
        let size = serde_json::to_vec(&row).unwrap().len();
        if rows.len() >= 100 || bytes + size > 64 * 1024 {
            partial = true;
            break;
        }
        bytes += size;
        rows.push(row);
    }
    json!({"rows":rows,"partial":partial})
}
pub fn verify_group(
    language: sodeck_plugin_client::protocol::localization::Language,
    container: &Value,
    key: &str,
    expected: &Value,
) -> Result<Value, String> {
    if container["State"]["Running"] != true
        || container["State"]["Paused"] == true
        || container["State"]["Restarting"] == true
    {
        return Err(crate::localization::in_language(
            language,
            "ports.containerNotRunning",
            json!({}),
            "容器当前未处于可转发的运行状态",
        ));
    }
    catalog(language, container)["rows"]
        .as_array()
        .and_then(|rows| {
            rows.iter().find(|row| {
                row["key"] == key
                    && row["bindings"] == *expected
                    && row["reason"].is_null()
                    && !row["targets"].as_array().is_none_or(|a| a.is_empty())
            })
        })
        .cloned()
        .ok_or_else(|| {
            crate::localization::in_language(
                language,
                "ports.bindingChanged",
                json!({}),
                "端口绑定已变化，请刷新后重新选择",
            )
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn container() -> Value {
        json!({"State":{"Running":true},"Config":{"ExposedPorts":{"53/udp":{},"99/tcp":{}}},"NetworkSettings":{"Ports":{"80/tcp":[{"HostIp":"0.0.0.0","HostPort":"8080"},{"HostIp":"::","HostPort":"8080"},{"HostIp":"0.0.0.0","HostPort":"8080"}]}}})
    }
    #[test]
    fn actual_binding_addresses_and_declarations() {
        let c = catalog(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            &container(),
        );
        let rows = c["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let group = rows
            .iter()
            .find(|r| r["containerPort"] == "80/tcp")
            .unwrap();
        assert_eq!(
            group["targets"],
            json!([{ "host":"127.0.0.1","port":8080},{"host":"::1","port":8080}])
        );
        assert_eq!(group["bindings"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn recheck_rejects_changed_members_and_non_running_container() {
        let lang = sodeck_plugin_client::protocol::localization::Language::ZhCn;
        let mut c = container();
        let group = catalog(lang, &c)["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["containerPort"] == "80/tcp")
            .unwrap()
            .clone();
        let key = group["key"].as_str().unwrap();
        assert!(verify_group(lang, &c, key, &group["bindings"]).is_ok());
        c["NetworkSettings"]["Ports"]["80/tcp"] = json!([{"HostIp":"0.0.0.0","HostPort":"8080"}]);
        assert!(verify_group(lang, &c, key, &group["bindings"]).is_err());
        assert_eq!(
            catalog(lang, &c)["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["containerPort"] == "80/tcp")
                .unwrap()["key"],
            group["key"]
        );
        c = container();
        c["State"]["Paused"] = json!(true);
        assert!(verify_group(lang, &c, key, &group["bindings"]).is_err());
    }
    #[test]
    fn groups_before_budgeting_and_keeps_distinct_mappings() {
        let lang = sodeck_plugin_client::protocol::localization::Language::ZhCn;
        let mut c = container();
        let mut bindings = vec![];
        for host in ["0.0.0.0", "::"] {
            for port in 1..=100 {
                bindings.push(json!({"HostIp":host,"HostPort":port.to_string()}));
            }
        }
        c["Config"]["ExposedPorts"] = json!({});
        c["NetworkSettings"]["Ports"] = json!({"80/tcp":bindings});
        let p = catalog(lang, &c);
        assert_eq!(p["partial"], false);
        assert_eq!(p["rows"].as_array().unwrap().len(), 100);
        assert!(p["rows"].as_array().unwrap().iter().all(|r| r["targets"]
            .as_array()
            .unwrap()
            .len()
            == 2));
        c["NetworkSettings"]["Ports"] = json!({"80/tcp":[{"HostIp":"10.0.0.1","HostPort":"8080"},{"HostIp":"10.0.0.2","HostPort":"8080"},{"HostIp":"0.0.0.0","HostPort":"8081"},{"HostIp":"::","HostPort":"8081"}],"80/udp":[{"HostIp":"0.0.0.0","HostPort":"8081"}]});
        let p = catalog(lang, &c);
        assert_eq!(p["rows"].as_array().unwrap().len(), 4);
    }
    #[test]
    fn invalid_and_scoped_bindings_cannot_be_guessed() {
        for host in ["bad", "fe80::1", "ff02::1", "255.255.255.255"] {
            let b = Binding {
                container_port: 80,
                protocol: "tcp".into(),
                host_ip: host.into(),
                host_port: 8080,
            };
            assert!(b
                .target(sodeck_plugin_client::protocol::localization::Language::ZhCn)
                .is_err());
        }
        let mut c = container();
        c["NetworkSettings"]["Ports"] = json!({"80/tcp":[{"HostPort":"8080"}]});
        assert!(catalog(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            &c
        )["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["targets"].as_array().unwrap().is_empty()));
    }
    #[test]
    fn catalog_is_bounded_and_marks_partial() {
        let mut c = container();
        let bindings = (1..=150)
            .map(|port| json!({"HostIp":"127.0.0.1","HostPort":port.to_string()}))
            .collect::<Vec<_>>();
        c["NetworkSettings"]["Ports"] = json!({"80/tcp":bindings});
        let p = catalog(
            sodeck_plugin_client::protocol::localization::Language::ZhCn,
            &c,
        );
        assert!(p["rows"].as_array().unwrap().len() <= 100);
        assert_eq!(p["partial"], true);
    }
}
