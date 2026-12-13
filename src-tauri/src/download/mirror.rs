use reqwest::Url;

use crate::config::DownloadSourceMode;

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const ALIYUN_MAVEN: &str = "https://maven.aliyun.com/repository/public";
const CERNET_MAVEN: &str = "https://mirrors.cernet.edu.cn";
const TENCENT_MAVEN: &str = "https://mirrors.cloud.tencent.com/nexus/repository/maven-public";
const MCIM: &str = "http://mod.mcimirror.top";
const MEDIAFILEZ: &str = "https://mediafilez.forgecdn.net";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouteSource {
    Official,
    Bmclapi,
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

pub fn resource_class(url: &str) -> ResourceClass {
    let Ok(parsed) = Url::parse(url) else {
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
        "edge.forgecdn.net" | "mediafilez.forgecdn.net" | "api.curseforge.com" => {
            ResourceClass::CurseForge
        }
        _ => ResourceClass::Other,
    }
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

    match host {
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
        "maven.minecraftforge.net" | "maven.fabricmc.net" | "files.minecraftforge.net" => {
            push(
                &mut out,
                with_base(BMCLAPI, &format!("/maven{path}")),
                RouteSource::Bmclapi,
            );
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
        "edge.forgecdn.net" => {
            // edge 对 Range 请求返回 404，直接给同路径的 mediafilez
            push(&mut out, with_base(MEDIAFILEZ, path), RouteSource::Official);
            push(&mut out, with_base(MCIM, path), RouteSource::Mcim);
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
        Some("bmclapi2.bangbang93.com") | Some("mod.mcimirror.top")
    )
}

pub fn resolve_routes(url: &str, mode: DownloadSourceMode) -> Vec<Route> {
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
    routes
}
