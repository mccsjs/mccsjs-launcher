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
    meta_throughput: Option<f64>,
    #[serde(default)]
    connect_avg_ms: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StoredHealth {
    v: u32,
    entries: Vec<(String, Health)>,
}

const HEALTH_SCHEMA: u32 = 2;
static LEGACY_DISCARDED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

type HealthKey = (ResourceClass, String, String);

static HEALTH: LazyLock<Mutex<HashMap<HealthKey, Health>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static HEALTH_DB: std::sync::OnceLock<crate::db::Db> = std::sync::OnceLock::new();
static SAVE_TX: std::sync::OnceLock<std::sync::mpsc::Sender<()>> = std::sync::OnceLock::new();
static SAVE_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const SAVE_EVERY: u32 = 20;

pub fn init(db: &crate::db::Db) {
    let _ = HEALTH_DB.set(db.clone());
    if LEGACY_DISCARDED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        save(db);
    }
}

const EWMA_ALPHA: f64 = 0.25;
const MAX_COOLDOWN: Duration = Duration::from_secs(300);
const SLOW_THRESHOLD: f64 = 50.0 * 1024.0;
const DEFAULT_THROTTLE_COOLDOWN: Duration = Duration::from_secs(30);
const THROTTLE_COOLDOWN_CAP: Duration = Duration::from_secs(60);
const CONNECT_EWMA_ALPHA: f64 = 0.25;
const TERMINAL_TTL: Duration = Duration::from_secs(120);
const TERMINAL_HOST_COOLDOWN: Duration = Duration::from_secs(300);
const TERMINAL_HOST_LIMIT: u32 = 2;
static TERMINAL_ROUTES: LazyLock<Mutex<HashMap<String, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static TERMINAL_HOSTS: LazyLock<Mutex<HashMap<String, (u32, Instant)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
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
    let Ok(stored) = serde_json::from_str::<StoredHealth>(&body) else {
        LEGACY_DISCARDED.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    };
    if stored.v != HEALTH_SCHEMA {
        LEGACY_DISCARDED.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    let mut map = HEALTH.lock().unwrap();
    for (key_text, health) in stored.entries {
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
    if let Ok(body) = serde_json::to_string(&StoredHealth {
        v: HEALTH_SCHEMA,
        entries,
    }) {
        let _ = db.route_health_put(&body);
    }
}

fn key(route: &Route, class: ResourceClass) -> HealthKey {
    let host = super::mirror::host_of(&route.url);
    (class, route.source.as_str().to_string(), host)
}

fn record_success_with(
    route: &Route,
    class: ResourceClass,
    bytes: u64,
    elapsed: Duration,
    meta: bool,
) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map.entry(key(route, class)).or_default();
    entry.successes = entry.successes.saturating_add(1);
    entry.failures = 0;
    entry.cooldown_until = None;
    if !elapsed.is_zero() && bytes > 0 {
        let rate = bytes as f64 / elapsed.as_secs_f64();
        let slot = if meta {
            &mut entry.meta_throughput
        } else {
            &mut entry.throughput
        };
        *slot = Some(match *slot {
            Some(current) => current * (1.0 - EWMA_ALPHA) + rate * EWMA_ALPHA,
            None => rate,
        });
    }
    drop(map);
    record_host_success(&super::mirror::host_of(&route.url));
    maybe_save();
}

/// 元数据请求按响应耗时单独记录，不参与文件排序
pub fn record_meta_success(route: &Route, class: ResourceClass, bytes: u64, elapsed: Duration) {
    record_success_with(route, class, bytes, elapsed, true);
}

/// 文件传输完成后按实际吞吐记录
pub fn record_transfer_success(route: &Route, class: ResourceClass, bytes: u64, elapsed: Duration) {
    record_success_with(route, class, bytes, elapsed, false);
}

pub fn file_throughput(route: &Route, class: ResourceClass) -> Option<f64> {
    let map = HEALTH.lock().unwrap();
    map.get(&key(route, class)).and_then(|entry| entry.throughput)
}

pub fn set_throughput(route: &Route, class: ResourceClass, rate: f64) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map.entry(key(route, class)).or_default();
    let slot = if class == ResourceClass::Metadata {
        &mut entry.meta_throughput
    } else {
        &mut entry.throughput
    };
    *slot = Some(match *slot {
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

pub fn throttle_cooldown(retry_after: Option<Duration>) -> Duration {
    retry_after
        .unwrap_or(DEFAULT_THROTTLE_COOLDOWN)
        .min(THROTTLE_COOLDOWN_CAP)
}

/// 401/403/404/410 属终态：本文件生命周期内不再重试该 URL
pub fn is_terminal_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::UNAUTHORIZED
            | reqwest::StatusCode::FORBIDDEN
            | reqwest::StatusCode::NOT_FOUND
            | reqwest::StatusCode::GONE
    )
}

/// 记录终态失败：URL 级冷却 + 同主机累计到阈值后整机冷却
pub fn record_terminal_failure(route: &Route, status: reqwest::StatusCode) {
    if !is_terminal_status(status) {
        return;
    }
    let now = Instant::now();
    TERMINAL_ROUTES
        .lock()
        .unwrap()
        .insert(route.url.clone(), now + TERMINAL_TTL);
    if status == reqwest::StatusCode::FORBIDDEN {
        let host = super::mirror::host_of(&route.url);
        let mut hosts = TERMINAL_HOSTS.lock().unwrap();
        let entry = hosts.entry(host.clone()).or_insert((0, now));
        if now.saturating_duration_since(entry.1) > Duration::from_secs(60) {
            *entry = (0, now);
        }
        entry.0 = entry.0.saturating_add(1);
        if entry.0 >= TERMINAL_HOST_LIMIT {
            drop(hosts);
            record_host_cooldown(&host, TERMINAL_HOST_COOLDOWN);
        }
    }
}

/// 该 URL 是否处于终态冷却
pub fn route_terminal(url: &str) -> bool {
    let now = Instant::now();
    let mut map = TERMINAL_ROUTES.lock().unwrap();
    match map.get(url) {
        Some(until) if *until > now => true,
        Some(_) => {
            map.remove(url);
            false
        }
        None => false,
    }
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
    let cooldown = if throttled {
        Some(throttle_cooldown(retry_after))
    } else {
        retry_after
    };
    if throttled {
        record_host_throttle(&super::mirror::host_of(&route.url), retry_after);
    }
    record_failure(route, class, cooldown);
}

pub fn reset_class(class: ResourceClass) {
    let mut map = HEALTH.lock().unwrap();
    map.retain(|key, _| key.0 != class);
}

#[cfg(test)]
pub fn reset_host(host: &str) {
    HOST_BREAKERS.lock().unwrap().remove(host);
    TERMINAL_HOSTS.lock().unwrap().remove(host);
    HEALTH.lock().unwrap().retain(|key, _| key.2 != host);
    BREAKERS.lock().unwrap().retain(|(key, _), _| key.2 != host);
    PROBES.lock().unwrap().retain(|key, _| key.2 != host);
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

#[derive(Default)]
struct HostBreaker {
    cooldown_until: Option<Instant>,
}

static HOST_BREAKERS: LazyLock<Mutex<HashMap<String, HostBreaker>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 429/503 立即冷却整个主机
pub fn record_host_throttle(host: &str, retry_after: Option<Duration>) {
    if host.is_empty() {
        return;
    }
    let now = Instant::now();
    let mut map = HOST_BREAKERS.lock().unwrap();
    let entry = map.entry(host.to_string()).or_default();
    entry.cooldown_until = Some(now + throttle_cooldown(retry_after));
}

fn record_host_cooldown(host: &str, cooldown: Duration) {
    if host.is_empty() {
        return;
    }
    let until = Instant::now() + cooldown.min(MAX_COOLDOWN);
    let mut map = HOST_BREAKERS.lock().unwrap();
    let entry = map.entry(host.to_string()).or_default();
    if entry.cooldown_until.is_none_or(|current| current < until) {
        entry.cooldown_until = Some(until);
    }
}

/// 主机是否冷却中
pub fn host_cooling(host: &str) -> bool {
    let now = Instant::now();
    let map = HOST_BREAKERS.lock().unwrap();
    map.get(host)
        .is_some_and(|entry| entry.cooldown_until.is_some_and(|until| until > now))
}

/// 主机成功后不清除服务端冷却
pub fn record_host_success(host: &str) {
    let now = Instant::now();
    let mut map = HOST_BREAKERS.lock().unwrap();
    if let Some(entry) = map.get_mut(host) {
        if entry.cooldown_until.is_some_and(|until| until <= now) {
            entry.cooldown_until = None;
        }
    }
}

pub fn sort_routes(routes: &mut [Route], class: ResourceClass, mode: DownloadSourceMode) {
    if routes.len() < 2 {
        return;
    }
    let now = Instant::now();
    let mut scored: Vec<(Route, bool, bool, u8, u32, bool, u8, u8, f64)> = {
        let map = HEALTH.lock().unwrap();
        routes
            .iter()
            .map(|route| {
                let host = super::mirror::host_of(&route.url);
                let preferred = u8::from(
                    mode != crate::config::DownloadSourceMode::Auto
                        || !matches!(
                            route.source,
                            super::mirror::RouteSource::Tuna
                                | super::mirror::RouteSource::Ustc
                                | super::mirror::RouteSource::Aliyun
                                | super::mirror::RouteSource::Cernet
                                | super::mirror::RouteSource::Tencent
                        ),
                );
                let health = map.get(&key(route, class)).or_else(|| {
                    map.iter()
                        .find_map(|(k, entry)| (k.0 == class && k.2 == host).then_some(entry))
                });
                let cooled = health
                    .and_then(|entry| entry.cooldown_until)
                    .is_some_and(|until| until > now)
                    || host_cooling(&host);
                let failures = health.map(|entry| entry.failures).unwrap_or(0);
                let poor_mirror = route.source.is_mirror()
                    && health
                        .and_then(|entry| entry.throughput)
                        .is_some_and(|rate| rate < 64.0 * 1024.0);
                let has_samples = health.is_some_and(|entry| entry.successes > 0);
                let mode_rank = match mode {
                    DownloadSourceMode::MirrorPreferred => u8::from(!route.source.is_mirror()),
                    DownloadSourceMode::OfficialPreferred | DownloadSourceMode::OfficialOnly => {
                        u8::from(route.source.is_mirror())
                    }
                    DownloadSourceMode::Auto => 0,
                };
                let official = u8::from(route.source.is_mirror());
                let rate = health.and_then(|entry| entry.throughput).unwrap_or(COLD_PRIOR_BPS);
                (
                    route.clone(),
                    cooled,
                    poor_mirror,
                    mode_rank,
                    failures,
                    has_samples,
                    official,
                    preferred,
                    rate,
                )
            })
            .collect()
    };
    scored.sort_by(|left, right| {
        left.2
            .cmp(&right.2)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.7.cmp(&right.7))
            .then_with(|| left.3.cmp(&right.3))
            .then_with(|| left.4.cmp(&right.4))
            .then_with(|| left.6.cmp(&right.6))
            .then_with(|| right.5.cmp(&left.5))
            .then_with(|| right.8.partial_cmp(&left.8).unwrap_or(std::cmp::Ordering::Equal))
    });
    // 跨平台备用源与 MCIM 始终排最后，仅在主源失败后尝试
    scored.sort_by_key(|entry| {
        matches!(
            entry.0.source,
            super::mirror::RouteSource::Mcim | super::mirror::RouteSource::Alternate
        )
    });
    for (slot, entry) in routes.iter_mut().zip(scored) {
        *slot = entry.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_statuses_are_client_rejections() {
        assert!(is_terminal_status(reqwest::StatusCode::FORBIDDEN));
        assert!(is_terminal_status(reqwest::StatusCode::NOT_FOUND));
        assert!(is_terminal_status(reqwest::StatusCode::GONE));
        assert!(is_terminal_status(reqwest::StatusCode::UNAUTHORIZED));
        assert!(!is_terminal_status(reqwest::StatusCode::TOO_MANY_REQUESTS));
        assert!(!is_terminal_status(reqwest::StatusCode::SERVICE_UNAVAILABLE));
    }

    #[test]
    fn throttle_cooldown_defaults_and_caps() {
        assert_eq!(throttle_cooldown(None), DEFAULT_THROTTLE_COOLDOWN);
        assert_eq!(
            throttle_cooldown(Some(Duration::from_secs(5))),
            Duration::from_secs(5)
        );
        assert_eq!(
            throttle_cooldown(Some(Duration::from_secs(600))),
            THROTTLE_COOLDOWN_CAP
        );
    }

    #[test]
    fn throttle_cools_down_whole_host() {
        let host = "throttle-test.invalid";
        record_host_throttle(host, Some(Duration::from_secs(5)));
        assert!(host_cooling(host));
        assert_eq!(
            throttle_cooldown(Some(Duration::from_secs(5))),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn route_tie_prefers_official_in_auto() {
        let mirror = Route {
            url: "https://tie-mirror.invalid/a.jar".into(),
            source: super::super::mirror::RouteSource::Bmclapi,
            range: true,
        };
        let official = Route {
            url: "https://tie-official.invalid/a.jar".into(),
            source: super::super::mirror::RouteSource::Official,
            range: true,
        };
        let mut routes = vec![mirror, official];
        sort_routes(
            &mut routes,
            ResourceClass::CurseForge,
            crate::config::DownloadSourceMode::Auto,
        );
        assert_eq!(routes[0].source, super::super::mirror::RouteSource::Official);
    }

    #[test]
    fn domestic_maven_precedes_official_in_auto() {
        let official = Route {
            url: "https://tie-official.invalid/a.jar".into(),
            source: super::super::mirror::RouteSource::Official,
            range: true,
        };
        let aliyun = Route {
            url: "https://tie-aliyun.invalid/a.jar".into(),
            source: super::super::mirror::RouteSource::Aliyun,
            range: true,
        };
        let mut routes = vec![official, aliyun];
        sort_routes(
            &mut routes,
            ResourceClass::MinecraftLibrary,
            crate::config::DownloadSourceMode::Auto,
        );
        assert_eq!(routes[0].source, super::super::mirror::RouteSource::Aliyun);
    }

    #[test]
    fn explicit_official_mode_still_precedes_aliyun() {
        let official = Route {
            url: "https://tie-official.invalid/a.jar".into(),
            source: super::super::mirror::RouteSource::Official,
            range: true,
        };
        let aliyun = Route {
            url: "https://tie-aliyun.invalid/a.jar".into(),
            source: super::super::mirror::RouteSource::Aliyun,
            range: true,
        };
        let mut routes = vec![aliyun, official];
        sort_routes(
            &mut routes,
            ResourceClass::MinecraftLibrary,
            crate::config::DownloadSourceMode::OfficialPreferred,
        );
        assert_eq!(routes[0].source, super::super::mirror::RouteSource::Official);
    }

    #[test]
    fn slow_mirror_stays_behind_cooled_official() {
        let official = Route {
            url: "https://slow-official.invalid/a.bin".into(),
            source: super::super::mirror::RouteSource::Official,
            range: true,
        };
        let mirror = Route {
            url: "https://slow-mirror.invalid/a.bin".into(),
            source: super::super::mirror::RouteSource::Bmclapi,
            range: true,
        };
        let class = ResourceClass::MinecraftAsset;
        let official_key = key(&official, class);
        let mirror_key = key(&mirror, class);
        {
            let mut map = HEALTH.lock().unwrap();
            map.insert(
                official_key.clone(),
                Health {
                    successes: 3,
                    cooldown_until: Some(Instant::now() + Duration::from_secs(10)),
                    throughput: Some(1024.0),
                    ..Default::default()
                },
            );
            map.insert(
                mirror_key.clone(),
                Health {
                    successes: 1,
                    throughput: Some(2.0 * 1024.0),
                    ..Default::default()
                },
            );
        }
        let mut routes = vec![mirror, official];
        sort_routes(&mut routes, class, crate::config::DownloadSourceMode::Auto);
        assert_eq!(routes[0].source, super::super::mirror::RouteSource::Official);
        HEALTH.lock().unwrap().remove(&official_key);
        HEALTH.lock().unwrap().remove(&mirror_key);
    }
}
