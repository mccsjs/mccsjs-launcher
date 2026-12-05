use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::models::VersionSummary;
use crate::paths;
use crate::{AppError, AppResult};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const CACHE_TTL_SECS: u64 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub latest: Latest,
    pub versions: Vec<ManifestVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Latest {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub release_time: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionJson {
    pub id: String,
    #[serde(rename = "type", default)]
    pub version_type: String,
    pub main_class: String,
    #[serde(default)]
    pub assets: String,
    pub asset_index: Option<AssetIndex>,
    pub downloads: Option<VersionDownloads>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    pub java_version: Option<JavaVersionReq>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
    pub arguments: Option<Arguments>,
    pub logging: Option<Logging>,
    #[serde(rename = "inheritsFrom", default)]
    pub inherits_from: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndex {
    pub id: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionDownloads {
    pub client: Option<Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersionReq {
    pub component: Option<String>,
    pub major_version: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Logging {
    pub client: Option<LoggingClient>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingClient {
    pub argument: Option<String>,
    pub file: Option<Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Artifact {
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub extract: Option<ExtractRule>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtractRule {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDownloads {
    pub artifact: Option<Artifact>,
    pub classifiers: Option<HashMap<String, Artifact>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<ArgumentEntry>,
    #[serde(default)]
    pub jvm: Vec<ArgumentEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ArgumentEntry {
    Plain(String),
    Conditional(ArgumentValue),
}

#[derive(Debug, Clone, Deserialize)]
pub struct ArgumentValue {
    #[serde(default)]
    pub rules: Vec<Rule>,
    pub value: StringOrList,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum StringOrList {
    One(String),
    Many(Vec<String>),
}

fn fresh_cache(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age.as_secs() > CACHE_TTL_SECS {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn write_cache(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, text);
}

pub async fn fetch_manifest(client: &reqwest::Client) -> AppResult<Manifest> {
    let cache = paths::caches_dir().join("version_manifest_v2.json");
    if let Some(text) = fresh_cache(&cache) {
        if let Ok(manifest) = serde_json::from_str::<Manifest>(&text) {
            return Ok(manifest);
        }
    }
    let text = crate::mirror::fetch_text(client, MANIFEST_URL).await?;
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|e| AppError::new("meta", e.to_string()))?;
    write_cache(&cache, &text);
    Ok(manifest)
}

pub async fn fetch_version_json(
    client: &reqwest::Client,
    version: &ManifestVersion,
) -> AppResult<VersionJson> {
    let text = fetch_version_raw(client, version).await?;
    serde_json::from_str(&text).map_err(|e| AppError::new("meta_version", e.to_string()))
}

pub async fn fetch_version_raw(
    client: &reqwest::Client,
    version: &ManifestVersion,
) -> AppResult<String> {
    let cache = paths::caches_dir()
        .join("versions")
        .join(format!("{}.json", version.id));
    if let Ok(text) = std::fs::read_to_string(&cache) {
        return Ok(text);
    }
    let text = crate::mirror::fetch_text(client, &version.url).await?;
    write_cache(&cache, &text);
    Ok(text)
}

pub fn installed_versions() -> Vec<VersionSummary> {
    let dir = paths::game_dir().join("versions");
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            let json_path = path.join(format!("{id}.json"));
            if !json_path.is_file() {
                continue;
            }
            let version_type = std::fs::read_to_string(&json_path)
                .ok()
                .and_then(|text| serde_json::from_str::<VersionJson>(&text).ok())
                .map(|json| json.version_type)
                .filter(|kind| !kind.is_empty())
                .unwrap_or_else(|| "release".into());
            out.push(VersionSummary {
                id,
                version_type,
                installed: true,
            });
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn rules_allow(rules: &[Rule]) -> bool {
    let mut allow = false;
    for rule in rules {
        if rule.features.is_some() {
            continue;
        }
        if let Some(os) = &rule.os {
            if let Some(name) = &os.name {
                if name != "windows" {
                    continue;
                }
            }
            if let Some(arch) = &os.arch {
                let current = std::env::consts::ARCH;
                let alias = if current == "x86_64" { "amd64" } else { "x86" };
                if arch != current && arch != alias && arch != "x86" {
                    continue;
                }
            }
        }
        match rule.action.as_str() {
            "allow" => allow = true,
            "disallow" => allow = false,
            _ => {}
        }
    }
    allow
}

pub fn library_allowed(library: &Library) -> bool {
    library
        .rules
        .as_ref()
        .is_none_or(|rules| rules_allow(rules))
}

pub fn maven_path(name: &str) -> String {
    let (coords, extension) = match name.split_once('@') {
        Some((coords, ext)) => (coords, ext),
        None => (name, "jar"),
    };
    let parts: Vec<&str> = coords.split(':').collect();
    if parts.len() < 3 {
        return coords.to_string();
    }
    let (group, artifact, version) = (parts[0], parts[1], parts[2]);
    let classifier = parts.get(3);
    let group_path = group.replace('.', "/");
    match classifier {
        Some(classifier) => format!(
            "{group_path}/{artifact}/{version}/{artifact}-{version}-{classifier}.{extension}"
        ),
        None => {
            format!("{group_path}/{artifact}/{version}/{artifact}-{version}.{extension}")
        }
    }
}

pub struct LoadedVersion {
    pub json: VersionJson,
    pub base_id: String,
}

pub fn load_installed_version(version_id: &str) -> AppResult<LoadedVersion> {
    let root = paths::game_dir().join("versions");
    load_from(&root, version_id, 0)
}

fn load_from(root: &Path, version_id: &str, depth: u32) -> AppResult<LoadedVersion> {
    if depth > 5 {
        return Err(AppError::new("meta", "版本继承层级过深"));
    }
    let path = root.join(version_id).join(format!("{version_id}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|_| AppError::new("meta", format!("版本 {version_id} 未安装")))?;
    let json: VersionJson =
        serde_json::from_str(&text).map_err(|e| AppError::new("meta", e.to_string()))?;
    match json.inherits_from.clone() {
        Some(parent_id) => {
            let parent = load_from(root, &parent_id, depth + 1)?;
            let merged = merge(parent.json, json);
            Ok(LoadedVersion {
                json: merged,
                base_id: parent.base_id,
            })
        }
        None => Ok(LoadedVersion {
            base_id: version_id.to_string(),
            json,
        }),
    }
}

fn merge(mut parent: VersionJson, child: VersionJson) -> VersionJson {
    let VersionJson {
        id,
        version_type,
        main_class,
        assets,
        asset_index,
        downloads,
        libraries,
        java_version,
        minecraft_arguments,
        arguments,
        logging,
        inherits_from: _,
    } = child;
    parent.id = id;
    if !main_class.is_empty() {
        parent.main_class = main_class;
    }
    if !version_type.is_empty() {
        parent.version_type = version_type;
    }
    if !assets.is_empty() {
        parent.assets = assets;
    }
    if asset_index.is_some() {
        parent.asset_index = asset_index;
    }
    if downloads.is_some() {
        parent.downloads = downloads;
    }
    if java_version.is_some() {
        parent.java_version = java_version;
    }
    if minecraft_arguments.is_some() {
        parent.minecraft_arguments = minecraft_arguments;
    }
    if logging.is_some() {
        parent.logging = logging;
    }
    match (&mut parent.arguments, arguments) {
        (Some(dst), Some(mut src)) => {
            dst.game.append(&mut src.game);
            dst.jvm.append(&mut src.jvm);
        }
        (dst @ None, Some(src)) => *dst = Some(src),
        _ => {}
    }
    let mut child_libraries = libraries;
    parent.libraries.append(&mut child_libraries);
    parent.inherits_from = None;
    parent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> VersionJson {
        serde_json::from_str(text).expect("测试 JSON 解析失败")
    }

    #[test]
    fn merges_loader_profile_into_base() {
        let parent = parse(
            r#"{"id":"1.21.4","mainClass":"net.minecraft.client.main.Main",
            "libraries":[{"name":"a:a:1"}],
            "arguments":{"game":["--username","${auth_player_name}"],
            "jvm":["-cp","${classpath}"]}}"#,
        );
        let child = parse(
            r#"{"id":"fabric-loader-x-1.21.4","inheritsFrom":"1.21.4",
            "mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
            "libraries":[{"name":"b:b:1"}],
            "arguments":{"game":[],"jvm":["-DFabricMcEmu=net.minecraft.client.main.Main "]}}"#,
        );
        let merged = merge(parent, child);
        assert_eq!(merged.id, "fabric-loader-x-1.21.4");
        assert!(merged.main_class.starts_with("net.fabricmc.loader"));
        assert_eq!(merged.libraries.len(), 2);
        let args = merged.arguments.expect("合并后参数缺失");
        assert_eq!(args.game.len(), 2);
        assert_eq!(args.jvm.len(), 3);
        assert!(merged.inherits_from.is_none());
    }
}
