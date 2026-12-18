use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use crate::config::DownloadSourceMode;

use super::mirror::{ResourceClass, Route};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Health {
    successes: u32,
    failures: u32,
    #[serde(skip)]
    cooldown_until: Option<Instant>,
    throughput: Option<f64>,
    #[serde(default)]
    connect_avg_ms: Option<u64>,
}

type HealthKey = (ResourceClass, String, String);

static HEALTH: LazyLock<Mutex<HashMap<HealthKey, Health>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static HEALTH_DB: std::sync::OnceLock<crate::db::Db> = std::sync::OnceLock::new();
static SAVE_TX: std::sync::OnceLock<std::sync::mpsc::Sender<()>> = std::sync::OnceLock::new();
static SAVE_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const SAVE_EVERY: u32 = 20;

pub fn init(db: &crate::db::Db) {
    let _ = HEALTH_DB.set(db.clone());
}

const EWMA_ALPHA: f64 = 0.25;
const MAX_COOLDOWN: Duration = Duration::from_secs(300);
const SLOW_THRESHOLD: f64 = 50.0 * 1024.0;
const SLOW_COOLDOWN: Duration = Duration::from_secs(30);
const CONNECT_EWMA_ALPHA: f64 = 0.25;
const FIRST_BYTE_FLOOR: u64 = 15_000;
const FIRST_BYTE_CAP: u64 = 30_000;
const TOTAL_FLOOR: u64 = 45_000;
const TOTAL_CAP: u64 = 120_000;
const COLD_START_SAMPLES: u32 = 2;
const PROBE_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
struct ProbeState {
    last_probed: Option<Instant>,
    in_flight: bool,
}

static PROBES: LazyLock<Mutex<HashMap<HealthKey, ProbeState>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub struct ProbeGuard {
    key: HealthKey,
}

impl Drop for ProbeGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = PROBES.lock() {
            if let Some(state) = map.get_mut(&self.key) {
                state.in_flight = false;
            }
        }
    }
}

pub fn try_claim_probe(route: &Route, class: ResourceClass) -> Option<ProbeGuard> {
    let needs = {
        let map = HEALTH.lock().unwrap();
        let host = super::mirror::host_of(&route.url);
        let health = map.get(&key(route, class)).or_else(|| {
            map.iter()
                .find_map(|(k, entry)| (k.0 == class && k.2 == host).then_some(entry))
        });
        match health {
            None => true,
            // 冷启动或已劣化才探测
            Some(health) => {
                health.successes < COLD_START_SAMPLES
                    || health.cooldown_until.is_some_and(|until| until > Instant::now())
                    || health.failures >= 2
                    || health
                        .throughput
                        .is_some_and(|rate| rate < SLOW_THRESHOLD)
            }
        }
    };
    if !needs {
        return None;
    }
    let mut map = PROBES.lock().unwrap();
    let state = map.entry(key(route, class)).or_default();
    if state.in_flight {
        return None;
    }
    if state
        .last_probed
        .is_some_and(|probed| probed.elapsed() < PROBE_COOLDOWN)
    {
        return None;
    }
    state.in_flight = true;
    state.last_probed = Some(Instant::now());
    Some(ProbeGuard {
        key: key(route, class),
    })
}

fn maybe_save() {
    if SAVE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % SAVE_EVERY != 0 {
        return;
    }
    request_save();
}

fn request_save() {
    let Some(db) = HEALTH_DB.get() else {
        return;
    };
    let sender = SAVE_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let db = db.clone();
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                save(&db);
            }
        });
        tx
    });
    let _ = sender.send(());
}

pub fn load(db: &crate::db::Db) {
    let Ok(Some(body)) = db.route_health_get() else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<Vec<(String, Health)>>(&body) else {
        return;
    };
    let mut map = HEALTH.lock().unwrap();
    for (key_text, health) in saved {
        let mut parts = key_text.splitn(3, '|');
        let (Some(class_text), Some(source), Some(host)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let class = match class_text {
            "metadata" => ResourceClass::Metadata,
            "asset" => ResourceClass::MinecraftAsset,
            "library" => ResourceClass::MinecraftLibrary,
            "loader" => ResourceClass::Loader,
            "modrinth" => ResourceClass::Modrinth,
            "curseforge" => ResourceClass::CurseForge,
            _ => ResourceClass::Other,
        };
        map.insert((class, source.to_string(), host.to_string()), health);
    }
}

pub fn flush() {
    request_save();
}

pub fn save(db: &crate::db::Db) {
    let entries: Vec<(String, Health)> = {
        let map = HEALTH.lock().unwrap();
        map.iter()
            .map(|((class, source, host), health)| {
                (
                    format!("{}|{}|{}", class.as_str(), source, host),
                    health.clone(),
                )
            })
            .collect()
    };
    if let Ok(body) = serde_json::to_string(&entries) {
        let _ = db.route_health_put(&body);
    }
}

fn key(route: &Route, class: ResourceClass) -> HealthKey {
    let host = super::mirror::host_of(&route.url);
    (class, route.source.as_str().to_string(), host)
}

pub fn record_success(route: &Route, class: ResourceClass, bytes: u64, elapsed: Duration) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map.entry(key(route, class)).or_default();
    entry.successes = entry.successes.saturating_add(1);
    entry.failures = 0;
    entry.cooldown_until = None;
    if !elapsed.is_zero() && bytes > 0 {
        let rate = bytes as f64 / elapsed.as_secs_f64();
        entry.throughput = Some(match entry.throughput {
            Some(current) => current * (1.0 - EWMA_ALPHA) + rate * EWMA_ALPHA,
            None => rate,
        });
    }
    if entry.successes >= 3
        && entry
            .throughput
            .is_some_and(|rate| rate < SLOW_THRESHOLD)
    {
        entry.cooldown_until = Some(Instant::now() + SLOW_COOLDOWN);
    }
    drop(map);
    record_host_success(&super::mirror::host_of(&route.url));
    maybe_save();
}

pub fn set_throughput(class: ResourceClass, source: &str, host: &str, rate: f64) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map
        .entry((class, source.to_string(), host.to_string()))
        .or_default();
    entry.throughput = Some(match entry.throughput {
        Some(current) => current * (1.0 - EWMA_ALPHA) + rate * EWMA_ALPHA,
        None => rate,
    });
}

pub fn record_connect_ms(route: &Route, class: ResourceClass, ms: u64) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map.entry(key(route, class)).or_default();
    entry.connect_avg_ms = Some(match entry.connect_avg_ms {
        Some(current) => (current as f64 * (1.0 - CONNECT_EWMA_ALPHA) + ms as f64 * CONNECT_EWMA_ALPHA) as u64,
        None => ms,
    });
}

pub fn source_timeouts(route: &Route, class: ResourceClass) -> (Duration, Duration) {
    let map = HEALTH.lock().unwrap();
    let lookup = map.get(&key(route, class)).or_else(|| {
        map.iter()
            .find_map(|(key, health)| {
            (key.0 == class && key.2 == super::mirror::host_of(&route.url)).then_some(health)
        })
    });
    let (avg_ms, failures) = match lookup {
        Some(health) => (health.connect_avg_ms, health.failures),
        None => (None, 0),
    };
    let stretch = 1 + failures.min(4) as u64;
    let first = avg_ms
        .map(|avg| (((avg as f64 * 2.0).max(FIRST_BYTE_FLOOR as f64)) * stretch as f64).min(FIRST_BYTE_CAP as f64) as u64)
        .unwrap_or(FIRST_BYTE_FLOOR);
    let total = avg_ms
        .map(|avg| (((avg as f64 * 3.0).max(TOTAL_FLOOR as f64)) * stretch as f64).min(TOTAL_CAP as f64) as u64)
        .unwrap_or(TOTAL_FLOOR);
    (
        Duration::from_millis(first),
        Duration::from_millis(total),
    )
}

pub fn record_failure(route: &Route, class: ResourceClass, retry_after: Option<Duration>) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map.entry(key(route, class)).or_default();
    entry.failures = entry.failures.saturating_add(1);
    if let Some(cooldown) = retry_after {
        entry.cooldown_until = Some(Instant::now() + cooldown.min(MAX_COOLDOWN));
    } else if entry.failures >= 3 {
        let base = (entry.failures as u64 * 10).min(MAX_COOLDOWN.as_secs());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.subsec_nanos())
            .unwrap_or(0);
        let jitter = 0.8 + (nanos % 401) as f64 / 1000.0;
        let wait = Duration::from_millis((base as f64 * jitter) as u64);
        entry.cooldown_until = Some(Instant::now() + wait);
    }
    maybe_save();
}

/// 4xx 表示这个资源有问题，不代表整条路由不可用
pub fn is_client_fault(status: reqwest::StatusCode) -> bool {
    status.is_client_error()
        && status != reqwest::StatusCode::REQUEST_TIMEOUT
        && status != reqwest::StatusCode::TOO_MANY_REQUESTS
        && status != reqwest::StatusCode::TOO_EARLY
}

pub fn record_status_failure(
    route: &Route,
    class: ResourceClass,
    status: reqwest::StatusCode,
    retry_after: Option<Duration>,
) {
    if is_client_fault(status) {
        return;
    }
    let throttled = status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::SERVICE_UNAVAILABLE;
    if throttled && route.source == super::mirror::RouteSource::Bmclapi {
        return;
    }
    record_failure(route, class, retry_after);
}

pub fn reset_class(class: ResourceClass) {
    let mut map = HEALTH.lock().unwrap();
    map.retain(|key, _| key.0 != class);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailCause {
    Stall,
    RateLimited,
    Server,
    Other,
}

#[derive(Default)]
struct Breaker {
    failures: u32,
    cooldown_until: Option<Instant>,
}

static BREAKERS: LazyLock<Mutex<HashMap<(HealthKey, FailCause), Breaker>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn breaker_open(route: &Route, class: ResourceClass) -> bool {
    let now = Instant::now();
    let key = key(route, class);
    let map = BREAKERS.lock().unwrap();
    map.iter().any(|((entry, _), breaker)| {
        *entry == key && breaker.cooldown_until.is_some_and(|until| until > now)
    })
}

/// 熔断冷却剩余时间；没有冷却返回 None
pub fn open_remaining(route: &Route, class: ResourceClass) -> Option<Duration> {
    let now = Instant::now();
    let key = key(route, class);
    let mut remaining: Option<Duration> = None;
    {
        let map = BREAKERS.lock().unwrap();
        for ((entry, _), breaker) in map.iter() {
            if *entry != key {
                continue;
            }
            if let Some(until) = breaker.cooldown_until {
                if until > now {
                    let left = until.saturating_duration_since(now);
                    remaining = Some(remaining.map_or(left, |current| current.min(left)));
                }
            }
        }
    }
    {
        let map = HEALTH.lock().unwrap();
        if let Some(entry) = map.get(&key) {
            if let Some(until) = entry.cooldown_until {
                if until > now {
                    let left = until.saturating_duration_since(now);
                    remaining = Some(remaining.map_or(left, |current| current.min(left)));
                }
            }
        }
    }
    remaining
}

pub fn record_breaker_failure(
    route: &Route,
    class: ResourceClass,
    cause: FailCause,
    retry_after: Option<Duration>,
) {
    let mut map = BREAKERS.lock().unwrap();
    let entry = map.entry((key(route, class), cause)).or_default();
    entry.failures = entry.failures.saturating_add(1);
    if let Some(after) = retry_after {
        entry.cooldown_until = Some(Instant::now() + after.min(MAX_COOLDOWN));
        return;
    }
    if entry.failures < 3 {
        return;
    }
    let step = (entry.failures - 3).min(6);
    let base = 1000u64.saturating_mul(1u64 << step).min(60_000);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.subsec_nanos())
        .unwrap_or(0);
    let jitter = 0.8 + (nanos % 401) as f64 / 1000.0;
    let wait = Duration::from_millis((base as f64 * jitter) as u64);
    entry.cooldown_until = Some(Instant::now() + wait.min(MAX_COOLDOWN));
}

pub fn record_breaker_success(route: &Route, class: ResourceClass) {
    let mut map = BREAKERS.lock().unwrap();
    let key = key(route, class);
    map.retain(|(entry, _), _| *entry != key);
}

/// 冷源先验吞吐，避免无样本的路由排到最后
const COLD_PRIOR_BPS: f64 = 96.0 * 1024.0;

const HOST_FAILURE_LIMIT: u32 = 5;
const HOST_FAILURE_WINDOW: Duration = Duration::from_secs(60);
const HOST_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
struct HostBreaker {
    failures: u32,
    window_start: Option<Instant>,
    cooldown_until: Option<Instant>,
}

static HOST_BREAKERS: LazyLock<Mutex<HashMap<String, HostBreaker>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 记录主机级失败
pub fn record_host_failure(host: &str) {
    if host.is_empty() {
        return;
    }
    let now = Instant::now();
    let mut map = HOST_BREAKERS.lock().unwrap();
    let entry = map.entry(host.to_string()).or_default();
    if entry
        .window_start
        .is_none_or(|start| now.saturating_duration_since(start) > HOST_FAILURE_WINDOW)
    {
        entry.failures = 0;
        entry.window_start = Some(now);
    }
    if entry.cooldown_until.is_some_and(|until| until > now) {
        return;
    }
    entry.failures = entry.failures.saturating_add(1);
    if entry.failures >= HOST_FAILURE_LIMIT {
        entry.failures = 0;
        entry.window_start = Some(now);
        entry.cooldown_until = Some(now + HOST_COOLDOWN);
    }
}

/// 主机是否冷却中
pub fn host_cooling(host: &str) -> bool {
    let now = Instant::now();
    let map = HOST_BREAKERS.lock().unwrap();
    map.get(host)
        .is_some_and(|entry| entry.cooldown_until.is_some_and(|until| until > now))
}

/// 主机成功后清零失败计数
pub fn record_host_success(host: &str) {
    let now = Instant::now();
    let mut map = HOST_BREAKERS.lock().unwrap();
    if let Some(entry) = map.get_mut(host) {
        if !entry.cooldown_until.is_some_and(|until| until > now) {
            entry.failures = 0;
            entry.cooldown_until = None;
        }
    }
}

fn route_score(health: Option<&Health>) -> f64 {
    let Some(health) = health else {
        return COLD_PRIOR_BPS;
    };
    let rate = health.throughput.unwrap_or(COLD_PRIOR_BPS);
    let total = health.successes.saturating_add(health.failures);
    let reliability = if total == 0 {
        1.0
    } else {
        (health.successes as f64 + 1.0) / (total as f64 + 1.0)
    };
    rate * reliability
}

pub fn sort_routes(routes: &mut [Route], class: ResourceClass, mode: DownloadSourceMode) {
    if routes.len() < 2 {
        return;
    }
    let now = Instant::now();
    let mut scored: Vec<(Route, bool, u8, f64, u32)> = {
        let map = HEALTH.lock().unwrap();
        routes
            .iter()
            .map(|route| {
                let host = super::mirror::host_of(&route.url);
                let health = map.get(&key(route, class)).or_else(|| {
                    map.iter()
                        .find_map(|(k, entry)| (k.0 == class && k.2 == host).then_some(entry))
                });
                let cooled = health
                    .and_then(|entry| entry.cooldown_until)
                    .is_some_and(|until| until > now)
                    || host_cooling(&host);
                let failures = health.map(|entry| entry.failures).unwrap_or(0);
                let mode_rank = match mode {
                    DownloadSourceMode::MirrorPreferred => u8::from(!route.source.is_mirror()),
                    DownloadSourceMode::OfficialPreferred | DownloadSourceMode::OfficialOnly => {
                        u8::from(route.source.is_mirror())
                    }
                    DownloadSourceMode::Auto => 0,
                };
                (
                    route.clone(),
                    cooled,
                    mode_rank,
                    route_score(health),
                    failures,
                )
            })
            .collect()
    };
    scored.sort_by(|left, right| {
        left.1
            .cmp(&right.1)
            .then_with(|| left.2.cmp(&right.2))
            .then_with(|| {
                right
                    .3
                    .partial_cmp(&left.3)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.4.cmp(&right.4))
            .then_with(|| right.0.source.is_mirror().cmp(&left.0.source.is_mirror()))
    });
    // MCIM 文件始终排最后
    scored.sort_by_key(|entry| entry.0.source == super::mirror::RouteSource::Mcim);
    for (slot, entry) in routes.iter_mut().zip(scored) {
        *slot = entry.0;
    }
}
