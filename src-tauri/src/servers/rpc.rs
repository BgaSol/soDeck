use super::{
    change::{AuthInputExt, CatalogError},
    *,
};

use sodeck_plugin_protocol::servers::{Create, Delete, Update};
fn revision(language: Language, s: &str) -> Result<u64, CatalogError> {
    if s.is_empty() || s.len() > 20 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err(CatalogError::new(
            "invalidParams",
            text(
                language,
                "write.revisionString",
                json!({}),
                "catalogRevision 必须为十进制 u64 字符串",
            ),
        ));
    }
    s.parse().map_err(|_| {
        CatalogError::new(
            "invalidParams",
            text(
                language,
                "write.revisionRange",
                json!({}),
                "catalogRevision 超出范围",
            ),
        )
    })
}
fn parse<T: serde::de::DeserializeOwned>(language: Language, p: &Value) -> Result<T, CatalogError> {
    // Parsing errors may contain secret input values; never return them to the caller.
    serde_json::from_value(p.clone()).map_err(|_| {
        CatalogError::new(
            "invalidParams",
            text(
                language,
                "write.params",
                json!({}),
                "服务器写入参数无效，请检查字段、类型和必需值",
            ),
        )
    })
}
fn no_null(p: &Value) -> bool {
    match p {
        Value::Null => false,
        Value::Object(o) => o.values().all(no_null),
        Value::Array(a) => a.iter().all(no_null),
        _ => true,
    }
}
fn valid_strings(p: &Value, field: &str) -> bool {
    match p {
        Value::Object(o) => o.iter().all(|(key, value)| valid_strings(value, key)),
        Value::Array(a) => a.iter().all(|value| valid_strings(value, field)),
        Value::String(s) => {
            let max = match field {
                "privateKeyPath" => 4096,
                "value" => 16384,
                _ => 256,
            };
            !s.contains('\0') && s.len() <= max && (field == "value" || !s.trim().is_empty())
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rpc_errors_preserve_codes_and_never_echo_secret_input() {
        let chinese = revision(Language::ZhCn, "+1").unwrap_err();
        let english = revision(Language::En, "+1").unwrap_err();
        assert_eq!(chinese.code, english.code);
        assert_eq!(
            english.message,
            "catalogRevision must be a decimal u64 string"
        );
        let input = json!({"catalogRevision":"1","server":{"host":"host","username":"ops","authentication":{"type":"password","secret":{"action":"secret-marker","value":"secret-marker"}}}});
        let error = parse::<Create>(Language::En, &input).err().unwrap();
        assert_eq!(error.code, "invalidParams");
        assert_eq!(
            error.message,
            "The server write parameters are invalid; check fields, types, and required values"
        );
        assert!(!error.message.contains("secret-marker"));
    }
    #[test]
    fn write_parameters_reject_ambiguous_or_secret_bearing_errors() {
        assert_eq!(
            revision(Language::ZhCn, "18446744073709551615").unwrap(),
            u64::MAX
        );
        for value in ["", "+1", "1e1", "18446744073709551616"] {
            assert_eq!(
                revision(Language::ZhCn, value).unwrap_err().code,
                "invalidParams"
            );
        }
        for server in [
            json!({"host":"test.invalid","username":"ops","copyFromId":"secret-marker"}),
            json!({"host":"test.invalid","username":"ops","authentication":{"type":"password","secret":{"action":"secret-marker","value":"secret-marker"}}}),
        ] {
            let error = parse::<Create>(
                Language::ZhCn,
                &json!({"catalogRevision":"1","server":server}),
            )
            .err()
            .unwrap();
            assert!(!error.message.contains("secret-marker"));
        }
        for patch in [
            json!({"port":null}),
            json!({"serverId":"other"}),
            json!({"route":[{"kind":"ssh","serverId":"gateway","id":"step"}]}),
        ] {
            assert!(parse::<Update>(
                Language::ZhCn,
                &json!({"catalogRevision":"1","serverId":"server","patch":patch})
            )
            .is_err());
        }
        assert!(!no_null(&json!({"authentication":{"secret":null}})));
    }
}
impl AppCore {
    pub(crate) fn servers_write(
        &self,
        plugin: &str,
        instance: &str,
        method: &str,
        p: &Value,
    ) -> Result<Value, CatalogError> {
        let language = self.locale().language;
        self.plugin_instance(plugin, instance).ok_or_else(|| {
            CatalogError::new(
                "staleInstance",
                text(language, "write.instance", json!({}), "插件实例不可用"),
            )
        })?;
        if !p.is_object() || !no_null(p) || !valid_strings(p, "") {
            return Err(CatalogError::new(
                "invalidParams",
                text(
                    language,
                    "write.invalidFields",
                    json!({}),
                    "服务器写入字段为空、超限、含 NUL 或 null",
                ),
            ));
        }
        let (rev, change, requested_id) = match method {
            "servers.create" => {
                let Create {
                    catalog_revision,
                    server: s,
                } = parse(language, p)?;
                let authentication = s
                    .authentication
                    .map(|a| a.input(SecretChange::Keep { remember: true }))
                    .unwrap_or(AuthInput {
                        r#type: "password".into(),
                        private_key_path: None,
                        username: None,
                        secret: SecretChange::Keep { remember: true },
                    });
                (
                    revision(language, &catalog_revision)?,
                    CatalogChange::SaveServer {
                        draft: ServerInput {
                            id: None,
                            copy_from_id: None,
                            name: s.name,
                            host: s.host,
                            port: s.port,
                            username: s.username,
                            tag_ids: s.tag_ids,
                            new_tag_names: vec![],
                            route: s.route.into_iter().map(RouteStep::from).collect(),
                            authentication,
                        },
                    },
                    None,
                )
            }
            "servers.update" => {
                let Update {
                    catalog_revision,
                    server_id,
                    patch,
                } = parse(language, p)?;
                if !crate::connections::rpc::valid_id(&server_id) {
                    return Err(CatalogError::new(
                        "invalidParams",
                        text(language, "write.serverId", json!({}), "serverId 无效"),
                    ));
                }
                (
                    revision(language, &catalog_revision)?,
                    CatalogChange::PatchServer {
                        id: server_id.clone(),
                        patch,
                    },
                    Some(server_id),
                )
            }
            "servers.delete" => {
                let Delete {
                    catalog_revision,
                    server_id,
                } = parse(language, p)?;
                if !crate::connections::rpc::valid_id(&server_id) {
                    return Err(CatalogError::new(
                        "invalidParams",
                        text(language, "write.serverId", json!({}), "serverId 无效"),
                    ));
                }
                (
                    revision(language, &catalog_revision)?,
                    CatalogChange::DeleteServer {
                        id: server_id.clone(),
                    },
                    Some(server_id),
                )
            }
            _ => {
                return Err(CatalogError::new(
                    "invalidParams",
                    text(language, "write.method", json!({}), "未知服务器写入方法"),
                ))
            }
        };
        let changed = self.apply_catalog_change(rev, change, Some((plugin, instance)))?;
        Ok(
            json!({"serverId":changed.selected_id.or(requested_id),"catalogRevision":changed.revision.to_string()}),
        )
    }
}
