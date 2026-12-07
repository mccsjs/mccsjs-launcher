use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use crate::config::DownloadSourceMode;

use super::mirror::{ResourceClass, Route};

#[derive(Clone, Debug, Default)]
struct Health {
    successes: u32,
    failures: u32,
    cooldown_until: Option<Instant>,
    throughput: Option<f64>,
}

type HealthKey = (ResourceClass, String, String);

static HEALTH: LazyLock<Mutex<HashMap<HealthKey, Health>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const EWMA_ALPHA: f64 = 0.25;
const MAX_COOLDOWN: Duration = Duration::from_secs(300);

fn key(route: &Route, class: ResourceClass) -> HealthKey {
    let host = super::mirror::host_of(&route.url);
    (class, route.source.as_str().to_string(), host)
}

pub fn cooling(route: &Route, class: ResourceClass) -> bool {
    let map = HEALTH.lock().unwrap();
    map.get(&key(route, class))
        .and_then(|health| health.cooldown_until)
        .is_some_and(|until| until > Instant::now())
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
}

pub fn record_failure(route: &Route, class: ResourceClass, retry_after: Option<Duration>) {
    let mut map = HEALTH.lock().unwrap();
    let entry = map.entry(key(route, class)).or_default();
    entry.failures = entry.failures.saturating_add(1);
    if let Some(cooldown) = retry_after {
        entry.cooldown_until = Some(Instant::now() + cooldown.min(MAX_COOLDOWN));
    } else if entry.failures >= 3 {
        let secs = (entry.failures as u64 * 10).min(MAX_COOLDOWN.as_secs());
        entry.cooldown_until = Some(Instant::now() + Duration::from_secs(secs));
    }
}

pub fn sort_routes(routes: &mut [Route], class: ResourceClass, mode: DownloadSourceMode) {
    let now = Instant::now();
    let map = HEALTH.lock().unwrap();
    let score = |route: &Route| -> (bool, u32, bool, Option<f64>) {
        let host = super::mirror::host_of(&route.url);
        let lookup = map.get(&key(route, class)).or_else(|| {
            map.iter()
                .find_map(|(key, health)| (key.0 == class && key.2 == host).then_some(health))
        });
        match lookup {
            Some(health) => (
                health.cooldown_until.is_some_and(|until| until > now),
                health.failures,
                health.successes > 0,
                health.throughput,
            ),
            None => (false, 0, false, None),
        }
    };
    let prefer_mirror = mode == DownloadSourceMode::MirrorPreferred;
    routes.sort_by(|left, right| {
        let (cool_l, fail_l, succ_l, rate_l) = score(left);
        let (cool_r, fail_r, succ_r, rate_r) = score(right);
        cool_l
            .cmp(&cool_r)
            .then_with(|| fail_l.cmp(&fail_r))
            .then_with(|| {
                if prefer_mirror {
                    right.source.is_mirror().cmp(&left.source.is_mirror())
                } else {
                    left.source.is_mirror().cmp(&right.source.is_mirror())
                }
            })
            .then_with(|| succ_r.cmp(&succ_l))
            .then_with(|| {
                rate_r
                    .partial_cmp(&rate_l)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
}
