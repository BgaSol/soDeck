// The isolated channel holds an actual SFTP response until this test releases it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the isolated OpenSSH commit fixture; run npm run files:test"]
async fn openssh_file_commit_boundaries() {
    let root = std::path::PathBuf::from(std::env::var_os("SODECK_COMMIT_FIXTURE").unwrap());
    {
        let (f, _, _, context) = file_connection().await;
        file_commit_cases(&f, &context, &root).await;
    }
    for mode in [
        "cancel",
        "reject",
        "stat",
        "lost",
        "close",
        "switch",
        "disconnect",
    ] {
        save_commit_case(&root, mode).await;
    }
    for mode in ["stop", "disconnect", "close", "switch"] {
        copy_batch_interrupted(&root, mode).await;
    }
}

fn file_host_change(f: &Fixture, server: &str, port: u16) -> Value {
    let mut change = configuration_draft(f, server, port);
    change["draft"]["host"] = json!("localhost");
    change["draft"]["authentication"] = json!({"type":"privateKey","privateKeyPath":std::env::var("SODECK_TEST_SSH_KEY").unwrap(),"secret":{"action":"keep","remember":true}});
    change
}

async fn decide_file_close(f: &Fixture, workspace: &str, token: &str, choice: &str) -> String {
    use sodeck::lifecycle::{Phase, Target};
    let op = f
        .core
        .close_prepare(
            "main",
            "close-files",
            Target::Workspace {
                id: workspace.to_owned(),
            },
        )
        .unwrap();
    f.core
        .close_report_inputs("main", &op.id, op.input_round, json!({"surfaces":[token]}))
        .unwrap();
    let status = || f.core.close_status("main", &op.id).unwrap();
    until(|| status().phase == Phase::Deciding).await;
    let decision = f
        .core
        .close_decide("main", &op.id, status().decision_revision, choice)
        .unwrap();
    for window in decision.inputs.keys() {
        f.core
            .close_report_inputs(window, &op.id, decision.input_round, json!({}))
            .unwrap();
    }
    op.id
}

async fn copy_batch_interrupted(root: &std::path::Path, mode: &str) {
    use sodeck::lifecycle::Phase;
    let (f, server, port, context) = file_connection().await;
    let name = format!("copy-{mode}");
    let source = root.join("sources");
    std::fs::create_dir_all(&source).unwrap();
    let target = root.join(&name);
    let later = format!("later-{mode}");
    std::fs::write(source.join(&name), b"committed").unwrap();
    std::fs::write(source.join(&later), b"must not run").unwrap();
    std::fs::write(&target, b"original").unwrap();
    f.core
        .ui_action(
            "main",
            &context,
            json!({"op":"open","key":"sodeck.files:files","requestId":"copy-test"}),
        )
        .unwrap();
    let snapshot = f.core.ui_snapshot("main").unwrap();
    let browser = snapshot["workspaces"][&context.workspace_id]["host"]["sidebars"]["left"]["top"]
        ["activeViewId"]
        .as_str()
        .unwrap();
    let mounted = f.core.ui_attach("main", browser).unwrap();
    let token = mounted["surfaceId"].as_str().unwrap();
    f.core.ui_surface_ready("main", token).unwrap();
    let path = |p: &std::path::Path| p.to_str().unwrap().replace('\\', "/");
    let batch = f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{
        "kind":"copy","roots":[path(&source.join(&name)),path(&source.join(&later))],"targetPath":path(root)
    }})).unwrap();
    let id = batch["batchId"].as_str().unwrap();
    conflict_choice(&f.core, token, id, "replace").await;
    until(|| target.with_extension("ready").exists()).await;
    let release = || std::fs::write(target.with_extension("resume"), []).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"committed");
    match mode {
        "close" => {
            let op = decide_file_close(&f, &context.workspace_id, token, "discard").await;
            let phase = || f.core.close_status("main", &op).unwrap().phase;
            until(|| phase() == Phase::Cleaning).await;
            release();
            until(|| phase() == Phase::Completed).await;
        }
        "switch" => {
            let change = file_host_change(&f, &server, port);
            let revision = f.core.server_catalog()["revision"].clone();
            let (op, ()) = tokio::join!(apply_configuration(&f, change, "discard"), async {
                until(|| f.core.server_catalog()["revision"] != revision).await;
                release();
            });
            assert_eq!(op.phase, Phase::Completed, "{:?}", op.error);
            assert_ne!(
                f.core.connection_views()[0].context.as_ref(),
                Some(&context)
            );
        }
        _ => {
            if mode == "stop" {
                f.core
                    .ui_event("main", token, json!({"action":"cancelBatch","batchId":id}))
                    .unwrap();
            } else {
                f.core.disconnect_connection("main", &context).unwrap();
            }
            release();
            let outcome = wait_file_batch(&f.core, token, id).await;
            assert_eq!(outcome["completedBytes"], "9", "{outcome}");
            assert_ne!(outcome["state"], "completed", "{outcome}");
        }
    }
    assert_commit_files(&target, mode);
    assert!(!root.join(later).exists());
}

async fn file_commit_cases(
    f: &Fixture,
    context: &sodeck::workspaces::Context,
    root: &std::path::Path,
) {
    let source = root.join("copy-source");
    std::fs::write(&source, b"committed").unwrap();
    for mode in ["guard", "batch", "cancel", "reject", "stat", "lost"] {
        let before_commit = matches!(mode, "guard" | "batch");
        let request = format!("copy-{mode}");
        let target = root.join(&request);
        std::fs::write(&target, b"original").unwrap();
        let path = target.to_str().unwrap().replace('\\', "/");
        let (token, id) = file_editor(f, context, &path);
        let batch = begin_direct_batch(&f.core, &id, &request);
        let op = json!({"kind":"copyFile","source":{"side":"remote","path":source.to_str().unwrap().replace('\\', "/")},
            "destination":{"side":"remote","path":path},"destinationGuard":{"kind":"capture"}});
        let started = fd(&f.core, &token, &id, json!({"action":"operation.start","requestId":request,
            "batchId":request,"expectedContext":context,"sequence":next_file_sequence(),"operation":op})).await.unwrap();
        let poll = || {
            fd(
                &f.core,
                &token,
                &id,
                json!({"action":"operation.poll","operationId":started["id"]}),
            )
        };
        if before_commit || mode == "cancel" {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !target.with_extension("ready").exists() {
                    let current = poll().await.unwrap();
                    assert!(
                        matches!(current["state"].as_str(), Some("running" | "committing")),
                        "{current}"
                    );
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            let view = poll().await.unwrap();
            assert_eq!(
                view["state"],
                if before_commit {
                    "running"
                } else {
                    "committing"
                },
                "{view}"
            );
            assert_eq!(view["transfer"]["commitAttempted"], !before_commit);
            assert_eq!(
                view["transfer"]["stage"],
                if before_commit {
                    "verifyTarget"
                } else {
                    "commit"
                }
            );
            if mode == "batch" {
                f.core
                    .files_control(
                        "sodeck.files",
                        &batch,
                        "files.batch.cancel",
                        &json!({"id":id,"batchId":request}),
                    )
                    .unwrap();
            } else {
                fd(
                    &f.core,
                    &token,
                    &id,
                    json!({"action":"operation.cancel","operationId":started["id"]}),
                )
                .await
                .unwrap();
            }
            std::fs::write(target.with_extension("resume"), []).unwrap();
        }
        let result = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let v = poll().await.unwrap();
                if !matches!(v["state"].as_str(), Some("running" | "committing")) {
                    break v;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            result["state"],
            match mode {
                "guard" | "batch" => "cancelled",
                "reject" => "failed",
                "lost" => "unknown",
                _ => "completed",
            },
            "{result}"
        );
        assert_eq!(
            result["transfer"]["commitState"],
            match mode {
                "guard" | "batch" | "reject" => "notCommitted",
                "lost" => "unknown",
                _ => "committed",
            }
        );
        assert_eq!(result["transfer"]["commitAttempted"], !before_commit);
        if mode == "stat" {
            assert!(result["result"]["cleanupWarning"].is_string());
        }
        if mode == "lost" {
            assert!(result["transfer"]["temporaryPath"].is_string());
        }
        let receipt = fd(
            &f.core,
            &token,
            &id,
            json!({"action":"operation.lookup","requestId":request,"batchId":request}),
        )
        .await
        .unwrap();
        assert_eq!(receipt, result);
        assert_commit_files(&target, mode);
        fd(
            &f.core,
            &token,
            &id,
            json!({"action":"operation.release","operationId":started["id"]}),
        )
        .await
        .unwrap();
        end_direct_batch(&f.core, &id, &batch, &request);
    }
}

async fn save_commit_case(root: &std::path::Path, mode: &str) {
    use sodeck::lifecycle::Phase;
    let (f, server, port, context) = file_connection().await;
    let name = format!("save-{mode}");
    let target = root.join(&name);
    std::fs::write(&target, b"original").unwrap();
    let path = target.to_str().unwrap().replace('\\', "/");
    let (token, id) = file_editor(&f, &context, &path);
    let data = |p| fd(&f.core, &token, &id, p);
    let doc = data(json!({"action":"document.load","path":path}))
        .await
        .unwrap();
    let draft = editor_draft(&f.core, &token, &id, &doc["draftRef"], 1, b"committed").await;
    f.core
        .ui_event(
            "main",
            &token,
            json!({"action":"editorState","editRevision":1}),
        )
        .unwrap();
    let held = || async {
        until(|| target.with_extension("ready").exists()).await;
        assert_eq!(std::fs::read(&target).unwrap(), b"committed");
        let state = data(json!({"action":"save.status"})).await.unwrap();
        assert_eq!(state["state"], "committing", "{mode}: {state}");
    };
    let release = || std::fs::write(target.with_extension("resume"), []).unwrap();
    if mode == "switch" {
        let change = file_host_change(&f, &server, port);
        let (op, ()) = tokio::join!(apply_configuration(&f, change, "save"), async {
            held().await;
            assert_eq!(
                f.core.connection_views()[0].context.as_ref(),
                Some(&context)
            );
            release();
        });
        assert_eq!(op.phase, Phase::Completed, "{:?}", op.error);
        let next = f.core.connection_views()[0].context.clone().unwrap();
        assert_ne!(next, context);
        assert!(data(json!({"action":"save.start","requestId":"stale","sequence":"2","expectedContext":context,"expectedDraftRef":draft})).await.is_err());
        let (_, next_id) = file_editor(&f, &next, &path);
        assert_ne!(id, next_id);
    } else if mode == "close" {
        let op = decide_file_close(&f, &context.workspace_id, &token, "save").await;
        let status = || f.core.close_status("main", &op).unwrap();
        held().await;
        assert_eq!(status().phase, Phase::Deciding);
        assert!(f.core.close_retry("main", &op).is_err());
        release();
        until(|| status().phase == Phase::Completed).await;
        assert!(data(json!({"action":"save.status"})).await.is_err());
    } else {
        let save = json!({"action":"save","requestId":name,"sequence":"1","expectedContext":context,"expectedDraftRef":draft});
        f.core.ui_event("main", &token, save.clone()).unwrap();
        if matches!(mode, "cancel" | "disconnect") {
            held().await;
            editor_draft(&f.core, &token, &id, &draft, 2, b"unsaved").await;
            if mode == "cancel" {
                data(json!({"action":"save.cancel","requestId":name}))
                    .await
                    .unwrap();
            } else {
                f.core.disconnect_connection("main", &context).unwrap();
            }
            release();
        }
        let result = job(&f.core, &token, &id).await;
        assert_eq!(
            result["state"],
            match mode {
                "lost" => "unknown",
                "reject" => "notCommitted",
                _ => "committed",
            },
            "{mode}: {result}"
        );
        if mode == "stat" {
            assert_eq!(result["result"]["baselineUnavailable"], true);
        }
        if matches!(mode, "lost" | "stat") {
            assert!(result["draft"]["writeBlock"].is_string());
            data(json!({"action":"save.release","requestId":name}))
                .await
                .unwrap();
            assert!(data(json!({"action":"save.start","requestId":"replay","sequence":"2","expectedDraftRef":draft,"expectedContext":context})).await.is_err());
        }
        if mode == "lost" {
            // Even after release the document remains blocked. Closing cannot
            // turn an unknown write into an implicit retry.
            let op = decide_file_close(&f, &context.workspace_id, &token, "save").await;
            let status = || f.core.close_status("main", &op).unwrap();
            until(|| status().error.is_some()).await;
            assert_eq!(status().phase, Phase::Deciding);
            f.core
                .close_decide("main", &op, status().decision_revision, "cancel")
                .unwrap();
            until(|| status().phase == Phase::Aborted).await;
            let current = data(json!({"action":"draft.describe"})).await.unwrap();
            assert_eq!(current["draftRef"], draft);
            assert!(current["writeBlock"].is_string());
        }
        if matches!(mode, "cancel" | "disconnect") {
            assert_eq!(result["draft"]["draftRef"]["revision"], "2");
            assert_ne!(result["draft"]["savedRevision"], "2");
        }
    }
    assert_commit_files(&target, mode);
}
fn assert_commit_files(target: &std::path::Path, mode: &str) {
    assert_eq!(
        std::fs::read_to_string(target).unwrap(),
        if matches!(mode, "guard" | "batch" | "reject") {
            "original"
        } else {
            "committed"
        }
    );
    assert_eq!(
        std::fs::read_to_string(target.with_extension("requests")).unwrap_or_default(),
        if matches!(mode, "guard" | "batch") {
            ""
        } else {
            "1"
        }
    );
    if mode == "lost" {
        assert!(!target.with_extension("removed").exists());
    }
}
