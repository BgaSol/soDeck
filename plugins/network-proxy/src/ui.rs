use crate::{runtime::View, service::Service};
use serde_json::{json, Value};
use sodeck_plugin_client::Client;
use std::sync::Arc;
pub fn handle(
    service: &Arc<Service>,
    client: &Client,
    method: &str,
    p: &Value,
) -> Result<Value, sodeck_plugin_client::RpcError> {
    let id = p["viewId"].as_str().ok_or(crate::localization::text(
        client.locale().language,
        "params.view",
        &json!({}),
        "缺少 viewId",
    ))?;
    if method == "ui.createView" {
        let context = &p["context"];
        let server = context["serverId"]
            .as_str()
            .ok_or(crate::localization::text(
                client.locale().language,
                "params.serverMissing",
                &json!({}),
                "缺少服务器",
            ))?
            .to_owned();
        let kind =
            p["viewType"]
                .as_str()
                .filter(|s| *s == "manager")
                .ok_or(crate::localization::text(
                    client.locale().language,
                    "params.viewType",
                    &json!({}),
                    "未知视图",
                ))?;
        let mut a = service.state.lock().unwrap();
        a.views.entry(id.into()).or_insert(View {
            page: Default::default(),
            server,
            kind: kind.into(),
            context: context.clone(),
            draft: Value::Null,
            draft_base: Value::Null,
            dirty: false,
            navigation: Value::Null,
            draft_revision: 0,
            navigation_revision: 0,
        });
        drop(a);
        service.context(id, context);
        service.publish();
        return service.response(id).map_err(Into::into);
    }
    if method == "ui.disposeView" || method == "ui.endConnection" {
        service.dispose(id);
        return Ok(json!({}));
    }
    if method == "ui.getView" {
        if !p["data"].is_null() {
            return service.read(client, id, p);
        }
        service.context(id, &p["context"]);
        return service.response(id).map_err(Into::into);
    }
    if method == "ui.beforeClose" {
        // The core owns close reservations, including cancellation for a view
        // that has never had a Surface. Do not keep a second frozen flag here.
        return service.response(id).map_err(Into::into);
    }
    if method == "ui.save" {
        service.save(id)?;
        return service.response(id).map_err(Into::into);
    }
    if method != "ui.event" {
        return Err(crate::localization::text(
            client.locale().language,
            "method.unknown",
            &json!({}),
            "未知网络插件方法",
        )
        .into());
    }
    let d = &p["data"];
    if d["action"] == "cancelSelection" {
        crate::target_selection::cancel(service, id);
        return service.response(id).map_err(Into::into);
    }
    let action = d["action"].as_str().ok_or(crate::localization::text(
        client.locale().language,
        "params.action",
        &json!({}),
        "缺少操作",
    ))?;
    if action == "resumeInput" {
        return service.response(id).map_err(Into::into);
    }
    if !service.state.lock().unwrap().views.contains_key(id) {
        return Err(crate::localization::text(
            client.locale().language,
            "view.closed",
            &json!({}),
            "视图已关闭",
        )
        .into());
    }
    match action {
        "edit.begin" => service.begin_edit(id, d["rule"].clone())?,
        "draft" => service.update_draft(id, d["rule"].clone(), &d["draftRevision"])?,
        "edit.cancel" => service.cancel_edit(id, &d["draftRevision"])?,
        "edit.reveal" => {
            let mut a = service.state.lock().unwrap();
            let v = a.views.get(id).unwrap();
            let rule_id = v.draft["id"].clone();
            let offset = a
                .rules
                .items
                .iter()
                .filter(|r| r.server == v.server)
                .position(|r| rule_id == r.id)
                .unwrap_or(0)
                / 20
                * 20;
            a.views
                .get_mut(id)
                .unwrap()
                .navigate(json!({"selected":rule_id,"offset":offset}))?;
        }
        "navigation" => {
            if serde_json::to_vec(&d["state"])
                .map_err(|e| e.to_string())?
                .len()
                > 2048
            {
                return Err(crate::localization::text(
                    client.locale().language,
                    "navigation.tooLarge",
                    &json!({}),
                    "导航状态过大",
                )
                .into());
            }
            let mut a = service.state.lock().unwrap();
            let v = a.views.get_mut(id).unwrap();
            if d["navigationRevision"].as_str() == Some(&v.navigation_revision.to_string()) {
                v.navigate(d["state"].clone())?;
            }
        }
        "save" => {
            service.save_as(id, d)?;
        }
        "start" | "stop" | "delete" | "check" => {
            let rule_id = d["id"].as_str().ok_or(crate::localization::text(
                client.locale().language,
                "params.rule",
                &json!({}),
                "缺少规则 ID",
            ))?;
            service.rule_for(id, rule_id)?;
            if service.state.lock().unwrap().views[id].kind != "manager" {
                return Err(crate::localization::text(
                    client.locale().language,
                    "view.managerRequired",
                    &json!({}),
                    "需要管理视图",
                )
                .into());
            }
            match action {
                "start" => service.start(id, rule_id)?,
                "stop" => service.stop(rule_id),
                "delete" => service.delete(
                    id,
                    rule_id,
                    d["revision"].as_u64().ok_or(crate::localization::text(
                        client.locale().language,
                        "params.revision",
                        &json!({}),
                        "缺少修订",
                    ))?,
                )?,
                "check" => service.check(client, id, rule_id, d["target"].clone())?,
                _ => unreachable!(),
            }
        }
        _ => {
            return Err(crate::localization::text(
                client.locale().language,
                "action.unknown",
                &json!({}),
                "未知网络操作",
            )
            .into())
        }
    }
    service.response(id).map_err(Into::into)
}
