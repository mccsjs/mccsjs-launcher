//! 下载源路由

use crate::model::DownloadSources;

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const MCIM: &str = "https://mod.mcimirror.top";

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

fn use_mirror(mode: &str) -> bool {
    match mode {
        "mirror" => true,
        "official" => false,
        _ => zh_locale(),
    }
}

fn replace_prefix(url: &str, official: &str, mirror: &str) -> Option<String> {
    url.strip_prefix(official)
        .map(|tail| format!("{mirror}{tail}"))
}

/// 元数据请求地址
pub fn metadata(url: &str, sources: &DownloadSources) -> String {
    if !use_mirror(&sources.metadata) {
        return url.to_string();
    }
    replace_prefix(url, "https://piston-meta.mojang.com", BMCLAPI)
        .or_else(|| replace_prefix(url, "https://piston-data.mojang.com", BMCLAPI))
        .unwrap_or_else(|| url.to_string())
}

/// 游戏文件下载地址
pub fn file(url: &str, sources: &DownloadSources) -> String {
    if !use_mirror(&sources.files) {
        return url.to_string();
    }
    if let Some(value) = replace_prefix(url, "https://piston-meta.mojang.com", BMCLAPI) {
        return value;
    }
    if let Some(value) = replace_prefix(url, "https://piston-data.mojang.com", BMCLAPI) {
        return value;
    }
    if let Some(value) = replace_prefix(url, "https://launcher.mojang.com", BMCLAPI) {
        return value;
    }
    if let Some(path) = url.strip_prefix("https://libraries.minecraft.net/") {
        return format!("{BMCLAPI}/maven/{path}");
    }
    if let Some(path) = url.strip_prefix("https://resources.download.minecraft.net/") {
        return format!("{BMCLAPI}/assets/{path}");
    }
    url.to_string()
}

/// Modrinth 请求地址
pub fn modrinth(url: &str, sources: &DownloadSources) -> String {
    if !use_mirror(&sources.modrinth) {
        return url.to_string();
    }
    if let Some(value) = replace_prefix(url, "https://api.modrinth.com/v2", &format!("{MCIM}/modrinth/v2")) {
        return value;
    }
    if let Some(path) = url.strip_prefix("https://cdn.modrinth.com/") {
        return format!("{MCIM}/modrinth/cdn/{path}");
    }
    url.to_string()
}

/// 第三方 API 地址
pub fn curseforge(url: &str, sources: &DownloadSources) -> String {
    if !use_mirror(&sources.curseforge) {
        return url.to_string();
    }
    if url.starts_with("https://api.curseforge.com/v1/") {
        return format!("{MCIM}/curseforge/v1/{}", &url["https://api.curseforge.com/v1/".len()..]);
    }
    url.to_string()
}
