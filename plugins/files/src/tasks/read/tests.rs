use super::*;

const EN: Language = Language::En;
fn context(generation: u64) -> Value {
    json!({"workspaceId":"w","serverId":"s","connectionId":format!("c{generation}"),"generation":generation})
}
fn batches(count: usize) -> HashMap<String, Arc<Batch>> {
    (100..100 + count)
        .map(|i| {
            let id = i.to_string();
            (
                id.clone(),
                Arc::new(Batch {
                    id: id.clone(),
                    view: "v".into(),
                    file: "f".into(),
                    context: context(1),
                    parameters: json!({}),
                    cancel: AtomicBool::new(false),
                    state: Mutex::new(json!({"id":id,"state":"running"})),
                    decision: Mutex::default(),
                    decision_wake: Condvar::new(),
                    policy: Mutex::new(json!({})),
                    journal: PathBuf::new(),
                    committed: AtomicU64::new(0),
                    receipts: Mutex::new(Vec::new()),
                }),
            )
        })
        .collect()
}

#[test]
fn conflict_and_receipt_decisions_cannot_replace_or_cross_waits() {
    let batch = batches(1).remove("100").unwrap();
    batch.begin_decision("op-1");
    assert!(!batch.answer(&Value::Null, Value::Null));
    assert!(batch.answer(&json!("op-1"), json!("skip")));
    assert!(!batch.answer(&json!("op-1"), json!("overwrite")));
    batch.begin_decision("op-2");
    assert!(!batch.answer(&json!("op-1"), json!("overwrite")));
    assert!(batch.answer(&json!("op-2"), json!(true)));
}

#[test]
fn only_changed_progress_and_real_state_transitions_advance_their_revisions() {
    let mut queue = Queue::default();
    let c = context(1);
    queue.projections.observe("v", &c, true);
    let task = batches(1).remove("100").unwrap();
    let write = json!({"kind":"createEmpty","endpoint":{"side":"remote","path":"/w/file"}});
    queue.projections.touch(&c, &write);
    let status = json!({"id":"1","received":"10","state":"running"});
    queue.update(&task, |s| observe_copy(s, &status));
    let first = queue.projections.scope(&c).unwrap().revision;
    queue.update(&task, |s| observe_copy(s, &status));
    assert_eq!(queue.projections.scope(&c).unwrap().revision, first);
    queue.update(&task, |s| {
        s["state"] = json!("needsReview");
        s["awaitingReceipt"] = json!(true);
    });
    let review = queue.projections.scope(&c).unwrap().directory_revision;
    assert!(review > first);
    queue.update(&task, |s| s["error"] = json!("updated diagnostic"));
    assert_eq!(
        queue.projections.scope(&c).unwrap().directory_revision,
        review
    );
    queue.update(&task, receipt_resolved);
    assert!(!terminal(&task.state.lock().unwrap()));
    queue.update(&task, |s| s["state"] = json!("completed"));
    assert!(queue.projections.scope(&c).unwrap().directory_revision > review);
}

#[test]
fn cache_pressure_evicts_an_older_snapshot_without_splicing_pages() {
    let mut cache = Projections::default();
    let c = context(1);
    cache.observe("v", &c, true);
    let tasks = batches(128);
    for task in tasks.values() {
        task.state.lock().unwrap()["detail"] = json!("x".repeat(9000));
    }
    let now = Instant::now();
    let first = cache.list(&tasks, &c, &json!({}), now, EN).unwrap();
    for _ in 0..4 {
        cache.changed(&c, None);
        cache.list(&tasks, &c, &json!({}), now, EN).unwrap();
        assert!(cache.pages.iter().map(|p| p.bytes).sum::<usize>() <= MAX_CACHE);
    }
    assert_eq!(
        cache
            .list(&tasks, &c, &json!({"cursor":first["next"]}), now, EN)
            .unwrap_err()
            .data["code"],
        "cursorExpired"
    );
}

#[test]
fn task_pages_pin_the_first_read_and_never_repeat_a_row() {
    let mut cache = Projections::default();
    let c = context(1);
    let now = Instant::now();
    cache.observe("v", &c, true);
    cache.observe("editor", &c, false);
    let mut tasks = batches(25);
    let first = cache.list(&tasks, &c, &json!({}), now, EN).unwrap();
    assert_eq!(first["tasks"].as_array().unwrap().len(), 24);
    assert_eq!(first["changeRevision"], first["revision"]);
    assert_eq!(first["tasks"][23]["id"], "101");
    let cursor = json!({"cursor":first["next"]});
    let revision = json!({"knownRevision":first["revision"]});
    let unchanged = cache.list(&tasks, &c, &revision, now, EN).unwrap();
    assert_eq!(unchanged["unchanged"], true);
    assert_eq!(unchanged["changeRevision"], first["revision"]);
    for malformed in [
        json!("01"),
        json!("+1"),
        json!(1),
        json!("18446744073709551616"),
    ] {
        let invalid = json!({"knownRevision":malformed});
        assert_eq!(
            cache.list(&tasks, &c, &invalid, now, EN).unwrap_err().data["code"],
            "invalidParams"
        );
    }
    assert_eq!(cache.list(&tasks, &c, &json!({}), now, EN).unwrap(), first);
    assert_eq!(cache.pages.len(), 1);
    tasks.insert("125".into(), batches(26).remove("125").unwrap());
    tasks.get("100").unwrap().state.lock().unwrap()["state"] = json!("completed");
    cache.changed(&c, None);
    let second = cache.list(&tasks, &c, &cursor, now, EN).unwrap();
    assert!(second.get("changeRevision").is_none());
    assert_eq!(second["revision"], first["revision"]);
    assert_eq!(second["tasks"][0]["id"], "100");
    assert_eq!(second["tasks"][0]["state"], "running");
    assert!(second["next"].is_null());
    tasks.remove("100");
    cache.changed(&c, None);
    assert_eq!(cache.list(&tasks, &c, &cursor, now, EN).unwrap(), second);
    let updated = cache.list(&tasks, &c, &revision, now, EN).unwrap();
    assert_ne!(updated["revision"], first["revision"]);
    assert_eq!(updated["tasks"][0]["id"], "125");
    cache.forget("v");
    assert_eq!(cache.list(&tasks, &c, &cursor, now, EN).unwrap(), second);
    assert_eq!(
        cache
            .list(&tasks, &c, &cursor, now + TTL, EN)
            .unwrap_err()
            .data["code"],
        "cursorExpired"
    );
    assert!(cache.pages.is_empty());
    cache.list(&tasks, &c, &json!({}), now + TTL, EN).unwrap();
    cache.forget("editor");
    assert!(cache.pages.is_empty() && cache.scopes.is_empty());
}

#[test]
fn reconnect_keeps_only_tasks_from_the_same_workspace_and_server() {
    let mut cache = Projections::default();
    let tasks = batches(1);
    let now = Instant::now();
    let original = context(1);
    let next = context(2);
    cache.observe("browser", &original, true);
    cache.observe("editor", &original, false);
    cache.observe("browser", &next, true);
    assert!(!cache.bound("editor", &original));
    assert!(!cache.bound("editor", &next));
    assert!(cache.bound("browser", &next));
    assert_eq!(
        cache.list(&tasks, &next, &json!({}), now, EN).unwrap()["tasks"][0]["id"],
        "100"
    );
    for field in ["serverId", "workspaceId"] {
        let mut other = context(3);
        other[field] = json!("another");
        cache.observe("other", &other, true);
        let snapshot = cache.list(&tasks, &other, &json!({}), now, EN).unwrap();
        assert_eq!(snapshot["tasks"], json!([]));
        cache.changed(&original, None);
        assert_eq!(
            cache.list(&tasks, &other, &json!({}), now, EN).unwrap(),
            snapshot
        );
    }
}

#[test]
fn old_context_cannot_publish_to_new_directories_or_resume_its_cursor() {
    let mut cache = Projections::default();
    let old = context(1);
    let next = context(2);
    cache.observe("v", &old, true);
    let now = Instant::now();
    let tasks = batches(25);
    let first = cache.list(&tasks, &old, &json!({}), now, EN).unwrap();
    cache.observe("v", &next, true);
    cache.observe("v", &old, true);
    assert!(cache.scope(&old).is_none());
    let err = cache
        .list(&tasks, &next, &json!({"cursor":first["next"]}), now, EN)
        .unwrap_err();
    assert_eq!(err.data["code"], "cursorExpired");
    let change = json!({"kind":"copyFile","destination":{"side":"remote","path":"/dir/target"}});
    cache.touch(&old, &change);
    cache.changed(&old, Some(&json!({"state":"completed"})));
    cache.touch(
        &next,
        &json!({"kind":"copyFile","destination":{"side":"local","path":"/other"}}),
    );
    cache.changed(&next, Some(&json!({"state":"completed"})));
    assert_eq!(cache.scope(&next).unwrap().directory_revision, 0);
    cache.touch(&next, &change);
    cache.touch(&next, &change);
    cache.changed(&next, Some(&json!({"state":"running"})));
    assert_eq!(cache.scope(&next).unwrap().directory_revision, 0);
    let mut review = json!({"state":"needsReview","awaitingReceipt":true});
    cache.changed(&next, Some(&review));
    let review_revision = cache.scope(&next).unwrap().directory_revision;
    assert_ne!(review_revision, 0);
    assert!(!terminal(&review));
    receipt_resolved(&mut review);
    assert!(!terminal(&review));
    cache.changed(&next, Some(&json!({"state":"completed"})));
    cache.changed(&next, None); // even if a hidden batch is cleared immediately
    let root = cache.scope(&next).unwrap().root();
    assert_eq!(root["directories"].as_array().unwrap().len(), 1);
    assert_eq!(root["directories"][0]["path"], "/dir");
    assert!(
        root["directoryRevision"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            > review_revision
    );
}

#[test]
fn summary_and_directory_limits_count_utf8_and_escapes() {
    let mut cache = Projections::default();
    let c = context(1);
    let now = Instant::now();
    cache.observe("v", &c, true);
    for i in 0..150 {
        cache.touch(&c,&json!({"kind":"mkdir","endpoint":{"side":"remote","path":format!("/{i}{}/test","汉\"".repeat(128))}}));
    }
    cache.changed(&c, Some(&json!({"state":"completed"})));
    let tasks = batches(26);
    for batch in tasks.values() {
        batch.state.lock().unwrap()["error"] = json!("汉\"\u{1}".repeat(1000));
    }
    let first = cache.list(&tasks, &c, &json!({}), now, EN).unwrap();
    assert_ne!(first["directoryFloor"], "0");
    assert!(!first["tasks"].as_array().unwrap().is_empty());
    assert!(first.to_string().len() <= MAX_PAGE);
    tasks["125"].state.lock().unwrap()["oversized"] = json!("a".repeat(MAX_PAGE));
    cache.changed(&c, None);
    assert_eq!(
        cache
            .list(&tasks, &c, &json!({}), now, EN)
            .unwrap_err()
            .data["code"],
        "resourceLimit"
    );
}

#[test]
fn journal_only_returns_committed_whole_lines_and_advances_by_raw_bytes() {
    let path = std::env::temp_dir().join(format!(
        "files-journal-{}-{}.jsonl",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _scratch = Scratch(vec![path.clone()]);
    let mut file = File::create_new(&path).unwrap();
    let entry = json!({"item":{"name":"汉\"".repeat(4096)},"state":"failed","failure":{"error":{"stage":"flush","osCode":28}}});
    for _ in 0..80 {
        append(&mut file, &entry).unwrap();
    }
    file.sync_all().unwrap();
    let end = file.stream_position().unwrap();
    file.write_all(b"{").unwrap();
    let mut offset = 0;
    let mut records = 0;
    while offset < end {
        let page = journal_page(&path, offset, end, EN).unwrap();
        assert!(page.to_string().len() <= MAX_PAGE);
        let entries = page["entries"].as_array().unwrap();
        records += entries.len();
        assert_eq!(entries[0]["failure"]["error"]["osCode"], 28);
        let next = page["offset"].as_u64().unwrap();
        assert!(next > offset);
        offset = next;
        assert_eq!(page["hasMore"], offset < end);
    }
    assert_eq!(records, 80);
    for invalid in [1, end - 1, end + 1] {
        assert_eq!(
            journal_page(&path, invalid, end, EN).unwrap_err().data["code"],
            "cursorExpired"
        );
    }
    assert_eq!(journal_page(&path, end, end, EN).unwrap()["hasMore"], false);
    file.set_len(0).unwrap();
    file.rewind().unwrap();
    append(&mut file, &json!({"failure":"x".repeat(MAX_PAGE)})).unwrap();
    assert_eq!(
        journal_page(&path, 0, file.stream_position().unwrap(), EN)
            .unwrap_err()
            .data["code"],
        "resourceLimit"
    );
}
