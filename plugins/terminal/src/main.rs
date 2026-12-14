mod localization;
use creation::CreateParams;
use serde_json::{json, Value};
use sodeck_plugin_client::protocol::requests as api;
use sodeck_plugin_client::RpcError;
use std::{collections::HashMap, sync::Mutex};
mod creation;
mod integration;
mod session;

fn resolve(client: &sodeck_plugin_client::Client, input: &Value) -> Result<CreateParams, RpcError> {
    CreateParams::parse_localized(input, client.locale().language, || {
        let settings = client.request(api::call::Settings(api::Page {
            page_id: "appearance".to_string(),
        }))?;
        settings["values"]["directoryMode"]
            .as_str()
            .map(str::to_owned)
            .ok_or(
                crate::localization::text(
                    client.locale().language,
                    "validation.directory",
                    &serde_json::json!({}),
                    "终端目录设置无效",
                )
                .into(),
            )
    })
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let terminals = session::Sessions::default();
    let settings = sodeck_plugin_client::settings::SettingsCache::default();
    let tickets = Mutex::new(HashMap::<String, OpenIntent>::new());
    sodeck_plugin_client::run_with_commands(&["terminal.open.v1"], move |client, callback| {
        let (method, p) = callback.into_parts();
        if method == "initialize" {
            return Ok(json!({}));
        }
        if method == "settings.changed" {
            return settings.changed(&p, &["appearance"]).map_err(Into::into);
        }
        if method == "commands.handle" {
            let command = p["commandId"].as_str().ok_or(crate::localization::text(
                client.locale().language,
                "validation.commandId",
                &serde_json::json!({}),
                "缺少 commandId",
            ))?;
            let params = resolve(client, &p["payload"])?;
            let opened = client.request(api::call::OpenView(api::OpenView {
                expected_context: serde_json::from_value(p["context"].clone()).map_err(|_| {
                    RpcError::invalid(crate::localization::text(
                        client.locale().language,
                        "validation.context",
                        &serde_json::json!({}),
                        "终端上下文无效",
                    ))
                })?,
                command_id: Some(command.into()),
                request_id: format!("open:{command}"),
                view_type: "terminal".into(),
                params: Some(params.value()),
                source_view_id: None,
                resource_key: None,
            }))?;
            return Ok(json!({"viewId":opened.view_id}));
        }

        let view = p["viewId"].as_str().ok_or(crate::localization::text(
            client.locale().language,
            "validation.viewId",
            &serde_json::json!({}),
            "缺少 viewId",
        ))?;
        if method == "ui.event"
            && matches!(
                p["data"]["action"].as_str(),
                Some("createTerminal" | "terminalCommandStatus")
            )
        {
            let ticket = {
                let mut all = tickets.lock().unwrap();
                if p["data"]["action"] == "createTerminal" {
                    let request =
                        p["data"]["requestId"]
                            .as_str()
                            .ok_or(crate::localization::text(
                                client.locale().language,
                                "validation.requestId",
                                &serde_json::json!({}),
                                "缺少 requestId",
                            ))?;
                    let replace = all.get(view).is_none_or(|t| {
                        t.ticket.context != p["context"]
                            || (t.result.as_ref().is_some_and(|r| r["status"] != "pending")
                                && t.ticket.request_id != request)
                    });
                    if replace {
                        all.insert(
                            view.into(),
                            OpenIntent {
                                ticket: sodeck_plugin_client::commands::Ticket::new(
                                    p["context"].clone(),
                                    view,
                                    request,
                                    "terminal.open.v1",
                                    p["data"]["params"].clone(),
                                ),
                                result: None,
                            },
                        );
                    }
                    if let Some(intent) = all.get(view) {
                        if intent.ticket.request_id == request
                            && intent.ticket.payload != p["data"]["params"]
                        {
                            return Err(crate::localization::text(
                                client.locale().language,
                                "validation.intent",
                                &serde_json::json!({}),
                                "相同终端意图参数不同",
                            )
                            .into());
                        }
                    }
                }
                let Some(intent) = all.get(view) else {
                    return Ok(
                        json!({"data":{"status":"unknown","error":{"message":crate::localization::text(client.locale().language, "request.notObserved", &serde_json::json!({}), "原始终端请求未被观察到，请核对工作台页面")}}}),
                    );
                };
                if let Some(result) = intent.result.as_ref().filter(|r| r["status"] != "pending") {
                    return Ok(json!({"data":result}));
                }
                intent.ticket.clone()
            };
            let reply = if p["data"]["action"] == "createTerminal" {
                ticket.submit(client)
            } else {
                match ticket.get(client) {
                    Err(e) if e.data["code"] == "notFound" => ticket.submit(client),
                    other => other,
                }
            };
            let result=reply.unwrap_or_else(|e|if e.code == -32003 {json!({"status":"pending","error":{"message":crate::localization::text(client.locale().language, "request.pending", &serde_json::json!({}), "终端回执待确认，保留原编号继续查询")}})}else{json!({"status":"failed","error":{"code":e.data["code"],"message":e.message}})});
            if let Some(intent) = tickets
                .lock()
                .unwrap()
                .get_mut(view)
                .filter(|t| t.ticket.request_id == ticket.request_id)
            {
                intent.result = Some(result.clone());
            }
            return Ok(json!({"data":result}));
        }

        if method == "ui.endConnection" {
            return Ok(json!({"metadata":{"dirty":false,"busy":false}}));
        }
        if method == "ui.disposeView" {
            tickets.lock().unwrap().remove(view);
            terminals.dispose(client, view)?;
            return Ok(json!({}));
        }
        if method == "ui.createView" {
            terminals.create(client, &p)?;
        }
        if method == "ui.createView"
            || method == "ui.getView"
            || method == "ui.event" && p["data"]["action"] == "startTerminal"
        {
            let mut data = if method == "ui.event" {
                terminals.start(client, &p)?
            } else {
                terminals.read(client, &p)?
            };
            data["commandPending"] = json!(tickets
                .lock()
                .unwrap()
                .get(view)
                .is_some_and(|t| t.result.as_ref().is_none_or(|r| r["status"] == "pending")));
            return Ok(
                json!({"metadata":{"title":data["title"],"titleMessage":data["titleMessage"],"dirty":false,"busy":false},"data":data}),
            );
        }
        match method {
            "ui.beforeClose" | "ui.save" => Ok(json!({"metadata":{"dirty":false,"busy":false}})),
            _ => Err(crate::localization::text(
                client.locale().language,
                "validation.method",
                &serde_json::json!({}),
                "未知终端插件方法",
            )
            .into()),
        }
    })
}
struct OpenIntent {
    ticket: sodeck_plugin_client::commands::Ticket,
    result: Option<Value>,
}
