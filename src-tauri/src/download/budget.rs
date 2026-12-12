use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::mirror::{Route, RouteSource};

const BMCLAPI_LIMIT: usize = 64;
const MIRROR_LIMIT: usize = 64;
const DOMESTIC_RATE: f64 = 64.0;
const DOMESTIC_BURST: f64 = 64.0;
const WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const ADMISSION_LOG: Duration = Duration::from_millis(25);

static BUDGETS: LazyLock<Mutex<HashMap<(String, usize), Arc<Semaphore>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static BUCKETS: LazyLock<Mutex<HashMap<String, Bucket>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct Bucket {
    tokens: f64,
    updated: Instant,
}

fn limit_for(source: RouteSource, official_concurrency: usize) -> usize {
    match source {
        RouteSource::Official => official_concurrency.max(1),
        RouteSource::Bmclapi => BMCLAPI_LIMIT,
        RouteSource::Aliyun | RouteSource::Cernet | RouteSource::Tencent | RouteSource::Alternate | RouteSource::Mcim => MIRROR_LIMIT,
    }
}

pub async fn acquire(
    route: &Route,
    official_concurrency: usize,
) -> crate::error::Result<OwnedSemaphorePermit> {
    let host = super::mirror::host_of(&route.url);
    let limit = limit_for(route.source, official_concurrency);
    let key = (host.clone(), limit);
    let semaphore = {
        let mut map = BUDGETS.lock().unwrap();
        map.entry(key)
            .or_insert_with(|| Arc::new(Semaphore::new(limit)))
            .clone()
    };
    let started = std::time::Instant::now();
    let permit = tokio::time::timeout(WAIT_TIMEOUT, semaphore.acquire_owned())
        .await
        .map_err(|_| {
            tracing::warn!(host = %host, limit, "download budget wait timed out");
            crate::error::Error::other("download budget wait timed out")
        })?
        .expect("download budget semaphore closed");
    let waited = started.elapsed();
    if waited > ADMISSION_LOG {
        tracing::debug!(
            host = %host,
            limit,
            waited_ms = waited.as_millis() as u64,
            "download budget admission"
        );
    }
    Ok(permit)
}

/// 按 host 令牌桶限速，互不阻塞
pub async fn throttle_domestic(url: &str) {
    if !super::mirror::is_domestic(url) {
        return;
    }
    let host = super::mirror::host_of(url);
    for _ in 0..64 {
        let wait = {
            let mut map = BUCKETS.lock().unwrap();
            let now = Instant::now();
            let bucket = map.entry(host.clone()).or_insert(Bucket {
                tokens: DOMESTIC_BURST,
                updated: now,
            });
            let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
            bucket.tokens = (bucket.tokens + elapsed * DOMESTIC_RATE).min(DOMESTIC_BURST);
            bucket.updated = now;
            if bucket.tokens >= 1.0 {
                bucket.tokens -= 1.0;
                None
            } else {
                Some(Duration::from_secs_f64(
                    (1.0 - bucket.tokens) / DOMESTIC_RATE,
                ))
            }
        };
        match wait {
            None => return,
            Some(delay) => tokio::time::sleep(delay).await,
        }
    }
}
