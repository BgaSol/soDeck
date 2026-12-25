use super::*;
use serde_json::json;

fn setup() -> (tempfile::TempDir, Arc<AppCore>) {
    let root = tempfile::tempdir().unwrap();
    let core = AppCore::open(root.path().into(), "test".into()).unwrap();
    (root, core)
}
fn record(now: u64, location: [i16; 2]) -> Record {
    Record {
        location,
        data_at: now,
        fetched_at: now,
        visual: Visual {
            kind: Kind::Snow,
            intensity: 2,
            is_day: false,
            wind: 0.,
            mixed: false,
        },
    }
}

#[test]
fn defaults_and_legacy_preferences_never_enable_network() {
    for value in [
        json!({"theme":"dark"}),
        json!({"theme":"dark","snowEnabled":true}),
        json!({"theme":"dark","snowEnabled":false}),
    ] {
        let p: crate::model::Preferences = serde_json::from_value(value).unwrap();
        assert!(!p.weather_ambience_enabled);
        assert_eq!(p.theme, "dark");
    }
    let p: crate::model::Preferences = serde_json::from_value(
        json!({"theme":"dark","snowEnabled":false,"weatherAmbienceEnabled":true}),
    )
    .unwrap();
    assert!(p.weather_ambience_enabled);
    let (_root, core) = setup();
    assert!(!core.snapshot().weather.enabled);
    assert!(!core.weather.started.load(Ordering::Acquire));
}

#[test]
fn waiting_follows_visibility_hourly_limit_and_server_backoff() {
    let (_root, core) = setup();
    let now = crate::core::now();
    let mono = Instant::now();
    assert_eq!(core.weather.next_wait(now, mono), None);
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    assert_eq!(core.weather.next_wait(now, mono), Some(Duration::ZERO));
    let (epoch, _) = core.weather.begin(now, mono).unwrap();
    assert_eq!(core.weather.next_wait(now, mono), None);
    core.weather
        .finish(epoch, Err(provider::Failure::new("test")));
    let at = mono + Duration::from_millis(HOUR - 50);
    assert_eq!(
        core.weather.next_wait(now + HOUR - 50, at),
        Some(Duration::from_millis(50))
    );
    core.weather.state.lock().unwrap().cache.not_before = now + HOUR + 300;
    assert_eq!(
        core.weather.next_wait(now + HOUR - 50, at),
        Some(Duration::from_millis(350))
    );
    core.weather.set_visible(false);
    assert_eq!(core.weather.next_wait(now, mono), None);
}

#[test]
fn no_attempt_yet_still_honors_backoff_and_direct_shutdown() {
    let (_root, core) = setup();
    let now = crate::core::now();
    let mono = Instant::now();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    core.weather.state.lock().unwrap().cache.not_before = now + 60000;
    assert!(core.weather.begin(now, mono).is_none());
    assert_eq!(
        core.weather.next_wait(now, mono),
        Some(Duration::from_secs(60))
    );
    core.shutdown().unwrap();
    assert_eq!(core.weather.next_wait(now + 60000, mono), None);
}

#[test]
fn one_attempt_per_hour_even_after_failure_and_reopen() {
    let (root, core) = setup();
    let now = crate::core::now();
    let mono = Instant::now();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    let (epoch, _) = core.weather.begin(now, mono).unwrap();
    assert!(core.weather.begin(now, mono).is_none());
    core.weather
        .finish(epoch, Err(provider::Failure::new("request")));
    assert!(core
        .weather
        .begin(now + HOUR - 1, mono + Duration::from_millis(HOUR - 1))
        .is_none());
    let reopened = Weather::open(root.path(), true);
    reopened.set_visible(true);
    assert!(reopened.begin(now + 1000, mono).is_none());
    assert!(core
        .weather
        .begin(now + HOUR, mono + Duration::from_millis(HOUR))
        .is_some());
}

#[test]
fn closing_and_disable_invalidate_late_results_and_cannot_resurrect_cache() {
    let (root, core) = setup();
    let now = crate::core::now();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    let (epoch, token) = core.weather.begin(now, Instant::now()).unwrap();
    core.set_weather_ambience_enabled(false).unwrap();
    assert!(token.is_cancelled());
    assert!(!core.weather.finish(epoch, Ok(record(now, [1, 2]))));
    assert!(!root.path().join("weather-cache.json").exists());
    core.set_weather_ambience_enabled(true).unwrap();
    assert!(!core.weather.finish(epoch, Ok(record(now, [1, 2]))));
    let (epoch, token) = core.weather.begin(now, Instant::now()).unwrap();
    core.set_closing(true);
    assert!(token.is_cancelled());
    assert!(core.weather.begin(now + HOUR, Instant::now()).is_none());
    assert!(!core.weather.finish(epoch, Ok(record(now, [1, 2]))));
    core.set_closing(false);
    assert!(core.weather.snapshot(now).enabled);
}

#[test]
fn shared_worker_runs_one_http_round_and_snapshot_reads_cannot_repeat_it() {
    use std::io::{Read, Write};
    let (_root, core) = setup();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = requests.clone();
    let server = std::thread::spawn(move || {
        for location in [true, false] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = [0; 4096];
            stream.read(&mut request).unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let body = if location { json!({"success":true,"latitude":39.9,"longitude":116.4}) } else {
                json!({"current_units":{"time":"unixtime","interval":"seconds","rain":"mm","showers":"mm","snowfall":"cm","wind_speed_10m":"km/h","wind_direction_10m":"°"},
                    "current":{"time":crate::core::now()/1000,"interval":900,"weather_code":71,"is_day":0,"rain":0.,"showers":0.,"snowfall":0.1}})
            }.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    Weather::start_with_provider(&core, Ok(provider::Provider::test_server(&base)));
    Weather::start_with_provider(&core, Ok(provider::Provider::test_server(&base)));
    let deadline = Instant::now() + Duration::from_secs(4);
    while core.snapshot().weather.status != "ready" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(core.snapshot().weather.visual.unwrap().kind, Kind::Snow);
    server.join().unwrap();
    for _ in 0..20 {
        core.weather.set_visible(false);
        core.weather.set_visible(true);
        let _ = core.snapshot();
    }
    core.set_weather_ambience_enabled(false).unwrap();
    core.weather.stop();
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    assert!(core.snapshot().weather.visual.is_none());
}

#[test]
fn disabling_cancels_a_real_inflight_location_before_weather_is_requested() {
    use std::io::{Read, Write};
    let (root, core) = setup();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (arrived, request) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = [0; 4096];
        let _ = stream.read(&mut bytes);
        arrived.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        let body = r#"{"success":true,"latitude":39.9,"longitude":116.4}"#;
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        std::thread::sleep(Duration::from_millis(100));
        listener.set_nonblocking(true).unwrap();
        assert!(
            listener.accept().is_err(),
            "Cancelled detection must not start a weather request"
        );
    });
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    Weather::start_with_provider(&core, Ok(provider::Provider::test_server(&base)));
    request.recv_timeout(Duration::from_secs(3)).unwrap();
    core.set_weather_ambience_enabled(false).unwrap();
    release.send(()).unwrap();
    server.join().unwrap();
    core.weather.stop();
    assert!(core.snapshot().weather.visual.is_none());
    assert!(!root.path().join("weather-cache.json").exists());
}

#[test]
fn location_change_clears_old_weather_before_the_next_request() {
    let (_root, core) = setup();
    let now = crate::core::now();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    let (epoch, _) = core.weather.begin(now, Instant::now()).unwrap();
    core.weather.finish(epoch, Ok(record(now, [1, 2])));
    assert!(core.weather.snapshot(now).visual.is_some());
    assert_eq!(core.weather.located(epoch, [1, 2]), Some(false));
    assert!(core.weather.snapshot(now).visual.is_some());
    assert_eq!(core.weather.located(epoch, [3, 4]), Some(true));
    core.weather
        .finish(epoch, Err(provider::Failure::new("request")));
    assert!(core.weather.snapshot(now).visual.is_none());
}

#[test]
fn expiry_is_bounded_by_source_time_and_does_not_extend_on_failure() {
    let (_root, core) = setup();
    let now = crate::core::now();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    let (epoch, _) = core.weather.begin(now, Instant::now()).unwrap();
    let mut r = record(now, [1, 2]);
    r.data_at -= HOUR;
    core.weather.finish(epoch, Ok(r));
    assert!(core.weather.snapshot(now).visual.is_some());
    core.weather
        .finish(epoch, Err(provider::Failure::new("request")));
    assert_eq!(core.weather.snapshot(now).status, "stale");
    assert!(core.weather.snapshot(now + HOUR).visual.is_none());
}

#[test]
fn hidden_windows_pause_admission_but_an_existing_round_can_finish() {
    let (_root, core) = setup();
    let now = crate::core::now();
    core.set_weather_ambience_enabled(true).unwrap();
    assert!(core.weather.begin(now, Instant::now()).is_none());
    core.weather.set_visible(true);
    let (epoch, token) = core.weather.begin(now, Instant::now()).unwrap();
    core.weather.set_visible(false);
    assert!(!token.is_cancelled());
    assert!(core.weather.finish(epoch, Ok(record(now, [1, 2]))));
    assert!(core.weather.begin(now + HOUR, Instant::now()).is_none());
    core.weather.set_visible(true);
    assert!(core.weather.begin(now + HOUR, Instant::now()).is_some());
}

#[test]
fn rate_limit_persists_and_clock_rollback_drops_old_records() {
    let (root, core) = setup();
    let now = crate::core::now();
    let mono = Instant::now();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    let (epoch, _) = core.weather.begin(now, mono).unwrap();
    core.weather.finish(
        epoch,
        Err(provider::Failure {
            kind: "rateLimited",
            retry_at: now + 3 * HOUR,
        }),
    );
    let reopened = Weather::open(root.path(), true);
    reopened.set_visible(true);
    assert!(reopened.begin(now + HOUR, mono).is_none());
    assert!(reopened.begin(now + 3 * HOUR, mono).is_some());
    assert!(core.weather.begin(now - 600_000, mono).is_some());
}

#[test]
fn corrupt_and_unwritable_cache_cannot_break_preferences_or_global_health() {
    let (root, core) = setup();
    fs::write(root.path().join("weather-cache.json"), b"invalid").unwrap();
    assert!(Weather::open(root.path(), true)
        .snapshot(crate::core::now())
        .visual
        .is_none());
    fs::remove_file(root.path().join("weather-cache.json")).unwrap();
    fs::create_dir(root.path().join("weather-cache.json")).unwrap();
    core.set_weather_ambience_enabled(true).unwrap();
    core.weather.set_visible(true);
    let now = crate::core::now();
    let (epoch, _) = core.weather.begin(now, Instant::now()).unwrap();
    core.weather.finish(epoch, Ok(record(now, [1, 2])));
    assert_eq!(core.weather.snapshot(now).cache_problem, Some("write"));
    core.set_weather_ambience_enabled(false).unwrap();
    let view = core.weather.snapshot(now);
    assert!(!view.enabled);
    assert_eq!(view.cache_problem, Some("cleanup"));
    assert!(core.snapshot().storage_errors.is_empty());
    assert_eq!(core.unread_count(), 0);
}
