use std::{
    collections::HashMap,
    future::Future,
    io::Read,
    path::{Path, PathBuf},
    pin::Pin,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    sync::{Arc, LazyLock, Mutex, OnceLock, Weak},
    time::Duration,
};

use futures::stream::{self, FuturesUnordered, StreamExt};
use serde::Serialize;
use sha1_smol::Sha1;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

mod budget;
pub(crate) mod content_cache;
mod h2_batch;
pub(crate) mod health;
pub(crate) mod mirror;
mod probe;
mod segment;

pub(crate) use h2_batch::download_assets;

use crate::{
    error::{Error, Result},
    files::FileManager,
    network::NetworkManager,
};

#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub sha256: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub completed: usize,
    pub total: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub current: String,
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hasher.digest().to_string()
}

pub async fn copy_verified(
    files: &FileManager,
    source: impl AsRef<std::path::Path>,
    destination: impl AsRef<std::path::Path>,
    expected_sha1: Option<&str>,
    expected_size: Option<u64>,
) -> Result<u64> {
    let destination = destination.as_ref();
    let copied = files.copy_external_into(source, destination).await?;
    let result = async {
        if let Some(expected) = expected_size {
            if copied != expected {
                return Err(Error::SizeMismatch {
                    path: destination.display().to_string(),
                    expected,
                    actual: copied,
                });
            }
        }
        if let Some(expected) = expected_sha1 {
            let bytes = files.read_async(destination).await?;
            let actual = sha1_hex(&bytes);
            if actual != expected {
                return Err(Error::Checksum {
                    path: destination.display().to_string(),
                    expected: expected.to_string(),
                    actual,
                });
            }
        }
        Ok(copied)
    }
    .await;
    if result.is_err() {
        let _ = files.remove_file_if_exists(destination);
    }
    result
}

async fn already_valid(files: &FileManager, spec: &DownloadSpec) -> bool {
    files.is_file(&spec.dest).unwrap_or(false)
        && verify_partial(files, &spec.dest, spec).await.is_ok()
}

pub async fn retain_missing(
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    concurrency: usize,
) -> Vec<DownloadSpec> {
    stream::iter(specs)
        .map(|spec| async move {
            let valid = already_valid(files, &spec).await;
            (spec, valid)
        })
        .buffer_unordered(concurrency.max(1))
        .filter_map(|(spec, valid)| async move { (!valid).then_some(spec) })
        .collect()
        .await
}

const ADAPT_STEP: usize = 16;
const ADAPT_MAX: usize = 512;
const ASSET_BATCH_CONCURRENCY: usize = 512;
const ADAPT_GAIN_RATIO: f64 = 1.05;
const ADAPT_DROP_RATIO: f64 = 0.7;
const ADAPT_EWMA_ALPHA: f64 = 0.25;
const ADAPT_FLOOR_DIVISOR: usize = 3;
const ADAPT_FAILURE_DROP: u32 = 2;
const ADAPT_PRESSURE_WINDOWS: u32 = 2;
const ADAPT_SAMPLE_INTERVAL: Duration = Duration::from_secs(5);

fn congestion_failure(error: &Error) -> bool {
    let is_pressure_status = |status: reqwest::StatusCode| {
        !status.is_client_error()
            || status == reqwest::StatusCode::REQUEST_TIMEOUT
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    };
    match error {
        Error::HttpStatus(status) | Error::HttpResponse { status, .. } => {
            is_pressure_status(*status)
        }
        Error::Http(http) => match http.status() {
            Some(status) => is_pressure_status(status),
            None => true,
        },
        Error::Other(text) => {
            text.contains("stalled")
                || text.contains("timed out")
                || text.contains("too slow")
                || text.contains("busy")
        }
        _ => false,
    }
}

fn adapt_floor(base: usize) -> usize {
    (base / ADAPT_FLOOR_DIVISOR).max(1)
}

/// 采样一次吞吐与失败数
fn next_concurrency(
    base: usize,
    current: usize,
    baseline: f64,
    sample_bps: f64,
    failures: u32,
    saturated: bool,
    pressure_windows: &mut u32,
) -> (usize, f64) {
    let mut next = current.max(1);
    let floor = adapt_floor(base).min(next);
    let mut next_baseline = baseline;
    if baseline <= 0.0 {
        if sample_bps > 0.0 {
            next_baseline = sample_bps;
        }
    } else if saturated && sample_bps > 0.0 {
        next_baseline = baseline * (1.0 - ADAPT_EWMA_ALPHA) + sample_bps * ADAPT_EWMA_ALPHA;
    }
    let pressured = failures >= ADAPT_FAILURE_DROP
        || (saturated && baseline > 0.0 && sample_bps <= baseline * ADAPT_DROP_RATIO);
    if pressured {
        *pressure_windows = pressure_windows.saturating_add(1);
        if *pressure_windows >= ADAPT_PRESSURE_WINDOWS {
            let cut = (next / 4).max(2);
            next = next.saturating_sub(cut).max(floor);
            *pressure_windows = 0;
        }
    } else {
        *pressure_windows = 0;
        if saturated && baseline > 0.0 && sample_bps >= baseline * ADAPT_GAIN_RATIO {
            next = (next + ADAPT_STEP).min(ADAPT_MAX);
        }
    }
    (next, next_baseline)
}

const RETRY_BASE: Duration = Duration::from_millis(300);
const RETRY_CEILING: Duration = Duration::from_secs(8);
const ROUND_RETRY_DELAYS_MS: [u64; 3] = [100, 300, 750];
const MIN_RETRY_ROUNDS: u32 = 3;
const BATCH_RETRY_DELAYS: [Duration; 2] =
    [Duration::from_secs(1), Duration::from_secs(2)];
const FIRST_BYTE_TIMEOUT_MIRROR: Duration = Duration::from_secs(10);
const FIRST_BYTE_TIMEOUT_PRIMARY: Duration = Duration::from_secs(20);
const FIRST_BYTE_TIMEOUT_CAP: Duration = Duration::from_secs(30);
const PRECONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const SEGMENT_ATTEMPTS: u32 = 4;
const SEGMENT_IDLE_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const PART_SUFFIX: &str = ".mccsjs-part";
const HEDGE_POLL: Duration = Duration::from_secs(5);
const MAX_HEDGES: u32 = 2;
const HEDGE_MIN_BYTES: u64 = 16 * 1024 * 1024;
const HEDGE_FRACTION: u64 = 10;
const MAX_DOWNLOAD_ATTEMPTS: u32 = 5;
const SEGMENT_ALWAYS_THRESHOLD: u64 = 16 * 1024 * 1024;
const FILE_TOTAL_BUDGET: Duration = Duration::from_secs(300);
const FILE_TOTAL_BUDGET_MAX: Duration = Duration::from_secs(1800);
/// 所有源都终态拒绝该文件，停止重试
const ALL_SOURCES_TERMINAL: &str = "all sources reject this file";
fn is_all_terminal(error: &Error) -> bool {
    matches!(error, Error::Other(text) if text == ALL_SOURCES_TERMINAL)
}
const SLOW_WINDOW: Duration = Duration::from_secs(3);
const SLOW_MIN_FLOW: Duration = Duration::from_secs(10);
const SLOW_FLOOR_ABSOLUTE: u64 = 16 * 1024;
const SLOW_FLOOR_PERCENT: u64 = 40;
const SLOW_REQUIRED_WINDOWS: u8 = 2;
const SLOW_TAIL_BYTES: u64 = 512 * 1024;
const TRICKLE_GAP: Duration = Duration::from_secs(5);
const PROBE_GAIN_PERCENT: u64 = 25;
const SWITCH_OVERHEAD: Duration = Duration::from_millis(600);
const SWITCH_MIN_SAVINGS: Duration = Duration::from_secs(2);
const SWITCH_SAVINGS_RATIO: f64 = 0.15;
const BREAKER_WAIT_CAP: Duration = Duration::from_secs(3);
const NO_RANGE_COOLDOWN: Duration = Duration::from_secs(600);
const DEST_LOCK_TIMEOUT: Duration = Duration::from_secs(20);
const ADMISSION_LOG: Duration = Duration::from_millis(25);
const FAIL_LOG_INTERVAL: Duration = Duration::from_secs(30);

/// 停滞超时按连续停滞次数递增
const STALL_TIMEOUTS: [Duration; 3] = [
    Duration::from_secs(10),
    Duration::from_secs(15),
    Duration::from_secs(20),
];

struct SlowGuard {
    started_at: std::time::Instant,
    window_start: std::time::Instant,
    window_bytes: u64,
    peak_rate: u64,
    slow_windows: u8,
    last_data_at: std::time::Instant,
    stall_strikes: usize,
    committed: bool,
    tail_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlowDecision {
    Continue,
    Probe { bytes_per_second: u64 },
    Idle,
}

impl SlowGuard {
    fn new() -> Self {
        Self::with_tail_bytes(SLOW_TAIL_BYTES)
    }

    fn for_segment() -> Self {
        Self::with_tail_bytes(0)
    }

    fn with_tail_bytes(tail_bytes: u64) -> Self {
        let now = std::time::Instant::now();
        Self {
            started_at: now,
            window_start: now,
            window_bytes: 0,
            peak_rate: 0,
            slow_windows: 0,
            last_data_at: now,
            stall_strikes: 0,
            committed: false,
            tail_bytes,
        }
    }

    fn idle_timeout(&self) -> Duration {
        STALL_TIMEOUTS[self.stall_strikes.min(STALL_TIMEOUTS.len() - 1)]
    }

    fn on_idle(&mut self) {
        self.stall_strikes = self.stall_strikes.saturating_add(1);
    }

    fn floor(&self) -> u64 {
        SLOW_FLOOR_ABSOLUTE.max(self.peak_rate * SLOW_FLOOR_PERCENT / 100)
    }

    fn on_chunk(&mut self, bytes: u64, remaining: u64) -> SlowDecision {
        let now = std::time::Instant::now();
        let gap = now.saturating_duration_since(self.last_data_at);
        // 逐块低速率：间隔超过 5 秒且低于 1KB/s
        if gap >= TRICKLE_GAP && gap.as_millis() as u64 > bytes {
            return SlowDecision::Idle;
        }
        self.last_data_at = now;
        self.window_bytes = self.window_bytes.saturating_add(bytes);
        let elapsed = self.window_start.elapsed();
        if elapsed < SLOW_WINDOW {
            return SlowDecision::Continue;
        }
        let rate = self.window_bytes as f64 / elapsed.as_secs_f64();
        self.peak_rate = self.peak_rate.max(rate as u64);
        let slow = self.started_at.elapsed() >= SLOW_MIN_FLOW && (rate as u64) < self.floor();
        self.slow_windows = if slow {
            self.slow_windows.saturating_add(1)
        } else {
            0
        };
        self.window_start = now;
        self.window_bytes = 0;
        // 尾巴很小就别折腾重连
        if self.tail_bytes > 0 && remaining > 0 && remaining <= self.tail_bytes {
            return SlowDecision::Continue;
        }
        if self.committed || self.slow_windows < SLOW_REQUIRED_WINDOWS {
            return SlowDecision::Continue;
        }
        self.slow_windows = 0;
        SlowDecision::Probe {
            bytes_per_second: rate as u64,
        }
    }

    fn commit(&mut self) {
        self.committed = true;
    }
}

static NO_RANGE: LazyLock<Mutex<HashMap<String, std::time::Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn range_host(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.to_string()))
        .unwrap_or_default()
}

fn disable_range(url: &str) {
    NO_RANGE
        .lock()
        .unwrap()
        .insert(range_host(url), std::time::Instant::now());
}

fn range_allowed(route: &mirror::Route) -> bool {
    if !route.range {
        return false;
    }
    let host = range_host(&route.url);
    let mut map = NO_RANGE.lock().unwrap();
    match map.get(&host) {
        Some(at) if at.elapsed() < NO_RANGE_COOLDOWN => false,
        Some(_) => {
            map.remove(&host);
            true
        }
        None => true,
    }
}

static BODY_ERRORS: LazyLock<Mutex<HashMap<String, (u32, std::time::Instant)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const H1_PREF_TTL: Duration = Duration::from_secs(30);
static H1_PREF: LazyLock<Mutex<HashMap<String, std::time::Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn h1_preferred(url: &str) -> bool {
    let host = mirror::host_of(url);
    H1_PREF
        .lock()
        .unwrap()
        .get(&host)
        .is_some_and(|at| at.elapsed() < H1_PREF_TTL)
}

fn note_h1_slow(url: &str) {
    let host = mirror::host_of(url);
    if !host.is_empty() {
        H1_PREF
            .lock()
            .unwrap()
            .insert(host, std::time::Instant::now());
    }
}

const BODY_ERROR_LIMIT: u32 = 2;
const BODY_ERROR_COOLDOWN: Duration = Duration::from_secs(60);

fn is_body_error(error: &Error) -> bool {
    matches!(error, Error::Http(e) if e.is_body() || e.is_decode())
}

fn note_body_error(url: &str, error: &Error) {
    if !is_body_error(error) {
        return;
    }
    let host = range_host(url);
    if host.is_empty() {
        return;
    }
    let mut map = BODY_ERRORS.lock().unwrap();
    let entry = map
        .entry(host.clone())
        .or_insert((0, std::time::Instant::now()));
    if entry.1.elapsed() > BODY_ERROR_COOLDOWN {
        *entry = (0, std::time::Instant::now());
    }
    entry.0 += 1;
    entry.1 = std::time::Instant::now();
    if entry.0 == BODY_ERROR_LIMIT {
            tracing::warn!(host = %host, "host body errors, disabling keep-alive");
        }
        drop(map);
    }

fn keepalive_disabled(url: &str) -> bool {
    let host = range_host(url);
    if host.is_empty() {
        return false;
    }
    let mut map = BODY_ERRORS.lock().unwrap();
    match map.get(&host) {
        Some((count, since)) if *count >= BODY_ERROR_LIMIT => {
            if since.elapsed() <= BODY_ERROR_COOLDOWN {
                return true;
            }
            map.remove(&host);
            false
        }
        _ => false,
    }
}

fn record_transfer_error(
    route: &mirror::Route,
    class: mirror::ResourceClass,
    error: &Error,
) {
    note_body_error(&route.url, error);
    health::record_failure(route, class, None);
    let text = error.to_string();
    let cause = if text.contains("stalled") || text.contains("timed out") {
        health::FailCause::Stall
    } else {
        health::FailCause::Other
    };
    health::record_breaker_failure(route, class, cause, None);
}

fn with_connection_mode(request: reqwest::RequestBuilder, url: &str) -> reqwest::RequestBuilder {
    if keepalive_disabled(url) {
        request.header(reqwest::header::CONNECTION, "close")
    } else {
        request
    }
}

/// 路由尝试顺序：健康路由优先，全部熔断时也强制试一条
async fn attempt_order(
    routes: &[mirror::Route],
    class: mirror::ResourceClass,
    offset: usize,
) -> Vec<usize> {
    let total = routes.len();
    if total == 0 {
        return Vec::new();
    }
    let offset = offset.min(total.saturating_sub(1));
    // 终态（403/404/410）是文件级永久拒绝；熔断/冷却是临时性的，可等待后重试
    let terminal: Vec<bool> = routes
        .iter()
        .map(|route| health::route_terminal(&route.url))
        .collect();
    let open: Vec<bool> = routes
        .iter()
        .enumerate()
        .map(|(index, route)| {
            terminal[index]
                || health::breaker_open(route, class)
                || health::host_cooling(&mirror::host_of(&route.url))
        })
        .collect();
    let window: Vec<usize> = (offset..total).collect();
    let mut healthy: Vec<usize> = window
        .iter()
        .copied()
        .filter(|index| !open[*index])
        .collect();
    if healthy.is_empty() {
        for index in 0..total {
            if !window.contains(&index) && !open[index] {
                healthy.push(index);
            }
        }
    }
    // 终态路由永不复活；临时熔断/冷却仍可等待后加回
    let cooling: Vec<usize> = window
        .iter()
        .copied()
        .filter(|index| open[*index] && !terminal[*index])
        .collect();
    if healthy.is_empty() && !cooling.is_empty() {
        let wait = cooling
            .iter()
            .filter_map(|index| health::open_remaining(&routes[*index], class))
            .min()
            .unwrap_or_default()
            .min(BREAKER_WAIT_CAP);
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
    healthy.extend(cooling);
    healthy
}

static PROBE_SLOTS: LazyLock<tokio::sync::Semaphore> =
    LazyLock::new(|| tokio::sync::Semaphore::new(2));

static TAIL_HEDGE_SLOTS: LazyLock<tokio::sync::Semaphore> =
    LazyLock::new(|| tokio::sync::Semaphore::new(8));

static SEGMENT_STREAMS: LazyLock<tokio::sync::Semaphore> =
    LazyLock::new(|| tokio::sync::Semaphore::new(128));

fn is_range_failure(error: &Error) -> bool {
    let text = error.to_string();
    ["ignored range", "invalid range", "invalid content range", "cannot resume"]
        .iter()
        .any(|needle| text.contains(needle))
}

fn switch_worthwhile(current_speed: u64, candidate_speed: u64, remaining: u64) -> bool {
    if current_speed == 0 || candidate_speed == 0 {
        return false;
    }
    let stay = remaining as f64 / current_speed as f64;
    let switch = SWITCH_OVERHEAD.as_secs_f64() + remaining as f64 / candidate_speed as f64;
    let required = (stay * SWITCH_SAVINGS_RATIO).max(SWITCH_MIN_SAVINGS.as_secs_f64());
    stay - switch > required
}

fn probe_significantly_faster(candidate: u64, current: u64) -> bool {
    candidate.saturating_mul(100) >= current.saturating_mul(100 + PROBE_GAIN_PERCENT)
}

/// 探测是否有明显更快的源，避免把慢但可用的传输掐掉
async fn faster_route(
    client: &NetworkManager,
    spec: &DownloadSpec,
    current_url: &str,
    current_speed: u64,
    remaining: u64,
) -> Option<mirror::Route> {
    if current_speed == 0 {
        return None;
    }
    let class = mirror::resource_class(&spec.url);
    let mode = client.source_mode();
    let mut routes = mirror::resolve_routes(&spec.url, mode);
    health::sort_routes(&mut routes, class, mode);
    let _slot = PROBE_SLOTS.acquire().await.ok()?;
    if let Some(route) = routes.iter().find(|route| {
        route.url != current_url
            && range_allowed(route)
            && !health::breaker_open(route, class)
            && health::file_throughput(route, class).is_some_and(|rate| {
                let speed = rate as u64;
                probe_significantly_faster(speed, current_speed)
                    && switch_worthwhile(current_speed, speed, remaining)
            })
    }) {
        return Some(route.clone());
    }
    for route in routes {
        if route.url == current_url || !range_allowed(&route) {
            continue;
        }
        if health::breaker_open(&route, class) {
            continue;
        }
        match probe::probe_route_speed(client, &route.url).await {
            Some(sample) => {
                let speed = sample.bytes_per_second as u64;
                health::record_transfer_success(&route, class, sample.bytes, sample.elapsed);
                if probe_significantly_faster(speed, current_speed)
                    && switch_worthwhile(current_speed, speed, remaining)
                {
                    return Some(route);
                }
            }
            None => health::record_failure(&route, class, None),
        }
    }
    None
}

fn error_status(error: &Error) -> Option<reqwest::StatusCode> {
    match error {
        Error::HttpStatus(status) | Error::HttpResponse { status, .. } => Some(*status),
        Error::Http(error) => error.status(),
        _ => None,
    }
}

static SMALL_FAIL_LOG: LazyLock<Mutex<(std::time::Instant, u64)>> =
    LazyLock::new(|| Mutex::new((std::time::Instant::now(), 0)));

fn log_small_failure(url: &str, reason: &str, elapsed_ms: u64) {
    let mut state = SMALL_FAIL_LOG.lock().unwrap();
    if state.0.elapsed() >= FAIL_LOG_INTERVAL {
        tracing::warn!(
            url,
            reason,
            elapsed_ms,
            suppressed = state.1,
            "small download failed"
        );
        *state = (std::time::Instant::now(), 0);
    } else {
        state.1 = state.1.saturating_add(1);
        tracing::debug!(url, reason, elapsed_ms, "small download failed");
    }
}

static DOWNLOAD_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<AsyncMutex<()>>>>> = OnceLock::new();

fn partial_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(PART_SUFFIX);
    destination.with_file_name(name)
}

async fn destination_lock(destination: &Path) -> Result<OwnedMutexGuard<()>> {
    let lock = {
        let mut locks = DOWNLOAD_LOCKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap();
        locks.retain(|_, lock| lock.strong_count() > 0);
        match locks.get(destination).and_then(Weak::upgrade) {
            Some(lock) => lock,
            None => {
                let lock = Arc::new(AsyncMutex::new(()));
                locks.insert(destination.to_path_buf(), Arc::downgrade(&lock));
                lock
            }
        }
    };
    let started = std::time::Instant::now();
    let guard = tokio::time::timeout(DEST_LOCK_TIMEOUT, lock.lock_owned())
        .await
        .map_err(|_| {
            tracing::warn!(dest = %destination.display(), "destination lock wait timed out");
            Error::other("destination lock wait timed out")
        })?;
    let waited = started.elapsed();
    if waited > ADMISSION_LOG {
        tracing::debug!(
            dest = %destination.display(),
            waited_ms = waited.as_millis() as u64,
            "destination lock admission"
        );
    }
    Ok(guard)
}

fn retryable_status(status: reqwest::StatusCode) -> bool {
    status.is_server_error()
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_EARLY
}

pub fn is_retryable(error: &Error) -> bool {
    match error {
        Error::Cancelled => false,
        Error::Checksum { .. } | Error::SizeMismatch { .. } => true,
        Error::HttpStatus(status) | Error::HttpResponse { status, .. } => retryable_status(*status),
        Error::Http(e) => {
            if let Some(status) = e.status() {
                return retryable_status(status);
            }
            e.is_timeout() || e.is_connect() || e.is_body() || e.is_decode() || e.is_request()
        }
        Error::Io(error) => matches!(
            error.kind(),
            std::io::ErrorKind::Interrupted
                | std::io::ErrorKind::TimedOut
                | std::io::ErrorKind::WouldBlock
        ),
        Error::Other(text) => !is_all_terminal(error) && transient_message(text),
        _ => false,
    }
}

fn transient_message(text: &str) -> bool {
    const NEEDLES: [&str; 6] = [
        "connect timed out",
        "download timed out",
        "small download timed out",
        "download request timed out",
        "download too slow",
        "download stalled",
    ];
    NEEDLES.iter().any(|needle| text.contains(needle))
}

fn effective_first_byte_timeout(
    source_timeout: Duration,
    mirror_route: bool,
    multi_route: bool,
) -> Duration {
    let floor = if multi_route && mirror_route {
        FIRST_BYTE_TIMEOUT_MIRROR
    } else {
        FIRST_BYTE_TIMEOUT_PRIMARY
    };
    source_timeout.max(floor).min(FIRST_BYTE_TIMEOUT_CAP)
}

fn retry_round_delay(round: u32) -> Duration {
    let index = round.saturating_sub(1).min(ROUND_RETRY_DELAYS_MS.len() as u32 - 1) as usize;
    let base = ROUND_RETRY_DELAYS_MS[index] as f64;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.subsec_nanos())
        .unwrap_or(0);
    let jitter = 0.85 + (nanos % 301) as f64 / 1000.0;
    Duration::from_millis((base * jitter) as u64)
}

fn retry_round_budget(configured: u32, route_total: usize) -> (u32, u32) {
    let rounds = configured.clamp(MIN_RETRY_ROUNDS, MAX_DOWNLOAD_ATTEMPTS);
    (rounds, rounds.saturating_mul(route_total.max(1) as u32))
}

/// 失败后动作
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FailureAction {
    /// 换下一个源
    SwitchRoute,
    /// 同源重试
    Retry,
    /// 从头重下
    Restart,
    /// 直接失败
    Fatal,
}

fn status_action(status: reqwest::StatusCode) -> FailureAction {
    if status.is_client_error()
        && status != reqwest::StatusCode::REQUEST_TIMEOUT
        && status != reqwest::StatusCode::TOO_MANY_REQUESTS
        && status != reqwest::StatusCode::TOO_EARLY
    {
        return FailureAction::SwitchRoute;
    }
    if status.is_server_error()
        || status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::TOO_EARLY
    {
        return FailureAction::SwitchRoute;
    }
    FailureAction::Retry
}

fn classify_failure(error: &Error) -> FailureAction {
    match error {
        Error::Cancelled => FailureAction::Fatal,
        Error::Checksum { .. } => FailureAction::Restart,
        Error::SizeMismatch { expected, actual, .. } if actual > expected => {
            FailureAction::Restart
        }
        Error::SizeMismatch { .. } => FailureAction::Retry,
        Error::HttpStatus(status) | Error::HttpResponse { status, .. } => status_action(*status),
        Error::Http(e) => {
            if let Some(status) = e.status() {
                return status_action(status);
            }
            if e.is_connect() {
                FailureAction::SwitchRoute
            } else {
                // 传输中断保留进度续传
                FailureAction::Retry
            }
        }
        Error::Io(error) => match error.kind() {
            std::io::ErrorKind::Interrupted
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::WouldBlock => FailureAction::Retry,
            _ => FailureAction::Fatal,
        },
        Error::Other(text) => {
            if is_all_terminal(error) {
                FailureAction::Fatal
            } else if text.contains("cannot resume") || text.contains("no download source") {
                FailureAction::SwitchRoute
            } else {
                FailureAction::Retry
            }
        }
        _ => FailureAction::Retry,
    }
}

pub fn retry_delay(attempt: u32) -> Duration {
    Duration::from_millis(RETRY_BASE.as_millis() as u64 * 2u64.pow(attempt.min(6)))
        .min(RETRY_CEILING)
}

fn tail_stall() -> Error {
    Error::other("download tail stalled")
}

fn is_tail_stall(error: &Error) -> bool {
    error.to_string() == "download tail stalled"
}

fn hedge_window(total: u64) -> u64 {
    (total / HEDGE_FRACTION).max(HEDGE_MIN_BYTES)
}

pub type RetryHook<'a> = Option<&'a (dyn Fn(u32, u32, &str) + Send + Sync)>;
type ByteHook<'a> = Option<&'a (dyn Fn(u64) + Send + Sync)>;

/// 元数据请求硬超时，避免重定向下 reqwest timeout 失效
const METADATA_TIMEOUT: Duration = Duration::from_secs(15);

/// 按镜像路由拉取元数据，逐源尝试且带硬超时
pub async fn fetch_metadata(client: &NetworkManager, url: &str) -> Result<Vec<u8>> {
    let class = mirror::resource_class(url);
    let mode = client.source_mode();
    let mut routes = mirror::resolve_routes(url, mode);
    health::sort_routes(&mut routes, class, mode);

    let mut last_error = None;
    for route in routes {
        if health::breaker_open(&route, class) {
            continue;
        }
        let started = std::time::Instant::now();
        let attempt = tokio::time::timeout(METADATA_TIMEOUT, async {
            let request = client.get(&route.url);
            let response = client.send_once(request).await?;
            response.error_for_status()?.bytes().await
        })
        .await;
        match attempt {
            Ok(Ok(bytes)) => {
                health::record_meta_success(&route, class, bytes.len() as u64, started.elapsed());
                health::record_breaker_success(&route, class);
                return Ok(bytes);
            }
            Ok(Err(error)) => {
                last_error = Some(error);
                health::record_breaker_failure(
                    &route,
                    class,
                    health::FailCause::Other,
                    None,
                );
            }
            Err(_) => {
                last_error = Some(Error::other("metadata request timed out"));
                health::record_breaker_failure(
                    &route,
                    class,
                    health::FailCause::Stall,
                    None,
                );
            }
        }
    }
    Err(last_error.unwrap_or_else(|| Error::other("no metadata source available")))
}

pub async fn download_one(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
) -> Result<bool> {
    download_one_reporting(client, files, spec, None, None).await
}

pub async fn download_one_reporting(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    on_retry: RetryHook<'_>,
    on_bytes: ByteHook<'_>,
) -> Result<bool> {
    let budget = match spec.size {
        Some(size) => FILE_TOTAL_BUDGET + Duration::from_secs(size / (64 * 1024)),
        None => FILE_TOTAL_BUDGET,
    }
    .min(FILE_TOTAL_BUDGET_MAX);
    let result = tokio::time::timeout(
        budget,
        download_one_inner(client, files, spec, on_retry, on_bytes),
    )
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(Error::other("下载总时限已到")),
    }
}

async fn download_one_inner(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    on_retry: RetryHook<'_>,
    on_bytes: ByteHook<'_>,
) -> Result<bool> {
    let _guard = destination_lock(&spec.dest).await?;
    let class = mirror::resource_class(&spec.url);
    let mut attempt = 0;
    let mut hedges = 0;
    let mut route_offset = 0usize;
    let mut route_switches = 0usize;
    let route_total = mirror::resolve_routes(&spec.url, client.source_mode()).len();
    let (attempts, route_attempt_budget) = if class == mirror::ResourceClass::Metadata {
        (1, route_total.max(1) as u32)
    } else {
        retry_round_budget(client.attempts(), route_total)
    };
    let max_route_switches = route_attempt_budget.saturating_sub(route_total as u32) as usize;
    loop {
        match download_once(client, files, spec, on_bytes, route_offset).await {
            Ok(created) => return Ok(created),
            Err(e) => {
                if is_tail_stall(&e) && hedges < MAX_HEDGES {
                    hedges += 1;
                    tracing::debug!(
                        dest = %spec.dest.display(),
                        hedge = hedges,
                        "tail hedge retry"
                    );
                    continue;
                }
                let action = classify_failure(&e);
                if action == FailureAction::Fatal {
                    return Err(e);
                }
                // 换源不消耗重试次数，但总次数有界；走到末尾后从头再来一轮
                if action == FailureAction::SwitchRoute
                    && route_total > 1
                    && route_switches < max_route_switches
                {
                    route_offset = (route_offset + 1) % route_total;
                    route_switches += 1;
                    let backoff = route_switches.saturating_sub(1).min(6) as u32;
                    tracing::warn!(
                        url = %spec.url,
                        route = route_offset,
                        error = %e,
                        "switch download route"
                    );
                    if let Some(hook) = on_retry {
                        hook(
                            attempt + 1,
                            attempts,
                            &format!("{}; switching source", short_reason(&e)),
                        );
                    }
                    tokio::time::sleep(retry_delay(backoff)).await;
                    continue;
                }
                route_offset = 0;
                attempt += 1;
                let restart = matches!(e, Error::Checksum { .. })
                    || matches!(e, Error::SizeMismatch { expected, actual, .. } if actual > expected);
                if restart {
                    health::reset_class(mirror::resource_class(&spec.url));
                    clear_partial(files, spec)?;
                    if let Some(hook) = on_bytes {
                        hook(0);
                    }
                }
                if attempt >= attempts || !is_retryable(&e) {
                    return Err(match attempt {
                        1 => e,
                        n => Error::other(format!("{e} (after {n} attempts)")),
                    });
                }
                if let Some(hook) = on_retry {
                    let saved = partial_len(files, &partial_path(&spec.dest));
                    let reason = if saved > 0 {
                        format!(
                            "{}; resuming from {}",
                            short_reason(&e),
                            readable_bytes(saved)
                        )
                    } else {
                        short_reason(&e)
                    };
                    hook(attempt, attempts, &reason);
                }
                let delay = if transient_message(&e.to_string()) {
                    retry_round_delay(attempt)
                } else {
                    retry_delay(attempt)
                };
                tokio::time::sleep(delay).await;
            }
        }
    }
}

fn short_reason(error: &Error) -> String {
    match error {
        Error::Checksum { .. } => "corrupt download".to_string(),
        Error::SizeMismatch { .. } => "incomplete download".to_string(),
        Error::Http(e) if e.is_timeout() => "timed out".to_string(),
        Error::Http(e) if e.is_connect() => "connection failed".to_string(),
        Error::Http(e) if e.is_body() || e.is_decode() => "interrupted transfer".to_string(),
        Error::Http(e) => match e.status() {
            Some(status) => format!("server said {status}"),
            None => "network error".to_string(),
        },
        Error::HttpStatus(status) | Error::HttpResponse { status, .. } => {
            format!("server said {status}")
        }
        other => other.to_string(),
    }
}

fn readable_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn partial_len(files: &FileManager, path: &Path) -> u64 {
    files
        .metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ContentRange {
    start: u64,
    end: u64,
    total: Option<u64>,
}

fn parse_content_range(value: &str) -> Option<ContentRange> {
    let value = value.trim().strip_prefix("bytes ")?;
    let (range, total) = value.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.parse().ok()?;
    let end = end.parse().ok()?;
    if end < start {
        return None;
    }
    let total = (total != "*").then(|| total.parse().ok()).flatten();
    Some(ContentRange { start, end, total })
}

fn response_range(response: &crate::network::ManagedResponse) -> Option<ContentRange> {
    response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)?
        .to_str()
        .ok()
        .and_then(parse_content_range)
}

fn retry_after_duration(response: &crate::network::ManagedResponse) -> Option<Duration> {
    let value = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?;
    value.parse::<u64>().ok().map(Duration::from_secs)
}

fn content_range_matches(
    response: &crate::network::ManagedResponse,
    offset: u64,
    end: Option<u64>,
) -> bool {
    response_range(response).is_some_and(|range| {
        range.start == offset && end.is_none_or(|expected| range.end == expected)
    })
}

fn record_throttle_response(
    route: &mirror::Route,
    class: mirror::ResourceClass,
    response: &crate::network::ManagedResponse,
) {
    let status = response.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
    {
        let retry_after = retry_after_duration(response);
        health::record_status_failure(route, class, status, retry_after);
    }
}

async fn send_download_range(
    client: &NetworkManager,
    url: &str,
    offset: u64,
    end: Option<u64>,
    route_offset: usize,
    avoid: &[String],
    fixed_routes: Option<&[mirror::Route]>,
) -> Result<(crate::network::ManagedResponse, mirror::Route)> {
    let class = mirror::resource_class(url);
    let mode = client.source_mode();
    let mut routes_owned;
    let routes = match fixed_routes {
        Some(routes) => routes,
        None => {
            routes_owned = mirror::resolve_routes(url, mode);
            health::sort_routes(&mut routes_owned, class, mode);
            &routes_owned
        }
    };

    // 只有真正需要发 Range 时才要求源支持续传
    let ranged = end.is_some() || offset > 0;
    let mut last_error = None;
    let order = attempt_order(&routes, class, route_offset).await;
    let preferred: Vec<usize> = order
        .iter()
        .copied()
        .filter(|index| !avoid.contains(&routes[*index].url))
        .collect();
    let no_usable_route = order.is_empty();
    let order = if preferred.is_empty() { order } else { preferred };
    let has_alternate = routes.len() > 1;
    for index in order {
        let route = &routes[index];
        tracing::info!(i = index, url = %route.url, "download route start");
        if ranged && !range_allowed(route) {
            tracing::debug!(url = %route.url, "route cannot resume ranges");
            last_error = Some(Error::other("download source cannot resume"));
            continue;
        }
        budget::throttle_domestic(&route.url).await;
        let permit = match budget::acquire(route, client.download_concurrency()).await {
            Ok(permit) => permit,
            Err(error) => {
                health::record_failure(route, class, None);
                tracing::warn!(url = %route.url, error = %error, "source busy, trying next");
                last_error = Some(error);
                continue;
            }
        };
        let mut request = with_connection_mode(client.download_get(&route.url), &route.url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .timeout(FILE_TOTAL_BUDGET_MAX);
        let range = if ranged {
            match end {
                Some(last) => format!("bytes={offset}-{last}"),
                None => format!("bytes={offset}-"),
            }
        } else {
            String::new()
        };
        let with_range = !range.is_empty();
        if with_range {
            request = request.header(reqwest::header::RANGE, range);
        }
        let source_first = health::source_timeouts(route, class).0;
        let header_timeout =
            effective_first_byte_timeout(source_first, route.source.is_mirror(), has_alternate);
        let result = match tokio::time::timeout(
            header_timeout,
            client.send_download_once(request),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(Error::other("download request timed out")),
        };
        drop(permit);

        match result {
            Ok(response) => {
                let status = response.status();
                if status == reqwest::StatusCode::PARTIAL_CONTENT
                    || (status.is_success() && !with_range)
                {
                    if with_range && !content_range_matches(&response, offset, end) {
                        disable_range(&route.url);
                        tracing::debug!(url = %route.url, "invalid content range");
                        last_error = Some(Error::other("invalid range response"));
                        continue;
                    }
                    health::record_breaker_success(route, class);
                    return Ok((response, route.clone()));
                }
                if status.is_success() {
                    // 服务器忽略 Range，这个源不能续传
                    disable_range(&route.url);
                    last_error = Some(Error::other("server ignored range request"));
                    continue;
                }
                if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
                    || status == reqwest::StatusCode::NOT_FOUND
                {
                    disable_range(&route.url);
                }
                if health::is_client_fault(status) {
                    health::record_terminal_failure(route, status);
                    tracing::debug!(url = %route.url, status = %status, "resource unavailable on this source");
                    last_error = Some(Error::HttpStatus(status));
                    continue;
                }
                let retry_after = if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                    || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                {
                    Some(health::throttle_cooldown(retry_after_duration(&response)))
                } else {
                    None
                };
                health::record_status_failure(route, class, status, retry_after);
                let cause = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    health::FailCause::RateLimited
                } else if status.is_server_error() {
                    health::FailCause::Server
                } else {
                    health::FailCause::Other
                };
                health::record_breaker_failure(route, class, cause, retry_after);
                tracing::warn!(url = %route.url, status = %status, "source unavailable, trying next");
                last_error = Some(Error::HttpStatus(status));
            }
            Err(error) => {
                record_transfer_error(route, class, &error);
                tracing::warn!(url = %route.url, error = %error, "source failed, trying next");
                last_error = Some(error);
            }
        }
    }
    if no_usable_route {
        return Err(Error::other(ALL_SOURCES_TERMINAL));
    }
    Err(last_error.unwrap_or_else(|| Error::other("no download source available")))
}

/// 清理残片
fn clear_partial(files: &FileManager, spec: &DownloadSpec) -> Result<()> {
    let partial = partial_path(&spec.dest);
    files.remove_file_if_exists(&partial)?;
    clear_segment_files(files, &partial);
    Ok(())
}

fn clear_segment_files(files: &FileManager, partial: &Path) {
    let Some(parent) = partial.parent() else { return };
    let Some(prefix) = partial.file_name().map(|name| format!("{}.seg", name.to_string_lossy())) else {
        return;
    };
    if let Ok(entries) = files.read_dir(parent) {
        for entry in entries {
            if entry
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
            {
                let _ = files.remove_file_if_exists(&entry);
            }
        }
    }
}

async fn send_download_request(
    client: &NetworkManager,
    url: &str,
    offset: u64,
    route_offset: usize,
) -> Result<(crate::network::ManagedResponse, mirror::Route)> {
    send_download_range(client, url, offset, None, route_offset, &[], None).await
}

/// 流式写入时同步计算哈希，避免下载后再全文件重读
struct LiveHash {
    sha1: Option<Sha1>,
    sha256: Option<Sha256>,
    bytes: u64,
}

impl LiveHash {
    fn new(spec: &DownloadSpec) -> Self {
        Self {
            sha1: spec.sha1.as_ref().map(|_| Sha1::new()),
            sha256: spec.sha256.as_ref().map(|_| Sha256::new()),
            bytes: 0,
        }
    }

    fn update(&mut self, chunk: &[u8]) {
        self.bytes = self.bytes.saturating_add(chunk.len() as u64);
        if let Some(hasher) = &mut self.sha1 {
            hasher.update(chunk);
        }
        if let Some(hasher) = &mut self.sha256 {
            hasher.update(chunk);
        }
    }

    fn verify(self, spec: &DownloadSpec, path: &Path) -> Result<u64> {
        if let Some(expected) = spec.size {
            if self.bytes != expected {
                return Err(Error::SizeMismatch {
                    path: path.display().to_string(),
                    expected,
                    actual: self.bytes,
                });
            }
        }
        if let (Some(hasher), Some(expected)) = (self.sha1, spec.sha1.as_ref()) {
            let actual = hasher.digest().to_string();
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(Error::Checksum {
                    path: path.display().to_string(),
                    expected: expected.clone(),
                    actual,
                });
            }
        }
        if let (Some(hasher), Some(expected)) = (self.sha256, spec.sha256.as_ref()) {
            let actual = hex::encode(hasher.finalize());
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(Error::Checksum {
                    path: path.display().to_string(),
                    expected: expected.clone(),
                    actual,
                });
            }
        }
        Ok(self.bytes)
    }
}

async fn verify_partial(files: &FileManager, path: &Path, spec: &DownloadSpec) -> Result<u64> {
    let files = files.clone();
    let path = path.to_path_buf();
    let expected_size = spec.size;
    let expected_sha1 = spec.sha1.clone();
    let expected_sha256 = spec.sha256.clone();
    tokio::task::spawn_blocking(move || {
        let mut file = files.open(&path)?;
        let mut sha1 = expected_sha1.as_ref().map(|_| Sha1::new());
        let mut sha256 = expected_sha256.as_ref().map(|_| Sha256::new());
        let mut actual_size = 0_u64;
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            actual_size += read as u64;
            if let Some(hasher) = &mut sha1 {
                hasher.update(&buffer[..read]);
            }
            if let Some(hasher) = &mut sha256 {
                hasher.update(&buffer[..read]);
            }
        }
        if let Some(expected) = expected_size {
            if actual_size != expected {
                return Err(Error::SizeMismatch {
                    path: path.display().to_string(),
                    expected,
                    actual: actual_size,
                });
            }
        }
        if let Some(expected) = expected_sha1 {
            let actual = sha1
                .expect("SHA-1 hasher exists when expected")
                .digest()
                .to_string();
            if actual != expected {
                return Err(Error::Checksum {
                    path: path.display().to_string(),
                    expected,
                    actual,
                });
            }
        }
        if let Some(expected) = expected_sha256 {
            let actual = hex::encode(
                sha256
                    .expect("SHA-256 hasher exists when expected")
                    .finalize(),
            );
            if !actual.eq_ignore_ascii_case(&expected) {
                return Err(Error::Checksum {
                    path: path.display().to_string(),
                    expected,
                    actual,
                });
            }
        }
        Ok(actual_size)
    })
    .await
    .map_err(|error| Error::other(format!("download verification task failed: {error}")))?
}

async fn download_small(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    on_bytes: ByteHook<'_>,
    route_offset: usize,
) -> Result<bool> {
    let mode = client.source_mode();
    let class = mirror::resource_class(&spec.url);
    let mut routes = mirror::resolve_routes(&spec.url, mode);
    health::sort_routes(&mut routes, class, mode);
    let mut last_error = None;
    let started_all = std::time::Instant::now();
    tracing::debug!(url = %spec.url, dest = %spec.dest.display(), "small download start");
    let partial = partial_path(&spec.dest);
    let order = attempt_order(&routes, class, route_offset).await;
    for index in order {
        let route = &routes[index];
        budget::throttle_domestic(&route.url).await;
        let (source_first, base_total) = health::source_timeouts(route, class);
        let first_timeout =
            effective_first_byte_timeout(source_first, route.source.is_mirror(), routes.len() > 1);
        let total_timeout = match spec.size {
            Some(size) => base_total
                .max(Duration::from_secs(size / (16 * 1024) + 30))
                .min(Duration::from_secs(600)),
            None => base_total,
        };
        let started = std::time::Instant::now();
        let outcome = tokio::time::timeout(total_timeout, async {
            let mut offset = partial_len(files, &partial);
            if spec.size.is_some_and(|expected| offset > expected) {
                files.remove_file_if_exists(&partial)?;
                offset = 0;
            }
            if spec.size == Some(offset) && offset > 0 {
                match verify_partial(files, &partial, spec).await {
                    Ok(_) => {
                        files.remove_file_if_exists(&spec.dest)?;
                        files.commit_download_part(&partial, &spec.dest).await?;
                        return Ok(offset);
                    }
                    Err(Error::Checksum { .. }) | Err(Error::SizeMismatch { .. }) => {
                        files.remove_file_if_exists(&partial)?;
                        offset = 0;
                    }
                    Err(error) => return Err(error),
                }
            }
            if offset > 0 && !range_allowed(route) {
                files.remove_file_if_exists(&partial)?;
                offset = 0;
                if let Some(hook) = on_bytes {
                    hook(0);
                }
            }
            let use_h1 = h1_preferred(&route.url);
            let mut request = if use_h1 {
                client.download_get(&route.url)
            } else {
                client.download_h2_get(&route.url)
            }
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .timeout(FILE_TOTAL_BUDGET_MAX);
            if offset > 0 {
                request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
            }
            let send = async {
                if use_h1 {
                    client.send_download_once(request).await
                } else {
                    client.send_download_h2_once(request).await
                }
            };
            let response = tokio::time::timeout(first_timeout, send)
                .await
                .map_err(|_| Error::other("connect timed out"))??;
            health::record_connect_ms(&route, class, started.elapsed().as_millis() as u64);
            let status = response.status();
            let response = if offset > 0 {
                if status == reqwest::StatusCode::PARTIAL_CONTENT {
                    response
                } else if status.is_success() {
                    // 服务器忽略 Range，这个源不能续传
                    disable_range(&route.url);
                    files.remove_file_if_exists(&partial)?;
                    offset = 0;
                    response
                } else {
                    record_throttle_response(route, class, &response);
                    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                        files.remove_file_if_exists(&partial)?;
                    }
                    let error = response
                        .error_for_status()
                        .err()
                        .unwrap_or_else(|| Error::other("unexpected response"));
                    return Err(error);
                }
            } else {
                record_throttle_response(route, class, &response);
                response.error_for_status()?
            };
            let use_live_hash = offset == 0;
            let mut writer = files.open_download_part(&partial, offset > 0).await?;
            let mut downloaded = offset;
            let mut live = LiveHash::new(spec);
            let mut last_progress = std::time::Instant::now();
            let mut slow = SlowGuard::new();
            let mut stream = response.bytes_stream();
            loop {
                let idle = slow.idle_timeout().saturating_sub(last_progress.elapsed());
                match tokio::time::timeout(idle, stream.next()).await {
                    Ok(Some(Ok(chunk))) => {
                        downloaded += chunk.len() as u64;
                        writer.write_all(&chunk).await?;
                        if use_live_hash {
                            live.update(&chunk);
                        }
                        last_progress = std::time::Instant::now();
                        let remaining = spec
                            .size
                            .map(|total| total.saturating_sub(downloaded))
                            .unwrap_or(0);
                        match slow.on_chunk(chunk.len() as u64, remaining) {
                            SlowDecision::Continue => {}
                            SlowDecision::Idle => {
                                return Err(Error::other("download stalled with no data"));
                            }
                            SlowDecision::Probe { bytes_per_second } => {
                                if faster_route(client, spec, &route.url, bytes_per_second, remaining)
                                    .await
                                    .is_some()
                                {
                                    return Err(Error::other("download too slow"));
                                }
                                slow.commit();
                            }
                        }
                    }
                    Ok(Some(Err(error))) => return Err(Error::Http(error)),
                    Ok(None) => break,
                    Err(_) => {
                        slow.on_idle();
                        return Err(Error::other("download stalled with no data"));
                    }
                }
            }
            writer.flush().await?;
            writer.sync_all().await?;
            drop(writer);
            let verified = if use_live_hash {
                live.verify(spec, &partial)
            } else {
                verify_partial(files, &partial, spec).await
            };
            if let Err(error) = verified {
                if matches!(error, Error::Checksum { .. } | Error::SizeMismatch { .. }) {
                    let _ = files.remove_file_if_exists(&partial);
                }
                return Err(error);
            }
            files.remove_file_if_exists(&spec.dest)?;
            files.commit_download_part(&partial, &spec.dest).await?;
            Ok::<u64, Error>(downloaded)
        })
        .await;
        match outcome {
            Ok(Ok(len)) => {
                health::record_transfer_success(&route, class, len, started.elapsed());
                health::record_breaker_success(&route, class);
                if let Some(hook) = on_bytes {
                    hook(len);
                }
                tracing::debug!(
                    url = %spec.url,
                    bytes = len,
                    elapsed_ms = started_all.elapsed().as_millis() as u64,
                    "small download done"
                );
                return Ok(true);
            }
            Ok(Err(error)) => {
                note_body_error(&route.url, &error);
                tracing::debug!(url = %route.url, error = %error, "small download source failed");
                let text = error.to_string();
                if let Some(status) = error_status(&error) {
                    health::record_terminal_failure(route, status);
                    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
                        || status == reqwest::StatusCode::NOT_FOUND
                    {
                        disable_range(&route.url);
                    }
                }
                if text.contains("too slow") {
                    // 只是慢，源本身没坏，不参与熔断
                    note_h1_slow(&route.url);
                    health::record_failure(route, class, None);
                } else if !error_status(&error).is_some_and(health::is_client_fault) {
                    let cause = if text.contains("stalled") {
                        note_h1_slow(&route.url);
                        health::FailCause::Stall
                    } else {
                        health::FailCause::Other
                    };
                    health::record_failure(route, class, None);
                    health::record_breaker_failure(route, class, cause, None);
                }
                last_error = Some(error);
            }
            Err(_) => {
                tracing::debug!(url = %route.url, "small download source timed out");
                note_h1_slow(&route.url);
                health::record_failure(route, class, None);
                health::record_breaker_failure(route, class, health::FailCause::Stall, None);
                last_error = Some(Error::other("small download timed out"));
            }
        }
    }
    let error = last_error.unwrap_or_else(|| Error::other("no download source available"));
    log_small_failure(
        &spec.url,
        &short_reason(&error),
        started_all.elapsed().as_millis() as u64,
    );
    Err(error)
}

const SEGMENT_WORKER_LIMIT: usize = 16;
const SEGMENTED_FILES_LIMIT: usize = 16;
const SPLIT_MIN_REMAINING: u64 = 512 * 1024;
const MAX_SEGMENT_SPLITS: usize = 64;
const SEGMENT_SPLIT_REQUEST: &str = "segment split requested";

fn contiguous_total(segments: &[segment::Segment]) -> Option<u64> {
    let mut end = None;
    let mut total = 0u64;
    for seg in segments {
        if seg.end <= seg.start {
            return None;
        }
        if let Some(prev_end) = end {
            if prev_end != seg.start {
                return None;
            }
        }
        end = Some(seg.end);
        total = total.saturating_add(seg.end - seg.start);
    }
    Some(total)
}

enum SegmentStep {
    Done,
    Split(Vec<segment::Segment>),
}

static SEGMENTED_FILE_SLOTS: LazyLock<tokio::sync::Semaphore> =
    LazyLock::new(|| tokio::sync::Semaphore::new(SEGMENTED_FILES_LIMIT));

async fn download_segmented(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    segments: &[segment::Segment],
    on_bytes: ByteHook<'_>,
    route_offset: usize,
) -> Result<bool> {
    let _file_slot = SEGMENTED_FILE_SLOTS
        .acquire()
        .await
        .map_err(|_| Error::other("segment gate closed"))?;
    let partial = partial_path(&spec.dest);
    let class = mirror::resource_class(&spec.url);
    let mode = client.source_mode();
    let mut routes = mirror::resolve_routes(&spec.url, mode);
    health::sort_routes(&mut routes, class, mode);
    let total: u64 = segments.iter().map(|seg| seg.end - seg.start).sum();
    let reported = AtomicU64::new(
        segments
            .iter()
            .map(|seg| segment::downloaded(files, &partial, seg))
            .sum(),
    );
    if let Some(hook) = on_bytes {
        hook(reported.load(Ordering::Relaxed).min(total));
    }

    // 队列拉取分段
    let queue = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
        segments.to_vec(),
    )));
    let all_segments = std::sync::Arc::new(std::sync::Mutex::new(segments.to_vec()));
    let pending = std::sync::Arc::new(AtomicU64::new(segments.len() as u64));
    let next_index = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(segments.len()));
    let split_budget = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(MAX_SEGMENT_SPLITS));
    let failure: std::sync::Arc<std::sync::Mutex<Option<Error>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let worker_count = segments
        .len()
        .min(client.download_concurrency().clamp(1, SEGMENT_WORKER_LIMIT));
    let mut workers = Vec::with_capacity(worker_count);
    for _ in 0..worker_count {
        let queue = std::sync::Arc::clone(&queue);
        let all_segments = std::sync::Arc::clone(&all_segments);
        let pending = std::sync::Arc::clone(&pending);
        let next_index = std::sync::Arc::clone(&next_index);
        let split_budget = std::sync::Arc::clone(&split_budget);
        let failure = std::sync::Arc::clone(&failure);
        let reported = &reported;
        let routes = &routes;
        let partial = &partial;
        workers.push(async move {
            loop {
                if failure.lock().unwrap().is_some() {
                    return;
                }
                let next = queue.lock().unwrap().pop_front();
                let Some(seg) = next else {
                    if pending.load(Ordering::Relaxed) == 0 {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let can_split = split_budget.load(Ordering::Relaxed) > 0;
                match download_segment(
                    client, files, spec, partial, seg, total, reported, on_bytes, route_offset,
                    routes, can_split, &split_budget, &next_index, &all_segments,
                )
                .await
                {
                    Ok(SegmentStep::Done) => {
                        pending.fetch_sub(1, Ordering::Relaxed);
                    }
                    Ok(SegmentStep::Split(tasks)) => {
                        let added = tasks.len() as u64;
                        pending.fetch_add(added, Ordering::Relaxed);
                        queue.lock().unwrap().extend(tasks);
                        pending.fetch_sub(1, Ordering::Relaxed);
                    }
                    Err(error) => {
                        let mut guard = failure.lock().unwrap();
                        if guard.is_none() {
                            *guard = Some(error);
                        }
                        return;
                    }
                }
            }
        });
    }
    futures::future::join_all(workers).await;
    if let Some(error) = failure.lock().unwrap().take() {
        return Err(error);
    }

    let mut ordered = all_segments.lock().unwrap().clone();
    ordered.sort_by_key(|seg| seg.start);
    if contiguous_total(&ordered) != Some(total) {
        clear_segment_files(files, &partial);
        return Err(Error::other("segment layout inconsistent"));
    }
    let merged = segment::merge(files, &partial, &ordered).await?;
    if let Some(expected) = spec.size {
        if merged != expected {
            return Err(Error::SizeMismatch {
                path: spec.dest.display().to_string(),
                expected,
                actual: merged,
            });
        }
    }
    verify_partial(files, &partial, spec).await?;
    files.remove_file_if_exists(&spec.dest)?;
    files.commit_download_part(&partial, &spec.dest).await?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
async fn download_segment(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    partial: &Path,
    mut seg: segment::Segment,
    total: u64,
    reported: &AtomicU64,
    on_bytes: ByteHook<'_>,
    route_offset: usize,
    routes: &[mirror::Route],
    mut can_split: bool,
    split_budget: &std::sync::atomic::AtomicUsize,
    next_index: &std::sync::atomic::AtomicUsize,
    all_segments: &std::sync::Mutex<Vec<segment::Segment>>,
) -> Result<SegmentStep> {
    let seg_path = segment::path(partial, &seg);
    let mut failures = 0u32;
    let mut avoid: Vec<String> = Vec::new();
    let mut hedges = 0u32;
    loop {
        let expected = seg.end - seg.start;
        let mut have = segment::downloaded(files, partial, &seg);
        if have > expected {
            // 段边界变化，丢弃超长残片
            files.remove_file_if_exists(&seg_path)?;
            let current = reported.load(Ordering::Relaxed);
            reported.fetch_sub(have.min(current), Ordering::Relaxed);
            have = 0;
        }
        if have >= expected {
            return Ok(SegmentStep::Done);
        }
        let outcome = fetch_segment_once(
            client,
            files,
            spec,
            partial,
            &seg,
            &seg_path,
            have,
            expected,
            total,
            reported,
            on_bytes,
            route_offset,
            &mut avoid,
            &mut hedges,
            routes,
            can_split,
        )
        .await;
        match outcome {
            Ok(()) => {
                let done = segment::downloaded(files, partial, &seg);
                if done >= expected {
                    return Ok(SegmentStep::Done);
                }
                failures += 1;
                if failures >= SEGMENT_ATTEMPTS {
                    return Err(Error::other(format!("segment {} incomplete", seg.index)));
                }
            }
            Err(error) if error.to_string().contains(SEGMENT_SPLIT_REQUEST) => {
                let original_end = seg.end;
                let written = segment::downloaded(files, partial, &seg);
                let consumed = (seg.start + written).min(original_end);
                let remaining = original_end - consumed;
                if can_split
                    && remaining >= SPLIT_MIN_REMAINING
                    && split_budget.fetch_sub(1, Ordering::Relaxed) > 0
                {
                    let mid = consumed + remaining / 2;
                    let first = segment::Segment { index: next_index.fetch_add(1, Ordering::Relaxed), start: consumed, end: mid };
                    let second = segment::Segment { index: next_index.fetch_add(1, Ordering::Relaxed), start: mid, end: original_end };
                    seg.end = consumed;
                    {
                        let mut all = all_segments.lock().unwrap();
                        if let Some(slot) = all.iter_mut().find(|item| item.index == seg.index) {
                            slot.end = consumed;
                        }
                        all.push(first.clone());
                        all.push(second.clone());
                    }
                    tracing::debug!(seg = seg.index, consumed, remaining, "slow segment split in half");
                    return Ok(SegmentStep::Split(vec![first, second]));
                }
                can_split = false;
                continue;
            }
            Err(error) => {
                if matches!(error, Error::Cancelled) || is_all_terminal(&error) {
                    return Err(error);
                }
                failures += 1;
                if failures >= SEGMENT_ATTEMPTS {
                    return Err(error);
                }
                tracing::debug!(seg = seg.index, failures, error = %error, "segment retry");
            }
        }
        tokio::time::sleep(retry_delay(failures.saturating_sub(1))).await;
    }
}

struct TempCleanup {
    files: FileManager,
    path: PathBuf,
    armed: bool,
}

impl Drop for TempCleanup {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.files.remove_file_if_exists(&self.path);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn tail_candidate(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    partial: &Path,
    seg: &segment::Segment,
    start: u64,
    end: u64,
    candidate: usize,
    route_offset: usize,
) -> Result<PathBuf> {
    let class = mirror::resource_class(&spec.url);
    let expected = end.saturating_sub(start);
    if expected == 0 {
        return Err(Error::other("empty tail hedge"));
    }
    let path = segment::tail_path(partial, seg.index, candidate);
    let _ = files.remove_file_if_exists(&path);
    let mut cleanup = TempCleanup {
        files: files.clone(),
        path: path.clone(),
        armed: true,
    };
    let last = end.saturating_sub(1);
    let (response, route) =
        send_download_range(client, &spec.url, start, Some(last), route_offset, &[], None).await?;
    let status = response.status();
    if status != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(Error::HttpStatus(status));
    }
    if !content_range_matches(&response, start, Some(last)) {
        disable_range(&route.url);
        return Err(Error::other("invalid tail range response"));
    }
    let body_started = std::time::Instant::now();
    let mut writer = files.open_download_part(&path, false).await?;
    let mut stream = response.bytes_stream();
    let mut done = 0u64;
    loop {
        match tokio::time::timeout(SEGMENT_IDLE_TIMEOUT, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                let accepted = usize::try_from(expected.saturating_sub(done))
                    .unwrap_or(usize::MAX)
                    .min(chunk.len());
                if accepted == 0 {
                    break;
                }
                writer.write_all(&chunk[..accepted]).await?;
                done += accepted as u64;
                if done >= expected {
                    break;
                }
            }
            Ok(Some(Err(error))) => {
                let error = Error::Http(error);
                drop(writer);
                record_transfer_error(&route, class, &error);
                return Err(error);
            }
            Ok(None) => break,
            Err(_) => {
                let error = Error::other("download stalled with no data");
                drop(writer);
                record_transfer_error(&route, class, &error);
                return Err(error);
            }
        }
    }
    writer.flush().await?;
    writer.sync_all().await?;
    drop(writer);
    if done != expected {
        return Err(Error::other("tail hedge incomplete"));
    }
    let elapsed = body_started.elapsed();
    if !elapsed.is_zero() {
        health::record_transfer_success(&route, class, done, elapsed);
        health::record_breaker_success(&route, class);
    }
    cleanup.armed = false;
    drop(cleanup);
    Ok(path)
}

#[allow(clippy::too_many_arguments)]
async fn race_tail_segment(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    partial: &Path,
    seg: &segment::Segment,
    seg_path: &Path,
    start: u64,
    end: u64,
    route_offset: usize,
) -> Result<u64> {
    let expected = end.saturating_sub(start);
    let first = tail_candidate(client, files, spec, partial, seg, start, end, 0, route_offset);
    let second = tail_candidate(
        client,
        files,
        spec,
        partial,
        seg,
        start,
        end,
        1,
        route_offset.saturating_add(1),
    );
    tokio::pin!(first, second);
    let winner = tokio::select! {
        result = &mut first => match result {
            Ok(path) => path,
            Err(error) => match second.await {
                Ok(path) => path,
                Err(_) => return Err(error),
            },
        },
        result = &mut second => match result {
            Ok(path) => path,
            Err(error) => match first.await {
                Ok(path) => path,
                Err(_) => return Err(error),
            },
        },
    };
    let _cleanup = TempCleanup {
        files: files.clone(),
        path: winner.clone(),
        armed: true,
    };
    let mut reader = tokio::fs::File::from_std(files.open(&winner)?);
    let mut writer = files.open_download_part(seg_path, true).await?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut copied = 0u64;
    loop {
        let read = reader.read(&mut buf).await?;
        if read == 0 {
            break;
        }
        writer.write_all(&buf[..read]).await?;
        copied += read as u64;
    }
    writer.flush().await?;
    writer.sync_all().await?;
    drop(writer);
    drop(reader);
    if copied != expected {
        return Err(Error::other("tail hedge incomplete"));
    }
    Ok(copied)
}

#[allow(clippy::too_many_arguments)]
async fn fetch_segment_once(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    partial: &Path,
    seg: &segment::Segment,
    seg_path: &Path,
    have: u64,
    expected: u64,
    total: u64,
    reported: &AtomicU64,
    on_bytes: ByteHook<'_>,
    route_offset: usize,
    avoid: &mut Vec<String>,
    hedges: &mut u32,
    routes: &[mirror::Route],
    can_split: bool,
) -> Result<()> {
    let Ok(_stream_slot) = SEGMENT_STREAMS.acquire().await else {
        return Err(Error::other("download streams busy"));
    };
    let class = mirror::resource_class(&spec.url);
    let start = seg.start + have;
    let (response, route) = send_download_range(
        client,
        &spec.url,
        start,
        Some(seg.end.saturating_sub(1)),
        route_offset,
        avoid,
        Some(routes),
    )
    .await?;
    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        files.remove_file_if_exists(seg_path)?;
        let current = reported.load(Ordering::Relaxed);
        reported.fetch_sub(have.min(current), Ordering::Relaxed);
        if let Some(hook) = on_bytes {
            hook(reported.load(Ordering::Relaxed).min(total));
        }
        return Err(Error::HttpStatus(status));
    }
    if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(Error::HttpResponse {
            status,
            message: format!("segment {} failed", seg.index),
        });
    }
    let body_started = std::time::Instant::now();
    let mut writer = files.open_download_part(seg_path, have > 0).await?;
    let mut stream = response.bytes_stream();
    let mut slow = SlowGuard::for_segment();
    let mut done = 0u64;
    let mut last_chunk_at = std::time::Instant::now();
    loop {
        let seg_done = have + done;
        let remaining = expected.saturating_sub(seg_done);
        let tail = remaining > 0 && remaining <= hedge_window(total);
        let poll = if tail { HEDGE_POLL } else { SEGMENT_IDLE_TIMEOUT };
        match tokio::time::timeout(poll, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                writer.write_all(&chunk).await?;
                done += chunk.len() as u64;
                last_chunk_at = std::time::Instant::now();
                let now = reported.fetch_add(chunk.len() as u64, Ordering::Relaxed)
                    + chunk.len() as u64;
                if let Some(hook) = on_bytes {
                    hook(now.min(total));
                }
                let remaining = expected.saturating_sub(have + done);
                match slow.on_chunk(chunk.len() as u64, remaining) {
                    SlowDecision::Continue => {}
                    SlowDecision::Idle => {
                        avoid.push(route.url.clone());
                        drop(writer);
                        let error = Error::other("download stalled with no data");
                        record_transfer_error(&route, class, &error);
                        return Err(error);
                    }
                    SlowDecision::Probe { bytes_per_second } => {
                        if faster_route(client, spec, &route.url, bytes_per_second, remaining)
                            .await
                            .is_some()
                        {
                            avoid.push(route.url.clone());
                            drop(writer);
                            health::record_failure(&route, class, None);
                            return Err(Error::other("download too slow"));
                        }
                        if can_split && remaining >= SPLIT_MIN_REMAINING {
                            writer.flush().await?;
                            drop(writer);
                            return Err(Error::other(SEGMENT_SPLIT_REQUEST));
                        }
                        slow.commit();
                    }
                }
            }
            Ok(Some(Err(error))) => {
                let error = Error::Http(error);
                drop(writer);
                record_transfer_error(&route, class, &error);
                return Err(error);
            }
            Ok(None) => break,
            Err(_) => {
                if tail && *hedges < MAX_HEDGES {
                    if let Ok(_slot) = TAIL_HEDGE_SLOTS.try_acquire() {
                        *hedges += 1;
                        writer.flush().await?;
                        writer.sync_all().await?;
                        drop(writer);
                        let hedge_start = seg.start + have + done;
                        let hedge_end = seg.end;
                        match race_tail_segment(
                            client,
                            files,
                            spec,
                            partial,
                            seg,
                            seg_path,
                            hedge_start,
                            hedge_end,
                            route_offset,
                        )
                        .await
                        {
                            Ok(added) => {
                                let now = reported.fetch_add(added, Ordering::Relaxed) + added;
                                if let Some(hook) = on_bytes {
                                    hook(now.min(total));
                                }
                                tracing::debug!(
                                    seg = seg.index,
                                    range_start = hedge_start,
                                    range_end = hedge_end,
                                    "tail hedge won"
                                );
                                return Ok(());
                            }
                            Err(error) => {
                                tracing::debug!(
                                    seg = seg.index,
                                    error = %error,
                                    "tail hedge failed"
                                );
                                avoid.push(route.url.clone());
                                return Err(error);
                            }
                        }
                    }
                }
                if last_chunk_at.elapsed() < SEGMENT_IDLE_TIMEOUT {
                    continue;
                }
                let error = Error::other("download stalled with no data");
                drop(writer);
                record_transfer_error(&route, class, &error);
                avoid.push(route.url.clone());
                return Err(error);
            }
        }
    }
    writer.flush().await?;
    writer.sync_all().await?;
    drop(writer);

    let now = segment::downloaded(files, partial, seg);
    if now <= have {
        return Err(Error::other(format!(
            "segment {} made no progress",
            seg.index
        )));
    }
    if now > expected {
        return Err(Error::SizeMismatch {
            path: spec.dest.display().to_string(),
            expected,
            actual: now,
        });
    }
    if now >= expected && done > 0 {
        let elapsed = body_started.elapsed();
        if !elapsed.is_zero() {
            health::record_transfer_success(&route, class, done, elapsed);
            health::record_breaker_success(&route, class);
        }
    }
    Ok(())
}

async fn reuse_global(files: &FileManager, spec: &DownloadSpec) -> Result<bool> {
    let class = mirror::resource_class(&spec.url);
    if !matches!(
        class,
        mirror::ResourceClass::MinecraftAsset | mirror::ResourceClass::MinecraftLibrary
    ) {
        return Ok(false);
    }
    let Ok(parsed) = reqwest::Url::parse(&spec.url) else {
        return Ok(false);
    };
    let relative = parsed.path().trim_start_matches('/').to_string();
    let candidate = match class {
        mirror::ResourceClass::MinecraftAsset => {
            let stripped =
                relative.strip_prefix("assets/").unwrap_or(&relative).to_string();
            files.paths().assets_objects().join(stripped)
        }
        _ => files.paths().libraries().join(relative),
    };
    if !files.is_file(&candidate).unwrap_or(false) {
        return Ok(false);
    }
    copy_verified(files, &candidate, &spec.dest, spec.sha1.as_deref(), spec.size).await?;
    Ok(true)
}

const ASSET_SEGMENT_THRESHOLD: u64 = 4 * 1024 * 1024;

fn segment_threshold(class: mirror::ResourceClass) -> u64 {
    match class {
        mirror::ResourceClass::MinecraftAsset => ASSET_SEGMENT_THRESHOLD,
        _ => segment::THRESHOLD,
    }
}

async fn download_once(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    on_bytes: ByteHook<'_>,
    route_offset: usize,
) -> Result<bool> {
    if already_valid(files, spec).await {
        if let Some(hook) = on_bytes {
            hook(spec.size.unwrap_or_else(|| {
                files
                    .metadata(&spec.dest)
                    .map(|metadata| metadata.len())
                    .unwrap_or(0)
            }));
        }
        tracing::trace!(dest = %spec.dest.display(), "already on disk, skipped");
        return Ok(false);
    }

    if reuse_global(files, spec).await? {
        tracing::trace!(dest = %spec.dest.display(), "reused from global store");
        return Ok(true);
    }

    let threshold = segment_threshold(mirror::resource_class(&spec.url));
    if spec.size.is_none_or(|size| size < threshold) {
        return download_small(client, files, spec, on_bytes, route_offset).await;
    }

    if let Some(size) = spec.size {
        // 大文件无条件分段，避免镜像变慢时锁死单流
        let force_segment = size >= SEGMENT_ALWAYS_THRESHOLD;
        let domestic = !force_segment && {
            let mode = client.source_mode();
            let mut routes = mirror::resolve_routes(&spec.url, mode);
            health::sort_routes(&mut routes, mirror::resource_class(&spec.url), mode);
            routes
                .first()
                .is_some_and(|route| mirror::is_domestic(&route.url))
        };
        let range_possible = {
            let mode = client.source_mode();
            let routes = mirror::resolve_routes(&spec.url, mode);
            routes.iter().any(range_allowed)
        };
        if !domestic && range_possible {
            let class = mirror::resource_class(&spec.url);
            let max_segments = if class == mirror::ResourceClass::MinecraftAsset {
                segment::ASSET_MAX_SEGMENTS
            } else {
                segment::MAX_SEGMENTS
            };
            let segments = segment::plan_limited(size, client.download_concurrency(), max_segments);
            if !segments.is_empty() {
                match download_segmented(
                    client,
                    files,
                    spec,
                    &segments,
                    on_bytes,
                    route_offset,
                )
                .await
                {
                    Ok(done) => return Ok(done),
                    Err(error) if is_range_failure(&error) => {
                        let partial = partial_path(&spec.dest);
                        for seg in &segments {
                            let _ = files.remove_file_if_exists(&segment::path(&partial, seg));
                        }
                        tracing::debug!(
                            url = %spec.url,
                            error = %error,
                            "segmented download unsupported, falling back to single stream"
                        );
                    }
                    Err(error) => return Err(error),
                }
            }
        }
    }

    let partial = partial_path(&spec.dest);
    let mut offset = partial_len(files, &partial);
    if spec.size.is_some_and(|expected| offset > expected) {
        files.remove_file_if_exists(&partial)?;
        offset = 0;
    }
    if spec.size == Some(offset) && offset > 0 {
        match verify_partial(files, &partial, spec).await {
            Ok(_) => {
                files.remove_file_if_exists(&spec.dest)?;
                files.commit_download_part(&partial, &spec.dest).await?;
                if let Some(hook) = on_bytes {
                    hook(offset);
                }
                return Ok(true);
            }
            Err(Error::Checksum { .. }) => {
                files.remove_file_if_exists(&partial)?;
                offset = 0;
            }
            Err(error) => return Err(error),
        }
    }
    if offset > 0 {
        let mode = client.source_mode();
        let routes = mirror::resolve_routes(&spec.url, mode);
        if !routes.iter().any(range_allowed) {
            files.remove_file_if_exists(&partial)?;
            offset = 0;
        }
    }

    if let Some(hook) = on_bytes {
        hook(offset);
    }
    let (response, route) = loop {
        let (response, route) = send_download_request(client, &spec.url, offset, route_offset).await?;
        if offset == 0 {
            let response = response.error_for_status()?;
            if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                let valid = response_range(&response).is_some_and(|range| {
                    range.start == 0
                        && spec
                            .size
                            .is_none_or(|expected| range.total == Some(expected))
                });
                if !valid {
                    return Err(Error::other(
                        "server returned an invalid partial download response",
                    ));
                }
            }
            break (response, route);
        }
        if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            let valid = response_range(&response).is_some_and(|range| {
                range.start == offset
                    && spec
                        .size
                        .is_none_or(|expected| range.total == Some(expected))
            });
            if valid {
                break (response, route);
            }
        } else if response.status().is_success() {
            files.remove_file_if_exists(&partial)?;
            offset = 0;
            if let Some(hook) = on_bytes {
                hook(0);
            }
            break (response, route);
        } else if response.status() != reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            break (response.error_for_status()?, route);
        }
        files.remove_file_if_exists(&partial)?;
        offset = 0;
        if let Some(hook) = on_bytes {
            hook(0);
        }
    };

    let expected_response = spec.size.map(|expected| expected.saturating_sub(offset));
    if let (Some(expected), Some(actual)) = (expected_response, response.content_length()) {
        if actual != expected {
            return Err(Error::SizeMismatch {
                path: spec.dest.display().to_string(),
                expected: spec.size.unwrap_or(expected),
                actual: offset + actual,
            });
        }
    }
    let use_live_hash = offset == 0;
    let class = mirror::resource_class(&spec.url);
    let transfer_start = offset;
    let body_started = std::time::Instant::now();
    let mut stream = response.bytes_stream();
    let mut writer = files.open_download_part(&partial, offset > 0).await?;
    let mut downloaded = offset;
    let mut live = LiveHash::new(spec);
    let mut slow = SlowGuard::new();
    let mut last_progress = std::time::Instant::now();

    loop {
        let next = tokio::time::timeout(HEDGE_POLL, stream.next()).await;
        match next {
            Ok(Some(Ok(chunk))) => {
                downloaded += chunk.len() as u64;
                last_progress = std::time::Instant::now();
                if let Some(expected) = spec.size {
                    if downloaded > expected {
                        return Err(Error::SizeMismatch {
                            path: spec.dest.display().to_string(),
                            expected,
                            actual: downloaded,
                        });
                    }
                }
                writer.write_all(&chunk).await?;
                if use_live_hash {
                    live.update(&chunk);
                }
                let remaining = spec
                    .size
                    .map(|total| total.saturating_sub(downloaded))
                    .unwrap_or(0);
                match slow.on_chunk(chunk.len() as u64, remaining) {
                    SlowDecision::Continue => {}
                    SlowDecision::Idle => {
                        return Err(Error::other("download stalled with no data"));
                    }
                    SlowDecision::Probe { bytes_per_second } => {
                        if faster_route(client, spec, &spec.url, bytes_per_second, remaining)
                            .await
                            .is_some()
                        {
                            return Err(Error::other("download too slow"));
                        }
                        slow.commit();
                    }
                }
                if let Some(hook) = on_bytes {
                    hook(downloaded);
                }
            }
            Ok(Some(Err(error))) => return Err(Error::Http(error)),
            Ok(None) => break,
            Err(_) => {
                if last_progress.elapsed() >= slow.idle_timeout() {
                    slow.on_idle();
                    return Err(Error::other("download stalled with no data"));
                }
                let tail = spec.size.is_some_and(|total| {
                    let remaining = total.saturating_sub(downloaded);
                    remaining > 0 && remaining <= hedge_window(total)
                });
                if tail {
                    return Err(tail_stall());
                }
            }
        }
    }
    writer.flush().await?;
    writer.sync_all().await?;
    drop(writer);

    if use_live_hash {
        live.verify(spec, &partial)?;
    } else {
        verify_partial(files, &partial, spec).await?;
    }
    files.remove_file_if_exists(&spec.dest)?;
    files.commit_download_part(&partial, &spec.dest).await?;
    let sent = downloaded.saturating_sub(transfer_start);
    if sent > 0 {
        let elapsed = body_started.elapsed();
        if !elapsed.is_zero() {
            health::record_transfer_success(&route, class, sent, elapsed);
            health::record_breaker_success(&route, class);
        }
    }
    tracing::trace!(url = %spec.url, dest = %spec.dest.display(), "downloaded");
    Ok(true)
}

fn deduplicate_specs(specs: Vec<DownloadSpec>) -> Result<Vec<DownloadSpec>> {
    let mut unique: HashMap<PathBuf, DownloadSpec> = HashMap::with_capacity(specs.len());
    for spec in specs {
        if let Some(existing) = unique.get(&spec.dest) {
            if existing.url != spec.url
                || existing.sha1 != spec.sha1
                || existing.sha256 != spec.sha256
                || existing.size != spec.size
            {
                return Err(Error::other(format!(
                    "conflicting downloads target {}",
                    spec.dest.display()
                )));
            }
            continue;
        }
        unique.insert(spec.dest.clone(), spec);
    }
    let mut specs: Vec<_> = unique.into_values().collect();
    specs.sort_by(|left, right| left.dest.cmp(&right.dest));
    Ok(specs)
}

const PROBE_MAX_HOSTS: usize = 3;
const PROBE_CONCURRENCY: usize = 2;
const DNS_PREWARM_CONCURRENCY: usize = 8;
const DNS_PREWARM_TIMEOUT: Duration = Duration::from_secs(10);

fn spawn_dns_prewarm(hosts: Vec<String>) {
    if hosts.is_empty() {
        return;
    }
    tokio::spawn(async move {
        stream::iter(hosts)
            .map(|host| async move {
                let _ = tokio::time::timeout(
                    DNS_PREWARM_TIMEOUT,
                    tokio::net::lookup_host((host.as_str(), 443)),
                )
                .await;
            })
            .buffer_unordered(DNS_PREWARM_CONCURRENCY)
            .for_each(|_| async {})
            .await;
    });
}

/// 提前建立下载连接并预热连接池
pub fn preconnect(client: &NetworkManager, urls: &[String]) {
    if urls.is_empty() {
        return;
    }
    let mode = client.source_mode();
    let mut targets: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for url in urls {
        for route in mirror::resolve_routes(url, mode) {
            let host = mirror::host_of(&route.url);
            if seen.insert(host) {
                targets.push(route.url);
            }
        }
    }
    if targets.is_empty() {
        return;
    }
    let http = client.download_h2_client();
    tokio::spawn(async move {
        let tasks = targets.into_iter().map(|url| {
            let http = http.clone();
            async move {
                let request = http
                    .get(&url)
                    .header(reqwest::header::RANGE, "bytes=0-0")
                    .header(reqwest::header::ACCEPT_ENCODING, "identity")
                    .timeout(PRECONNECT_TIMEOUT);
                let ok = tokio::time::timeout(PRECONNECT_TIMEOUT, async {
                    let response = request.send().await.ok()?;
                    if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                        // 读完 1 字节让连接回池
                        let _ = response.bytes().await.ok()?;
                        Some(())
                    } else {
                        // 忽略 Range 的源不读 body，避免拉整文件
                        response.status().is_success().then_some(())
                    }
                })
                .await
                .ok()
                .flatten()
                .is_some();
                (url, ok)
            }
        });
        let results = stream::iter(tasks)
            .buffer_unordered(8)
            .collect::<Vec<_>>()
            .await;
        for (url, ok) in results {
            tracing::debug!(url = %url, ok, "download preconnect");
        }
    });
}

fn spawn_warmup(client: &NetworkManager, specs: &[DownloadSpec]) {
    let urls: Vec<String> = specs.iter().map(|spec| spec.url.clone()).collect();
    preconnect(client, &urls);
    let mode = client.source_mode();
    let mut seen = std::collections::HashSet::new();
    let mut hosts: Vec<String> = Vec::new();
    let mut probes: Vec<(mirror::ResourceClass, mirror::Route, health::ProbeGuard)> = Vec::new();
    for spec in specs {
        let routes = mirror::resolve_routes(&spec.url, mode);
        let mut first: Option<mirror::Route> = None;
        for route in &routes {
            let host = mirror::host_of(&route.url);
            if seen.insert(host.clone()) {
                hosts.push(host);
            }
            if first.is_none() {
                first = Some(route.clone());
            }
        }
        if probes.len() >= PROBE_MAX_HOSTS {
            continue;
        }
        let Some(route) = first else {
            continue;
        };
        let class = mirror::resource_class(&spec.url);
        let host = mirror::host_of(&route.url);
        let Some(guard) = health::try_claim_probe(&route, class) else {
            tracing::debug!(host = %host, class = class.as_str(), "endpoint probe skipped");
            continue;
        };
        probes.push((class, route, guard));
    }
    spawn_dns_prewarm(hosts);
    if probes.is_empty() {
        return;
    }
    let http = client.download_client();
    tokio::spawn(async move {
        let results = stream::iter(probes)
            .map(|(class, route, guard)| {
                let http = http.clone();
                let host = mirror::host_of(&route.url);
                let source = route.source.as_str();
                async move {
                    let _keep = guard;
                    match probe::probe_speed(&http, &route.url).await {
                        Some(rate) => {
                            tracing::info!(
                                host = %host,
                                source = %source,
                                class = class.as_str(),
                                rate_kbps = (rate / 1024.0) as u64,
                                "endpoint probe ok"
                            );
                            health::set_throughput(&route, class, rate)
                        }
                        None => {
                            tracing::info!(
                                host = %host,
                                source = %source,
                                class = class.as_str(),
                                "endpoint probe failed"
                            );
                            health::record_failure(&route, class, None)
                        }
                    }
                }
            })
            .buffer_unordered(PROBE_CONCURRENCY)
            .count()
            .await;
        tracing::info!(results, "endpoint probe done");
    });
}

#[derive(Debug, Default)]
pub struct DownloadBatchReport {
    pub failed: Vec<(PathBuf, String)>,
}

#[allow(clippy::too_many_arguments)]
pub async fn download_many_cancellable<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    concurrency: usize,
    on_progress: F,
    cancel: Option<CancellationToken>,
    written: Option<&std::sync::Mutex<Vec<PathBuf>>>,
    on_retry: RetryHook<'_>,
) -> Result<()>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    let report = download_many_inner(
        client, files, specs, concurrency, on_progress, cancel, written, on_retry, None,
    )
    .await?;
    if let Some((path, error)) = report.failed.first() {
        return Err(Error::other(format!(
            "{} 个文件下载失败（例如 {}：{error}）",
            report.failed.len(),
            path.display()
        )));
    }
    Ok(())
}

/// 文件下载成功回调
pub type FileSuccessHook<'a> = Option<&'a (dyn Fn(&DownloadSpec) + Send + Sync)>;

#[allow(clippy::too_many_arguments)]
pub async fn download_many_reporting<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    concurrency: usize,
    on_progress: F,
    cancel: Option<CancellationToken>,
    written: Option<&std::sync::Mutex<Vec<PathBuf>>>,
    on_retry: RetryHook<'_>,
) -> Result<DownloadBatchReport>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    download_many_reporting_with_success(
        client, files, specs, concurrency, on_progress, cancel, written, on_retry, None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn download_many_reporting_with_success<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    concurrency: usize,
    on_progress: F,
    cancel: Option<CancellationToken>,
    written: Option<&std::sync::Mutex<Vec<PathBuf>>>,
    on_retry: RetryHook<'_>,
    on_success: FileSuccessHook<'_>,
) -> Result<DownloadBatchReport>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    download_many_inner(
        client, files, specs, concurrency, on_progress, cancel, written, on_retry, on_success,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn download_many_inner<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    concurrency: usize,
    on_progress: F,
    cancel: Option<CancellationToken>,
    written: Option<&std::sync::Mutex<Vec<PathBuf>>>,
    on_retry: RetryHook<'_>,
    on_success: FileSuccessHook<'_>,
) -> Result<DownloadBatchReport>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    let started = std::time::Instant::now();
    let specs = deduplicate_specs(specs)?;
    spawn_warmup(client, &specs);
    let total = specs.len();
    let total_bytes: u64 = specs.iter().filter_map(|s| s.size).sum();
    let asset_batch = specs
        .iter()
        .all(|spec| mirror::resource_class(&spec.url) == mirror::ResourceClass::MinecraftAsset);
    let batch_concurrency = if asset_batch && total > 32 {
        ASSET_BATCH_CONCURRENCY
    } else {
        concurrency
    };
    tracing::debug!(total, total_bytes, concurrency = batch_concurrency, "download batch started");
    let completed = AtomicUsize::new(0);
    let done_bytes = AtomicU64::new(0);
    let cancel_ref = &cancel;
    let mut pending = specs;
    let mut failed: Vec<(PathBuf, String)> = Vec::new();
    let mut last_limit = batch_concurrency.max(1).min(ADAPT_MAX);
    let mut pass = 0usize;
    while !pending.is_empty() {
        if cancel
            .as_ref()
            .is_some_and(|token| token.is_cancelled())
        {
            return Err(Error::Cancelled);
        }
        if pass > 0 {
            let delay = BATCH_RETRY_DELAYS[pass - 1];
            tracing::warn!(
                pass = pass + 1,
                files = pending.len(),
                delay_ms = delay.as_millis() as u64,
                "retrying failed downloads"
            );
            tokio::time::sleep(delay).await;
        }
        let (pass_failed, limit) = run_batch_pass(
            client,
            files,
            std::mem::take(&mut pending),
            total,
            total_bytes,
            batch_concurrency,
            &completed,
            &done_bytes,
            &on_progress,
            cancel_ref,
            written,
            on_retry,
            on_success,
        )
        .await?;
        last_limit = limit;
        let allow_retry = pass < BATCH_RETRY_DELAYS.len();
        let (retryable, terminal) = split_failed_downloads(pass_failed, allow_retry);
        failed.extend(terminal);
        pending = retryable;
        pass += 1;
    }
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    tracing::info!(
        total,
        total_bytes,
        failures = failed.len(),
        elapsed_ms = (elapsed * 1000.0) as u64,
        concurrency = last_limit,
        "download batch finished"
    );
    health::flush();
    Ok(DownloadBatchReport { failed })
}

fn split_failed_downloads(
    failed: Vec<(DownloadSpec, Error)>,
    allow_retry: bool,
) -> (Vec<DownloadSpec>, Vec<(PathBuf, String)>) {
    let mut retryable = Vec::new();
    let mut terminal = Vec::new();
    for (spec, error) in failed {
        if allow_retry && is_retryable(&error) {
            retryable.push(spec);
        } else {
            terminal.push((spec.dest, error.to_string()));
        }
    }
    (retryable, terminal)
}

#[allow(clippy::too_many_arguments)]
async fn run_batch_pass<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    total: usize,
    total_bytes: u64,
    concurrency: usize,
    completed: &AtomicUsize,
    done_bytes: &AtomicU64,
    on_progress: &F,
    cancel: &Option<CancellationToken>,
    written: Option<&std::sync::Mutex<Vec<PathBuf>>>,
    on_retry: RetryHook<'_>,
    on_success: FileSuccessHook<'_>,
) -> Result<(Vec<(DownloadSpec, Error)>, usize)>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    let started = std::time::Instant::now();
    let failed_sink = std::sync::Mutex::new(Vec::<(DownloadSpec, Error)>::new());
    let sink = &failed_sink;

    let base_concurrency = concurrency.max(1).min(ADAPT_MAX);
    let mut limit = base_concurrency;
    let mut baseline = 0.0_f64;
    let mut seen_failures = 0usize;
    let mut pressure_windows = 0u32;
    let mut last_bytes = 0u64;
    let mut last_sample_at = started;

    let mut pending = specs.into_iter();
    let mut in_flight: FuturesUnordered<
        Pin<Box<dyn Future<Output = Result<()>> + Send + '_>>,
    > = FuturesUnordered::new();
    let period = ADAPT_SAMPLE_INTERVAL;
    let mut ticker =
        tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        while in_flight.len() < limit {
            let Some(spec) = pending.next() else {
                break;
            };
            let task: Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> = Box::pin(
                run_download_task(
                    client, files, spec, total, total_bytes, completed, done_bytes, sink,
                    on_progress, cancel, written, on_retry, on_success,
                ),
            );
            in_flight.push(task);
        }
        if in_flight.is_empty() {
            break;
        }
        let active = in_flight.len();
        tokio::select! {
            Some(result) = in_flight.next() => {
                result?;
            }
            _ = ticker.tick() => {
                let now_bytes = done_bytes.load(Ordering::Relaxed);
                let elapsed = last_sample_at.elapsed().as_secs_f64();
                let delta = now_bytes.saturating_sub(last_bytes);
                last_bytes = now_bytes;
                last_sample_at = std::time::Instant::now();
                if elapsed < 1.0 {
                    continue;
                }
                let (total_failed, failures) = {
                    let sink = sink.lock().unwrap();
                    let total = sink.len();
                    let failures = sink[seen_failures.min(total)..]
                        .iter()
                        .filter(|(_, error)| congestion_failure(error))
                        .count() as u32;
                    (total, failures)
                };
                seen_failures = total_failed;
                let sample_bps = delta as f64 / elapsed;
                let saturated = active >= limit;
                let (next_limit, next_baseline) = next_concurrency(
                    base_concurrency,
                    limit,
                    baseline,
                    sample_bps,
                    failures,
                    saturated,
                    &mut pressure_windows,
                );
                baseline = next_baseline;
                if next_limit != limit {
                    tracing::debug!(
                        from = limit,
                        to = next_limit,
                        sample_bps = sample_bps as u64,
                        failures,
                        "download concurrency adjusted"
                    );
                    limit = next_limit;
                }
            }
        }
    }
    drop(in_flight);
    Ok((failed_sink.into_inner().unwrap(), limit))
}

#[allow(clippy::too_many_arguments)]
async fn run_download_task<F>(
    client: &NetworkManager,
    files: &FileManager,
    spec: DownloadSpec,
    total: usize,
    total_bytes: u64,
    completed: &AtomicUsize,
    done_bytes: &AtomicU64,
    sink: &std::sync::Mutex<Vec<(DownloadSpec, Error)>>,
    on_progress: &F,
    cancel: &Option<CancellationToken>,
    written: Option<&std::sync::Mutex<Vec<PathBuf>>>,
    on_retry: RetryHook<'_>,
    on_success: FileSuccessHook<'_>,
) -> Result<()>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    if let Some(token) = cancel {
        if token.is_cancelled() {
            return Err(Error::Cancelled);
        }
    }
    let name = spec
        .dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let reported = AtomicU64::new(0);
    let report_bytes = |bytes: u64| {
        if spec.size.is_none() {
            return;
        }
        let previous = reported.swap(bytes, Ordering::Relaxed);
        let aggregate = if bytes >= previous {
            done_bytes.fetch_add(bytes - previous, Ordering::Relaxed) + bytes - previous
        } else {
            done_bytes.fetch_sub(previous - bytes, Ordering::Relaxed) - (previous - bytes)
        };
        on_progress(DownloadProgress {
            completed: completed.load(Ordering::Relaxed),
            total,
            downloaded_bytes: aggregate,
            total_bytes,
            current: name.clone(),
        });
    };
    let result = match cancel {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => return Err(Error::Cancelled),
            result = download_one_reporting(client, files, &spec, on_retry, Some(&report_bytes)) => result,
        },
        None => download_one_reporting(client, files, &spec, on_retry, Some(&report_bytes)).await,
    };
    let created = match result {
        Ok(created) => created,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(error) => {
            tracing::warn!(url = %spec.url, error = %error, "download failed");
            sink.lock()
                .unwrap()
                .push((spec, error));
            on_progress(DownloadProgress {
                completed: completed.load(Ordering::Relaxed),
                total,
                downloaded_bytes: done_bytes.load(Ordering::Relaxed),
                total_bytes,
                current: name,
            });
            return Ok(());
        }
    };
    if created {
        if let Some(sink) = written {
            sink.lock().unwrap().push(spec.dest.clone());
        }
        if let Some(hook) = on_success {
            hook(&spec);
        }
    }
    let c = completed.fetch_add(1, Ordering::Relaxed) + 1;
    let expected = spec.size.unwrap_or(0);
    let previous = reported.swap(expected, Ordering::Relaxed);
    let b = if expected >= previous {
        done_bytes.fetch_add(expected - previous, Ordering::Relaxed) + expected - previous
    } else {
        done_bytes.fetch_sub(previous - expected, Ordering::Relaxed) - (previous - expected)
    };
    on_progress(DownloadProgress {
        completed: c,
        total,
        downloaded_bytes: b,
        total_bytes,
        current: name,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{sha1_hex, *};

    fn network() -> NetworkManager {
        NetworkManager::new()
    }

    fn files(root: &std::path::Path) -> FileManager {
        FileManager::new(crate::paths::Paths::plain(root.to_path_buf())).unwrap()
    }

    fn read_request(socket: &mut std::net::TcpStream) -> String {
        let mut request = [0_u8; 2048];
        let read = std::io::Read::read(socket, &mut request).unwrap();
        String::from_utf8_lossy(&request[..read]).into_owned()
    }

    fn clear_loopback_state() {
        let host = "127.0.0.1";
        super::NO_RANGE.lock().unwrap().remove(host);
        super::H1_PREF.lock().unwrap().remove(host);
        super::BODY_ERRORS.lock().unwrap().remove(host);
        super::health::reset_host(host);
    }

    #[tokio::test]
    async fn verified_copies_reject_corrupt_manual_files() {
        let dir = std::env::temp_dir().join(format!("mccsjs-manual-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.jar");
        let destination = dir.join("installed.jar");
        std::fs::write(&source, b"correct").unwrap();
        let files = files(&dir);

        copy_verified(
            &files,
            &source,
            &destination,
            Some(&sha1_hex(b"correct")),
            Some(7),
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"correct");

        std::fs::write(&source, b"corrupt").unwrap();
        let error = copy_verified(
            &files,
            &source,
            &destination,
            Some(&sha1_hex(b"correct")),
            Some(7),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Checksum { .. }));
        assert!(!destination.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancelled_before_start_downloads_nothing() {
        let dir = std::env::temp_dir().join(format!("mccsjs-cancel-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let token = CancellationToken::new();
        token.cancel();

        let written = std::sync::Mutex::new(Vec::new());
        let specs = vec![DownloadSpec {
            url: "http://127.0.0.1:1/never".into(),
            dest: dir.join("never.jar"),
            sha1: None,
            sha256: None,
            size: None,
        }];

        let network = network();
        let files = files(&dir);
        let result = download_many_cancellable(
            &network,
            &files,
            specs,
            2,
            |_| {},
            Some(token),
            Some(&written),
            None,
        )
        .await;

        assert!(
            matches!(result, Err(Error::Cancelled)),
            "expected pre-cancelled batch to stop, got {result:?}"
        );
        assert!(written.lock().unwrap().is_empty());
        assert!(!dir.join("never.jar").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_is_never_retried() {
        assert!(!is_retryable(&Error::Cancelled));
    }

    #[test]
    fn all_terminal_sources_stop_retrying_immediately() {
        let error = Error::other(super::ALL_SOURCES_TERMINAL);
        assert!(super::is_all_terminal(&error));
        assert!(!is_retryable(&error));
        assert_eq!(super::classify_failure(&error), super::FailureAction::Fatal);
        assert!(!super::is_range_failure(&error));
    }

    #[tokio::test]
    async fn attempt_order_drops_all_terminal_routes() {
        use super::mirror::RouteSource;
        let routes = vec![
            mirror::Route {
                url: "https://term-a.invalid/dead.jar".into(),
                source: RouteSource::Official,
                range: true,
            },
            mirror::Route {
                url: "https://term-b.invalid/dead.jar".into(),
                source: RouteSource::Bmclapi,
                range: true,
            },
        ];
        for route in &routes {
            health::record_terminal_failure(route, reqwest::StatusCode::FORBIDDEN);
        }
        let order = super::attempt_order(&routes, mirror::ResourceClass::CurseForge, 0).await;
        assert!(
            order.is_empty(),
            "all-terminal routes must not be resurrected, got {order:?}"
        );
    }

    #[tokio::test]
    async fn attempt_order_keeps_healthy_alternate_when_primaries_terminal() {
        use super::mirror::RouteSource;
        let primary = mirror::Route {
            url: "https://term-c.invalid/dead-alt.jar".into(),
            source: RouteSource::Official,
            range: true,
        };
        let backup = mirror::Route {
            url: "https://cdn.modrinth.com/data/abc/versions/xyz/dead-alt.jar".into(),
            source: RouteSource::Alternate,
            range: true,
        };
        health::record_terminal_failure(&primary, reqwest::StatusCode::FORBIDDEN);
        let routes = vec![primary, backup];
        let order = super::attempt_order(&routes, mirror::ResourceClass::CurseForge, 0).await;
        assert_eq!(order, vec![1], "only the healthy alternate must remain");
    }

    #[test]
    fn corrupt_bodies_are_retried_but_disk_errors_are_not() {
        assert!(is_retryable(&Error::Checksum {
            path: "a.jar".into(),
            expected: "x".into(),
            actual: "y".into(),
        }));
        assert!(!is_retryable(&Error::Io(std::io::Error::other(
            "disk full"
        ))));
        assert!(!is_retryable(&Error::other("nope")));
    }

    #[test]
    fn incomplete_bodies_are_retried() {
        assert!(is_retryable(&Error::SizeMismatch {
            path: "a.jar".into(),
            expected: 10,
            actual: 5,
        }));
    }

    #[test]
    fn transfer_failures_keep_progress() {
        assert_eq!(
            classify_failure(&Error::other("download stalled with no data")),
            FailureAction::Retry
        );
        assert_eq!(
            classify_failure(&Error::other("download request timed out")),
            FailureAction::Retry
        );
        assert_eq!(
            classify_failure(&Error::HttpStatus(reqwest::StatusCode::FORBIDDEN)),
            FailureAction::SwitchRoute
        );
        assert_eq!(
            classify_failure(&Error::HttpStatus(reqwest::StatusCode::SERVICE_UNAVAILABLE)),
            FailureAction::SwitchRoute
        );
    }

    #[test]
    fn corruption_restarts_from_zero() {
        let corrupt = Error::Checksum {
            path: "a.jar".into(),
            expected: "x".into(),
            actual: "y".into(),
        };
        assert_eq!(classify_failure(&corrupt), FailureAction::Restart);
        let oversize = Error::SizeMismatch {
            path: "a.jar".into(),
            expected: 3,
            actual: 5,
        };
        assert_eq!(classify_failure(&oversize), FailureAction::Restart);
        let short = Error::SizeMismatch {
            path: "a.jar".into(),
            expected: 5,
            actual: 3,
        };
        assert_eq!(classify_failure(&short), FailureAction::Retry);
    }

    #[test]
    fn terminal_errors_do_not_count_as_congestion() {
        assert!(!congestion_failure(&Error::HttpStatus(
            reqwest::StatusCode::FORBIDDEN
        )));
        assert!(!congestion_failure(&Error::HttpStatus(
            reqwest::StatusCode::NOT_FOUND
        )));
        assert!(congestion_failure(&Error::HttpStatus(
            reqwest::StatusCode::TOO_MANY_REQUESTS
        )));
        assert!(congestion_failure(&Error::HttpStatus(
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        )));
        assert!(congestion_failure(&Error::other(
            "download stalled with no data"
        )));
        assert!(!congestion_failure(&Error::other(
            "all sources reject this file"
        )));
    }

    #[test]
    fn adaptive_concurrency_backs_off_on_failure() {
        let mut pressure = 0;
        let (limit, baseline) = next_concurrency(64, 64, 0.0, 1024.0, 0, true, &mut pressure);
        assert_eq!(limit, 64);
        assert_eq!(baseline, 1024.0);
        let (first, _) = next_concurrency(64, 64, 1024.0, 1024.0, 2, true, &mut pressure);
        assert_eq!(first, 64);
        let (slowed, _) = next_concurrency(64, 64, 1024.0, 1024.0, 2, true, &mut pressure);
        assert!(slowed < 64);
        assert!(slowed >= adapt_floor(64));
        let (grown, _) = next_concurrency(64, 64, 1024.0, 1200.0, 0, true, &mut pressure);
        assert_eq!(grown, 64 + ADAPT_STEP);
        let (first_drop, _) = next_concurrency(64, 64, 1024.0, 500.0, 0, true, &mut pressure);
        assert_eq!(first_drop, 64);
        let (dropped, _) = next_concurrency(64, 64, 1024.0, 500.0, 0, true, &mut pressure);
        assert!(dropped < 64);
        let (idle, _) = next_concurrency(64, 64, 1024.0, 10.0, 0, false, &mut pressure);
        assert_eq!(idle, 64);
        let mut pressure = 0;
        let mut limit = 8;
        for _ in 0..8 {
            limit = next_concurrency(8, limit, 1024.0, 0.0, 2, true, &mut pressure).0;
        }
        assert_eq!(limit, adapt_floor(8));
    }

    #[test]
    fn retry_delay_grows_then_settles() {
        assert!(retry_delay(1) < retry_delay(2));
        assert!(retry_delay(2) < retry_delay(3));
        assert_eq!(retry_delay(30), RETRY_CEILING);
    }

    #[tokio::test]
    async fn a_dead_host_is_retried_before_giving_up() {
        let started = std::time::Instant::now();
        let spec = DownloadSpec {
            url: "http://127.0.0.1:1/gone".into(),
            dest: std::env::temp_dir().join("mccsjs-retry-probe.jar"),
            sha1: None,
            sha256: None,
            size: None,
        };
        let files = files(std::env::temp_dir().as_path());
        let network = network();
        network
            .reconfigure(&crate::config::LauncherSettings {
                max_retries: 2,
                ..Default::default()
            })
            .unwrap();
        let result = download_one(&network, &files, &spec).await;
        let message = result.unwrap_err().to_string();

        let expected = retry_round_budget(network.attempts(), 1).0;
        assert!(
            message.contains(&format!("after {expected} attempts")),
            "error should report the retries, got: {message}"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(500),
            "should have backed off between attempts, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn downloads_default_to_ten_attempts() {
        assert_eq!(network().attempts(), 10);
        assert_eq!(crate::config::default_max_retries(), 10);
    }

    #[tokio::test]
    async fn cancelling_mid_flight_aborts_the_remaining_queue() {
        let dir = std::env::temp_dir().join(format!("mccsjs-midflight-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let token = CancellationToken::new();

        let specs: Vec<DownloadSpec> = (0..8)
            .map(|i| DownloadSpec {
                url: "http://10.255.255.1/hang".into(),
                dest: dir.join(format!("f{i}.jar")),
                sha1: None,
                sha256: None,
                size: None,
            })
            .collect();

        let cancel = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            cancel.cancel();
        });

        let started = std::time::Instant::now();
        let network = network();
        let files = files(&dir);
        let result =
            download_many_cancellable(&network, &files, specs, 4, |_| {}, Some(token), None, None)
                .await;

        assert!(
            matches!(result, Err(Error::Cancelled)),
            "expected Cancelled, got {result:?}"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "cancel should abort in flight requests, took {:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancelling_an_active_download_preserves_its_partial_file() {
        clear_loopback_state();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            read_request(&mut socket);
            std::io::Write::write_all(
                &mut socket,
                b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
            for _ in 0..20 {
                if std::io::Write::write_all(&mut socket, &vec![b'x'; 16 * 1024]).is_err() {
                    return;
                }
                if std::io::Write::flush(&mut socket).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        });

        let dir =
            std::env::temp_dir().join(format!("mccsjs-active-cancel-{}", uuid::Uuid::new_v4()));
        let token = CancellationToken::new();
        let cancel_on_timer = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancel_on_timer.cancel();
        });
        let destination = dir.join("file.jar");

        let result = download_many_cancellable(
            &network(),
            &files(&dir),
            vec![DownloadSpec {
                url: format!("http://{address}/file"),
                dest: destination.clone(),
                sha1: None,
                sha256: None,
                size: Some(1_000_000),
            }],
            1,
            |_| {},
            Some(token),
            None,
            None,
        )
        .await;

        assert!(
            matches!(result, Err(Error::Cancelled)),
            "expected cancellation mid-flight, got {result:?}"
        );
        let saved = std::fs::read(partial_path(&destination)).unwrap();
        assert!(!saved.is_empty());
        assert!(saved.iter().all(|byte| *byte == b'x'));
        let _ = std::fs::remove_dir_all(&dir);
        clear_loopback_state();
    }

    #[tokio::test]
    async fn interrupted_transfer_resumes_from_the_saved_byte() {
        clear_loopback_state();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let first_request = read_request(&mut first);
            assert!(!first_request.to_ascii_lowercase().contains("range:"));
            std::io::Write::write_all(
                &mut first,
                b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabc",
            )
            .unwrap();
            drop(first);

            let (mut second, _) = listener.accept().unwrap();
            let second_request = read_request(&mut second);
            assert!(second_request
                .to_ascii_lowercase()
                .contains("range: bytes=3-"));
            std::io::Write::write_all(
                &mut second,
                b"HTTP/1.1 206 Partial Content\r\nContent-Length: 5\r\nContent-Range: bytes 3-7/8\r\nConnection: close\r\n\r\ndefgh",
            )
            .unwrap();
        });

        let dir = std::env::temp_dir().join(format!("mccsjs-resume-{}", uuid::Uuid::new_v4()));
        let destination = dir.join("file.jar");
        let spec = DownloadSpec {
            url: format!("http://{address}/file"),
            dest: destination.clone(),
            sha1: Some(sha1_hex(b"abcdefgh")),
            sha256: None,
            size: Some(8),
        };

        assert!(download_one(&network(), &files(&dir), &spec).await.unwrap());
        server.join().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"abcdefgh");
        assert!(!partial_path(&destination).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn persisted_partial_is_resumed_by_a_later_download() {
        clear_loopback_state();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            assert!(read_request(&mut socket)
                .to_ascii_lowercase()
                .contains("range: bytes=3-"));
            std::io::Write::write_all(
                &mut socket,
                b"HTTP/1.1 206 Partial Content\r\nContent-Length: 5\r\nContent-Range: bytes 3-7/8\r\nConnection: close\r\n\r\ndefgh",
            )
            .unwrap();
        });

        let dir =
            std::env::temp_dir().join(format!("mccsjs-persisted-resume-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("file.jar");
        std::fs::write(partial_path(&destination), b"abc").unwrap();
        let spec = DownloadSpec {
            url: format!("http://{address}/file"),
            dest: destination.clone(),
            sha1: Some(sha1_hex(b"abcdefgh")),
            sha256: None,
            size: Some(8),
        };

        assert!(download_one(&network(), &files(&dir), &spec).await.unwrap());
        server.join().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"abcdefgh");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_server_ignoring_range_restarts_without_duplicating_bytes() {
        clear_loopback_state();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            assert!(read_request(&mut socket)
                .to_ascii_lowercase()
                .contains("range: bytes=3-"));
            std::io::Write::write_all(
                &mut socket,
                b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcdefgh",
            )
            .unwrap();
        });

        let dir = std::env::temp_dir().join(format!("mccsjs-no-range-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("file.jar");
        std::fs::write(partial_path(&destination), b"abc").unwrap();
        let spec = DownloadSpec {
            url: format!("http://{address}/file"),
            dest: destination.clone(),
            sha1: Some(sha1_hex(b"abcdefgh")),
            sha256: None,
            size: Some(8),
        };

        assert!(download_one(&network(), &files(&dir), &spec).await.unwrap());
        server.join().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"abcdefgh");
        let _ = std::fs::remove_dir_all(&dir);
        clear_loopback_state();
    }

    #[test]
    fn contiguous_total_validates_coverage() {
        use segment::Segment;
        let ok = vec![Segment { index: 0, start: 0, end: 4 }, Segment { index: 1, start: 4, end: 10 }];
        assert_eq!(contiguous_total(&ok), Some(10));
        let gap = vec![Segment { index: 0, start: 0, end: 3 }, Segment { index: 1, start: 4, end: 10 }];
        assert_eq!(contiguous_total(&gap), None);
        let overlap = vec![Segment { index: 0, start: 0, end: 6 }, Segment { index: 1, start: 4, end: 10 }];
        assert_eq!(contiguous_total(&overlap), None);
        assert_eq!(contiguous_total(&[]), Some(0));
    }

    #[tokio::test]
    async fn shrunk_segment_and_split_halves_merge_in_order() {
        use segment::Segment;
        let dir = std::env::temp_dir().join(format!("mccsjs-segmerge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let fm = files(&dir);
        let partial = dir.join("m.mccsjs-part");
        let mb = 1024 * 1024u64;
        let full: Vec<u8> = (0..10 * mb).map(|i| (i % 251) as u8).collect();

        let original = Segment { index: 0, start: 0, end: 10 * mb };
        let orig_path = segment::path(&partial, &original);
        std::fs::write(&orig_path, &full[..4 * mb as usize]).unwrap();
        let shrunk = Segment { index: 0, start: 0, end: 4 * mb };
        assert_eq!(orig_path, segment::path(&partial, &shrunk));

        let first = Segment { index: 1, start: 4 * mb, end: 7 * mb };
        let second = Segment { index: 2, start: 7 * mb, end: 10 * mb };
        std::fs::write(segment::path(&partial, &first), &full[4 * mb as usize..7 * mb as usize]).unwrap();
        std::fs::write(segment::path(&partial, &second), &full[7 * mb as usize..]).unwrap();

        let mut layout = vec![first.clone(), second, shrunk];
        layout.sort_by_key(|s| s.start);
        assert_eq!(contiguous_total(&layout), Some(10 * mb));
        let merged = segment::merge(&fm, &partial, &layout).await.unwrap();
        assert_eq!(merged, 10 * mb);
        assert_eq!(std::fs::read(&partial).unwrap(), full);
        assert!(!segment::path(&partial, &first).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_segment_files_removes_only_matching_residue() {
        let dir = std::env::temp_dir().join(format!("mccsjs-segclean-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let fm = files(&dir);
        let partial = dir.join("a.jar.mccsjs-part");
        std::fs::write(&partial, b"abc").unwrap();
        std::fs::write(segment::path(&partial, &segment::Segment { index: 0, start: 0, end: 10 }), b"x").unwrap();
        std::fs::write(segment::tail_path(&partial, 0, 1), b"y").unwrap();
        let keep = dir.join("other.jar.mccsjs-part.seg0_0_10");
        std::fs::write(&keep, b"z").unwrap();

        clear_partial(&fm, &DownloadSpec {
            url: "https://example.invalid/a.jar".into(),
            dest: dir.join("a.jar"),
            sha1: None,
            sha256: None,
            size: Some(10),
        }).unwrap();

        assert!(!partial.exists());
        assert!(!segment::path(&partial, &segment::Segment { index: 0, start: 0, end: 10 }).exists());
        assert!(keep.exists(), "unrelated partial residue must be kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_destinations_are_collapsed_or_rejected() {
        let destination = PathBuf::from("same.jar");
        let spec = DownloadSpec {
            url: "https://example.invalid/file".into(),
            dest: destination.clone(),
            sha1: Some("hash".into()),
            sha256: None,
            size: Some(3),
        };
        assert_eq!(
            deduplicate_specs(vec![spec.clone(), spec.clone()])
                .unwrap()
                .len(),
            1
        );

        let mut conflict = spec.clone();
        conflict.url = "https://example.invalid/other".into();
        assert!(deduplicate_specs(vec![spec, conflict]).is_err());
    }

    #[test]
    fn content_ranges_are_strictly_parsed() {
        assert_eq!(
            parse_content_range("bytes 3-7/8"),
            Some(ContentRange {
                start: 3,
                end: 7,
                total: Some(8),
            })
        );
        assert_eq!(
            parse_content_range("bytes 3-7/*"),
            Some(ContentRange {
                start: 3,
                end: 7,
                total: None,
            })
        );
        assert_eq!(parse_content_range("bytes 7-3/8"), None);
        assert_eq!(parse_content_range("items 3-7/8"), None);
    }

    #[tokio::test]
    async fn already_valid_files_are_not_recorded_as_written() {
        let dir = std::env::temp_dir().join(format!("mccsjs-existing-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let dest = dir.join("present.jar");
        std::fs::write(&dest, b"abc").unwrap();

        let spec = DownloadSpec {
            url: "http://127.0.0.1:1/unused".into(),
            dest: dest.clone(),
            sha1: Some(sha1_hex(b"abc")),
            sha256: None,
            size: None,
        };
        let network = network();
        let files = files(&dir);
        assert!(!download_one(&network, &files, &spec).await.unwrap());

        let written = std::sync::Mutex::new(Vec::new());
        let result = download_many_cancellable(
            &network,
            &files,
            vec![spec],
            2,
            |_| {},
            None,
            Some(&written),
            None,
        )
        .await;

        assert!(result.is_ok());
        assert!(
            written.lock().unwrap().is_empty(),
            "pre-existing file must not be rollback eligible"
        );
        assert!(dest.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha1_matches_known_vector() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    #[tokio::test]
    async fn verifies_sha256_downloads() {
        let dir = std::env::temp_dir().join(format!("mccsjs-sha256-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("runtime.zip");
        std::fs::write(&destination, b"abc").unwrap();
        let mut spec = DownloadSpec {
            url: "https://example.invalid/runtime.zip".into(),
            dest: destination.clone(),
            sha1: None,
            sha256: Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into()),
            size: Some(3),
        };
        let files = files(&dir);

        assert_eq!(
            verify_partial(&files, &destination, &spec).await.unwrap(),
            3
        );
        spec.sha256 = Some("wrong".into());
        assert!(matches!(
            verify_partial(&files, &destination, &spec).await,
            Err(Error::Checksum { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switch_worthwhile_requires_clear_savings() {
        // 16KB/s 拖 10MB，候选 300KB/s 明显值得换
        assert!(super::switch_worthwhile(16 * 1024, 300 * 1024, 10 * 1024 * 1024));
        // 剩余太小就不折腾
        assert!(!super::switch_worthwhile(16 * 1024, 300 * 1024, 16 * 1024));
        // 候选不够快
        assert!(!super::switch_worthwhile(100 * 1024, 110 * 1024, 10 * 1024 * 1024));
        assert!(!super::switch_worthwhile(0, 300 * 1024, 10 * 1024 * 1024));
    }

    #[test]
    fn probe_threshold_requires_quarter_gain() {
        assert!(super::probe_significantly_faster(125, 100));
        assert!(!super::probe_significantly_faster(124, 100));
    }

    #[test]
    fn asset_segments_need_larger_files() {
        assert_eq!(
            super::segment_threshold(mirror::ResourceClass::MinecraftAsset),
            4 * 1024 * 1024
        );
        assert_eq!(
            super::segment_threshold(mirror::ResourceClass::Modrinth),
            segment::THRESHOLD
        );
    }

    #[test]
    fn transient_timeout_errors_are_retryable() {
        for message in [
            "connect timed out",
            "small download timed out",
            "download request timed out",
            "download too slow",
            "download stalled with no data",
        ] {
            assert!(
                super::is_retryable(&Error::Other(message.to_string())),
                "{message} should be retryable"
            );
        }
        assert!(!super::is_retryable(&Error::Cancelled));
        assert!(!super::is_retryable(&Error::other(
            "destination lock wait timed out"
        )));
    }

    #[test]
    fn first_byte_timeout_floors() {
        let source = Duration::from_secs(15);
        assert_eq!(
            super::effective_first_byte_timeout(source, false, true),
            Duration::from_secs(20)
        );
        let mirror_multi = super::effective_first_byte_timeout(source, true, true);
        assert!(mirror_multi >= Duration::from_secs(10));
        assert_eq!(
            super::effective_first_byte_timeout(Duration::from_secs(5), true, true),
            Duration::from_secs(10)
        );
        assert_eq!(
            super::effective_first_byte_timeout(source, true, false),
            Duration::from_secs(20)
        );
        assert_eq!(
            super::effective_first_byte_timeout(Duration::from_secs(45), false, true),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn retry_rounds_and_route_budget() {
        assert_eq!(super::retry_round_budget(10, 2), (5, 10));
        assert_eq!(super::retry_round_budget(10, 3), (5, 15));
        assert_eq!(super::retry_round_budget(1, 2), (3, 6));
        let first = super::retry_round_delay(1);
        let second = super::retry_round_delay(2);
        let third = super::retry_round_delay(3);
        assert!(first >= Duration::from_millis(85) && first <= Duration::from_millis(115));
        assert!(second >= Duration::from_millis(255) && second <= Duration::from_millis(345));
        assert!(third >= Duration::from_millis(637) && third <= Duration::from_millis(862));
        assert!(first < second && second < third);
    }

    #[test]
    fn batch_retry_only_selects_retryable_failures() {
        let spec = |name: &str| DownloadSpec {
            url: format!("https://example.invalid/{name}"),
            dest: std::env::temp_dir().join(name),
            sha1: None,
            sha256: None,
            size: None,
        };
        let failed = vec![
            (spec("timeout.jar"), Error::other("connect timed out")),
            (
                spec("missing.jar"),
                Error::HttpStatus(reqwest::StatusCode::NOT_FOUND),
            ),
        ];
        let (retry, terminal) = super::split_failed_downloads(failed, true);
        assert_eq!(retry.len(), 1);
        assert_eq!(retry[0].dest.file_name().unwrap(), "timeout.jar");
        assert_eq!(terminal.len(), 1);
        assert!(terminal[0].0.ends_with("missing.jar"));
        let (retry, terminal) = super::split_failed_downloads(
            vec![(spec("timeout.jar"), Error::other("connect timed out"))],
            false,
        );
        assert!(retry.is_empty());
        assert_eq!(terminal.len(), 1);
    }
}
