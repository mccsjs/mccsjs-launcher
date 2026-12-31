use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use reqwest::{header::IF_NONE_MATCH, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;

use crate::{config::DownloadSourceMode, db::CachedResponse, error::Result, state::AppState};

pub const TTL_TAGS: i64 = 60 * 60 * 24;
pub const TTL_SEARCH: i64 = 60 * 30;
pub const TTL_PROJECT: i64 = 60 * 60;
pub const TTL_VERSIONS: i64 = 60 * 15;
pub const TTL_FILES: i64 = 60 * 60;

pub const MAX_STALE_FALLBACK: i64 = 60 * 60 * 24;

const POST_DEADLINE: Duration = Duration::from_secs(30);
const API_ROUTE_TIMEOUT: Duration = Duration::from_secs(10);
const CURSEFORGE_ROUTE_TIMEOUT: Duration = Duration::from_secs(25);
const CURSEFORGE_OFFICIAL_TIMEOUT: Duration = Duration::from_secs(3);
const API_TOTAL_DEADLINE: Duration = Duration::from_secs(30);
const ROUTE_COOLDOWN: Duration = Duration::from_secs(20);
const HEDGE_DELAY: Duration = Duration::from_secs(2);
const MCIM_STALE_SECS: i64 = 2 * 24 * 60 * 60;

static ROUTE_FAILED_AT: std::sync::LazyLock<Mutex<HashMap<String, Instant>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

fn route_key(target: &str) -> String {
    reqwest::Url::parse(target)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| target.to_string())
}

fn route_cooling(target: &str) -> bool {
    ROUTE_FAILED_AT
        .lock()
        .unwrap()
        .get(&route_key(target))
        .is_some_and(|at| at.elapsed() < ROUTE_COOLDOWN)
}

fn mark_route_failure(target: &str) {
    ROUTE_FAILED_AT
        .lock()
        .unwrap()
        .insert(route_key(target), Instant::now());
}

fn mark_route_success(target: &str) {
    ROUTE_FAILED_AT.lock().unwrap().remove(&route_key(target));
}

fn is_coolable_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

fn is_coolable_error(error: &crate::error::Error) -> bool {
    let text = error.to_string().to_ascii_lowercase();
    text.contains("timed out") || text.contains("timeout") || text.contains("error sending request")
}

fn order_routes<'a>(routes: &[(&'a str, bool)]) -> Vec<(&'a str, bool)> {
    let mut fresh = Vec::new();
    let mut cooling = Vec::new();
    for &route in routes {
        if route_cooling(route.0) {
            cooling.push(route);
        } else {
            fresh.push(route);
        }
    }
    fresh.extend(cooling);
    fresh
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn servable_stale(cached: &Option<CachedResponse>) -> Option<&CachedResponse> {
    cached
        .as_ref()
        .filter(|entry| entry.age_secs <= MAX_STALE_FALLBACK)
}

fn rejects_key(status: StatusCode) -> bool {
    matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
}

fn is_curseforge_api(url: &str) -> bool {
    url.starts_with("https://api.curseforge.com/")
}

fn route_timeout(target: &str, is_mirror: bool) -> Duration {
    if !is_curseforge_api(target) && !target.contains("/curseforge/") {
        return API_ROUTE_TIMEOUT;
    }
    if is_mirror {
        CURSEFORGE_ROUTE_TIMEOUT
    } else {
        CURSEFORGE_OFFICIAL_TIMEOUT
    }
}

fn terminal_route_failure(error: &crate::error::Error) -> bool {
    match error {
        crate::error::Error::HttpStatus(status)
        | crate::error::Error::HttpResponse { status, .. } => matches!(
            *status,
            StatusCode::UNAUTHORIZED
                | StatusCode::FORBIDDEN
                | StatusCode::NOT_FOUND
                | StatusCode::GONE
        ),
        _ => false,
    }
}

/// 校验 MCIM 缓存日期
fn mcim_body_fresh(body: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return true;
    };
    let entries: Vec<&serde_json::Value> = match value.get("data") {
        Some(data @ (serde_json::Value::Array(_) | serde_json::Value::Object(_))) => match data {
            serde_json::Value::Array(items) => items.iter().collect(),
            other => vec![other],
        },
        _ => match &value {
            serde_json::Value::Array(items) => items.iter().collect(),
            other => vec![other],
        },
    };
    let now = chrono::Utc::now();
    let mut saw_dated = false;
    let mut saw_undated = false;
    for entry in entries {
        let mut latest: Option<chrono::DateTime<chrono::Utc>> = None;
        for field in ["sync_at", "checked_at"] {
            match entry.get(field) {
                None | Some(serde_json::Value::Null) => {}
                Some(serde_json::Value::String(text)) => {
                    let Ok(date) = chrono::DateTime::parse_from_rfc3339(text) else {
                        return false;
                    };
                    let date = date.with_timezone(&chrono::Utc);
                    latest = Some(latest.map_or(date, |current| current.max(date)));
                }
                Some(_) => return false,
            }
        }
        match latest {
            Some(date) => {
                saw_dated = true;
                if (now - date).num_seconds().abs() > MCIM_STALE_SECS {
                    return false;
                }
            }
            None => saw_undated = true,
        }
    }
    !(saw_dated && saw_undated)
}

enum RouteOutcome<T> {
    Success(T),
    KeyRejected(crate::error::Error),
    Failed(crate::error::Error),
}

async fn try_route<T: DeserializeOwned, F: Fn(&str, bool) -> RequestBuilder>(
    state: &AppState,
    key: &str,
    ttl_secs: i64,
    cached: &Option<CachedResponse>,
    target: &str,
    is_mirror: bool,
    build: &F,
    deadline: tokio::time::Instant,
) -> RouteOutcome<T> {
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    if remaining.is_zero() {
        return RouteOutcome::Failed(crate::error::Error::other("API deadline exceeded"));
    }
    let timeout = route_timeout(target, is_mirror).min(remaining);
    let mut request = build(target, is_mirror);
    if !is_mirror {
        if let Some(etag) = cached.as_ref().and_then(|entry| entry.etag.as_deref()) {
            request = request.header(IF_NONE_MATCH, etag);
        }
    }
    tracing::debug!(target = %target, is_mirror, "API route start");
    let started = Instant::now();
    let fetched = match state.network.fetch_body_once(request, timeout).await {
        Ok(fetched) => fetched,
        Err(error) => {
            if is_coolable_error(&error) {
                mark_route_failure(target);
            }
            tracing::warn!(target = %target, elapsed_ms = started.elapsed().as_millis() as u64, error = %error, "API route failed");
            return RouteOutcome::Failed(error);
        }
    };
    tracing::debug!(target = %target, status = %fetched.status, elapsed_ms = started.elapsed().as_millis() as u64, "API route response");
    if fetched.status == StatusCode::NOT_MODIFIED {
        mark_route_success(target);
        if let Some(entry) = cached {
            let _ = state.db.cache_touch(key, now());
            return match serde_json::from_str(&entry.body) {
                Ok(value) => RouteOutcome::Success(value),
                Err(error) => RouteOutcome::Failed(crate::error::Error::Json(error)),
            };
        }
        return RouteOutcome::Failed(crate::error::Error::other("意外的 304 响应"));
    }
    if fetched.status.is_success() {
        if is_mirror && !mcim_body_fresh(&fetched.body) {
            return RouteOutcome::Failed(crate::error::Error::other("镜像缓存已过期"));
        }
        return match serde_json::from_str::<T>(&fetched.body) {
            Ok(value) => {
                mark_route_success(target);
                let _ = state.db.cache_put(
                    key,
                    &fetched.body,
                    fetched.etag.as_deref(),
                    now(),
                    ttl_secs,
                );
                RouteOutcome::Success(value)
            }
            Err(error) => RouteOutcome::Failed(crate::error::Error::Json(error)),
        };
    }
    if is_coolable_status(fetched.status) {
        mark_route_failure(target);
    }
    let error = crate::error::Error::http_response(fetched.status, fetched.body.as_bytes());
    if !is_mirror && rejects_key(fetched.status) {
        RouteOutcome::KeyRejected(error)
    } else {
        RouteOutcome::Failed(error)
    }
}

pub async fn fetch<T: DeserializeOwned>(
    state: &AppState,
    key: &str,
    ttl_secs: i64,
    url: &str,
    build: impl Fn(&str, bool) -> RequestBuilder,
) -> Result<T> {
    let cached = state.db.cache_get(key, now()).ok().flatten();
    if let Some(entry) = &cached {
        if entry.fresh {
            if let Ok(value) = serde_json::from_str(&entry.body) {
                return Ok(value);
            }
        }
    }

    let mirror = crate::download::mirror::api_mirror_url(url);
    let mode = state.network.source_mode();
    // CurseForge 官方 API 国内常超时，走镜像优先
    let mirror_first = mode == DownloadSourceMode::MirrorPreferred
        || (mode == DownloadSourceMode::Auto && url.contains("api.curseforge.com"));
    let mut routes: Vec<(&str, bool)> = Vec::with_capacity(2);
    if mode == DownloadSourceMode::OfficialOnly {
        routes.push((url, false));
    } else if mirror_first {
        if let Some(mirror_url) = mirror.as_deref() {
            routes.push((mirror_url, true));
        }
        routes.push((url, false));
    } else {
        routes.push((url, false));
        if let Some(mirror_url) = mirror.as_deref() {
            routes.push((mirror_url, true));
        }
    }

    let mut last_error = None;
    let mut key_rejected = false;
    let deadline = tokio::time::Instant::now() + API_TOTAL_DEADLINE;
    let ordered = order_routes(&routes);
    if is_curseforge_api(url) {
        for (target, is_mirror) in ordered {
            match try_route(
                state, key, ttl_secs, &cached, target, is_mirror, &build, deadline,
            )
            .await
            {
                RouteOutcome::Success(value) => return Ok(value),
                RouteOutcome::KeyRejected(error) => {
                    key_rejected = true;
                    last_error = Some(error);
                }
                RouteOutcome::Failed(error) => {
                    let terminal = is_mirror && terminal_route_failure(&error);
                    last_error = Some(error);
                    if terminal {
                        break;
                    }
                }
            }
        }
        if !key_rejected {
            if let Some(entry) = servable_stale(&cached) {
                return Ok(serde_json::from_str(&entry.body)?);
            }
        }
        return Err(last_error.unwrap_or_else(|| crate::error::Error::other("API 请求失败")));
    }
    let mut iter = ordered.into_iter();
    let Some(first) = iter.next() else {
        return Err(last_error.unwrap_or_else(|| crate::error::Error::other("API 请求失败")));
    };
    let second = iter.next();
    match second {
        None => match try_route(state, key, ttl_secs, &cached, first.0, first.1, &build, deadline).await {
            RouteOutcome::Success(value) => return Ok(value),
            RouteOutcome::KeyRejected(error) => {
                key_rejected = true;
                last_error = Some(error);
            }
            RouteOutcome::Failed(error) => last_error = Some(error),
        },
        Some(second) => {
            // 官方 2 秒未返回则并发请求镜像，先到先得
            let notify = tokio::sync::Notify::new();
            let first_fut = try_route(state, key, ttl_secs, &cached, first.0, first.1, &build, deadline);
            let second_fut = async {
                tokio::select! {
                    _ = tokio::time::sleep(HEDGE_DELAY) => {}
                    _ = notify.notified() => {}
                }
                try_route(state, key, ttl_secs, &cached, second.0, second.1, &build, deadline).await
            };
            tokio::pin!(first_fut, second_fut);
            let mut first_pending = true;
            let mut second_done = false;
            while first_pending || !second_done {
                tokio::select! {
                    outcome = &mut first_fut, if first_pending => {
                        first_pending = false;
                        match outcome {
                            RouteOutcome::Success(value) => return Ok(value),
                            RouteOutcome::KeyRejected(error) => {
                                key_rejected = true;
                                last_error = Some(error);
                            }
                            RouteOutcome::Failed(error) => last_error = Some(error),
                        }
                        notify.notify_one();
                    }
                    outcome = &mut second_fut, if !second_done => {
                        second_done = true;
                        match outcome {
                            RouteOutcome::Success(value) => return Ok(value),
                            RouteOutcome::KeyRejected(error) => {
                                key_rejected = true;
                                last_error = Some(error);
                            }
                            RouteOutcome::Failed(error) => last_error = Some(error),
                        }
                    }
                }
            }
        }
    }
    if !key_rejected {
        if let Some(entry) = servable_stale(&cached) {
            return Ok(serde_json::from_str(&entry.body)?);
        }
    }
    Err(last_error.unwrap_or_else(|| crate::error::Error::other("API 请求失败")))
}

pub async fn post<T: DeserializeOwned>(state: &AppState, request: RequestBuilder) -> Result<T> {
    let fetched = state.network.fetch_body(request).await?;
    if !fetched.status.is_success() {
        return Err(crate::error::Error::http_response(
            fetched.status,
            fetched.body.as_bytes(),
        ));
    }
    Ok(serde_json::from_str(&fetched.body)?)
}

pub async fn post_cached<T: DeserializeOwned>(
    state: &AppState,
    key: &str,
    ttl_secs: i64,
    request: RequestBuilder,
) -> Result<T> {
    let cached = state.db.cache_get(key, now()).ok().flatten();
    if let Some(entry) = &cached {
        if entry.fresh {
            if let Ok(value) = serde_json::from_str(&entry.body) {
                return Ok(value);
            }
        }
    }

    let fetched = match state.network.fetch_body_once(request, POST_DEADLINE).await {
        Ok(fetched) => fetched,
        Err(error) => match servable_stale(&cached) {
            Some(entry) => return Ok(serde_json::from_str(&entry.body)?),
            None => return Err(error),
        },
    };

    if !fetched.status.is_success() {
        let error = crate::error::Error::http_response(fetched.status, fetched.body.as_bytes());
        if rejects_key(fetched.status) {
            return Err(error);
        }
        return match servable_stale(&cached) {
            Some(entry) => Ok(serde_json::from_str(&entry.body)?),
            None => Err(error),
        };
    }

    let value = serde_json::from_str(&fetched.body)?;
    let _ = state
        .db
        .cache_put(key, &fetched.body, fetched.etag.as_deref(), now(), ttl_secs);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::{rejects_key, servable_stale, MAX_STALE_FALLBACK};
    use crate::db::CachedResponse;
    use reqwest::StatusCode;

    fn entry(age_secs: i64) -> Option<CachedResponse> {
        Some(CachedResponse {
            body: "{}".to_string(),
            etag: None,
            fresh: false,
            age_secs,
        })
    }

    #[test]
    fn stale_entries_are_served_only_inside_the_fallback_window() {
        assert!(servable_stale(&entry(MAX_STALE_FALLBACK - 1)).is_some());
        assert!(servable_stale(&entry(MAX_STALE_FALLBACK)).is_some());
        assert!(servable_stale(&entry(MAX_STALE_FALLBACK + 1)).is_none());
        assert!(servable_stale(&None).is_none());
    }

    #[test]
    fn only_auth_failures_bypass_the_stale_fallback() {
        assert!(rejects_key(StatusCode::UNAUTHORIZED));
        assert!(rejects_key(StatusCode::FORBIDDEN));
        assert!(!rejects_key(StatusCode::INTERNAL_SERVER_ERROR));
        assert!(!rejects_key(StatusCode::TOO_MANY_REQUESTS));
        assert!(!rejects_key(StatusCode::SERVICE_UNAVAILABLE));
    }

    #[test]
    fn only_transient_api_failures_cool_a_route() {
        assert!(super::is_coolable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(super::is_coolable_status(StatusCode::INTERNAL_SERVER_ERROR));
        assert!(super::is_coolable_status(StatusCode::BAD_GATEWAY));
        assert!(!super::is_coolable_status(StatusCode::BAD_REQUEST));
        assert!(!super::is_coolable_status(StatusCode::UNAUTHORIZED));
        assert!(!super::is_coolable_status(StatusCode::NOT_FOUND));
        assert!(super::is_coolable_error(&crate::error::Error::other("request timed out")));
        assert!(super::is_coolable_error(&crate::error::Error::other("error sending request")));
        assert!(!super::is_coolable_error(&crate::error::Error::other("API deadline exceeded")));
        assert!(!super::is_coolable_error(&crate::error::Error::other("镜像缓存已过期")));
    }

    #[test]
    fn curseforge_route_timeouts_are_relaxed() {
        assert_eq!(
            super::route_timeout("https://mod.mcimirror.top/curseforge/v1/mods/search", true),
            super::CURSEFORGE_ROUTE_TIMEOUT
        );
        assert_eq!(
            super::route_timeout("https://api.curseforge.com/v1/mods/search", false),
            super::CURSEFORGE_OFFICIAL_TIMEOUT
        );
        assert_eq!(
            super::route_timeout("https://api.modrinth.com/v2/search", false),
            super::API_ROUTE_TIMEOUT
        );
        assert_eq!(
            super::route_timeout("https://mod.mcimirror.top/modrinth/v2/search", true),
            super::API_ROUTE_TIMEOUT
        );
        assert!(super::terminal_route_failure(&crate::error::Error::HttpStatus(StatusCode::NOT_FOUND)));
        assert!(!super::terminal_route_failure(&crate::error::Error::other("request timed out")));
    }

    #[test]
    fn mcim_cache_dates_guard_staleness() {
        let now = chrono::Utc::now();
        let fresh = (now - chrono::Duration::hours(1)).to_rfc3339();
        let stale = (now - chrono::Duration::days(3)).to_rfc3339();
        assert!(super::mcim_body_fresh("[{\"id\":1}]"));
        assert!(super::mcim_body_fresh(&format!(
            "[{{\"id\":1,\"sync_at\":\"{fresh}\"}}]"
        )));
        assert!(!super::mcim_body_fresh(&format!(
            "[{{\"id\":1,\"sync_at\":\"{stale}\"}}]"
        )));
        assert!(!super::mcim_body_fresh(&format!(
            "[{{\"id\":1,\"sync_at\":\"{fresh}\"}},{{\"id\":2}}]"
        )));
        assert!(!super::mcim_body_fresh("[{\"sync_at\":\"bad\"}]"));
        assert!(super::mcim_body_fresh(&format!(
            "{{\"data\":{{\"sync_at\":\"{fresh}\"}}}}"
        )));
        assert!(super::mcim_body_fresh("not json"));
    }
}
