use super::*;

fn context(generation: u64) -> Value {
    json!({"serverId":"s","workspaceId":"w","connectionId":format!("c{generation}"),"generation":generation})
}

fn entry() -> Entry {
    Entry {
        target: Arc::new(Target {
            view: "view".into(),
            context: serde_json::from_value(context(1)).unwrap(),
        }),
        armed: None,
        pending: None,
    }
}

#[test]
fn progress_keeps_first_deadline_and_priority_changes_expedite_it() {
    let now = Instant::now();
    let first = now + Duration::from_millis(350);
    let mut e = entry();
    assert!(!e.change(7, first));
    e.armed = Some(7);
    assert!(!e.change(7, first));
    assert!(e.change(8, first));
    assert!(!e.change(30, first + Duration::from_millis(250)));
    assert_eq!(e.pending.as_ref().unwrap().due, first);
    assert_eq!(e.pending.as_ref().unwrap().revision, 30);
    assert!(e.change(31, now));
    let job = e.pending.take().unwrap();
    assert_eq!((job.revision, job.due), (31, now));
    assert!(!e.change(32, now));
    assert!(e.pending.is_none());
}

#[test]
fn a_read_does_not_retract_a_job_and_an_old_reply_cannot_erase_a_newer_change() {
    let now = Instant::now();
    let mut e = entry();
    e.armed = Some(1);
    assert!(e.change(2, now));
    e.armed = Some(2);
    let sent = e.pending.take().unwrap();
    assert_eq!(sent.revision, 2);
    assert!(e.change(3, now));
    assert!(!e.retry(sent, now));
    assert_eq!(e.pending.as_ref().unwrap().revision, 3);
    let next = e.pending.take().unwrap();
    assert!(!e.retry(next, now));
    e.armed = Some(4);
    assert!(!e.change(5, now + Duration::from_secs(1)));
    let latest = e.pending.take().unwrap();
    assert_eq!((latest.revision, latest.retries), (5, 0));
    assert_eq!(latest.due, now + Duration::from_millis(250));
}

#[test]
fn retries_keep_identity_stop_after_three_and_can_be_rearmed() {
    let mut now = Instant::now();
    let mut e = entry();
    e.armed = Some(u64::MAX - 3);
    assert!(e.change(u64::MAX - 2, now));
    let mut job = e.pending.take().unwrap();
    for delay in [250, 1000, 3000] {
        assert!(!e.retry(job, now));
        assert!(!e.change(u64::MAX - 1, now));
        now += Duration::from_millis(delay);
        job = e.pending.take().unwrap();
        assert_eq!((job.revision, job.due), (u64::MAX - 2, now));
    }
    assert!(e.retry(job, now));
    assert!(e.pending.is_none());
    e.armed = Some(u64::MAX - 1);
    assert!(e.change(u64::MAX, now));
}

#[test]
fn view_lifetime_and_disconnect_release_registrations_and_the_idle_worker() {
    let client = Client::new();
    let dispatcher = &client.inner.changes;
    let mut old = ViewObserver::default();
    assert!(old.observe(&client, "view", &json!({}), 1).is_err());
    assert!(dispatcher.state.lock().unwrap().worker.is_none());
    old.observe(&client, "view", &context(1), 1).unwrap();
    assert_eq!(
        old.observe(&client, "view", &context(2), 1)
            .unwrap_err()
            .data["code"],
        "staleContext"
    );
    assert_eq!(
        old.observe(&client, "sibling", &context(1), 1)
            .unwrap_err()
            .data["code"],
        "staleContext"
    );
    let old_target = old.binding.as_ref().unwrap().1.clone();
    old.changed(2, Duration::from_secs(120));
    old.observe(&client, "view", &context(1), 2).unwrap();
    assert_eq!(
        dispatcher
            .state
            .lock()
            .unwrap()
            .next()
            .unwrap()
            .pending
            .as_ref()
            .unwrap()
            .revision,
        2
    );
    let mut new = ViewObserver::default();
    new.observe(&client, "view", &context(2), 1).unwrap();
    drop(old);
    let mut sibling = ViewObserver::default();
    sibling.observe(&client, "sibling", &context(2), 1).unwrap();
    {
        let mut state = dispatcher.state.lock().unwrap();
        assert!(state.current(&old_target).is_none());
        assert!(state.next().is_none());
        assert_eq!(state.views.len(), 2);
    }
    drop(sibling);
    assert_eq!(dispatcher.state.lock().unwrap().views.len(), 1);
    new.changed(2, Duration::from_secs(120));
    client.close();
    dispatcher.join();
    assert!(new.observe(&client, "view", &context(2), 2).is_err());
    let state = dispatcher.state.lock().unwrap();
    assert!(state.stopped && state.views.is_empty() && state.worker.is_none());
}
