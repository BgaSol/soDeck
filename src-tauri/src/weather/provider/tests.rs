use super::*;
use serde_json::{json, Value};
use std::io::{Read, Write};

fn weather(code: u16, now: u64) -> Value {
    json!({"current_units":{"time":"unixtime","interval":"seconds","rain":"mm","showers":"mm","snowfall":"cm","wind_speed_10m":"km/h","wind_direction_10m":"°"},
        "current":{"time":now/1000,"interval":900,"weather_code":code,"is_day":1,"rain":0.,"showers":0.,"snowfall":0.,"wind_speed_10m":12.,"wind_direction_10m":90.}})
}

#[test]
fn conditions_units_and_freshness_are_validated() {
    let now = 1_800_000_000_000;
    for (code, kind) in [
        (0, Kind::Clear),
        (1, Kind::Cloudy),
        (3, Kind::Overcast),
        (48, Kind::Fog),
        (57, Kind::Rain),
        (82, Kind::Rain),
        (77, Kind::Snow),
        (86, Kind::Snow),
        (99, Kind::Storm),
    ] {
        assert_eq!(
            normalize(serde_json::from_value(weather(code, now)).unwrap(), now)
                .unwrap()
                .0
                .kind,
            kind
        );
    }
    for code in [4, 50, 52, 60, 62, 70, 72, 94, 100] {
        assert!(normalize(serde_json::from_value(weather(code, now)).unwrap(), now).is_err());
    }
    for field in ["is_day", "interval", "time"] {
        let mut value = weather(71, now);
        value["current"][field] = json!(if field == "time" { now } else { 9000 });
        assert!(
            serde_json::from_value(value)
                .ok()
                .and_then(|v| normalize(v, now).ok())
                .is_none(),
            "{field}"
        );
    }
    let mut value = weather(71, now);
    value["current_units"]["snowfall"] = json!("mm");
    assert!(normalize(serde_json::from_value(value).unwrap(), now).is_err());
    assert!(normalize(
        serde_json::from_value(weather(71, now - MAX_AGE)).unwrap(),
        now
    )
    .is_err());
    let mut value = weather(71, now);
    value["current"]["rain"] = json!(-1);
    assert!(normalize(serde_json::from_value(value).unwrap(), now).is_err());
}

#[test]
fn precipitation_interval_and_mixed_weather_are_not_guessed_from_temperature() {
    let now = 1_800_000_000_000;
    let mut value = weather(95, now);
    value["current"]["rain"] = json!(3.);
    let a = normalize(serde_json::from_value(value.clone()).unwrap(), now)
        .unwrap()
        .0;
    assert_eq!(a.intensity, 3);
    assert!(a.wind < 0., "Wind from the east moves precipitation west");
    value["current"]["interval"] = json!(3600);
    assert_eq!(
        normalize(serde_json::from_value(value.clone()).unwrap(), now)
            .unwrap()
            .0
            .intensity,
        2
    );
    value["current"]["snowfall"] = json!(0.1);
    value["current"]["wind_speed_10m"] = Value::Null;
    let b = normalize(serde_json::from_value(value).unwrap(), now)
        .unwrap()
        .0;
    assert!(b.mixed);
    assert_eq!(b.wind, 0.);
    assert_eq!(
        normalize(serde_json::from_value(weather(0, now)).unwrap(), now)
            .unwrap()
            .0
            .kind,
        Kind::Clear
    );
}

#[test]
fn location_requires_successful_bounded_coordinates_not_a_city_or_ip() {
    for value in [
        json!({"success":false,"latitude":1.,"longitude":1.}),
        json!({"success":true,"latitude":91.,"longitude":1.}),
    ] {
        assert!(!serde_json::from_value::<Location>(value).unwrap().valid());
    }
    let value: Location =
        serde_json::from_value(json!({"success":true,"latitude":39.92,"longitude":116.42}))
            .unwrap();
    assert!(value.valid());
    assert_eq!(value.key(), [399, 1164]);
}

#[test]
fn rate_limit_dates_and_seconds_are_bounded() {
    let now = 1_800_000_000_000;
    assert_eq!(retry_after("7200", now), Some(now + 7_200_000));
    assert_eq!(retry_after("9999999", now), Some(now + 86_400_000));
    assert_eq!(retry_after("Sun, 06 Nov 1994 08:49:37 GMT", now), Some(now));
    assert_eq!(retry_after("broken", now), None);
}

fn server(
    responses: Vec<(u16, String, Vec<u8>)>,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut paths = Vec::new();
        for (status, headers, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 2048];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            paths.push(String::from_utf8_lossy(&request).into_owned());
            let _ = write!(
                stream,
                "HTTP/1.1 {status} response\r\nConnection: close\r\n{headers}\r\n"
            );
            let _ = stream.write_all(&body);
        }
        paths
    });
    (base, thread)
}

#[tokio::test]
async fn real_http_chain_uses_only_the_two_endpoints() {
    let now = 1_800_000_000_000;
    let (base, thread) = server(vec![
        (
            200,
            String::new(),
            br#"{"success":true,"latitude":39.9,"longitude":116.4}"#.to_vec(),
        ),
        (
            200,
            String::new(),
            serde_json::to_vec(&weather(73, now)).unwrap(),
        ),
    ]);
    let p = Provider::test_server(&base);
    let location = p.locate(now).await.unwrap();
    assert_eq!(p.current(&location, now).await.unwrap().0.kind, Kind::Snow);
    let requests = thread.join().unwrap();
    assert!(requests[0].starts_with("GET /location "));
    assert!(requests[1].starts_with("GET /weather?"));
    assert!(requests[1].contains("timeformat=unixtime"));
    assert!(!requests
        .iter()
        .any(|r| r.to_lowercase().contains("authorization:")));
}

#[tokio::test]
async fn oversized_bodies_status_and_parse_errors_are_local_failures() {
    for (status, headers, body, kind) in [
        (200, "", vec![b' '; MAX_RESPONSE + 1], "size"),
        (200, "", b"not json".to_vec(), "data"),
        (429, "Retry-After: 7200\r\n", vec![], "rateLimited"),
        (
            302,
            "Location: http://127.0.0.1:1/private\r\n",
            vec![],
            "status",
        ),
    ] {
        let (base, thread) = server(vec![(status, headers.into(), body)]);
        let p = Provider::test_server(&base);
        let failure = p.locate(1_800_000_000_000).await.err().unwrap();
        assert_eq!(failure.kind, kind);
        if status == 429 {
            assert_eq!(failure.retry_at, 1_800_007_200_000);
        }
        thread.join().unwrap();
    }
}
