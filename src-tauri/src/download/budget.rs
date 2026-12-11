use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::mirror::{Route, RouteSource};

const BMCLAPI_LIMIT: usize = 64;
const MIRROR_LIMIT: usize = 64;
const DOMESTIC_INTERVAL: Duration = Duration::from_millis(100);
const WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const ADMISSION_LOG: Duration = Duration::from_millis(25);

static BUDGETS: LazyLock<Mutex<HashMap<(String, usize), Arc<Semaphore>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static DOMESTIC_THROTTLE: LazyLock<Mutex<Instant>> =
    LazyLock::new(|| Mutex::new(Instant::now()));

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

pub async fn throttle_domestic(url: &str) {
    if !super::mirror::is_domestic(url) {
        return;
    }
    let wait = {
        let last = DOMESTIC_THROTTLE.lock().unwrap();
        let elapsed = last.elapsed();
        if elapsed < DOMESTIC_INTERVAL {
            Some(DOMESTIC_INTERVAL - elapsed)
        } else {
            None
        }
    };
    if let Some(delay) = wait {
        tokio::time::sleep(delay).await;
    }
    *DOMESTIC_THROTTLE.lock().unwrap() = Instant::now();
}
