//! 下载源路由

use crate::model::DownloadSources;
use reqwest::{header::HeaderName, header::HeaderValue, Method, Response};
use std::time::{Duration, Instant};

const RETRIES: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_millis(750),
];

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const MCIM: &str = "https://mod.mcimirror.top";
const ALIYUN: &str = "https://maven.aliyun.com/repository/public";
const LAUNCHER_META: &str = "https://launcher-meta.modrinth.com";
/// 修正退役域名
pub fn canonical(url: &str) -> String {
    if let Some(path) = url.strip_prefix("https://cdn-alt.modrinth.com/") {
        return format!("https://cdn.modrinth.com/{path}");
    }
    if let Some(path) = url.strip_prefix("https://bmclapi.bangbang93.com/") {
        return format!("{BMCLAPI}/{path}");
    }
    if let Some(path) = url.strip_prefix("https://mod.tianpao.top/data/") {
        return format!("https://cdn.modrinth.com/data/{path}");
    }
    if let Some(path) = url.strip_prefix("https://mod.tianpao.top/files/") {
        return format!("https://edge.forgecdn.net/files/{path}");
    }
    if let Some(path) = url.strip_prefix("https://mod.tianpao.top/media/") {
        return format!("https://media.forgecdn.net/{path}");
    }
    if url.starts_with("https://mod.tianpao.top/") {
        return url.to_string();
    }
    if let Some(path) = url.strip_prefix("http://files.minecraftforge.net/maven/") {
        return format!("https://maven.minecraftforge.net/{path}");
    }
    if let Some(path) = url.strip_prefix("https://files.minecraftforge.net/maven/") {
        return format!("https://maven.minecraftforge.net/{path}");
    }
    url.to_string()
}

fn replace_prefix(url: &str, official: &str, mirror: &str) -> Option<String> {
    url.strip_prefix(official)
        .map(|tail| format!("{mirror}{tail}"))
}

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
        "official_preferred" | "official_only" => false,
        _ => zh_locale(),
    }
}

fn mirror_allowed(mode: &str) -> bool {
    mode != "official_only"
}

fn mirror_for(url: &str, mode: &str, category: &str) -> Option<String> {
    if !mirror_allowed(mode) {
        return None;
    }
    match category {
        "metadata" => replace_prefix(url, "https://piston-meta.mojang.com", BMCLAPI)
            .or_else(|| replace_prefix(url, "https://launchermeta.mojang.com", BMCLAPI))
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
            if let Some(path) = url.strip_prefix("https://repo.maven.apache.org/maven2/") {
                return Some(format!("{ALIYUN}/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://repo1.maven.org/maven2/") {
                return Some(format!("{ALIYUN}/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://maven.fabricmc.net/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://maven.minecraftforge.net/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://maven.neoforged.net/releases/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://meta.fabricmc.net/") {
                return Some(format!("{BMCLAPI}/fabric-meta/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://files.minecraftforge.net/maven/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://maven.quiltmc.org/repository/release/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://repo.spongepowered.org/maven/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://repo.cleanroommc.com/releases/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://maven.glass-launcher.net/babric/") {
                return Some(format!("{BMCLAPI}/maven/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://maven.neoforged.net/releases/") {
                return Some(format!("https://neoforged.forgecdn.net/releases/{path}"));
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
        "loader" => {
            if let Some(value) = replace_prefix(url, "https://meta.fabricmc.net/", &format!("{BMCLAPI}/fabric-meta/")) {
                return Some(value);
            }
            if url.starts_with("https://bmclapi2.bangbang93.com/optifine") {
                return None;
            }
            if let Some(value) = replace_prefix(url, "https://launcher-meta.modrinth.com/", &format!("{LAUNCHER_META}/")) {
                return Some(value);
            }
            None
        }
        "cf_file" => {
            if let Some(path) = url.strip_prefix("https://maven.neoforged.net/releases/") {
                return Some(format!("https://neoforged.forgecdn.net/releases/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://edge.forgecdn.net/") {
                return Some(format!("https://mediafilez.forgecdn.net/{path}"));
            }
            if let Some(path) = url.strip_prefix("https://media.forgecdn.net/") {
                return Some(format!("https://edge.forgecdn.net/{path}"));
            }
            replace_prefix(url, "https://mediafilez.forgecdn.net/", "https://edge.forgecdn.net/")
        }
        _ => None,
    }
}

/// 生成候选地址
pub fn candidates(url: &str, mode: &str, category: &str) -> Vec<String> {
    let url = canonical(url);
    let Some(mirror) = mirror_for(&url, mode, category) else {
        return vec![url];
    };
    let mut list = if mirror_first(mode) {
        vec![mirror, url.to_string()]
    } else {
        vec![url.to_string(), mirror]
    };
    crate::transfer::rank(&mut list, mirror_first(mode));
    list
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

/// 文件备用域名
pub fn cf_file(url: &str) -> Vec<String> {
    candidates(url, "mirror_preferred", "cf_file")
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

/// 带换源的 GET 请求
pub async fn get(
    urls: Vec<String>,
    query: &[(&str, String)],
    headers: &[(String, String)],
) -> Result<Response, String> {
    let mut last_error = String::new();
    for (index, url) in urls.iter().enumerate() {
        if crate::transfer::cooled(url) {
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
        let started = Instant::now();
        match request.send().await {
            Ok(response) => {
                let ttfb = started.elapsed();
                let status = response.status();
                if status.is_success() {
                    crate::transfer::success(url, ttfb, 0, ttfb);
                    return Ok(response);
                }
                let code = status.as_u16();
                last_error = format!("请求失败 HTTP {code}");
                crate::transfer::failure(url, Some(code));
            }
            Err(error) => {
                last_error = crate::auth::network_error("请求失败", error);
                crate::transfer::failure(url, None);
            }
        }
        if index + 1 < urls.len() {
            tokio::time::sleep(RETRIES[index.min(RETRIES.len() - 1)]).await;
        }
    }
    Err(last_error)
}
