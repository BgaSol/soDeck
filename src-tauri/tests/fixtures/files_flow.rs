// Independent OpenSSH SFTP through the real external file plugin.
async fn fd(core: &Arc<AppCore>, token: &str, id: &str, mut p: Value) -> Result<Value, String> {
    p["id"] = json!(id);
    core.files_data("main", token, p).await.map_err(Into::into)
}
async fn editor_draft(core:&Arc<AppCore>,token:&str,id:&str,document:&Value,sequence:u64,bytes:&[u8])->Value {
    use sha2::Digest;
    let hash:String=sha2::Sha256::digest(bytes).iter().map(|byte|format!("{byte:02x}")).collect();
    let identity=json!({"id":id,"documentId":document["documentId"],"uploadId":format!("draft-{sequence}"),"uploadSequence":sequence.to_string(),"editRevision":sequence.to_string(),"size":bytes.len(),"sha256":hash});
    let mut p=identity.clone();p["action"]=json!("draft.begin");
    fd(core,token,id,p).await.unwrap();
    for (i,chunk) in bytes.chunks(16384).enumerate(){let mut p=identity.clone();p["action"]=json!("draft.append");p["offset"]=json!(i*16384);p["data"]=json!(chunk);assert_eq!(fd(core,token,id,p).await.is_ok(),true);}
    let mut p=identity;p["action"]=json!("draft.commit");let reply=fd(core,token,id,p).await.unwrap();reply["draftRef"].clone()
}
fn next_file_sequence() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed).to_string()
}
fn begin_direct_batch(core: &Arc<AppCore>, file: &str, batch: &str) -> String {
    let instance = core.snapshot().plugins.into_iter().find(|p|p.manifest.id=="sodeck.files").unwrap().instance_id.unwrap();
    core.files_control("sodeck.files", &instance, "files.batch.begin", &json!({"id":file,"batchId":batch,"context":core.connection_views()[0].context})).unwrap();
    instance
}
fn end_direct_batch(core: &Arc<AppCore>, file: &str, instance: &str, batch: &str) {
    core.files_control("sodeck.files", instance, "files.batch.end", &json!({"id":file,"batchId":batch})).unwrap();
}
async fn job(core: &Arc<AppCore>, token: &str, id: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let v = fd(core, token, id, json!({"action":"save.status"}))
                .await
                .unwrap();
            if !["running","committing"].contains(&v["state"].as_str().unwrap_or("")) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap()
}
async fn wait_file_batch(core: &Arc<AppCore>, token: &str, id: &str) -> Value {
    let result = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let snapshot = core
                .ui_read("main", token, json!({"action":"readTasks"}))
                .unwrap();
            let batch = snapshot["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == id)
                .unwrap()
                .clone();
            if batch["awaitingReceipt"] != true && ["completed", "partial", "failed", "cancelled", "needsReview"]
                .contains(&batch["state"].as_str().unwrap_or(""))
            {
                return batch;
            }
            tokio::time::sleep(Duration::from_millis(35)).await;
        }
    })
    .await;
    result.unwrap_or_else(|_| {
        panic!(
            "文件批次超时 {id}: {}",
            core.ui_read("main", token, json!({"action":"readTasks"}))
                .unwrap()
        )
    })
}
async fn file_operation(core: &Arc<AppCore>, token: &str, file: &str, operation: Value) -> Value {
    let request = format!("test-{}", rand::random::<u64>());
    let batch = begin_direct_batch(core, file, &request);
    let context = core.connection_views()[0].context.clone().unwrap();
    let sequence = next_file_sequence();
    let started = fd(
        core,
        token,
        file,
        json!({"action":"operation.start","requestId":request,"batchId":request,"expectedContext":context,"sequence":sequence,"operation":operation}),
    )
    .await
    .unwrap();
    let id = started["id"].as_str().unwrap();
    let duplicate = fd(
        core,
        token,
        file,
        json!({"action":"operation.start","requestId":request,"batchId":request,"expectedContext":context,"sequence":sequence,"operation":operation}),
    )
    .await
    .unwrap();
    assert_eq!(duplicate["id"], started["id"]);
    assert!(fd(
        core,
        token,
        file,
        json!({"action":"operation.start","requestId":request,"batchId":request,"expectedContext":context,"sequence":sequence,"operation":{"kind":"inspect","endpoint":{"side":"remote","path":"/different"}}})
    )
    .await
    .unwrap_err()
    .contains("重复操作参数不一致"));
    let result = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let state = fd(
                core,
                token,
                file,
                json!({"action":"operation.poll","operationId":id}),
            )
            .await
            .unwrap();
            if !["running", "committing"].contains(&state["state"].as_str().unwrap_or("")) {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    fd(
        core,
        token,
        file,
        json!({"action":"operation.release","operationId":id}),
    )
    .await
    .unwrap();
    assert!(fd(core,token,file,json!({"action":"operation.start","requestId":format!("{request}-stale"),"sequence":"1","batchId":request,"expectedContext":context,"operation":operation})).await.unwrap_err().contains("序号已退役"));
    end_direct_batch(core, file, &batch, &request);
    result
}
async fn conflict_choice(core: &Arc<AppCore>, token: &str, id: &str, choice: &str) {
    let item_id = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let snapshot = core
                .ui_read("main", token, json!({"action":"readTasks"}))
                .unwrap();
            if let Some(task) = snapshot["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == id && t["state"] == "awaitingConflict")
            {
                break task["conflict"]["itemId"].clone();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    core.ui_event(
        "main",
        token,
        json!({"action":"resolveConflict","batchId":id,"conflictId":item_id,"choice":choice,"applyAll":true}),
    )
    .unwrap();
}
fn file_editor(
    f: &Fixture,
    context: &sodeck::workspaces::Context,
    remote: &str,
) -> (String, String) {
    let created = f
        .core
        .ui_action(
            "main",
            context,
            json!({
                "op":"open", "key":"sodeck.files:editor", "requestId":remote,
                "resourceKey":remote, "params":{"path":remote}
            }),
        )
        .unwrap();
    let mounted = f
        .core
        .ui_attach("main", created["viewId"].as_str().unwrap())
        .unwrap();
    let token = mounted["surfaceId"].as_str().unwrap().to_string();
    f.core.ui_surface_ready("main", &token).unwrap();
    (
        token,
        mounted["data"]["fileId"].as_str().unwrap().to_string(),
    )
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires isolated OpenSSH and actual files package; run npm run files:test"]
async fn openssh_files_plugin() {
    let f = Fixture::new();
    let remote = f.path.join("remote 中文");
    std::fs::create_dir_all(&remote).unwrap();
    let document = remote.join("设置 file.txt");
    let original = "\u{feff}hello\r\n中文\r\n".as_bytes();
    std::fs::write(&document, original).unwrap();
    let large = remote.join("large.bin");
    std::fs::write(&large, vec![42u8; 2 * 1024 * 1024]).unwrap();
    let port = std::env::var("SODECK_TEST_SSH_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let server = f.server("127.0.0.1", port, json!([]));
    let mut draft = f.core.server_catalog()["servers"][0].clone();
    draft["username"] = json!(std::env::var("SODECK_TEST_SSH_USER").unwrap());
    draft["authentication"] = json!({"type":"privateKey","privateKeyPath":std::env::var("SODECK_TEST_SSH_KEY").unwrap(),"secret":{"action":"clear"}});
    f.change(json!({"op":"saveServer","draft":draft}));
    let context = connected(&f, &server).await.context.unwrap();
    f.core
        .load(std::path::Path::new(
            &std::env::var("SODECK_TEST_FILES_PLUGIN").unwrap(),
        ))
        .unwrap();
    f.core.ui_action("main", &context, json!({"op":"open","key":"sodeck.files:files","requestId":"files-fixture"})).unwrap();
    let state = f.core.ui_snapshot("main").unwrap();
    let browser = state["workspaces"][&context.workspace_id]["host"]["sidebars"]["left"]["top"]["activeViewId"]
        .as_str()
        .unwrap();
    let mounted = f.core.ui_attach("main", browser).unwrap();
    let token = mounted["surfaceId"].as_str().unwrap();
    let id = mounted["data"]["fileId"].as_str().unwrap();
    f.core.ui_surface_ready("main", token).unwrap();
    let remote_path = remote.to_str().unwrap().replace('\\', "/");
    let path = document.to_str().unwrap().replace('\\', "/");
    // Primitive assertions and plugin Tasks each own their resource's sequence allocator.
    let primitive_path = f.path.join("primitive.txt");
    std::fs::write(&primitive_path, []).unwrap();
    let (primitive_token, primitive_id) = file_editor(&f, &context, &primitive_path.to_str().unwrap().replace('\\', "/"));
    let entries = fd(
        &f.core,
        token,
        id,
        json!({"action":"list","path":remote_path}),
    )
    .await
    .unwrap();
    assert!(entries["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["name"] == "设置 file.txt"));
    // Changed destination guards and malformed local components must preserve originals.
    {
    let token = primitive_token.as_str();
    let id = primitive_id.as_str();
    let protected = f.path.join("protected.bin");
    std::fs::write(&protected, b"keep-original").unwrap();
    let reference = f
        .core
        .files_register_input("main", token, id, vec![protected.clone()], true)
        .unwrap();
    fd(
        &f.core,
        token,
        id,
        json!({"action":"input.claim","inputId":reference["inputId"]}),
    )
    .await
    .unwrap();
    let target = json!({"side":"local","inputId":reference["inputId"],"rootId":"0","relative":[]});
    let rejected=file_operation(&f.core,token,id,json!({"kind":"copyFile","source":{"side":"remote","path":large.to_str().unwrap().replace('\\',"/")},"destination":target,"destinationGuard":{"kind":"absent"}})).await;
    assert_eq!(rejected["state"], "failed", "{rejected}");
    assert_eq!(rejected["error"]["code"], "targetExists");
    assert_eq!(std::fs::read(&protected).unwrap(), b"keep-original");
    let inspected = file_operation(
        &f.core,
        token,
        id,
        json!({"kind":"inspect","endpoint":target}),
    )
    .await;
    std::fs::write(&protected, b"external-writer-changed").unwrap();
    let rejected=file_operation(&f.core,token,id,json!({"kind":"copyFile","source":{"side":"remote","path":large.to_str().unwrap().replace('\\',"/")},"destination":target,"destinationGuard":{"kind":"match","stamp":inspected["result"]["attrs"]["stamp"]}})).await;
    assert_eq!(rejected["error"]["code"], "targetChanged", "{rejected}");
    assert_eq!(
        std::fs::read(&protected).unwrap(),
        b"external-writer-changed"
    );
    let traversal=file_operation(&f.core,token,id,json!({"kind":"inspect","endpoint":{"side":"local","inputId":reference["inputId"],"rootId":"0","relative":[".."]}})).await;
    assert_eq!(traversal["error"]["code"], "invalid", "{traversal}");
    // Program-owned data is a direct destination, never a fabricated user file input.
    let plugin_data=f.path.join("plugin-data/sodeck.files");std::fs::create_dir_all(plugin_data.join("evidence")).unwrap();
    let destination=json!({"side":"pluginData","relative":["evidence","binary.bin"]});
    let source=json!({"side":"remote","path":large.to_str().unwrap().replace('\\',"/")});
    let copy=json!({"kind":"copyFile","source":source,"destination":destination,"destinationGuard":{"kind":"absent"}});
    let result=file_operation(&f.core,token,id,copy.clone()).await;assert_eq!(result["state"],"completed","{result}");assert_eq!(std::fs::read(plugin_data.join("evidence/binary.bin")).unwrap(),std::fs::read(&large).unwrap());
    // A changed source can finish all bytes while correctly refusing final delivery.
    {
        let changing = remote.join("changing-source.bin");
        std::fs::File::create(&changing).unwrap().set_len(16*1024*1024).unwrap();
        let request = "changed-after-stream-start";
        let direct = begin_direct_batch(&f.core, id, request);
        let started = fd(&f.core,token,id,json!({"action":"operation.start","requestId":request,"sequence":next_file_sequence(),"batchId":request,"expectedContext":context,"operation":{"kind":"copyFile","source":{"side":"remote","path":changing.to_str().unwrap().replace('\\',"/")},"destination":{"side":"pluginData","relative":["evidence","changed-after-transfer.bin"]},"destinationGuard":{"kind":"absent"}}})).await.unwrap();
        let operation = started["id"].as_str().unwrap();
        assert_eq!(started["transfer"]["phase"],"preparing");
        let mut changed = false;
        let result = tokio::time::timeout(Duration::from_secs(90),async {loop {
            let snapshot=fd(&f.core,token,id,json!({"action":"operation.poll","operationId":operation})).await.unwrap();
            if !changed && snapshot["received"].as_str().and_then(|n|n.parse::<u64>().ok()).unwrap_or(0)>0 {
                assert_eq!(snapshot["state"],"running","source mutation must happen during the actual stream: {snapshot}");
                std::fs::OpenOptions::new().write(true).open(&changing).unwrap().set_times(std::fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH+Duration::from_secs(1234567890))).unwrap();
                changed=true;
            }
            if !["running","committing"].contains(&snapshot["state"].as_str().unwrap_or("")){break snapshot;}
            tokio::time::sleep(Duration::from_millis(1)).await;
        }}).await.unwrap();
        assert!(changed);assert_eq!(result["received"],(16u64*1024*1024).to_string());
        assert_eq!(result["state"],"failed","{result}");assert_eq!(result["transfer"]["phase"],"finalizing");
        assert_eq!(result["error"]["stage"],"verifySource");assert_eq!(result["error"]["code"],"sourceChanged");
        assert_eq!(result["transfer"]["commitState"],"notCommitted");assert!(!plugin_data.join("evidence/changed-after-transfer.bin").exists());
        fd(&f.core,token,id,json!({"action":"operation.release","operationId":operation})).await.unwrap();
        end_direct_batch(&f.core,id,&direct,request);
    }
    let repeat=file_operation(&f.core,token,id,copy.clone()).await;assert_eq!(repeat["error"]["code"],"targetExists","{repeat}");
    for relative in [json!(["..","escape"]),json!(["evidence","../escape"]),json!(["C:\\escape"]),json!(["C:escape"]),json!(["evidence","a\\b"]),json!(["evidence","a:b"]),json!(["evidence","a/b"]),json!([])]{let mut bad=copy.clone();bad["destination"]["relative"]=relative.clone();let result=file_operation(&f.core,token,id,bad).await;assert!(matches!(result["error"]["code"].as_str(),Some("invalid"|"invalidName")),"relative={relative}, result={result}");}
    let inspect=file_operation(&f.core,token,id,json!({"kind":"inspect","endpoint":destination})).await;assert_eq!(inspect["error"]["code"],"invalid");
    let mut bad=copy.clone();bad["destinationGuard"]=json!({"kind":"match","stamp":"any"});let result=file_operation(&f.core,token,id,bad).await;assert_eq!(result["error"]["code"],"invalid");
    let mut changed=copy.clone();changed["destination"]["relative"]=json!(["evidence","changed.bin"]);changed["sourceStamp"]=json!("stale");let result=file_operation(&f.core,token,id,changed).await;assert_eq!(result["error"]["code"],"sourceChanged");assert!(!plugin_data.join("evidence/changed.bin").exists());
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::os::unix::fs::symlink(&f.path,plugin_data.join("link")).unwrap();let mut bad=copy.clone();bad["destination"]["relative"]=json!(["link","escape.bin"]);let result=file_operation(&f.core,token,id,bad).await;assert_eq!(result["error"]["code"],"sourceChanged","{result}");assert!(!f.path.join("escape.bin").exists());assert_eq!(std::fs::metadata(&plugin_data).unwrap().permissions().mode() & 0o777,0o700);}
    }
    // Real external-process batches: directory upload/download, empty folders and binary bytes.
    let upload = f.path.join("本地 上传");
    std::fs::create_dir_all(upload.join("空目录")).unwrap();
    std::fs::create_dir_all(upload.join("nested")).unwrap();
    std::fs::write(
        upload.join("nested").join("data.bin"),
        vec![173u8; 2 * 1024 * 1024],
    )
    .unwrap();
    std::fs::write(upload.join(".hidden"), b"hidden").unwrap();
    std::fs::write(upload.join("empty.txt"), []).unwrap();
    let input = f
        .core
        .files_register_input("main", token, id, vec![upload.clone()], false)
        .unwrap();
    let batch = f.core.ui_event("main", token, json!({"action":"startBatch","parameters":{"kind":"upload","inputId":input["inputId"],"targetPath":remote_path}})).unwrap();
    let batch = wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await;
    assert_eq!(batch["state"], "completed", "{batch}");
    assert_eq!(batch["failed"], "0", "{batch}");
    let uploaded = remote.join("本地 上传");
    assert!(uploaded.join("空目录").is_dir());
    assert_eq!(
        std::fs::read(uploaded.join("nested/data.bin")).unwrap(),
        vec![173u8; 2 * 1024 * 1024]
    );
    assert_eq!(
        std::fs::metadata(uploaded.join("empty.txt")).unwrap().len(),
        0
    );
    let output = f.path.join("download-directory");
    std::fs::create_dir(&output).unwrap();
    let input = f
        .core
        .files_register_input("main", token, id, vec![output.clone()], true)
        .unwrap();
    let batch = f.core.ui_event("main", token, json!({"action":"startBatch","parameters":{"kind":"download","inputId":input["inputId"],"single":false,"roots":[uploaded.to_str().unwrap().replace('\\',"/")]}})).unwrap();
    let batch = wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await;
    assert_eq!(batch["state"], "completed", "{batch}");
    assert!(output.join("本地 上传/空目录").is_dir());
    assert_eq!(
        std::fs::read(output.join("本地 上传/nested/data.bin")).unwrap(),
        vec![173u8; 2 * 1024 * 1024]
    );
    let host = &f.core;
    let workspace = &context.workspace_id;
    let wait_browser_busy = |expected: bool| async move {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if host.ui_state().workspaces[workspace].views.iter()
                    .any(|v| v.id == browser && v.busy == expected) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }).await.expect("busy must converge without a task query");
    };
    // The same destination requires an explicit conflict choice; skip keeps the original.
    std::fs::write(upload.join(".hidden"), b"changed-source").unwrap();
    let input = f
        .core
        .files_register_input("main", token, id, vec![upload.join(".hidden")], false)
        .unwrap();
    let batch=f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"upload","inputId":input["inputId"],"targetPath":uploaded.to_str().unwrap().replace('\\',"/")}})).unwrap();
    let batch_id = batch["batchId"].as_str().unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let snapshot = f
                .core
                .ui_read("main", token, json!({"action":"readTasks"}))
                .unwrap();
            let task = snapshot["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == batch_id)
                .unwrap();
            if task["state"] == "awaitingConflict" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    wait_browser_busy(true).await;
    let shared = f.core.ui_read("main", &primitive_token, json!({"action":"readTasks"})).unwrap();
    assert!(shared["tasks"].as_array().unwrap().iter().any(|t| t["id"] == batch_id));
    assert!(host.ui_state().workspaces[workspace].views.iter().all(|v| v.id == browser || !v.busy));
    f.core
        .ui_event(
            "main",
            token,
            json!({"action":"resolveConflict","batchId":batch_id,"conflictId":shared["tasks"].as_array().unwrap().iter().find(|t|t["id"]==batch_id).unwrap()["conflict"]["itemId"],"choice":"skip"}),
        )
        .unwrap();
    wait_browser_busy(false).await;
    let journal = f.core.ui_read("main", &primitive_token, json!({"action":"readItems","batchId":batch_id,"offset":0})).unwrap();
    assert_eq!(journal["entries"][0]["state"],"skipped");
    let batch = wait_file_batch(&f.core, token, batch_id).await;
    assert_eq!(batch["skipped"], "1", "{batch}");
    assert!(f.core.ui_event("main", token, json!({"action":"retryFailed","batchId":batch_id})).is_err());
    assert_eq!(std::fs::read(uploaded.join(".hidden")).unwrap(), b"hidden");
    {
    let token = primitive_token.as_str();
    let id = primitive_id.as_str();
    let input = f
        .core
        .files_register_input("main", token, id, vec![upload.join(".hidden")], false)
        .unwrap();
    fd(
        &f.core,
        token,
        id,
        json!({"action":"input.claim","inputId":input["inputId"]}),
    )
    .await
    .unwrap();
    let overwrite_target = json!({"side":"remote","path":uploaded.join(".hidden").to_str().unwrap().replace('\\',"/")});
    let stamp = file_operation(
        &f.core,
        token,
        id,
        json!({"kind":"inspect","endpoint":overwrite_target}),
    )
    .await;
    let replaced=file_operation(&f.core,token,id,json!({"kind":"copyFile","source":{"side":"local","inputId":input["inputId"],"rootId":"0","relative":[]},"destination":overwrite_target,"destinationGuard":{"kind":"match","stamp":stamp["result"]["attrs"]["stamp"]}})).await;
    assert_eq!(replaced["state"], "completed", "{replaced}");
    assert_eq!(
        std::fs::read(uploaded.join(".hidden")).unwrap(),
        b"changed-source"
    );
    }
    // Remote mutations use the same batch queue and explicit conflict choices.
    let ops = remote.join("operations");
    let ops_path = ops.to_str().unwrap().replace('\\', "/");
    let batch = f
        .core
        .ui_event(
            "main",
            token,
            json!({"action":"startBatch","parameters":{"kind":"mkdir","path":ops_path}}),
        )
        .unwrap();
    assert_eq!(
        wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await["state"],
        "completed"
    );
    let empty = ops.join("new.txt");
    let empty_path = empty.to_str().unwrap().replace('\\', "/");
    let batch = f
        .core
        .ui_event(
            "main",
            token,
            json!({"action":"startBatch","parameters":{"kind":"createEmpty","path":empty_path}}),
        )
        .unwrap();
    assert_eq!(
        wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await["state"],
        "completed"
    );
    let renamed = ops.join("renamed.txt");
    let renamed_path = renamed.to_str().unwrap().replace('\\', "/");
    assert!(f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"rename","path":empty_path,"destination":renamed_path}})).unwrap_err().message.contains("不支持"));
    assert!(empty.exists());assert!(!renamed.exists());
    let renamed_path=empty_path.clone();
    let batch=f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"copy","roots":[renamed_path],"targetPath":ops_path}})).unwrap();
    let copy_id = batch["batchId"].as_str().unwrap();
    conflict_choice(&f.core, token, copy_id, "keepBoth").await;
    assert_eq!(
        wait_file_batch(&f.core, token, copy_id).await["state"],
        "completed"
    );
    assert!(ops.join("new (1).txt").exists());
    let move_source = remote.join("move-replace.txt");
    let move_target = ops.join("move-replace.txt");
    std::fs::write(&move_source, b"new move content").unwrap();
    std::fs::write(&move_target, b"old target").unwrap();
    assert!(f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"move","roots":[move_source.to_str().unwrap().replace('\\',"/")],"targetPath":ops_path}})).unwrap_err().message.contains("不支持"));
    assert_eq!(std::fs::read(move_source).unwrap(),b"new move content");
    assert_eq!(std::fs::read(move_target).unwrap(),b"old target");
    // A directory larger than one page must visit each child exactly once.
    let many = remote.join("many");
    std::fs::create_dir(&many).unwrap();
    for index in 0..215 {
        std::fs::write(many.join(format!("{index}.txt")), index.to_string()).unwrap();
    }
    let many_path = many.to_str().unwrap().replace('\\', "/");
    // Retiring a batch cursor must not close the browser or cached copy channel.
    let browsing = fd(&f.core, &primitive_token, &primitive_id, json!({"action":"list","path":many_path})).await.unwrap();
    assert_eq!(browsing["more"], true);
    let listed = file_operation(&f.core, &primitive_token, &primitive_id, json!({"kind":"list","endpoint":{"side":"remote","path":many_path}})).await;
    assert_eq!(listed["state"], "completed", "{listed}");
    assert_eq!(listed["result"]["more"], true);
    // file_operation ends its batch; browsing remains on a different channel.
    let continued = fd(&f.core, &primitive_token, &primitive_id, json!({"action":"list","next":true,"cursor":browsing["cursor"]})).await.unwrap();
    assert_eq!(continued["entries"].as_array().unwrap().len(), 100);
    fd(&f.core, &primitive_token, &primitive_id, json!({"action":"closeDirectory","cursor":browsing["cursor"]})).await.unwrap();
    let batch=f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"copy","roots":[many_path],"targetPath":ops_path}})).unwrap();
    let result = wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await;
    assert_eq!(result["state"], "completed", "{result}");
    assert_eq!(std::fs::read_dir(ops.join("many")).unwrap().count(), 215);
    let moved = remote.join("moved");
    std::fs::create_dir(&moved).unwrap();
    assert!(f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"move","roots":[ops.join("many").to_str().unwrap().replace('\\',"/")],"targetPath":moved.to_str().unwrap().replace('\\',"/")}})).is_err());
    assert_eq!(std::fs::read_dir(ops.join("many")).unwrap().count(),215);
    let moved=ops.join("many");
    let batch=f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"delete","roots":[moved.to_str().unwrap().replace('\\',"/")]}})).unwrap();
    let deleted=wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await;
    assert_eq!(deleted["state"],"completed","{deleted}");
    assert!(!moved.exists());
    // Failed-only retry leaves previously successful files alone.
    let missing = f.path.join("missing-local.txt");
    let good = f.path.join("good-local.txt");
    std::fs::write(&good, b"first-copy").unwrap();
    let input = f
        .core
        .files_register_input("main", token, id, vec![missing.clone(), good], false)
        .unwrap();
    let batch=f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"upload","inputId":input["inputId"],"targetPath":ops_path}})).unwrap();
    let failed = wait_file_batch(&f.core, token, batch["batchId"].as_str().unwrap()).await;
    assert_eq!(failed["state"], "partial", "{failed}");
    std::fs::write(&missing, b"retry-success").unwrap();
    std::fs::write(ops.join("good-local.txt"), b"external-after-success").unwrap();
    let retried = f
        .core
        .ui_event(
            "main",
            token,
            json!({"action":"retryFailed","batchId":failed["id"]}),
        )
        .unwrap();
    let retried = wait_file_batch(&f.core, token, retried["batchId"].as_str().unwrap()).await;
    assert_eq!(retried["state"], "completed", "{retried}");
    assert_eq!(
        std::fs::read(ops.join("good-local.txt")).unwrap(),
        b"external-after-success"
    );
    assert_eq!(
        std::fs::read(ops.join("missing-local.txt")).unwrap(),
        b"retry-success"
    );
    // Discard-close must also wake a plugin waiting for a conflict decision.
    let pending=f.core.ui_event("main",token,json!({"action":"startBatch","parameters":{"kind":"copy","roots":[renamed_path],"targetPath":ops_path}})).unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let state = f
                .core
                .ui_read("main", token, json!({"action":"readTasks"}))
                .unwrap();
            if state["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["id"] == pending["batchId"] && b["state"] == "awaitingConflict")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let close = f
        .core
        .ui_close_prepare(
            "main",
            vec![context.workspace_id.clone()],
            Some(browser.into()),
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let progress = f
                .core
                .ui_close_poll("main", close["token"].as_str().unwrap(), false)
                .unwrap();
            if progress["waiting"].as_array().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    f.core
        .ui_close_finish(
            close["token"].as_str().unwrap(),
            vec![browser.into()],
            "cancel",
        )
        .unwrap();
    assert_eq!(
        wait_file_batch(&f.core, token, pending["batchId"].as_str().unwrap()).await["state"],
        "cancelled"
    );
    // Cancel a real streamed overwrite after the first bytes; the original stays intact.
    {
    let token = primitive_token.as_str();
    let id = primitive_id.as_str();
    let cancel_source = f.path.join("cancel-source.bin");
    std::fs::write(&cancel_source, vec![71u8; 32 * 1024 * 1024]).unwrap();
    let cancel_target = remote.join("cancel-original.bin");
    std::fs::write(&cancel_target, b"original-before-cancel").unwrap();
    let input = f
        .core
        .files_register_input("main", token, id, vec![cancel_source], false)
        .unwrap();
    fd(
        &f.core,
        token,
        id,
        json!({"action":"input.claim","inputId":input["inputId"]}),
    )
    .await
    .unwrap();
    let destination =
        json!({"side":"remote","path":cancel_target.to_str().unwrap().replace('\\',"/")});
    let stamp = file_operation(
        &f.core,
        token,
        id,
        json!({"kind":"inspect","endpoint":destination}),
    )
    .await;
    let direct_instance=begin_direct_batch(&f.core,id,"cancel-stream-test");
    let operation=fd(&f.core,token,id,json!({"action":"operation.start","requestId":"cancel-stream-test","batchId":"cancel-stream-test","expectedContext":context,"sequence":next_file_sequence(),"operation":{"kind":"copyFile","source":{"side":"local","inputId":input["inputId"],"rootId":"0","relative":[]},"destination":destination,"destinationGuard":{"kind":"match","stamp":stamp["result"]["attrs"]["stamp"]}}})).await.unwrap();
    let operation_id = operation["id"].as_str().unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let status = fd(
                &f.core,
                token,
                id,
                json!({"action":"operation.poll","operationId":operation_id}),
            )
            .await
            .unwrap();
            assert_eq!(status["state"], "running", "{status}");
            if status["received"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0)
                > 0
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    fd(
        &f.core,
        token,
        id,
        json!({"action":"operation.cancel","operationId":operation_id}),
    )
    .await
    .unwrap();
    let cancelled = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let status = fd(
                &f.core,
                token,
                id,
                json!({"action":"operation.poll","operationId":operation_id}),
            )
            .await
            .unwrap();
            if status["state"] != "running" {
                break status;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(cancelled["state"], "cancelled", "{cancelled}");
    assert_eq!(
        std::fs::read(&cancel_target).unwrap(),
        b"original-before-cancel"
    );
    assert!(!std::fs::read_dir(&remote)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(".sodeck-")));
    fd(
        &f.core,
        token,
        id,
        json!({"action":"operation.release","operationId":operation_id}),
    )
    .await
    .unwrap();
    end_direct_batch(&f.core,id,&direct_instance,"cancel-stream-test");
    }
    let source_token=token;let source_file=id;
    let created=f.core.ui_action("main",&context,json!({"op":"open","key":"sodeck.files:editor","requestId":"edit-file","resourceKey":path,"params":{"path":path}})).unwrap();
    let editor = created["viewId"].as_str().unwrap();
    let mount = f.core.ui_attach("main", editor).unwrap();
    let token = mount["surfaceId"].as_str().unwrap();
    let id = mount["data"]["fileId"].as_str().unwrap();
    f.core.ui_surface_ready("main", token).unwrap();
    let read = fd(&f.core, token, id, json!({"action":"document.load","path":path}))
        .await
        .unwrap();
    assert_eq!(read["size"], original.len());
    let chunk = fd(&f.core, token, id, json!({"action":"draft.chunk","draftRef":read["draftRef"],"offset":0}))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_value::<Vec<u8>>(chunk["data"].clone()).unwrap(),
        original
    );
    let replacement = "\u{feff}changed\r\n中文\r\n".as_bytes();
    let reference=editor_draft(&f.core,token,id,&read["draftRef"],1,replacement).await;
    let save=json!({"action":"save.start","requestId":"save-1","sequence":"1","expectedContext":context,"expectedDraftRef":reference});
    let accepted=fd(&f.core,token,id,save.clone()).await.unwrap();assert_eq!(accepted["request"]["requestId"],"save-1");
    let mut reconcile=save.clone();
    reconcile["action"]=json!("save.reconcile");
    let observed=fd(&f.core,token,id,reconcile.clone()).await.unwrap();
    assert_eq!(observed["id"],accepted["id"]);
    reconcile["sequence"]=json!("2");
    assert!(fd(&f.core,token,id,reconcile).await.is_err());
    let newer=editor_draft(&f.core,token,id,&reference,2,b"newer draft").await;
    assert!(fd(&f.core,token,id,json!({"action":"stage","data":[120]})).await.is_err());
    assert!(fd(&f.core,token,id,json!({"action":"save"})).await.is_err());
    assert!(f.core.files_export_begin("main",token,&json!({"id":id})).is_err());
    let saved=job(&f.core,token,id).await;assert_eq!(saved["state"],"committed","{saved}");
    assert_eq!(std::fs::read(&document).unwrap(),replacement);
    let facts=fd(&f.core,token,id,json!({"action":"draft.describe"})).await.unwrap();
    assert_eq!(facts["savedRevision"],"1");assert_eq!(facts["draftRef"]["revision"],"2");
    let duplicate=fd(&f.core,token,id,save).await.unwrap();assert_eq!(duplicate["request"],accepted["request"]);
    let exported=f.path.join("fixed-draft.txt");
    let export=json!({"id":id,"action":"export.start","requestId":"export-1","sequence":"1","expectedDraftRef":newer});
    let (_,task)=f.core.files_export_begin("main",token,&export).unwrap();
    assert!(f.core.files_export_begin("main",token,&export).unwrap().1.is_none());
    let latest=editor_draft(&f.core,token,id,&newer,3,b"should-not-overwrite").await;
    let done=f.core.files_export_finish(task.unwrap(),Ok(Some(exported.clone()))).await;
    assert_eq!(done["state"],"completed","{done}");assert_eq!(std::fs::read(exported).unwrap(),b"newer draft");
    assert_eq!(fd(&f.core,token,id,json!({"action":"export.release","requestId":"export-1"})).await.is_ok(),true);
    let cancelled_path=f.path.join("cancelled-export.txt");
    std::fs::write(&cancelled_path,b"keep-local").unwrap();
    let export=json!({"id":id,"action":"export.start","requestId":"export-2","sequence":"2","expectedDraftRef":latest});
    let (_,task)=f.core.files_export_begin("main",token,&export).unwrap();
    assert_eq!(fd(&f.core,token,id,json!({"action":"export.cancel","requestId":"export-2","sequence":"2"})).await.is_ok(),true);
    assert_eq!(fd(&f.core,token,id,json!({"action":"export.status","requestId":"export-2"})).await.unwrap()["state"],"waitingInput");
    let done=f.core.files_export_finish(task.unwrap(),Ok(Some(cancelled_path.clone()))).await;
    assert_eq!(done["state"],"cancelled");assert_eq!(std::fs::read(cancelled_path).unwrap(),b"keep-local");
    assert_eq!(fd(&f.core,token,id,json!({"action":"save.release","requestId":"save-1"})).await.is_ok(),true);
    std::fs::write(&document,b"external-change").unwrap();
    let started=fd(&f.core,token,id,json!({"action":"save.start","requestId":"save-2","sequence":"2","expectedContext":context,"expectedDraftRef":latest})).await.unwrap();assert_eq!(started["request"]["requestId"],"save-2");
    let failed=job(&f.core,token,id).await;assert_eq!(failed["state"],"notCommitted","{failed}");assert!(failed["error"].as_str().unwrap().contains("已被修改"));assert_eq!(std::fs::read(&document).unwrap(),b"external-change");
    let download = |remote: &str, destination: &std::path::Path| {
        let input=f.core.files_register_input("main",source_token,source_file,vec![destination.to_owned()],true).unwrap();
        f.core.ui_event("main",source_token,json!({"action":"startBatch","parameters":{"kind":"download","inputId":input["inputId"],"single":true,"roots":[remote]}})).unwrap()["batchId"].as_str().unwrap().to_string()
    };
    let local=f.path.join("download.bin");
    let batch=download(&large.to_str().unwrap().replace('\\',"/"),&local);
    assert_eq!(wait_file_batch(&f.core,source_token,&batch).await["state"],"completed");
    assert_eq!(std::fs::read(&local).unwrap(),vec![42u8;2*1024*1024]);
    let cancel_remote=remote.join("cancel.bin");std::fs::File::create(&cancel_remote).unwrap().set_len(64*1024*1024).unwrap();
    let cancel_local=f.path.join("cancel-download.bin");std::fs::write(&cancel_local,b"keep-local-original").unwrap();
    let batch=download(&cancel_remote.to_str().unwrap().replace('\\',"/"),&cancel_local);
    conflict_choice(&f.core,source_token,&batch,"replace").await;
    tokio::time::timeout(Duration::from_secs(20),async {loop {
        let page=f.core.ui_read("main",source_token,json!({"action":"readTasks"})).unwrap();
        let status=page["tasks"].as_array().unwrap().iter().find(|b|b["id"]==batch).unwrap();
        assert!(!["completed","failed"].contains(&status["state"].as_str().unwrap_or("")),"{status}");
        if status["currentOperation"]["received"].as_str().and_then(|n|n.parse::<u64>().ok()).unwrap_or(0)>0 {break;}
        tokio::time::sleep(Duration::from_millis(2)).await;
    }}).await.unwrap();
    f.core.ui_event("main",source_token,json!({"action":"cancelBatch","batchId":batch})).unwrap();
    assert_eq!(wait_file_batch(&f.core,source_token,&batch).await["state"],"cancelled");
    assert_eq!(std::fs::read(&cancel_local).unwrap(),b"keep-local-original");
    assert!(!std::fs::read_dir(&f.path).unwrap().any(|p|p.unwrap().file_name().to_string_lossy().ends_with(".part")));
    let retry=download(&path,&cancel_local);conflict_choice(&f.core,source_token,&retry,"replace").await;
    assert_eq!(wait_file_batch(&f.core,source_token,&retry).await["state"],"completed");
    assert_eq!(std::fs::read(cancel_local).unwrap(),b"external-change");
    // Exact editor limit is supported; an oversized read/stage never replaces
    // the last complete local draft, including when a chunked stage is aborted.
    const LIMIT: usize = 1024 * 1024;
    let boundary = remote.join("boundary.txt");
    std::fs::write(&boundary, vec![b'x'; LIMIT]).unwrap();
    let boundary = boundary.to_str().unwrap().replace('\\', "/");
    let (bt, bi) = file_editor(&f, &context, &boundary);
    let exact = fd(&f.core, &bt, &bi, json!({"action":"document.load", "path":boundary}))
        .await
        .unwrap();
    assert_eq!(exact["size"], LIMIT);
    let document_id=&exact["draftRef"]["documentId"];
    let upload=json!({"action":"draft.begin","documentId":document_id,"uploadId":"interrupted","uploadSequence":"1","editRevision":"1","size":LIMIT,"sha256":"0".repeat(64)});
    fd(&f.core,&bt,&bi,upload).await.unwrap();
    assert!(fd(&f.core,&bt,&bi,json!({"action":"draft.append","documentId":document_id,"uploadId":"interrupted","uploadSequence":"1","offset":0,"data":vec![0u8;16385]})).await.unwrap_err().contains("草稿分片越界"));
    for offset in (0..LIMIT).step_by(16384) {
        fd(&f.core,&bt,&bi,json!({"action":"draft.append","documentId":document_id,"uploadId":"interrupted","uploadSequence":"1","offset":offset,"data":vec![b'y';16384]})).await.unwrap();
    }
    assert!(fd(&f.core,&bt,&bi,json!({"action":"draft.append","documentId":document_id,"uploadId":"interrupted","uploadSequence":"1","offset":LIMIT,"data":[121]})).await.is_err());
    fd(&f.core,&bt,&bi,json!({"action":"draft.abort","documentId":document_id,"uploadId":"interrupted","uploadSequence":"1"})).await.unwrap();
    let intact = fd(&f.core, &bt, &bi, json!({"action":"draft.chunk", "draftRef":exact["draftRef"], "offset":0}))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_value::<Vec<u8>>(intact["data"].clone()).unwrap(),
        vec![b'x'; 16384]
    );
    let too_large = remote.join("too-large.txt");
    std::fs::write(&too_large, vec![b'x'; LIMIT + 1]).unwrap();
    let too_large = too_large.to_str().unwrap().replace('\\', "/");
    let (ot, oi) = file_editor(&f, &context, &too_large);
    assert!(fd(
        &f.core,
        &ot,
        &oi,
        json!({"action":"document.load", "path":too_large})
    )
    .await
    .unwrap_err()
    .contains("1 MiB"));
    let metrics = f.core.network_snapshot();
    let payload = metrics["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["pluginId"] == "sodeck.files")
        .unwrap();
    assert!(
        payload["received"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            >= 2 * 1024 * 1024
    );
    f.core.disconnect_connection("main", &context).unwrap();
    let draft = fd(&f.core, token, id, json!({"action":"draft.chunk","draftRef":latest,"offset":0}))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_value::<Vec<u8>>(draft["data"].clone()).unwrap(),
        b"should-not-overwrite"
    );
    let plan = f
        .core
        .ui_close_prepare("main", vec![context.workspace_id], None)
        .unwrap();
    f.core
        .ui_close_finish(
            plan["token"].as_str().unwrap(),
            serde_json::from_value(plan["views"].clone()).unwrap(),
            "discard",
        )
        .unwrap();
    f.core.shutdown().unwrap();
    configuration_file_pages_keep_original_document().await;
}

async fn file_connection() -> (Fixture, String, u16, sodeck::workspaces::Context) {
    let f=Fixture::new();
    let port=std::env::var("SODECK_TEST_SSH_PORT").unwrap().parse().unwrap();
    let server=f.server("127.0.0.1",port,json!([]));
    let mut change=configuration_draft(&f,&server,port);
    change["draft"]["username"]=json!(std::env::var("SODECK_TEST_SSH_USER").unwrap());
    change["draft"]["authentication"]=json!({"type":"privateKey","privateKeyPath":std::env::var("SODECK_TEST_SSH_KEY").unwrap(),"secret":{"action":"clear"}});
    f.change(change);
    let old=connected(&f,&server).await.context.unwrap();
    f.core.load(std::path::Path::new(&std::env::var("SODECK_TEST_FILES_PLUGIN").unwrap())).unwrap();
    (f,server,port,old)
}
async fn configuration_file_pages_keep_original_document() {
    let (f,server,port,old)=file_connection().await;
    let remote=f.path.join("connection-original.txt");std::fs::write(&remote,b"original-file-content\n").unwrap();let path=remote.to_str().unwrap().replace('\\',"/");
    let (token,id)=file_editor(&f,&old,&path);
    let document=fd(&f.core,&token,&id,json!({"action":"document.load","path":path})).await.unwrap();
    let mut change=configuration_draft(&f,&server,port);
    change["draft"]["host"]=json!("localhost");
    change["draft"]["authentication"]=json!({"type":"privateKey","privateKeyPath":std::env::var("SODECK_TEST_SSH_KEY").unwrap(),"secret":{"action":"keep","remember":true}});
    let op=apply_configuration(&f,change,"discard").await;
    assert_eq!(op.phase,sodeck::lifecycle::Phase::Completed,"{:?}",op.error);
    assert_eq!(op.configuration_apply.unwrap().targets[0].state,"connected");
    let current=f.core.connection_views()[0].context.clone().unwrap();assert_ne!(old,current);
    let original=fd(&f.core,&token,&id,json!({"action":"draft.chunk","draftRef":document["draftRef"],"offset":"0"})).await.unwrap();
    assert_eq!(serde_json::from_value::<Vec<u8>>(original["data"].clone()).unwrap(),b"original-file-content\n");
    assert!(fd(&f.core,&token,&id,json!({"action":"save.start","requestId":"must-not-write","sequence":"1","expectedContext":old,"expectedDraftRef":document["draftRef"]})).await.is_err());
    std::fs::write(&remote,b"new-target-content\n").unwrap();
    let (new_token,new_id)=file_editor(&f,&current,&path);assert_ne!(new_id,id);
    let fresh=fd(&f.core,&new_token,&new_id,json!({"action":"document.load","path":path})).await.unwrap();
    let bytes=fd(&f.core,&new_token,&new_id,json!({"action":"draft.chunk","draftRef":fresh["draftRef"],"offset":"0"})).await.unwrap();
    assert_eq!(serde_json::from_value::<Vec<u8>>(bytes["data"].clone()).unwrap(),b"new-target-content\n");
    let export=f.path.join("original-export.txt");
    let (_,task)=f.core.files_export_begin("main",&token,&json!({"id":id,"requestId":"history-export","sequence":"1","expectedDraftRef":document["draftRef"]})).unwrap();
    let result=f.core.files_export_finish(task.unwrap(),Ok(Some(export.clone()))).await;assert_eq!(result["state"],"completed","{result}");
    assert_eq!(std::fs::read(export).unwrap(),b"original-file-content\n");
    let close=f.core.ui_close_prepare("main",vec![current.workspace_id],None).unwrap();
    f.core.ui_close_finish(close["token"].as_str().unwrap(),serde_json::from_value(close["views"].clone()).unwrap(),"discard").unwrap();
    f.core.shutdown().unwrap();
}
