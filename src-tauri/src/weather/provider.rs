use super::{Kind, Visual, MAX_AGE};
use reqwest::{Client, Url};
use serde::Deserialize;
use std::time::Duration;

pub(super) const MAX_RESPONSE: usize = 64 * 1024;

#[derive(Debug)]
pub(super) struct Failure {
    pub kind: &'static str,
    pub retry_at: u64,
}
impl Failure {
    pub fn new(kind: &'static str) -> Self {
        Self { kind, retry_at: 0 }
    }
}

#[derive(Deserialize)]
pub(super) struct Location {
    success: bool,
    pub latitude: f64,
    pub longitude: f64,
}
impl Location {
    pub fn key(&self) -> [i16; 2] {
        [
            (self.latitude * 10.).round() as i16,
            (self.longitude * 10.).round() as i16,
        ]
    }
    fn valid(&self) -> bool {
        self.success
            && self.latitude.is_finite()
            && self.longitude.is_finite()
            && (-90. ..=90.).contains(&self.latitude)
            && (-180. ..=180.).contains(&self.longitude)
    }
}

#[derive(Deserialize)]
struct Weather {
    current: Current,
    current_units: Units,
}
#[derive(Deserialize)]
struct Units {
    time: String,
    interval: String,
    rain: String,
    showers: String,
    snowfall: String,
    wind_speed_10m: String,
    wind_direction_10m: String,
}
#[derive(Deserialize)]
struct Current {
    time: u64,
    interval: u32,
    weather_code: u16,
    is_day: u8,
    rain: f64,
    showers: f64,
    snowfall: f64,
    wind_speed_10m: Option<f64>,
    wind_direction_10m: Option<f64>,
}

pub(super) struct Provider {
    client: Client,
    location: Url,
    weather: Url,
}
impl Provider {
    pub fn new() -> Result<Self, Failure> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .https_only(true)
            .user_agent("SoDeck-weather")
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(9))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| Failure::new("client"))?;
        Ok(Self {
            client,
            location: Url::parse("https://ipwho.is/").unwrap(),
            weather: Url::parse("https://api.open-meteo.com/v1/forecast").unwrap(),
        })
    }
    async fn get<T: serde::de::DeserializeOwned>(&self, url: Url, now: u64) -> Result<T, Failure> {
        // Never return reqwest's error text: it can include the coordinate-bearing URL.
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|_| Failure::new("request"))?;
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let delay = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| retry_after(v, now))
                .unwrap_or(0);
            return Err(Failure {
                kind: "rateLimited",
                retry_at: delay,
            });
        }
        if !response.status().is_success() {
            return Err(Failure::new("status"));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE as u64)
        {
            return Err(Failure::new("size"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::new("body"))? {
            if bytes.len() + chunk.len() > MAX_RESPONSE {
                return Err(Failure::new("size"));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| Failure::new("data"))
    }
    pub async fn locate(&self, now: u64) -> Result<Location, Failure> {
        let value: Location = self.get(self.location.clone(), now).await?;
        if !value.valid() {
            return Err(Failure::new("location"));
        }
        Ok(value)
    }
    pub async fn current(&self, location: &Location, now: u64) -> Result<(Visual, u64), Failure> {
        let mut url = self.weather.clone();
        url.query_pairs_mut()
            .append_pair("latitude", &location.latitude.to_string())
            .append_pair("longitude", &location.longitude.to_string())
            .append_pair(
                "current",
                "weather_code,is_day,rain,showers,snowfall,wind_speed_10m,wind_direction_10m",
            )
            .append_pair("timeformat", "unixtime")
            .append_pair("wind_speed_unit", "kmh");
        normalize(self.get(url, now).await?, now)
    }
    #[cfg(test)]
    pub fn test_server(base: &str) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self {
            client: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(1))
                .build()
                .unwrap(),
            location: Url::parse(&format!("{base}/location")).unwrap(),
            weather: Url::parse(&format!("{base}/weather")).unwrap(),
        }
    }
}

fn normalize(input: Weather, now: u64) -> Result<(Visual, u64), Failure> {
    let c = input.current;
    let u = input.current_units;
    let time = c
        .time
        .checked_mul(1000)
        .ok_or_else(|| Failure::new("time"))?;
    if u.time != "unixtime"
        || u.interval != "seconds"
        || u.rain != "mm"
        || u.showers != "mm"
        || u.snowfall != "cm"
        || u.wind_speed_10m != "km/h"
        || u.wind_direction_10m != "°"
        || c.is_day > 1
        || c.interval == 0
        || c.interval > 3600
        || time > now.saturating_add(300_000)
        || time.saturating_add(MAX_AGE) <= now
        || [c.rain, c.showers, c.snowfall]
            .iter()
            .any(|v| !v.is_finite() || *v < 0. || *v > 1000.)
    {
        return Err(Failure::new("data"));
    }
    let (kind, mut intensity) = match c.weather_code {
        0 => (Kind::Clear, 1),
        1 | 2 => (Kind::Cloudy, 1),
        3 => (Kind::Overcast, 1),
        45 | 48 => (Kind::Fog, 1),
        51 | 56 | 61 | 66 | 80 => (Kind::Rain, 1),
        53 | 63 | 81 => (Kind::Rain, 2),
        55 | 57 | 65 | 67 | 82 => (Kind::Rain, 3),
        71 | 77 | 85 => (Kind::Snow, 1),
        73 => (Kind::Snow, 2),
        75 | 86 => (Kind::Snow, 3),
        95 => (Kind::Storm, 2),
        96 | 99 => (Kind::Storm, 3),
        _ => return Err(Failure::new("condition")),
    };
    if kind == Kind::Storm {
        let rate = (c.rain + c.showers) * 3600. / c.interval as f64;
        intensity = if rate < 2.5 {
            1
        } else if rate < 10. {
            2
        } else {
            3
        };
    }
    let wind = match (c.wind_speed_10m, c.wind_direction_10m) {
        (Some(speed), Some(direction))
            if speed.is_finite()
                && direction.is_finite()
                && (0. ..=500.).contains(&speed)
                && (0. ..=360.).contains(&direction) =>
        {
            // Meteorological direction describes where wind comes from.
            (-direction.to_radians().sin() * (speed / 50.).min(1.)) as f32
        }
        _ => 0.,
    };
    Ok((
        Visual {
            kind,
            intensity,
            is_day: c.is_day == 1,
            wind,
            mixed: matches!(kind, Kind::Rain | Kind::Snow | Kind::Storm)
                && c.snowfall > 0.
                && c.rain + c.showers > 0.,
        },
        time,
    ))
}

// Retry-After accepts seconds or IMF-fixdate; no dependency is needed for this fixed wire format.
fn retry_after(value: &str, now: u64) -> Option<u64> {
    if let Ok(seconds) = value.trim().parse::<u64>() {
        return Some(now.saturating_add(seconds.min(86_400).saturating_mul(1000)));
    }
    let parts: Vec<_> = value.split_whitespace().collect();
    if parts.len() != 6 || parts[5] != "GMT" {
        return None;
    }
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == parts[2])?
        + 1;
    let year = parts[3].parse::<i32>().ok()?;
    let day = parts[1].parse::<u8>().ok()?;
    let hms: Vec<_> = parts[4]
        .split(':')
        .map(str::parse::<u8>)
        .collect::<Result<_, _>>()
        .ok()?;
    if hms.len() != 3 {
        return None;
    }
    let date =
        time::Date::from_calendar_date(year, time::Month::try_from(month as u8).ok()?, day).ok()?;
    let timestamp = date
        .with_hms(hms[0], hms[1], hms[2])
        .ok()?
        .assume_utc()
        .unix_timestamp();
    Some(
        (u64::try_from(timestamp).ok()?.saturating_mul(1000))
            .clamp(now, now.saturating_add(86_400_000)),
    )
}

#[cfg(test)]
mod tests;
