//! Forge 安装

use crate::model::DownloadSources;
use std::path::Path;

const FORGE_META: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";

fn forge_game_version(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split('-').collect();
    let candidate = parts.first().copied()?;
    if candidate.split('.').count() >= 2 {
        return Some(candidate.to_string());
    }
    None
}

fn pick_version(versions: &[String], game: &str, requested: Option<&str>) -> Result<String, String> {
    let matches: Vec<&String> = versions
        .iter()
        .filter(|value| forge_game_version(value).as_deref() == Some(game))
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
        .ok_or_else(|| format!("{game} 没有可用的 Forge 版本"))
}

/// 安装 Forge
pub fn install(
    requested: Option<&str>,
    game_version: &str,
    game_directory: &Path,
    sources: &DownloadSources,
) -> Result<String, String> {
    let text = super::installer::fetch_text(FORGE_META)
        .map_err(|_| "无法读取 Forge 元数据".to_string())?;
    let versions = super::installer::parse_versions(&text)?;
    let version = pick_version(&versions, game_version, requested)?;
    let name = format!("forge-{game_version}-{version}-installer.jar");
    let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{game_version}-{version}/{name}");
    super::installer::install_from_url(&name, &url, game_version, game_directory, sources)
}
