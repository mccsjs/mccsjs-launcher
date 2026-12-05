//! 下载源路由

use crate::model::DownloadSources;
use reqwest::{header::HeaderName, header::HeaderValue, Method, Response};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const MCIM: &str = "https://mod.mcimirror.top";
const COOLDOWN: Duration = Duration::from_secs(180);
const RETRIES: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_millis(750),
];

static COOLED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn zh_locale() -> bool {
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(name) {
            let value = value.to_ascii_lowercase();
            if value.contains("zh") || value.contains("cn") {
                return true;
            }
        }
    }
    false
}

fn mirror_first(mode: &str) -> bool {
    match mode {
        "mirror_preferred" => true,
        "official_preferred" => false,
        "official_only" => false,
        _ => zh_locale(),
    }
}

fn mirror_allowed(mode: &str) -> bool {
    mode != "official_only"
}

fn authority(url: &str) -> String {
    url.split('/')
        .nth(2)
        .unwrap_or(url)
        .to_ascii_lowercase()
}

fn cooled(url: &str) -> bool {
    let key = authority(url);
    let Ok(mut guard) = COOLED.lock() else {
        return false;
    };
    let map = guard.get_or_insert_with(HashMap::new);
    map.retain(|_, at| at.elapsed() < COOLDOWN);
    map.contains_key(&key)
}

fn cool_down(url: &str) {
    if let Ok(mut guard) = COOLED.lock() {
        guard
            .get_or_insert_with(HashMap::new)
            .insert(authority(url), Instant::now());
    }
}

fn replace_prefix(url: &str, official: &str, mirror: &str) -> Option<String> {
    url.strip_prefix(official)
        .map(|tail| format!("{mirror}{tail}"))
}

fn mirror_for(url: &str, mode: &str, category: &str) -> Option<String> {
    if !mirror_allowed(mode) {
        return None;
    }
    match category {
        "metadata" => replace_prefix(url, "https://piston-meta.mojang.com", BMCLAPI)
            .or_else(|| replace_prefix(url, "https://piston-data.mojang.com", BMCLAPI))
            .or_else(|| replace_prefix(url, "https://launcher.mojang.com", BMCLAPI)),
        "files" => {
            if let Some(value) = replace_prefix(url, "https://piston-meta.mojang.com", BMCLAPI) {
                return Some(value);
            }
            if let Some(value) = replace_prefix(url, "https://piston-data.mojang.com", BMCLAPI) {
                return Some(value);
            }
            if let Some(value) = replace_prefix(url, "https://launcher.mojang.com", BMCLAPI) {
                return Some(value);
            }
            if let Some(path) = url.strip_prefix("https://libraries.minecraft.net/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://resources.download.minecraft.net/") {
                return Some(format!("{BMCLAPI}/assets/{path}"));
            }
            None
        }
        "modrinth" => {
            if let Some(value) =
                replace_prefix(url, "https://api.modrinth.com/v2", &format!("{MCIM}/modrinth/v2"))
            {
                return Some(value);
            }
            if let Some(value) =
                replace_prefix(url, "https://api.modrinth.com/v3", &format!("{MCIM}/modrinth/v3"))
            {
                return Some(value);
            }
            replace_prefix(url, "https://cdn.modrinth.com/", &format!("{MCIM}/modrinth/cdn/"))
        }
        "curseforge" => replace_prefix(
            url,
            "https://api.curseforge.com/v1/",
            &format!("{MCIM}/curseforge/v1/"),
        ),
        _ => None,
    }
}

/// 生成候选地址 官方地址始终在列表中
pub fn candidates(url: &str, mode: &str, category: &str) -> Vec<String> {
    let Some(mirror) = mirror_for(url, mode, category) else {
        return vec![url.to_string()];
    };
    if mirror_first(mode) {
        vec![mirror, url.to_string()]
    } else {
        vec![url.to_string(), mirror]
    }
}

pub fn metadata(url: &str, sources: &DownloadSources) -> Vec<String> {
    candidates(url, &sources.metadata, "metadata")
}

pub fn file(url: &str, sources: &DownloadSources) -> Vec<String> {
    candidates(url, &sources.files, "files")
}

pub fn modrinth(url: &str, sources: &DownloadSources) -> Vec<String> {
    candidates(url, &sources.modrinth, "modrinth")
}

pub fn curseforge(url: &str, sources: &DownloadSources) -> Vec<String> {
    candidates(url, &sources.curseforge, "curseforge")
}

fn is_mirror(url: &str) -> bool {
    url.starts_with(BMCLAPI) || url.starts_with(MCIM)
}

fn sensitive(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "x-api-key"
    )
}

/// 带换源的 GET 请求 敏感头不会发给镜像
pub async fn get(
    urls: Vec<String>,
    query: &[(&str, String)],
    headers: &[(String, String)],
) -> Result<Response, String> {
    let mut last_error = String::new();
    for (index, url) in urls.iter().enumerate() {
        if is_mirror(url) && cooled(url) {
            continue;
        }
        let mut request = crate::auth::http_client()?.request(Method::GET, url);
        if !query.is_empty() {
            request = request.query(query);
        }
        for (name, value) in headers {
            if is_mirror(url) && sensitive(name) {
                continue;
            }
            let Ok(key) = HeaderName::from_bytes(name.as_bytes()) else {
                continue;
            };
            let Ok(value) = HeaderValue::from_str(value) else {
                continue;
            };
            request = request.header(key, value);
        }
        match request.send().await {
            Ok(response) if response.status().is_success() => return Ok(response),
            Ok(response) => {
                let status = response.status().as_u16();
                last_error = format!("请求失败 HTTP {status}");
                if matches!(status, 401 | 403 | 404 | 410) {
                    cool_down(url);
                }
            }
            Err(error) => {
                last_error = crate::auth::network_error("请求失败", error);
                cool_down(url);
            }
        }
        if index + 1 < urls.len() {
            tokio::time::sleep(RETRIES[index.min(RETRIES.len() - 1)]).await;
        }
    }
    Err(last_error)
}
