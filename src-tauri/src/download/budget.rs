use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::mirror::{Route, RouteSource};

const BMCLAPI_LIMIT: usize = 16;
const MIRROR_LIMIT: usize = 16;

static BUDGETS: LazyLock<Mutex<HashMap<(String, usize), Arc<Semaphore>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn limit_for(source: RouteSource, official_concurrency: usize) -> usize {
    match source {
        RouteSource::Official => official_concurrency.max(1),
        RouteSource::Bmclapi => BMCLAPI_LIMIT,
        RouteSource::Aliyun | RouteSource::Cernet | RouteSource::Alternate | RouteSource::Mcim => MIRROR_LIMIT,
    }
}

pub async fn acquire(route: &Route, official_concurrency: usize) -> OwnedSemaphorePermit {
    let host = super::mirror::host_of(&route.url);
    let limit = limit_for(route.source, official_concurrency);
    let key = (host, limit);
    let semaphore = {
        let mut map = BUDGETS.lock().unwrap();
        map.entry(key)
            .or_insert_with(|| Arc::new(Semaphore::new(limit)))
            .clone()
    };
    semaphore
        .acquire_owned()
        .await
        .expect("download budget semaphore closed")
}
