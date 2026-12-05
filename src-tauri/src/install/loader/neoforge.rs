//! NeoForge 安装

use crate::model::DownloadSources;
use std::path::Path;

const NEO_META: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const NEO_OLD_META: &str = "https://neoforged.forgecdn.net/releases/net/neoforged/forge/maven-metadata.xml";
const NEO_BACKUP: &str = "https://neoforged.forgecdn.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const NEO_ROOT: &str = "https://neoforged.forgecdn.net/releases";

fn neo_game_version(value: &str) -> Option<String> {
    let clean = value.split('+').next().unwrap_or(value);
    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() < 3 {
        return None;
    }
    let major = parts[0].parse::<u32>().ok()?;
    let minor = parts[1].parse::<u32>().ok()?;
    if major >= 26 {
        return Some(if parts.len() >= 4 && parts[2] != "0" {
            format!("{major}.{minor}.{}", parts[2])
        } else {
            format!("{major}.{minor}")
        });
    }
    if major == 21 || major == 20 {
        return Some(format!("{major}.{minor}"));
    }
    if major == 47 {
        return Some("1.20.1".to_string());
    }
    None
}

fn pick_version(versions: &[String], game: &str, requested: Option<&str>) -> Result<String, String> {
    let matches: Vec<&String> = versions
        .iter()
        .filter(|value| neo_game_version(value).as_deref() == Some(game))
        .collect();
    if let Some(value) = requested.filter(|value| !value.is_empty()) {
        return matches
            .iter()
            .find(|candidate| candidate.as_str() == value)
            .map(|value| (*value).clone())
            .ok_or_else(|| format!("找不到加载器版本 {value}"));
    }
    matches
        .iter()
        .find(|value| super::installer::stable(value))
        .or_else(|| matches.first())
        .map(|value| (*value).clone())
        .ok_or_else(|| format!("{game} 没有可用的 NeoForge 版本"))
}

/// 安装 NeoForge
pub fn install(
    requested: Option<&str>,
    game_version: &str,
    game_directory: &Path,
    sources: &DownloadSources,
) -> Result<String, String> {
    let text = super::installer::fetch_text(NEO_META)
        .or_else(|_| super::installer::fetch_text(NEO_BACKUP))
        .or_else(|_| super::installer::fetch_text(NEO_OLD_META))
        .map_err(|_| "无法读取 NeoForge 元数据".to_string())?;
    let versions = super::installer::parse_versions(&text)?;
    let version = pick_version(&versions, game_version, requested)?;
    if version.starts_with("47.") {
        let name = format!("forge-1.20.1-{version}-installer.jar");
        let url = format!("{NEO_ROOT}/net/neoforged/forge/{version}/{name}");
        super::installer::install_from_url(&name, &url, game_version, game_directory, sources)
    } else {
        let name = format!("neoforge-{version}-installer.jar");
        let url = format!("{NEO_ROOT}/net/neoforged/neoforge/{version}/{name}");
        super::installer::install_from_url(&name, &url, game_version, game_directory, sources)
    }
}
