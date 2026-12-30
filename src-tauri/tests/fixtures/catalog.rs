//! Headless UI test bridge to the actual catalog service. Never bundled.
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--desktop-script") {
        use tauri::plugin::Plugin;
        let plugin = sodeck::desktop_behavior::plugin::<tauri::Wry>();
        let script = plugin.initialization_script_2().unwrap();
        println!(
            "{}",
            json!({"script": script.script, "allFrames": !script.for_main_frame_only})
        );
        return;
    }
    let core =
        sodeck::AppCore::open(std::env::args().nth(1).unwrap().into(), "2.0.0".into()).unwrap();
    core.set_language("zh-CN").unwrap();
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), json!({"pubkey":"test-discovery-only"}));
    let builder = tauri::test::mock_builder();
    #[cfg(target_os = "linux")]
    let builder = {
        let mut environment = tauri::Env::default();
        environment.appimage = Some("/tmp/sodeck-test.AppImage".into());
        builder.manage(environment)
    };
    let app = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap();
    let updates = std::sync::Arc::new(sodeck::desktop_updates::UpdateService::with_test_client(
        core.clone(),
        sodeck::updates::ReleaseClient::test_server(
            &std::env::var("SODECK_TEST_PLUGIN_API")
                .unwrap_or_else(|_| "http://127.0.0.1:1".into()),
        ),
    ));
    if std::env::var_os("SODECK_TEST_PREPARE_OFFICIAL").is_some() {
        let reservation = updates.reserve_default_installation();
        core.start_enabled();
        if let Some(reservation) = reservation {
            let service = updates.clone();
            tauri::async_runtime::spawn(async move {
                let _ = service.prepare_official(reservation).await;
            });
        }
    }
    let desktop_catalog = std::env::var_os("SODECK_TEST_DESKTOP_CATALOG").is_some();
    let connection_events = std::env::var_os("SODECK_TEST_CONNECTION_EVENTS").is_some();
    let shared_events = std::env::var_os("SODECK_TEST_SHARED_EVENTS").is_some();
    let close_events = std::env::var_os("SODECK_TEST_CLOSE_EVENTS").is_some();
    let view_events = std::env::var_os("SODECK_TEST_VIEW_EVENTS").is_some();
    if shared_events || close_events || view_events || connection_events {
        core.set_listener(std::sync::Arc::new(move |name, payload| {
            let event = match name {
                "component-state-changed" if shared_events => "state",
                "component-view-changed" if view_events => name,
                "core-close-changed" | "core-close-redelivery" if close_events => name,
                "connections-changed" | "server-catalog-changed" if connection_events => name,
                "console-changed" => name,
                _ => return,
            };
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{}", json!({"event":event,"payload":payload})).unwrap();
            stdout.flush().unwrap();
        }));
    }
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let args = &request["args"];
        let result = match request["command"].as_str().unwrap() {
            "get_locale" => Ok(json!(core.locale())),
            "set_language" => core
                .set_language(args["language"].as_str().unwrap_or_default())
                .map(|state| json!(state)),
            "login_startup_state" => Ok(
                json!({"enabled":false,"state":"unavailable","reason":"无界面测试不修改系统启动项"}),
            ),
            "close_register_host" => core
                .register_close_host(args["window"].as_str().unwrap_or("main"))
                .map(|_| Value::Null),
            "close_prepare" => serde_json::from_value(args["target"].clone())
                .map_err(|e| e.to_string())
                .and_then(|target| {
                    if let Some(expected) = args.get("expectedTab").filter(|v| !v.is_null()) {
                        return core.close_prepare_tab(
                            args["window"].as_str().unwrap_or("main"),
                            args["requestId"].as_str().unwrap(),
                            target,
                            serde_json::from_value(expected.clone()).map_err(|e| e.to_string())?,
                        );
                    }
                    core.close_prepare(
                        args["window"].as_str().unwrap_or("main"),
                        args["requestId"].as_str().unwrap(),
                        target,
                    )
                })
                .map(|o| json!(o)),
            "close_status" if desktop_catalog => {
                let result = core.close_status_result(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                );
                let response = match result {
                    Ok(value) => json!({"value":value}),
                    Err(error) => json!({"error":error}),
                };
                println!("{response}");
                io::stdout().flush().unwrap();
                continue;
            }
            "close_status" => core
                .close_status(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                )
                .map(|o| json!(o)),
            "close_operations" => Ok(json!(
                core.close_operations(args["window"].as_str().unwrap_or("main"))
            )),
            "close_ack" => {
                core.close_ack(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                    args["revision"].as_u64().unwrap(),
                );
                Ok(Value::Null)
            }
            "close_report_inputs" => core
                .close_report_inputs(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                    args["inputRound"].as_u64().unwrap(),
                    args["report"].clone(),
                )
                .map(|o| json!(o)),
            "close_decide" => core
                .close_decide(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                    args["decisionRevision"].as_u64().unwrap(),
                    args["decision"].as_str().unwrap(),
                )
                .map(|o| json!(o)),
            "close_retry" => core
                .close_retry(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                )
                .map(|o| json!(o)),
            "close_exit_after_failure" => core
                .close_exit_after_failure(
                    args["window"].as_str().unwrap_or("main"),
                    args["operationId"].as_str().unwrap(),
                )
                .map(|o| json!(o)),
            "official_plugins" => {
                let base = std::env::var("SODECK_TEST_PLUGIN_API")
                    .expect("catalog fixture requires a loopback test API");
                core.official_plugins(
                    &sodeck::updates::ReleaseClient::test_server(&base),
                    args["refresh"].as_bool().unwrap_or(false),
                )
                .map(|catalog| json!(catalog))
            }
            "install_official_plugin" => tauri::async_runtime::block_on(
                updates.install_official(args["id"].as_str().unwrap().into()),
            )
            .map(|id| json!(id)),
            "retry_official_preparation" => {
                tauri::async_runtime::block_on(updates.retry_official_preparation())
                    .map(|_| Value::Null)
            }
            "register_console" => {
                core.register_console(
                    args["window"].as_str().unwrap(),
                    args["registration"].as_str().unwrap().to_owned(),
                );
                Ok(Value::Null)
            }
            "console_ack" => {
                core.console_ack(
                    args["window"].as_str().unwrap(),
                    args["registration"].as_str().unwrap(),
                    args["sequence"].as_u64().unwrap(),
                );
                Ok(Value::Null)
            }
            "console_logs" => {
                core.console_logs(
                    args["window"].as_str().unwrap(),
                    args["registration"].as_str().unwrap(),
                    args["active"].as_bool().unwrap(),
                );
                Ok(Value::Null)
            }
            "unread_count" => Ok(json!(core.unread_count())),
            "network_sample" => Ok(core.network_sample()),
            "snapshot" => Ok(json!(core.snapshot())),
            "read_logs" => core.prepare_log_read(
                "main",
                serde_json::from_value(args["filter"].clone()).unwrap(),
                args["reuseHistory"].as_bool().unwrap_or(false),
            )()
            .map(|rows| json!(rows)),
            "read_messages" => Ok(json!(core.messages())),
            "mark_read" => core.mark_read(args["id"].as_str()).map(|_| Value::Null),
            "settings_catalog" => Ok(core.settings_catalog()),
            "settings_resource" => core
                .settings_resource(
                    args["pluginId"].as_str().unwrap(),
                    args["definitionToken"].as_str().unwrap(),
                    args["relative"].as_str().unwrap(),
                )
                .map(|(bytes, mime)| json!({"bytes":bytes,"mime":mime})),
            "settings_page" => core.settings_page(
                args["pluginId"].as_str().unwrap(),
                args["pageId"].as_str().unwrap(),
            ),
            "save_settings" => core.save_settings_for_window(
                args["window"].as_str().unwrap_or("main"),
                args["pluginId"].as_str().unwrap(),
                args["pageId"].as_str().unwrap(),
                args["input"].clone(),
            ),
            "retry_settings_apply" => core.retry_settings_apply(
                args["pluginId"].as_str().unwrap(),
                args["pageId"].as_str().unwrap(),
                args["revision"].as_str().unwrap(),
            ),
            "settings_for_surface" => core.settings_for_surface(
                args["window"].as_str().unwrap_or("main"),
                args["surfaceId"].as_str().unwrap(),
            ),
            "settings_applied" => core.settings_applied(
                args["window"].as_str().unwrap_or("main"),
                args["surfaceId"].as_str().unwrap(),
                args["input"].clone(),
            ),
            "save_settings_for_surface" => core.save_settings_for_surface(
                args["window"].as_str().unwrap_or("main"),
                args["surfaceId"].as_str().unwrap(),
                args["input"].clone(),
            ),
            "network_snapshot" => Ok(core.network_snapshot()),
            "component_data" => {
                if args["request"]["op"] == "files" {
                    let result = if ["input.chooseUpload", "input.chooseDownload"]
                        .contains(&args["request"]["action"].as_str().unwrap_or(""))
                    {
                        let local =
                            std::env::var(if args["request"]["action"] == "input.chooseUpload" {
                                "SODECK_TEST_UPLOAD_PATH"
                            } else {
                                "SODECK_TEST_DOWNLOAD_PATH"
                            })
                            .expect("test local file source");
                        let local = std::path::PathBuf::from(local);
                        let local = if args["request"]["action"] == "input.chooseDownload"
                            && args["request"]["single"] != true
                        {
                            std::env::var_os("SODECK_TEST_DOWNLOAD_DIRECTORY")
                                .map(std::path::PathBuf::from)
                                .unwrap_or_else(|| local.parent().unwrap().to_path_buf())
                        } else {
                            local
                        };
                        core.files_register_input(
                            args["window"].as_str().unwrap_or("main"),
                            args["surfaceId"].as_str().unwrap(),
                            args["request"]["id"].as_str().unwrap(),
                            vec![local],
                            args["request"]["action"] == "input.chooseDownload",
                        )
                        .map_err(|e| sodeck_plugin_protocol::ApiError::execution(e.to_string()))
                    } else if args["request"]["action"] == "export.start" {
                        match core.files_export_begin(
                            args["window"].as_str().unwrap_or("main"),
                            args["surfaceId"].as_str().unwrap(),
                            &args["request"],
                        ) {
                            Ok((receipt, task)) => {
                                if let Some(task) = task {
                                    let core = core.clone();
                                    let path = std::env::var("SODECK_TEST_DOWNLOAD_PATH")
                                        .expect("test export destination");
                                    tauri::async_runtime::spawn(async move {
                                        core.files_export_finish(task, Ok(Some(path.into()))).await;
                                    });
                                }
                                Ok(receipt)
                            }
                            Err(error) => Err(error.into()),
                        }
                    } else {
                        tauri::async_runtime::block_on(core.files_data(
                            args["window"].as_str().unwrap_or("main"),
                            args["surfaceId"].as_str().unwrap(),
                            args["request"].clone(),
                        ))
                    };
                    let mut out = io::stdout().lock();
                    let reply = match result {
                        Ok(value) => json!({"id":request["id"],"value":value}),
                        Err(error) => json!({"id":request["id"],"error":error}),
                    };
                    writeln!(out, "{reply}").unwrap();
                    out.flush().unwrap();
                    continue;
                }
                let token = args["surfaceId"].as_str().unwrap().to_string();
                let send_token = token.clone();
                let sink: sodeck::streams::Sink = std::sync::Arc::new(move |frame| {
                    let mut out = io::stdout().lock();
                    serde_json::to_writer(
                        &mut out,
                        &json!({"event":"data","surface":send_token,"frame":frame}),
                    )
                    .map_err(|e| e.to_string())?;
                    writeln!(out)
                        .and_then(|_| out.flush())
                        .map_err(|e| e.to_string())
                });
                tauri::async_runtime::block_on(core.terminal_data(
                    args["window"].as_str().unwrap_or("main"),
                    &token,
                    serde_json::from_value(args["request"].clone()).unwrap(),
                    Some(sink),
                ))
                .map(|_| Value::Null)
                .map_err(|error| error.message)
            }
            "update_snapshot" => Ok(json!(core.update_snapshot())),
            "set_update_network" => core
                .set_update_network(
                    args["expectedRevision"].as_u64().unwrap(),
                    serde_json::from_value(args["preferences"].clone()).unwrap(),
                )
                .map(|saved| json!(saved)),
            "test_update_mirror" => {
                let base = std::env::var("SODECK_TEST_PLUGIN_API").unwrap();
                let client = sodeck::updates::ReleaseClient::test_server(&base);
                // Inject a single local endpoint so the production diagnostic never contacts public nodes.
                let prefix = args["prefix"].as_str().map(|p| {
                    format!(
                        "{base}/{}/",
                        if p.contains("failed") {
                            "diagnostic-failed"
                        } else {
                            "diagnostic"
                        }
                    )
                });
                client
                    .diagnose(prefix.as_deref())
                    .map(|results| json!(results))
            }
            "set_automatic_updates" => core
                .set_automatic_updates(args["enabled"].as_bool().unwrap())
                .map(|_| Value::Null),
            "add_plugin" => core
                .add_plugin(std::path::Path::new(args["directory"].as_str().unwrap()))
                .map(|id| json!(id)),
            "set_plugin_enabled" => core
                .set_enabled(
                    args["id"].as_str().unwrap(),
                    args["enabled"].as_bool().unwrap(),
                )
                .map(|_| Value::Null),
            "set_plugin_update_source" => core
                .set_update_source_checked(
                    args["id"].as_str().unwrap(),
                    serde_json::from_value(args["source"].clone()).unwrap(),
                    serde_json::from_value(args["expected"].clone()).unwrap(),
                )
                .map(|_| Value::Null),
            "check_update" => tauri::async_runtime::block_on(
                updates.request_check(app.handle(), Some(args["id"].as_str().unwrap().into())),
            )
            .map(|_| Value::Null),
            "check_updates" => {
                tauri::async_runtime::block_on(updates.request_check(app.handle(), None))
                    .map(|_| Value::Null)
            }
            "retry_updates" => tauri::async_runtime::block_on(
                updates.request_retry(app.handle(), args["id"].as_str().map(str::to_owned)),
            )
            .map(|_| Value::Null),
            "pause_update_downloads" => core
                .pause_update_downloads(args["paused"].as_bool().unwrap())
                .map(|_| Value::Null),
            "acknowledge_update_explanation" => {
                core.acknowledge_update_explanation().map(|_| Value::Null)
            }
            "start_automatic_updates" => {
                updates.start(app.handle().clone());
                Ok(Value::Null)
            }
            "set_theme" => core
                .set_theme(args["theme"].as_str().unwrap())
                .map(|_| Value::Null),
            "fixture_weather" => {
                let kind = serde_json::from_value(args["kind"].clone());
                kind.map(|kind| {
                    core.fixture_weather(
                        kind,
                        args["intensity"].as_u64().unwrap_or(2) as u8,
                        args["isDay"].as_bool().unwrap_or(false),
                    );
                    Value::Null
                })
                .map_err(|e| e.to_string())
            }
            "set_weather_ambience_enabled" => serde_json::from_value(args["enabled"].clone())
                .map_err(|e| e.to_string())
                .and_then(|enabled| core.set_weather_ambience_enabled(enabled))
                .map(|_| Value::Null),
            "set_close_behavior" => serde_json::from_value(args["behavior"].clone())
                .map_err(|e| e.to_string())
                .and_then(|behavior| core.set_desktop_preferences(Some(behavior), false))
                .map(|_| Value::Null),
            "desktop_state" | "desktop_ready" => Ok(
                json!({"generation":1,"visible":true,"blocked":false,"navigation":null,"background":null}),
            ),
            "desktop_present"
            | "desktop_navigation_done"
            | "desktop_background_done"
            | "frontend_ready" => Ok(Value::Null),
            "connection" => {
                let c = &args["command"];
                let window = args["window"].as_str().unwrap_or("main");
                let result = match c["op"].as_str().unwrap() {
                    "snapshot" => Ok(()),
                    "start" => {
                        if let Some(expected) = c.get("expectedContext").filter(|v| !v.is_null()) {
                            serde_json::from_value(expected.clone())
                                .map_err(|e| e.to_string())
                                .and_then(|context| core.reconnect_connection(window, &context))
                                .map(|_| ())
                        } else {
                            core.start_connection(window, c["serverId"].as_str().unwrap())
                                .map(|_| ())
                        }
                    }
                    "join" => core.join_connection(
                        window,
                        c["serverId"].as_str().unwrap(),
                        c["attemptId"].as_str().unwrap(),
                    ),
                    "cancel" => core.cancel_connection(window, c["attemptId"].as_str().unwrap()),
                    "answer" => core.answer_connection(
                        window,
                        c["attemptId"].as_str().unwrap(),
                        c["questionId"].as_str().unwrap(),
                        serde_json::from_value(c["answer"].clone()).unwrap(),
                    ),
                    "disconnect" => core.disconnect_connection(
                        window,
                        &serde_json::from_value(c["context"].clone()).unwrap(),
                    ),
                    "focus" => (|| {
                        let context = serde_json::from_value(c["context"].clone()).unwrap();
                        let mut state = core.workspace_state();
                        state.validate_identity(&context)?;
                        let owner = state.owner(&context.workspace_id).ok_or("工作区已关闭")?;
                        state.activate(&owner, Some(&context.workspace_id))
                    })(),
                    _ => Err("未知测试连接操作".into()),
                };
                result.map(|_| json!(core.desktop_connection_views()))
            }
            "connection_disconnection" => serde_json::from_value(args["context"].clone())
                .map_err(|e| e.to_string())
                .and_then(|context| core.connection_disconnection(&context))
                .map(|r| json!(r)),
            "export_server_share" => core
                .export_server_share(
                    args["revision"].as_u64().unwrap(),
                    args["serverId"].as_str().map(str::to_owned),
                )
                .map_err(|e| e.message),
            "preview_server_share" => core
                .preview_server_share(args["code"].as_str().unwrap())
                .map_err(|e| e.message),
            "import_server_share" => core
                .import_server_share(
                    args["revision"].as_u64().unwrap(),
                    args["code"].as_str().unwrap(),
                )
                .map_err(|e| e.message),
            "server_catalog" => Ok(core.server_catalog()),
            "component_ui" => match sodeck::component_ui::dispatch(
                &core,
                args["window"].as_str().unwrap(),
                args["operation"].as_str().unwrap(),
                args["args"].clone(),
            ) {
                // Mirror the host's structured read errors, including revision expiry.
                Err(error) if args["operation"] == "read" => {
                    println!("{}", json!({"error":error}));
                    io::stdout().flush().unwrap();
                    continue;
                }
                result => result.map_err(|error| error.to_string()),
            },
            "fixture_load_plugin" => core
                .load(std::path::Path::new(args["directory"].as_str().unwrap()))
                .map(|p| json!(p)),
            "change_catalog" => core.change_catalog(
                args["revision"].as_u64().unwrap(),
                serde_json::from_value(args["change"].clone()).unwrap(),
            ),
            "connection_configuration_request" => Ok(json!(core.connection_configuration_request(
                args["window"].as_str().unwrap_or("main"),
                args["requestId"].as_str().unwrap()
            ))),
            "preview_catalog_change" => core.preview_catalog_change(
                args["revision"].as_u64().unwrap(),
                serde_json::from_value(args["change"].clone()).unwrap(),
            ),
            "apply_connection_configuration" => core.apply_connection_configuration(
                args["window"].as_str().unwrap_or("main"),
                args["requestId"].as_str().unwrap(),
                args["revision"].as_u64().unwrap(),
                serde_json::from_value(args["change"].clone()).unwrap(),
                serde_json::from_value(args["targets"].clone()).unwrap(),
            ),
            "recover_catalog" => core.recover_catalog(),
            "workspace_fixture_open" => core
                .accept_connected(sodeck::workspaces::ConnectedSession {
                    server_id: args["serverId"].as_str().unwrap().into(),
                    connection_id: args["connectionId"].as_str().unwrap().into(),
                    endpoint: args["endpoint"].as_str().unwrap().into(),
                })
                .map(|w| json!(w)),
            "workspace_snapshot" => core
                .workspace_projection(args["window"].as_str().unwrap())
                .map(|p| json!(p)),
            "workspace_ready" => core
                .workspace_state()
                .ready(args["window"].as_str().unwrap())
                .map(|_| Value::Null),
            "workspace_surface" => Ok(Value::Null),
            "workbench_fixture_prepare" => (|| {
                let scope =
                    serde_json::from_value(args["scope"].clone()).map_err(|e| e.to_string())?;
                let destination: sodeck::workbench_move::Destination =
                    serde_json::from_value(args["destination"].clone()).unwrap_or_default();
                let (target, destination) = if destination.return_to_source {
                    core.resolve_workbench_return(
                        args["window"].as_str().unwrap(),
                        args["id"].as_str().unwrap(),
                        &scope,
                    )?
                } else {
                    (args["target"].as_str().unwrap().into(), destination)
                };
                core.prepare_workbench_move(
                    args["window"].as_str().unwrap(),
                    args["id"].as_str().unwrap(),
                    &target,
                    0,
                    args["requestId"].as_str().unwrap().into(),
                    core.workspace_projection(&target).is_err(),
                    scope,
                    destination,
                )
                .map(|m| {
                    core.workspace_changed();
                    json!(m)
                })
            })(),
            "workbench_fixture_commit" => (|| {
                core.commit_workbench_move(
                    &serde_json::from_value(args["movement"].clone()).map_err(|e| e.to_string())?,
                )
                .map(|_| {
                    core.workspace_changed();
                    Value::Null
                })
            })(),
            "workbench_fixture_return_window" => core
                .prepare_window_return(
                    args["window"].as_str().unwrap(),
                    args["requestId"].as_str().unwrap().into(),
                )
                .map(|m| {
                    core.workspace_changed();
                    json!(m)
                }),
            "workbench_fixture_commit_many" => (|| {
                let movements: Vec<sodeck::workspaces::Move> =
                    serde_json::from_value(args["movements"].clone()).map_err(|e| e.to_string())?;
                core.commit_workbench_moves(&movements).map(|_| {
                    core.workspace_changed();
                    Value::Null
                })
            })(),
            "workbench_fixture_drain" => (|| {
                core.begin_transfer_drain(
                    &serde_json::from_value(args["movement"].clone()).map_err(|e| e.to_string())?,
                )
                .map(|_| Value::Null)
            })(),
            "workspace_cancel_move" => Ok(Value::Null),
            "workspace_activate" => {
                if let Some(expected) = args.get("expectedContext") {
                    serde_json::from_value(expected.clone())
                        .map_err(|e| e.to_string())
                        .and_then(|context| {
                            core.select_workspace_tab(args["window"].as_str().unwrap(), &context)
                        })
                        .map(|_| Value::Null)
                } else {
                    core.workspace_state()
                        .activate(args["window"].as_str().unwrap(), args["id"].as_str())
                        .map(|_| Value::Null)
                }
            }

            "workspace_close" => core
                .close_prepare(
                    args["window"].as_str().unwrap(),
                    "fixture-workspace-close",
                    sodeck::lifecycle::Target::Workspace {
                        id: args["id"].as_str().unwrap().into(),
                    },
                )
                .map(|_| Value::Null),
            "workspace_move" | "workbench_move" => (|| {
                let target = args["target"].as_str().unwrap_or("workspace-browser");
                let register = core.workspace_projection(target).is_err();
                let m = core.prepare_workspace_move(
                    args["window"].as_str().unwrap(),
                    args["id"].as_str().unwrap(),
                    target,
                    args["index"].as_u64().unwrap_or(u64::MAX) as usize,
                    "browser-move".into(),
                    register,
                )?;
                if register {
                    core.workspace_state().ready(target)?;
                }
                core.commit_workspace_move(&m)?;
                core.workspace_changed();
                Ok(Value::Null)
            })(),
            _ => Err("Unsupported test command".into()),
        };
        let response = match result {
            Ok(value) => json!({"value":value}),
            Err(message)
                if desktop_catalog
                    && matches!(
                        request["command"].as_str(),
                        Some("change_catalog" | "apply_connection_configuration")
                    ) =>
            {
                json!({"error":{"kind":"rejected","message":message}})
            }
            Err(error) => json!({"error":error}),
        };
        println!("{response}");
        io::stdout().flush().unwrap();
    }
    core.detach_host();
    updates.stop();
    // UI integration tests may stop early; explicitly release process groups.
    let preparation = core.close_fixture_prepare(
        "main",
        sodeck::lifecycle::Target::Application {
            action: sodeck::lifecycle::Action::Exit,
        },
    );
    let plan = match preparation {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("Test aborted before close decisions: {error}");
            for plugin in core.snapshot().plugins {
                if !plugin.cleanup_complete {
                    core.unload(&plugin.manifest.id)
                        .expect("aborted fixture process cleanup");
                }
            }
            std::process::exit(1);
        }
    };
    core.ui_close_finish(
        plan["token"].as_str().unwrap(),
        serde_json::from_value(plan["views"].clone()).unwrap(),
        "discard",
    )
    .expect("fixture process/resource cleanup");
}
