use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use reqwest::Url;

use crate::config::DownloadSourceMode;

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const TUNA_ADOPTIUM: &str = "https://mirrors.tuna.tsinghua.edu.cn/Adoptium";
const USTC_GITHUB_RELEASE: &str = "https://mirrors.ustc.edu.cn/github-release";
const ALIYUN_MAVEN: &str = "https://maven.aliyun.com/repository/public";
const CERNET_MAVEN: &str = "https://mirrors.cernet.edu.cn";
const TENCENT_MAVEN: &str = "https://mirrors.cloud.tencent.com/nexus/repository/maven-public";
const MCIM: &str = "https://mod.mcimirror.top";
const MEDIAFILEZ: &str = "https://mediafilez.forgecdn.net";
const MEDIA_FORGECDN: &str = "https://media.forgecdn.net";
const EDGE_FORGECDN: &str = "https://edge.forgecdn.net";

/// 主源不可用时的跨平台备用地址（如 CurseForge 文件的 Modrinth 镜像）
static ALTERNATE_URLS: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 登记备用地址，主源失败后自动切换
pub fn register_alternate(primary: &str, alternate: &str) {
    if primary == alternate {
        return;
    }
    ALTERNATE_URLS
        .lock()
        .unwrap()
        .insert(primary.to_string(), alternate.to_string());
}

fn alternate_of(url: &str) -> Option<String> {
    ALTERNATE_URLS.lock().unwrap().get(url).cloned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouteSource {
    Official,
    Bmclapi,
    Tuna,
    Ustc,
    Aliyun,
    Cernet,
    Tencent,
    Alternate,
    Mcim,
}

impl RouteSource {
    pub fn is_mirror(self) -> bool {
        self != RouteSource::Official
    }

    pub fn as_str(self) -> &'static str {
        match self {
            RouteSource::Official => "official",
            RouteSource::Bmclapi => "bmclapi",
            RouteSource::Tuna => "tuna",
            RouteSource::Ustc => "ustc",
            RouteSource::Aliyun => "aliyun",
            RouteSource::Cernet => "cernet",
            RouteSource::Tencent => "tencent",
            RouteSource::Alternate => "alternate",
            RouteSource::Mcim => "mcim",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Route {
    pub url: String,
    pub source: RouteSource,
    /// 是否可用 Range 请求（edge 对 Range 返回 404）
    pub range: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceClass {
    Metadata,
    MinecraftAsset,
    MinecraftLibrary,
    Loader,
    Modrinth,
    CurseForge,
    Other,
}

impl ResourceClass {
    pub fn as_str(self) -> &'static str {
        match self {
            ResourceClass::Metadata => "metadata",
            ResourceClass::MinecraftAsset => "asset",
            ResourceClass::MinecraftLibrary => "library",
            ResourceClass::Loader => "loader",
            ResourceClass::Modrinth => "modrinth",
            ResourceClass::CurseForge => "curseforge",
            ResourceClass::Other => "other",
        }
    }
}

fn with_base(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

fn replace_authority(url: &str, host: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    format!("{scheme}://{host}{}", &rest[end..])
}

fn retired_replacement(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if host == "cdn-alt.modrinth.com" {
        return Some(replace_authority(url, "cdn.modrinth.com"));
    }
    if host != "mod.tianpao.top" {
        return None;
    }
    let path = parsed.path();
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let suffix = &rest[end..];
    if path.starts_with("/data/") && suffix.starts_with("/data/") {
        return Some(format!("{scheme}://cdn.modrinth.com{suffix}"));
    }
    if path.starts_with("/files/") && suffix.starts_with("/files/") {
        return Some(format!("{scheme}://edge.forgecdn.net{suffix}"));
    }
    if path.starts_with("/media/") && suffix.starts_with("/media/") {
        return Some(format!(
            "{scheme}://media.forgecdn.net{}",
            &suffix["/media".len()..]
        ));
    }
    None
}

/// 还原退役域名
pub fn normalize_url(url: &str) -> String {
    retired_replacement(url).unwrap_or_else(|| url.to_string())
}

/// API 镜像地址
pub fn api_mirror_url(url: &str) -> Option<String> {
    if let Some(rest) = url.strip_prefix("https://api.modrinth.com/v2") {
        return Some(format!("{MCIM}/modrinth/v2{rest}"));
    }
    if let Some(rest) = url.strip_prefix("https://api.curseforge.com/v1") {
        return Some(format!("{MCIM}/curseforge/v1{rest}"));
    }
    None
}

pub fn resource_class(url: &str) -> ResourceClass {
    let normalized = normalize_url(url);
    let Ok(parsed) = Url::parse(&normalized) else {
        return ResourceClass::Other;
    };
    match parsed.host_str().unwrap_or("") {
        "piston-meta.mojang.com"
        | "launchermeta.mojang.com"
        | "launcher.mojang.com"
        | "piston-data.mojang.com" => ResourceClass::Metadata,
        "resources.download.minecraft.net" => ResourceClass::MinecraftAsset,
        "libraries.minecraft.net" | "repo.maven.apache.org" | "repo1.maven.org" => {
            ResourceClass::MinecraftLibrary
        }
        "maven.minecraftforge.net"
        | "maven.fabricmc.net"
        | "maven.neoforged.net"
        | "meta.fabricmc.net"
        | "files.minecraftforge.net" => ResourceClass::Loader,
        "cdn.modrinth.com" | "api.modrinth.com" => ResourceClass::Modrinth,
        "edge.forgecdn.net" | "mediafilez.forgecdn.net" | "media.forgecdn.net"
        | "api.curseforge.com" => {
            ResourceClass::CurseForge
        }
        _ => ResourceClass::Other,
    }
}

fn adoptium_routes(path: &str) -> Vec<Route> {
    let Some(rest) = path.strip_prefix("/adoptium/") else {
        return Vec::new();
    };
    let Some((repo, tail)) = rest.split_once("/releases/download/") else {
        return Vec::new();
    };
    let Some((_, filename)) = tail.rsplit_once('/') else {
        return Vec::new();
    };
    if !filename.ends_with(".zip") && !filename.ends_with(".tar.gz") {
        return Vec::new();
    }
    let Some(major) = repo
        .strip_prefix("temurin")
        .and_then(|text| text.strip_suffix("-binaries"))
        .and_then(|text| text.parse::<u32>().ok())
    else {
        return Vec::new();
    };
    let Some(rest) = filename.strip_prefix(&format!("OpenJDK{major}U-")) else {
        return Vec::new();
    };
    let Some((kind, rest)) = rest.split_once('_') else {
        return Vec::new();
    };
    if !matches!(kind, "jdk" | "jre") {
        return Vec::new();
    }
    let Some((arch, rest)) = rest.split_once('_') else {
        return Vec::new();
    };
    let Some((os, _)) = rest.split_once('_') else {
        return Vec::new();
    };
    if arch.is_empty() || os.is_empty() {
        return Vec::new();
    }
    vec![
        Route {
            url: format!("{TUNA_ADOPTIUM}/{major}/{kind}/{arch}/{os}/{filename}"),
            source: RouteSource::Tuna,
            range: true,
        },
        Route {
            url: format!("{USTC_GITHUB_RELEASE}/adoptium/{repo}/LatestRelease/{filename}"),
            source: RouteSource::Ustc,
            range: true,
        },
    ]
}

fn mirror_routes(parsed: &Url, path: &str) -> Vec<Route> {
    let host = parsed.host_str().unwrap_or("");
    let mut out = Vec::new();
    let push = |out: &mut Vec<Route>, url: String, source: RouteSource| {
        out.push(Route {
            url,
            source,
            range: true,
        });
    };
    let push_range = |out: &mut Vec<Route>, url: String, source: RouteSource, range: bool| {
        out.push(Route { url, source, range });
    };

    match host {
        "github.com" => out.extend(adoptium_routes(path)),
        "resources.download.minecraft.net" => {
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/assets{path}")),
                RouteSource::Bmclapi,
            );
        }
        "libraries.minecraft.net" => {
            push(
                &mut out,
                with_base(ALIYUN_MAVEN, path),
                RouteSource::Aliyun,
            );
            push(
                &mut out,
                with_base(CERNET_MAVEN, &format!("/maven{path}")),
                RouteSource::Cernet,
            );
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/maven{path}")),
                RouteSource::Bmclapi,
            );
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/libraries{path}")),
                RouteSource::Bmclapi,
            );
        }
        "repo.maven.apache.org" | "repo1.maven.org" if path.starts_with("/maven2/") => {
            let tail = path.trim_start_matches("/maven2");
            push(
                &mut out,
                with_base(ALIYUN_MAVEN, &format!("/repository/public{tail}")),
                RouteSource::Aliyun,
            );
            push(
                &mut out,
                with_base(TENCENT_MAVEN, &format!("/repository/public{tail}")),
                RouteSource::Tencent,
            );
            push(
                &mut out,
                with_base(CERNET_MAVEN, &format!("/maven{tail}")),
                RouteSource::Cernet,
            );
        }
        "maven.minecraftforge.net" | "maven.fabricmc.net" => {
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/maven{path}")),
                RouteSource::Bmclapi,
            );
        }
        "files.minecraftforge.net" if path.starts_with("/maven") => {
            push(&mut out, with_base(BMCLAPI, path), RouteSource::Bmclapi);
        }
        "maven.neoforged.net" if path.starts_with("/releases/") => {
            let tail = path.trim_start_matches("/releases/");
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/maven/{tail}")),
                RouteSource::Bmclapi,
            );
            if tail.starts_with("net/neoforged/") {
                push(
                    &mut out,
                    format!("https://neoforged.forgecdn.net/{tail}"),
                    RouteSource::Alternate,
                );
            }
        }
        "meta.fabricmc.net" => {
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/fabric-meta{path}")),
                RouteSource::Bmclapi,
            );
        }
        "piston-meta.mojang.com"
        | "launchermeta.mojang.com"
        | "launcher.mojang.com"
        | "piston-data.mojang.com" => {
            push(&mut out, with_base(BMCLAPI, path), RouteSource::Bmclapi);
        }
        // 仅作文件兜底：镜像 302 跳到 CDN；API 元数据不走明文镜像
        "cdn.modrinth.com" => {
            push(&mut out, with_base(MCIM, path), RouteSource::Mcim);
        }
        "edge.forgecdn.net" | "mediafilez.forgecdn.net" | "media.forgecdn.net" => {
            for (base, candidate) in [
                (MEDIAFILEZ, "mediafilez.forgecdn.net"),
                (EDGE_FORGECDN, "edge.forgecdn.net"),
                (MEDIA_FORGECDN, "media.forgecdn.net"),
            ] {
                if candidate == host && candidate != "mediafilez.forgecdn.net" {
                    continue;
                }
                push_range(
                    &mut out,
                    with_base(base, path),
                    RouteSource::Official,
                    candidate != "edge.forgecdn.net",
                );
            }
        }
        _ => {}
    }
    out
}

pub fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .unwrap_or_default()
}

pub fn is_domestic(url: &str) -> bool {
    matches!(
        Url::parse(url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(str::to_string))
            .as_deref(),
        Some("bmclapi2.bangbang93.com")
        | Some("mod.mcimirror.top")
        | Some("mirrors.tuna.tsinghua.edu.cn")
        | Some("mirrors.ustc.edu.cn")
    )
}

pub fn resolve_routes(url: &str, mode: DownloadSourceMode) -> Vec<Route> {
    let normalized = normalize_url(url);
    let url = normalized.as_str();
    let official = Route {
        range: Url::parse(url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(|host| host.to_string()))
            .is_none_or(|host| host != "edge.forgecdn.net"),
        url: url.to_string(),
        source: RouteSource::Official,
    };
    if mode == DownloadSourceMode::OfficialOnly {
        return vec![official];
    }

    let Ok(parsed) = Url::parse(url) else {
        return vec![official];
    };
    let mut routes = mirror_routes(&parsed, parsed.path());
    routes.push(official);

    let mut seen = std::collections::HashSet::new();
    routes.retain(|route| seen.insert(route.url.clone()));

    // 跨平台备用源（如 CurseForge 文件的 Modrinth 镜像）作为最后候选
    if let Some(alternate) = alternate_of(url) {
        if !seen.contains(&alternate) {
            routes.push(Route {
                url: alternate,
                source: RouteSource::Alternate,
                range: true,
            });
        }
    }

    match mode {
        DownloadSourceMode::Auto => {
            // Auto: official-first, health data can push failing official behind mirror
        }
        DownloadSourceMode::MirrorPreferred => {
            routes.sort_by_key(|route| !route.source.is_mirror());
        }
        DownloadSourceMode::OfficialPreferred => {
            routes.sort_by_key(|route| route.source.is_mirror());
        }
        DownloadSourceMode::OfficialOnly => {}
    }
    // MCIM 文件只做最后兜底
    if matches!(
        host_of(url).as_str(),
        "cdn.modrinth.com" | "edge.forgecdn.net"
    ) {
        routes.sort_by_key(|route| route.source == RouteSource::Mcim);
    }
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(routes: &[Route]) -> Vec<String> {
        routes.iter().map(|route| route.url.clone()).collect()
    }

    #[test]
    fn registered_alternate_is_added_as_last_route() {
        let primary = "https://edge.forgecdn.net/files/777/888/alternate-test.jar";
        let backup = "https://cdn.modrinth.com/data/abc/versions/xyz/alternate-test.jar";
        register_alternate(primary, backup);
        let routes = resolve_routes(primary, DownloadSourceMode::Auto);
        let list = urls(&routes);
        assert!(list.contains(&backup.to_string()), "alternate missing: {list:?}");
        assert_eq!(list.last().unwrap(), backup, "alternate must be last");
        assert!(routes.last().unwrap().source == RouteSource::Alternate);
    }

    #[test]
    fn official_only_ignores_registered_alternate() {
        let primary = "https://edge.forgecdn.net/files/777/889/official-only-test.jar";
        let backup = "https://cdn.modrinth.com/data/abc/versions/xyz/official-only-test.jar";
        register_alternate(primary, backup);
        let routes = resolve_routes(primary, DownloadSourceMode::OfficialOnly);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].source, RouteSource::Official);
    }

    #[test]
    fn forge_files_mirror_keeps_single_maven_prefix() {
        let url =
            "https://files.minecraftforge.net/maven/net/minecraftforge/forge/1.20.1/forge.jar";
        let routes = resolve_routes(url, DownloadSourceMode::Auto);
        assert!(urls(&routes).contains(
            &"https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/1.20.1/forge.jar"
                .to_string()
        ));
        assert!(urls(&routes).iter().all(|u| !u.contains("/maven/maven/")));
    }

    #[test]
    fn forgecdn_hosts_cross_fill_candidates() {
        let url = "https://mediafilez.forgecdn.net/files/1/2/mod.jar";
        let routes = resolve_routes(url, DownloadSourceMode::Auto);
        let all = urls(&routes);
        assert!(all.contains(&"https://edge.forgecdn.net/files/1/2/mod.jar".to_string()));
        assert!(all.contains(&"https://media.forgecdn.net/files/1/2/mod.jar".to_string()));
        let edge = routes
            .iter()
            .find(|r| r.url == "https://edge.forgecdn.net/files/1/2/mod.jar")
            .unwrap();
        assert!(!edge.range);
        assert!(
            !all.iter().any(|url| url.contains("mcimirror")),
            "Forge CDN 文件不由 MCIM 兜底"
        );
    }

    #[test]
    fn forgecdn_prefers_mediafilez_first() {
        for host in [
            "edge.forgecdn.net",
            "media.forgecdn.net",
            "mediafilez.forgecdn.net",
        ] {
            let url = format!("https://{host}/files/1/2/mod.jar");
            let routes = resolve_routes(&url, DownloadSourceMode::Auto);
            assert_eq!(
                routes[0].url,
                "https://mediafilez.forgecdn.net/files/1/2/mod.jar",
                "wrong priority for {host}"
            );
        }
    }

    #[test]
    fn mcim_stays_last_for_files() {
        let url = "https://cdn.modrinth.com/data/x/a.jar";
        for mode in [DownloadSourceMode::Auto, DownloadSourceMode::MirrorPreferred] {
            let routes = resolve_routes(url, mode);
            let last = routes.last().unwrap();
            assert_eq!(last.source, RouteSource::Mcim);
            assert!(last.url.starts_with("https://mod.mcimirror.top/"));
        }
    }

    #[test]
    fn retired_hosts_restore_official_origins() {
        assert_eq!(
            normalize_url("https://cdn-alt.modrinth.com/data/a.jar?x=1"),
            "https://cdn.modrinth.com/data/a.jar?x=1"
        );
        assert_eq!(
            normalize_url("https://mod.tianpao.top/data/a.jar"),
            "https://cdn.modrinth.com/data/a.jar"
        );
        assert_eq!(
            normalize_url("https://mod.tianpao.top/files/1/2/a.jar"),
            "https://edge.forgecdn.net/files/1/2/a.jar"
        );
        assert_eq!(
            normalize_url("https://mod.tianpao.top/media/attachments/1/icon.png"),
            "https://media.forgecdn.net/attachments/1/icon.png"
        );
    }

    #[test]
    fn adoptium_archives_use_domestic_mirrors() {
        let url = "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.8%2B9/OpenJDK21U-jre_x64_windows_hotspot_21.0.8_9.zip";
        let routes = resolve_routes(url, DownloadSourceMode::Auto);
        assert_eq!(routes[0].url, "https://mirrors.tuna.tsinghua.edu.cn/Adoptium/21/jre/x64/windows/OpenJDK21U-jre_x64_windows_hotspot_21.0.8_9.zip");
        assert_eq!(routes[0].source, RouteSource::Tuna);
        assert_eq!(routes[1].url, "https://mirrors.ustc.edu.cn/github-release/adoptium/temurin21-binaries/LatestRelease/OpenJDK21U-jre_x64_windows_hotspot_21.0.8_9.zip");
        assert_eq!(routes[1].source, RouteSource::Ustc);
        assert_eq!(routes.last().unwrap().url, url);
    }

    #[test]
    fn adoptium_supported_majors_map_mirror_paths() {
        for (major, name) in [
            (8, "OpenJDK8U-jdk_x64_windows_hotspot_8u492b09.zip"),
            (17, "OpenJDK17U-jre_aarch64_mac_hotspot_17.0.17_10.tar.gz"),
            (25, "OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip"),
        ] {
            let url = format!(
                "https://github.com/adoptium/temurin{major}-binaries/releases/download/jdk/OpenJDK{major}U-x/{name}"
            );
            let routes = resolve_routes(&url, DownloadSourceMode::Auto);
            assert!(
                routes
                    .iter()
                    .any(|route| route.source == RouteSource::Tuna
                        && route.url.contains(&format!("/Adoptium/{major}/"))),
                "missing TUNA route for {url}"
            );
            assert!(
                routes
                    .iter()
                    .any(|route| route.source == RouteSource::Ustc
                        && route.url.ends_with(name)),
                "missing USTC route for {url}"
            );
        }
    }

    #[test]
    fn non_adoptium_github_archives_have_no_mirror() {
        let url = "https://github.com/example/repo/releases/download/v1/app.zip";
        let routes = resolve_routes(url, DownloadSourceMode::Auto);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].source, RouteSource::Official);
        let adoptium = "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.8%2B9/OpenJDK21U-jre_x64_windows_hotspot_21.0.8_9.zip";
        assert_eq!(
            resolve_routes(adoptium, DownloadSourceMode::OfficialOnly).len(),
            1
        );
    }

    #[test]
    fn api_urls_map_to_mcim_prefixes() {
        assert_eq!(
            api_mirror_url("https://api.modrinth.com/v2/project/abc").as_deref(),
            Some("https://mod.mcimirror.top/modrinth/v2/project/abc")
        );
        assert_eq!(
            api_mirror_url("https://api.curseforge.com/v1/mods/search").as_deref(),
            Some("https://mod.mcimirror.top/curseforge/v1/mods/search")
        );
        assert_eq!(api_mirror_url("https://example.com/v2/x"), None);
    }
}
