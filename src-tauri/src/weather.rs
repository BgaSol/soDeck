//! App-owned weather. Windows consume projections; they never start detection.
mod provider;
#[cfg(test)]
mod tests;

use crate::{storage, AppCore};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

const HOUR: u64 = 3_600_000;
const MAX_AGE: u64 = 2 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Clear,
    Cloudy,
    Overcast,
    Fog,
    Rain,
    Snow,
    Storm,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visual {
    pub kind: Kind,
    pub intensity: u8,
    pub is_day: bool,
    pub wind: f32,
    pub mixed: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub revision: u64,
    pub enabled: bool,
    pub status: &'static str,
    pub visual: Option<Visual>,
    pub expires_at: Option<u64>,
    pub cache_problem: Option<&'static str>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    location: [i16; 2],
    visual: Visual,
    data_at: u64,
    fetched_at: u64,
}
impl Record {
    fn expiry(&self) -> u64 {
        self.data_at.min(self.fetched_at).saturating_add(MAX_AGE)
    }
    fn valid(&self, now: u64) -> bool {
        self.expiry() > now
            && self.fetched_at <= now
            && self.data_at <= now.saturating_add(300_000)
            && (1..=3).contains(&self.visual.intensity)
            && self.visual.wind.is_finite()
            && self.visual.wind.abs() <= 1.
            && (-900..=900).contains(&self.location[0])
            && (-1800..=1800).contains(&self.location[1])
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Cache {
    last_attempt_at: u64,
    not_before: u64,
    record: Option<Record>,
}
struct State {
    enabled: bool,
    visible: bool,
    closing: bool,
    revision: u64,
    epoch: u64,
    fetching: bool,
    failed: bool,
    last_clock: u64,
    last_mono: Option<Instant>,
    cache: Cache,
    problem: Option<&'static str>,
    cancel: CancellationToken,
}
pub struct Weather {
    // Orders preference changes and cache commits without holding a lock across HTTP.
    commit: Mutex<()>,
    state: Mutex<State>,
    path: PathBuf,
    wake: Arc<Notify>,
    stop: CancellationToken,
    started: AtomicBool,
}
impl Weather {
    pub(crate) fn open(root: &std::path::Path, enabled: bool) -> Self {
        let path = root.join("weather-cache.json");
        let now = crate::core::now();
        let mut problem = None;
        let cache = if enabled {
            fs::File::open(&path)
                .ok()
                .and_then(|file| {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    file.take((provider::MAX_RESPONSE + 1) as u64)
                        .read_to_end(&mut bytes)
                        .ok()?;
                    (bytes.len() <= provider::MAX_RESPONSE)
                        .then(|| serde_json::from_slice::<Cache>(&bytes).ok())
                        .flatten()
                })
                .filter(|c| {
                    c.last_attempt_at <= now && c.not_before <= now.saturating_add(86_400_000)
                })
                .map(|mut c| {
                    c.record = c.record.filter(|r| r.valid(now));
                    c
                })
                .unwrap_or_default()
        } else {
            if fs::remove_file(&path).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) {
                problem = Some("cleanup");
            }
            Cache::default()
        };
        Self {
            commit: Mutex::new(()),
            state: Mutex::new(State {
                enabled,
                visible: false,
                closing: false,
                revision: 1,
                epoch: 0,
                fetching: false,
                failed: false,
                last_clock: now,
                last_mono: None,
                cache,
                problem,
                cancel: CancellationToken::new(),
            }),
            path,
            wake: Arc::new(Notify::new()),
            stop: CancellationToken::new(),
            started: AtomicBool::new(false),
        }
    }
    pub fn snapshot(&self, now: u64) -> Snapshot {
        let s = self.state.lock().unwrap();
        let record = s
            .enabled
            .then_some(s.cache.record.as_ref())
            .flatten()
            .filter(|r| r.valid(now));
        Snapshot {
            revision: s.revision,
            enabled: s.enabled,
            status: if !s.enabled {
                "disabled"
            } else if s.fetching {
                "fetching"
            } else if record.is_some() {
                if s.failed {
                    "stale"
                } else {
                    "ready"
                }
            } else {
                "unavailable"
            },
            visual: record.map(|r| r.visual.clone()),
            expires_at: record.map(Record::expiry),
            cache_problem: s.problem,
        }
    }
    fn persist(&self) {
        let cache = self.state.lock().unwrap().cache.clone();
        let problem = storage::write_json(&self.path, &cache)
            .err()
            .map(|_| "write");
        self.state.lock().unwrap().problem = problem;
    }
    pub fn set_enabled(&self, core: &AppCore, enabled: bool) -> Result<(), String> {
        let _commit = self.commit.lock().unwrap();
        core.store
            .lock()
            .unwrap()
            .set_weather_ambience_enabled(enabled)?;
        let mut s = self.state.lock().unwrap();
        if s.enabled != enabled {
            s.cancel.cancel();
            s.cancel = CancellationToken::new();
            s.epoch += 1;
            s.revision += 1;
            s.enabled = enabled;
            s.fetching = false;
            s.failed = false;
            s.cache = Cache::default();
            s.last_mono = None;
            drop(s);
            let problem = fs::remove_file(&self.path)
                .err()
                .filter(|e| e.kind() != std::io::ErrorKind::NotFound)
                .map(|_| if enabled { "write" } else { "cleanup" });
            self.state.lock().unwrap().problem = problem;
        } else {
            drop(s);
        }
        self.wake.notify_one();
        Ok(())
    }
    pub fn set_visible(&self, visible: bool) {
        let mut s = self.state.lock().unwrap();
        if s.visible != visible {
            s.visible = visible;
            self.wake.notify_one();
        }
    }
    pub fn closing_changed(&self, closing: bool) {
        let _commit = self.commit.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        s.closing = closing;
        if closing {
            s.cancel.cancel();
            s.cancel = CancellationToken::new();
            s.epoch += 1;
            s.fetching = false;
            s.revision += 1;
        }
        self.wake.notify_one();
    }
    pub fn stop(&self) {
        self.stop.cancel();
        self.closing_changed(true);
    }
    pub(crate) fn resume(&self) {
        self.wake.notify_one();
    }
    fn next_wait(&self, now: u64, mono: Instant) -> Option<Duration> {
        let s = self.state.lock().unwrap();
        if !s.enabled || !s.visible || s.closing || s.fetching {
            return None;
        }
        let wall = s
            .cache
            .last_attempt_at
            .saturating_add(HOUR)
            .saturating_sub(now);
        let until = s.last_mono.map_or(wall, |last| {
            wall.min(HOUR.saturating_sub(mono.saturating_duration_since(last).as_millis() as u64))
        });
        let due = if now.saturating_add(300_000) < s.last_clock {
            0
        } else {
            let wait = if s.cache.last_attempt_at == 0 {
                0
            } else {
                until
            };
            wait.max(s.cache.not_before.saturating_sub(now))
        };
        // Some desktop backends do not report a wall clock adjustment or wake.
        Some(Duration::from_millis(due.min(15 * 60 * 1000)))
    }
    fn begin(&self, now: u64, mono: Instant) -> Option<(u64, CancellationToken)> {
        let _commit = self.commit.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        if !s.enabled || !s.visible || s.closing || s.fetching || self.stop.is_cancelled() {
            return None;
        }
        if now.saturating_add(300_000) < s.last_clock {
            s.cache = Cache::default();
            s.last_mono = None;
            s.revision += 1;
        }
        s.last_clock = now;
        let due = s.cache.last_attempt_at == 0
            || now >= s.cache.last_attempt_at.saturating_add(HOUR)
            || s.last_mono
                .is_some_and(|last| mono.duration_since(last).as_millis() >= HOUR as u128);
        if !due || now < s.cache.not_before {
            return None;
        }
        s.cache.last_attempt_at = now;
        s.last_mono = Some(mono);
        s.fetching = true;
        s.revision += 1;
        let result = (s.epoch, s.cancel.clone());
        drop(s);
        self.persist();
        Some(result)
    }
    fn located(&self, epoch: u64, location: [i16; 2]) -> Option<bool> {
        let _commit = self.commit.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        if s.epoch != epoch || !s.enabled || s.closing {
            return None;
        }
        if s.cache
            .record
            .as_ref()
            .is_some_and(|r| r.location != location)
        {
            s.cache.record = None;
            s.revision += 1;
            drop(s);
            self.persist();
            return Some(true);
        }
        Some(false)
    }
    fn finish(&self, epoch: u64, result: Result<Record, provider::Failure>) -> bool {
        let _commit = self.commit.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        if s.epoch != epoch || !s.enabled {
            return false;
        }
        s.fetching = false;
        s.revision += 1;
        match result {
            Ok(record) => {
                s.cache.record = Some(record);
                s.failed = false;
                s.cache.not_before = 0;
            }
            Err(failure) => {
                s.failed = true;
                s.cache.not_before = s.cache.not_before.max(failure.retry_at);
            }
        }
        drop(s);
        self.persist();
        true
    }
    pub fn start(core: &Arc<AppCore>) {
        Self::start_with_provider(core, provider::Provider::new());
    }
    fn start_with_provider(
        core: &Arc<AppCore>,
        provider: Result<provider::Provider, provider::Failure>,
    ) {
        if core.weather.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let source = Arc::downgrade(core);
        let wake = core.weather.wake.clone();
        let stop = core.weather.stop.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let Some(core) = source.upgrade() else {
                    break;
                };
                let eligible = {
                    let s = core.weather.state.lock().unwrap();
                    s.enabled && s.visible && !core.is_closing()
                };
                if eligible {
                    if let Some((epoch, cancel)) =
                        core.weather.begin(crate::core::now(), Instant::now())
                    {
                        core.event("core-changed", serde_json::Value::Null);
                        let request = async {
                            let p = provider
                                .as_ref()
                                .map_err(|_| provider::Failure::new("client"))?;
                            let location = p.locate(crate::core::now()).await?;
                            match core.weather.located(epoch, location.key()) {
                                Some(true) => core.event("core-changed", serde_json::Value::Null),
                                Some(false) => (),
                                None => return Err(provider::Failure::new("cancelled")),
                            }
                            let (visual, data_at) =
                                p.current(&location, crate::core::now()).await?;
                            Ok(Record {
                                location: location.key(),
                                visual,
                                data_at,
                                fetched_at: crate::core::now(),
                            })
                        };
                        let result = tokio::select! {
                            biased;
                            _ = stop.cancelled() => break,
                            _ = cancel.cancelled() => None,
                            value = tokio::time::timeout(Duration::from_secs(20), request) => Some(value.unwrap_or_else(|_| Err(provider::Failure::new("timeout")))),
                        };
                        if let Some(result) = result {
                            if let Err(error) = &result {
                                core.log(
                                    None,
                                    "debug",
                                    "天气检测未完成",
                                    Some(serde_json::json!({"stage":error.kind})),
                                );
                            }
                            if core.weather.finish(epoch, result) {
                                core.event("core-changed", serde_json::Value::Null);
                            }
                        }
                    }
                }
                let wait = core.weather.next_wait(crate::core::now(), Instant::now());
                drop(core);
                if let Some(wait) = wait {
                    tokio::select! {_=stop.cancelled()=>break,_=wake.notified()=>{},_=tokio::time::sleep(wait)=>{}}
                } else {
                    tokio::select! {_=stop.cancelled()=>break,_=wake.notified()=>{}}
                }
            }
        });
    }
    pub(crate) fn verification_sample(&self, kind: Kind, intensity: u8, is_day: bool) {
        let _commit = self.commit.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        let now = crate::core::now();
        s.cache.record = Some(Record {
            location: [0, 0],
            data_at: now,
            fetched_at: now,
            visual: Visual {
                kind,
                intensity: intensity.clamp(1, 3),
                is_day,
                wind: 0.2,
                mixed: false,
            },
        });
        s.revision += 1;
        s.failed = false;
    }
    pub(crate) fn has_visible_window(&self) -> bool {
        self.state.lock().unwrap().visible
    }
}

#[cfg(feature = "test-fixtures")]
impl AppCore {
    pub fn fixture_weather(&self, kind: Kind, intensity: u8, is_day: bool) {
        self.weather.verification_sample(kind, intensity, is_day);
        self.application_changed();
    }
}
