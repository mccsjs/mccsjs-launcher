//! 连接健康度与熔断

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TTL: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_HOSTS: usize = 64;
const TERMINAL_COOLDOWN: Duration = Duration::from_secs(180);
const RATE_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    ok: u32,
    fail: u32,
    streak: u32,
    ttfb_ms: u64,
    bps: u64,
    cooldown_until: u64,
    updated: u64,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            ok: 0,
            fail: 0,
            streak: 0,
            ttfb_ms: 0,
            bps: 0,
            cooldown_until: 0,
            updated: now(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    entries: HashMap<String, Entry>,
}

static STORE: Mutex<Option<(Store, PathBuf)>> = Mutex::new(None);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn host(url: &str) -> String {
    url.split('/')
        .nth(2)
        .unwrap_or(url)
        .to_ascii_lowercase()
}

pub fn init(data_directory: &Path) {
    let path = data_directory.join("download-health.json");
    let mut store = Store::default();
    if let Ok(bytes) = fs::read(&path) {
        if let Ok(value) = serde_json::from_slice::<Store>(&bytes) {
            store = value;
        }
    }
    let cutoff = now() - TTL.as_secs();
    store.entries.retain(|_, entry| entry.updated >= cutoff);
    if store.entries.len() > MAX_HOSTS {
        let mut list: Vec<_> = store.entries.into_iter().collect();
        list.sort_by(|a, b| b.1.updated.cmp(&a.1.updated));
        list.truncate(MAX_HOSTS);
        store.entries = list.into_iter().collect();
    }
    if let Ok(mut guard) = STORE.lock() {
        *guard = Some((store, path));
    }
}

fn flush(store: &Store, path: &Path) {
    let Ok(bytes) = serde_json::to_vec_pretty(store) else {
        return;
    };
    let temp = path.with_extension("json.tmp");
    if fs::write(&temp, bytes).is_err() {
        return;
    }
    let _ = fs::rename(&temp, path);
}

pub fn cooled(url: &str) -> bool {
    let Ok(guard) = STORE.lock() else {
        return false;
    };
    let Some((store, _)) = guard.as_ref() else {
        return false;
    };
    store
        .entries
        .get(&host(url))
        .is_some_and(|entry| entry.cooldown_until > now())
}

fn score(url: &str) -> i64 {
    let Ok(guard) = STORE.lock() else {
        return 0;
    };
    let Some((store, _)) = guard.as_ref() else {
        return 0;
    };
    let Some(entry) = store.entries.get(&host(url)) else {
        return 0;
    };
    let success = entry.ok as i64 * 2;
    let failure = entry.fail as i64 * 3;
    let latency = (entry.ttfb_ms / 200) as i64;
    let speed = (entry.bps / (1024 * 1024)) as i64;
    success - failure - latency + speed - (entry.streak as i64 * 2)
}

/// 按健康度排序
pub fn rank(urls: &mut [String], mirror_first: bool) {
    let is_mirror = |url: &str| {
        url.starts_with("https://bmclapi2.bangbang93.com")
            || url.starts_with("https://mod.mcimirror.top")
    };
    urls.sort_by_key(|url| {
        let preferred = is_mirror(url) == mirror_first;
        (!preferred, score(url))
    });
}

fn apply(url: &str, update: impl FnOnce(&mut Entry)) {
    let Ok(mut guard) = STORE.lock() else {
        return;
    };
    let Some((store, path)) = guard.as_mut() else {
        return;
    };
    let entry = store.entries.entry(host(url)).or_default();
    update(entry);
    entry.updated = now();
    flush(store, path);
}

pub fn success(url: &str, ttfb: Duration, bytes: u64, elapsed: Duration) {
    apply(url, |entry| {
        entry.ok += 1;
        entry.streak = 0;
        entry.cooldown_until = 0;
        let sample = ttfb.as_millis().min(u64::MAX as u128) as u64;
        entry.ttfb_ms = if entry.ttfb_ms == 0 {
            sample
        } else {
            (entry.ttfb_ms * 3 + sample) / 4
        };
        if elapsed.as_millis() > 0 {
            let rate = bytes.saturating_mul(1000) / elapsed.as_millis() as u64;
            entry.bps = if entry.bps == 0 {
                rate
            } else {
                (entry.bps * 3 + rate) / 4
            };
        }
    });
}

pub fn failure(url: &str, status: Option<u16>) {
    let seconds = match status {
        Some(401 | 403 | 404 | 410) => TERMINAL_COOLDOWN.as_secs(),
        Some(429) => RATE_COOLDOWN.as_secs(),
        _ => 0,
    };
    apply(url, |entry| {
        entry.fail += 1;
        entry.streak += 1;
        if seconds > 0 {
            entry.cooldown_until = now() + seconds;
        } else if entry.streak >= 3 {
            let step = (entry.streak - 3).min(6);
            let backoff = 1u64 << step;
            entry.cooldown_until = now() + backoff.min(60);
        }
    });
}
