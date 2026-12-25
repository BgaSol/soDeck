use super::*;
use crate::shared_state::tests::{ack, filter, fixture_with_wake, owner, put, subscribe_live};

fn accepted(frame: &Value) -> Value {
    let mut result = json!({"accepted":true, "batchId":frame["batchId"], "part":frame["part"]});
    if frame["part"].as_u64().unwrap() + 1 == frame["parts"].as_u64().unwrap() {
        result["appliedRevision"] = frame["toRevision"].clone();
    }
    result
}

#[test]
fn idle_wait_has_no_timer_and_expires_snapshots_and_renewed_leases_without_writes() {
    let (hub, _, reader, now, wake) = fixture_with_wake();
    let mut cursor = 0;
    assert_eq!(hub.plan(now, &mut cursor).1, None);
    hub.list(&reader, filter("t"), now).unwrap();
    wake.try_recv().unwrap();
    let expiry = now + limits::SNAPSHOT_IDLE;
    assert_eq!(hub.plan(now, &mut cursor).1, Some(expiry));
    assert_eq!(hub.plan(expiry, &mut cursor).1, None);
    assert_eq!(hub.usage().snapshots, 0);
    assert_eq!(wake.try_recv(), Err(mpsc::TryRecvError::Empty));

    subscribe_live(&hub, &reader, "client", expiry);
    wake.try_recv().unwrap();
    let renewed = expiry + Duration::from_secs(20);
    hub.subscribe(&reader, "client", filter("test.facts.v1"), Some(0), renewed)
        .unwrap();
    wake.try_recv().unwrap();
    let end = renewed + limits::LEASE;
    assert_eq!(hub.plan(renewed, &mut cursor).1, Some(end));
    assert_eq!(hub.plan(end, &mut cursor).1, None);
    assert_eq!(hub.usage().subscriptions, 0);
    assert_eq!(wake.try_recv(), Err(mpsc::TryRecvError::Empty));
}

#[test]
fn commit_before_sleep_and_ack_of_previous_batch_cannot_lose_or_duplicate_a_frame() {
    let (hub, writer, mut reader, now, wake) = fixture_with_wake();
    reader.target = DeliveryTarget::Surface {
        window_id: "main".into(),
        surface_id: "s".into(),
    };
    let id = subscribe_live(&hub, &reader, "client", now);
    wake.try_recv().unwrap();
    let mut cursor = 0;
    assert_eq!(hub.plan(now, &mut cursor).1, Some(now + limits::LEASE));

    // A commit after planning but before waiting must displace the lease timer.
    put(&hub, &writer, "k", 0, json!(1), now);
    wake.try_recv().unwrap();
    let (jobs, next) = hub.plan(now, &mut cursor);
    assert_eq!(jobs.len(), 1);
    assert_eq!(next, Some(now + FRAME_TIMEOUT));
    let first = hub.pending_frame(&id).unwrap().1.frame;
    for i in 1..=20 {
        put(&hub, &writer, "k", i, json!(i + 1), now);
    }
    assert_eq!(wake.try_recv(), Err(mpsc::TryRecvError::Empty));
    ack(&hub, &reader, &first, now);
    wake.try_recv().unwrap();
    assert_eq!(hub.plan(now, &mut cursor).0.len(), 1);
    let last = hub.pending_frame(&id).unwrap().1.frame;
    assert_eq!(last["changes"][0]["record"]["value"], 21);
    ack(&hub, &reader, &first, now);
    assert_eq!(wake.try_recv(), Err(mpsc::TryRecvError::Empty));
    assert!(hub.plan(now, &mut cursor).0.is_empty());
    hub.remove_surface("main", "s", now);
    wake.try_recv().unwrap();
    assert!(hub.pending_frame(&id).is_none());
    assert_eq!(hub.plan(now, &mut cursor).1, None);
}

#[test]
fn an_outstanding_process_reply_does_not_keep_the_idle_worker_alive() {
    let (hub, writer, reader, now, wake) = fixture_with_wake();
    subscribe_live(&hub, &reader, "client", now);
    put(&hub, &writer, "k", 0, json!(1), now);
    wake.try_recv().unwrap();
    let jobs = hub.plan(now, &mut 0).0;
    assert_eq!(jobs.len(), 1);
    let waiting = std::thread::spawn(move || wake.recv_timeout(Duration::from_secs(2)));
    drop(hub);
    assert_eq!(
        waiting.join().unwrap(),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    drop(jobs);
}

#[test]
fn four_simultaneous_timeouts_retry_together_and_late_replies_cannot_ack_the_retry() {
    let (hub, writer, reader, now, wake) = fixture_with_wake();
    for n in 0..4 {
        subscribe_live(&hub, &reader, &n.to_string(), now);
    }
    put(&hub, &writer, "k", 0, json!(1), now);
    wake.try_recv().unwrap();
    let mut cursor = 0;
    let (first, next) = hub.plan(now, &mut cursor);
    assert_eq!(first.len(), 4);
    assert_eq!(next, Some(now + FRAME_TIMEOUT));
    let (second, next) = hub.plan(now + FRAME_TIMEOUT, &mut cursor);
    assert_eq!(second.len(), 4);
    assert_eq!(next, Some(now + 2 * FRAME_TIMEOUT));
    for job in first {
        let frame = hub.pending_frame(&job.subscription).unwrap().1;
        job.reply.unwrap().send(Ok(accepted(&frame.frame)));
    }
    wake.try_recv().unwrap();
    assert!(hub.plan(now + FRAME_TIMEOUT, &mut cursor).0.is_empty());
    let (third, _) = hub.plan(now + 2 * FRAME_TIMEOUT, &mut cursor);
    assert_eq!(third.len(), 4);
    let (reset, _) = hub.plan(now + 3 * FRAME_TIMEOUT, &mut cursor);
    assert_eq!(reset.len(), 4);
    for job in reset {
        assert_eq!(
            hub.pending_frame(&job.subscription).unwrap().1.frame["resetRequired"],
            true
        );
    }
    drop((second, third));
    let (jobs, next) = hub.plan(now + 3 * FRAME_TIMEOUT, &mut cursor);
    assert!(jobs.is_empty());
    assert_eq!(next, Some(now + limits::LEASE));
}

#[test]
fn rejected_and_dropped_replies_wake_after_completion_and_back_off() {
    let (hub, writer, reader, now, wake) = fixture_with_wake();
    let id = subscribe_live(&hub, &reader, "client", now);
    put(&hub, &writer, "k", 0, json!(1), now);
    let mut cursor = 0;
    let mut at = now;
    wake.try_recv().unwrap();
    for delay in [100, 500] {
        let reply = hub.plan(at, &mut cursor).0.pop().unwrap().reply.unwrap();
        assert_eq!(wake.try_recv(), Err(mpsc::TryRecvError::Empty));
        if delay == 100 {
            reply.send(Ok(json!({"accepted":true,"batchId":"stale","part":0})));
        } else {
            drop(reply);
        }
        wake.try_recv().unwrap();
        let (jobs, next) = hub.plan(at, &mut cursor);
        assert!(jobs.is_empty());
        at += Duration::from_millis(delay);
        assert_eq!(next, Some(at));
    }
    let reply = hub.plan(at, &mut cursor).0.pop().unwrap().reply.unwrap();
    let mut invalid = accepted(&hub.pending_frame(&id).unwrap().1.frame);
    invalid["appliedRevision"] = json!("0");
    reply.send(Ok(invalid));
    wake.try_recv().unwrap();
    let reset = hub.plan(at, &mut cursor).0;
    assert_eq!(reset.len(), 1);
    assert_eq!(
        hub.pending_frame(&id).unwrap().1.frame["resetRequired"],
        true
    );
    hub.remove_view(&reader.producer, 1001, at);
    assert!(hub.pending_frame(&id).is_none());
    drop(reset);
    assert_eq!(hub.plan(at, &mut cursor).1, None);
}

#[test]
fn full_instance_yields_to_another_instance_and_its_waiting_subscriber() {
    let (hub, writer, reader, now, _) = fixture_with_wake();
    let mut waiting: HashSet<_> = (0..5)
        .map(|i| subscribe_live(&hub, &reader, &i.to_string(), now))
        .collect();
    let other = subscribe_live(&hub, &writer, "other", now);
    put(&hub, &writer, "k", 0, json!(1), now);
    let mut cursor = 0;
    let (jobs, _) = hub.plan(now, &mut cursor);
    assert_eq!(jobs.len(), 5);
    assert!(jobs.iter().any(|job| job.subscription == other));
    put(&hub, &writer, "k", 1, json!(2), now);
    for job in jobs {
        waiting.remove(&job.subscription);
        job.reply.unwrap().send(Ok(accepted(
            &hub.pending_frame(&job.subscription).unwrap().1.frame,
        )));
    }
    assert_eq!(waiting.len(), 1);
    let (jobs, _) = hub.plan(now, &mut cursor);
    assert_eq!(jobs.len(), 5);
    assert!(jobs.iter().any(|job| waiting.contains(&job.subscription)));
}

#[test]
fn process_ack_advances_one_part_at_a_time_and_releases_the_batch_on_final_revision() {
    let (hub, writer, reader, now, _) = fixture_with_wake();
    let id = subscribe_live(&hub, &reader, "client", now);
    for i in 0..3 {
        put(
            &hub,
            &writer,
            &i.to_string(),
            0,
            json!("x".repeat(12000)),
            now,
        );
    }
    let mut cursor = 0;
    for part in 0..2 {
        let job = hub.plan(now, &mut cursor).0.pop().unwrap();
        let frame = hub.pending_frame(&id).unwrap().1.frame;
        assert_eq!(frame["part"], part);
        assert_eq!(frame["parts"], 2);
        job.reply.unwrap().send(Ok(accepted(&frame)));
    }
    let (jobs, next) = hub.plan(now, &mut cursor);
    assert!(jobs.is_empty());
    assert_eq!(next, Some(now + limits::LEASE));
    assert_eq!(
        hub.inner.lock().unwrap().subscriptions[&id].confirmed_revision,
        3
    );
}

fn surface_subscriptions(
    hub: &StateHub,
    context: &Context,
    now: Instant,
) -> HashMap<String, Owner> {
    let mut owners = HashMap::new();
    for i in 0..=64 {
        let instance = format!("consumer-{}", i / 32);
        let mut reader = owner(context, &instance, "c-view");
        reader.target = DeliveryTarget::Surface {
            window_id: "main".into(),
            surface_id: format!("s-{i}"),
        };
        hub.activate_instance("test.plugin", &instance).unwrap();
        hub.activate_view(reader.producer.clone(), context).unwrap();
        owners.insert(subscribe_live(hub, &reader, "client", now), reader);
    }
    owners
}

#[test]
fn global_limit_waits_for_ack_and_surface_resets_do_not_strand_the_tail() {
    let (hub, writer, _, now, _) = fixture_with_wake();
    let owners = surface_subscriptions(&hub, &writer.context, now);
    put(&hub, &writer, "k", 0, json!(1), now);
    let mut cursor = 0;
    let (first, _) = hub.plan(now, &mut cursor);
    assert_eq!(first.len(), 64);
    let (jobs, next) = hub.plan(now, &mut cursor);
    assert!(jobs.is_empty());
    assert_eq!(next, Some(now + FRAME_TIMEOUT));
    let id = &first[0].subscription;
    let frame = hub.pending_frame(id).unwrap().1.frame;
    ack(&hub, &owners[id], &frame, now);
    assert!(hub.pending_frame(id).is_none());
    assert_eq!(hub.plan(now, &mut cursor).0.len(), 1);
    put(&hub, &writer, "k", 1, json!(2), now);
    ack(&hub, &owners[id], &frame, now);
    assert!(hub.plan(now, &mut cursor).0.is_empty());

    for id in owners.keys() {
        hub.inner.lock().unwrap().reset_subscription(id);
    }
    let (reset, next) = hub.plan(now, &mut cursor);
    assert_eq!(reset.len(), 64);
    assert_eq!(next, Some(now));
    let (tail, next) = hub.plan(now, &mut cursor);
    assert_eq!(tail.len(), 1);
    assert_eq!(next, Some(now + limits::LEASE));
    assert!(hub.plan(now, &mut cursor).0.is_empty());
}
