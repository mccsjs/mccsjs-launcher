use std::sync::atomic::{AtomicU8, Ordering};

use crate::{AppError, AppResult};

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
const MCIM: &str = "https://mod.mcimirror.top";
const ALIYUN_MAVEN: &str = "https://maven.aliyun.com/repository/public";
const CERNET: &str = "https://mirrors.cernet.edu.cn";

/// 镜像模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorMode {
    OfficialOnly,
    Auto,
    MirrorPreferred,
}

impl MirrorMode {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "official" => Self::OfficialOnly,
            "mirror" | "bmclapi" => Self::MirrorPreferred,
            _ => Self::Auto,
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::OfficialOnly => 0,
            Self::Auto => 1,
            Self::MirrorPreferred => 2,
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            0 => Self::OfficialOnly,
            2 => Self::MirrorPreferred,
            _ => Self::Auto,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(1);

pub fn set_mode(mode: MirrorMode) {
    MODE.store(mode.code(), Ordering::Relaxed);
}

pub fn mode() -> MirrorMode {
    MirrorMode::from_code(MODE.load(Ordering::Relaxed))
}

fn push(urls: &mut Vec<String>, original: &str, url: String) {
    if url != original && !urls.iter().any(|existing| existing == &url) {
        urls.push(url);
    }
}

fn forgecdn_sibling(host: &str, path: &str) -> Option<String> {
    let sibling = match host {
        "edge.forgecdn.net" => "mediafilez.forgecdn.net",
        "mediafilez.forgecdn.net" => "edge.forgecdn.net",
        _ => return None,
    };
    if !path.starts_with("/files/") {
        return None;
    }
    Some(format!("https://{sibling}{path}"))
}

/// 生成镜像候选
pub fn candidate_urls(url: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let Some(rest) = url.strip_prefix("https://") else {
        return urls;
    };
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host.to_ascii_lowercase(), format!("/{path}")),
        None => (rest.to_ascii_lowercase(), String::new()),
    };
    let host = host.as_str();

    match host {
        "resources.download.minecraft.net" => {
            push(&mut urls, url, format!("{BMCLAPI}/assets{path}"));
        }
        "libraries.minecraft.net" => {
            push(&mut urls, url, format!("{ALIYUN_MAVEN}{path}"));
            push(&mut urls, url, format!("{CERNET}/maven{path}"));
            push(&mut urls, url, format!("{BMCLAPI}/maven{path}"));
            push(&mut urls, url, format!("{BMCLAPI}/libraries{path}"));
        }
        "maven.fabricmc.net" | "maven.minecraftforge.net" => {
            push(&mut urls, url, format!("{BMCLAPI}/maven{path}"));
        }
        "files.minecraftforge.net" if path.starts_with("/maven/") => {
            push(&mut urls, url, format!("{BMCLAPI}{path}"));
        }
        "maven.neoforged.net" => {
            if let Some(relative) = path.strip_prefix("/releases/") {
                push(&mut urls, url, format!("{BMCLAPI}/maven/{relative}"));
                if relative.starts_with("net/neoforged/") {
                    push(
                        &mut urls,
                        url,
                        format!("https://neoforged.forgecdn.net{}", path.as_str()),
                    );
                }
            }
        }
        "meta.fabricmc.net" => {
            push(&mut urls, url, format!("{BMCLAPI}/fabric-meta{path}"));
        }
        "piston-meta.mojang.com"
        | "launchermeta.mojang.com"
        | "launcher.mojang.com"
        | "piston-data.mojang.com" => {
            push(&mut urls, url, format!("{BMCLAPI}{path}"));
        }
        "api.modrinth.com" => {
            push(&mut urls, url, format!("{MCIM}/modrinth{path}"));
        }
        "cdn.modrinth.com" => {
            push(&mut urls, url, format!("{MCIM}{path}"));
        }
        "api.curseforge.com" => {
            push(&mut urls, url, format!("{MCIM}/curseforge{path}"));
        }
        "edge.forgecdn.net" => {
            if let Some(sibling) = forgecdn_sibling(host, &path) {
                push(&mut urls, url, sibling);
            }
            push(&mut urls, url, format!("{MCIM}{path}"));
        }
        "mediafilez.forgecdn.net" => {
            push(&mut urls, url, format!("{MCIM}{path}"));
        }
        _ => {}
    }
    urls
}

/// 本次尝试的候选顺序
pub fn ordered_candidates(url: &str) -> Vec<String> {
    match mode() {
        MirrorMode::OfficialOnly => vec![url.to_string()],
        MirrorMode::Auto => {
            let mut candidates = vec![url.to_string()];
            candidates.extend(candidate_urls(url));
            candidates
        }
        MirrorMode::MirrorPreferred => {
            let mut candidates = candidate_urls(url);
            candidates.push(url.to_string());
            candidates
        }
    }
}

fn net(err: reqwest::Error) -> AppError {
    AppError::new("network", err.to_string())
}

/// 文本获取（含镜像）
pub async fn fetch_text(client: &reqwest::Client, url: &str) -> AppResult<String> {
    let candidates = ordered_candidates(url);
    let mut last_err = AppError::new("network", "网络请求失败");
    for candidate in &candidates {
        for _ in 0..2 {
            match client.get(candidate).send().await {
                Ok(response) if response.status().is_success() => {
                    return response.text().await.map_err(net);
                }
                Ok(response) => {
                    last_err = AppError::new("network", format!("HTTP {}", response.status()));
                }
                Err(err) => last_err = net(err),
            }
        }
    }
    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_library_hosts_to_maven_mirrors() {
        let urls =
            candidate_urls("https://libraries.minecraft.net/org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar");
        assert!(urls.iter().any(|url| url.starts_with(ALIYUN_MAVEN)));
        assert!(urls.iter().any(|url| url.starts_with(CERNET)));
        assert!(urls.iter().any(|url| url.starts_with(BMCLAPI)));
    }

    #[test]
    fn maps_assets_meta_and_loader_hosts() {
        let assets = candidate_urls("https://resources.download.minecraft.net/ab/abcdef");
        assert_eq!(assets, vec![format!("{BMCLAPI}/assets/ab/abcdef")]);
        let manifest =
            candidate_urls("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json");
        assert_eq!(
            manifest,
            vec![format!("{BMCLAPI}/mc/game/version_manifest_v2.json")]
        );
        let fabric = candidate_urls("https://meta.fabricmc.net/v2/versions/loader");
        assert_eq!(
            fabric,
            vec![format!("{BMCLAPI}/fabric-meta/v2/versions/loader")]
        );
        let neo = candidate_urls(
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.268/neoforge-21.1.268-installer.jar",
        );
        assert!(neo.iter().any(|url| url.contains("forgecdn")));
        assert!(neo.iter().any(|url| url.starts_with(BMCLAPI)));
    }

    #[test]
    fn modrinth_api_and_cdn_use_mcim() {
        let api = candidate_urls("https://api.modrinth.com/v2/search");
        assert_eq!(api, vec![format!("{MCIM}/modrinth/v2/search")]);
        let cdn = candidate_urls("https://cdn.modrinth.com/data/AANobbMI/versions/x/sodium.jar");
        assert_eq!(
            cdn,
            vec![format!("{MCIM}/data/AANobbMI/versions/x/sodium.jar")]
        );
    }
}
