//! 版本清单与版本 JSON

use crate::auth::{http_client, network_error};
use crate::download_source;
use crate::model::DownloadSources;
use crate::install::rules::Rule;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path, time::Duration};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const CACHE_TTL: Duration = Duration::from_secs(3600);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub time: String,
    pub release_time: String,
}

#[derive(Serialize, Deserialize)]
struct VersionManifest {
    versions: Vec<VersionSummary>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadInfo {
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<DownloadInfo>,
    #[serde(default)]
    pub classifiers: Option<HashMap<String, DownloadInfo>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub extract: Option<LibraryExtract>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LibraryExtract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndexRef {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    pub url: String,
    #[serde(default)]
    pub total_size: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoggingFile {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoggingConfig {
    pub file: LoggingFile,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionDetails {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub assets: String,
    #[serde(default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub downloads: Option<HashMap<String, DownloadInfo>>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub logging: Option<HashMap<String, LoggingConfig>>,
    #[serde(default)]
    pub checksums: Option<HashMap<String, String>>,
}

#[derive(Serialize, Deserialize)]
pub struct AssetIndex {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

fn cache_path(directory: &Path) -> std::path::PathBuf {
    directory.join("cache").join("version_manifest_v2.json")
}

fn cache_fresh(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    modified.elapsed().unwrap_or(Duration::MAX) < CACHE_TTL
}

/// 读取版本清单
pub async fn versions(directory: &Path, sources: &DownloadSources) -> Result<Vec<VersionSummary>, String> {
    let path = cache_path(directory);
    let cached = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<VersionManifest>(&bytes).ok());

    if !cache_fresh(&path) || cached.is_none() {
        let response = http_client()?
            .get(download_source::metadata(MANIFEST_URL, sources))
            .send()
            .await
            .map_err(|e| network_error("读取版本清单", e))?;
        if response.status().is_success() {
            if let Ok(bytes) = response.bytes().await {
                if let Ok(manifest) = serde_json::from_slice::<VersionManifest>(&bytes) {
                    if let Some(parent) = path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&path, &bytes);
                    return Ok(manifest.versions);
                }
            }
        }
    }

    cached
        .map(|manifest| manifest.versions)
        .ok_or_else(|| "无法读取版本清单 请检查网络连接".to_string())
}

pub async fn version_details(url: &str, sources: &DownloadSources) -> Result<VersionDetails, String> {
    let response = http_client()?
        .get(download_source::metadata(url, sources))
        .send()
        .await
        .map_err(|e| network_error("读取版本信息", e))?;
    if !response.status().is_success() {
        return Err(format!("读取版本信息失败 HTTP {}", response.status().as_u16()));
    }
    response
        .json()
        .await
        .map_err(|e| format!("版本信息无法解析：{e}"))
}

pub async fn asset_index(reference: &AssetIndexRef, sources: &DownloadSources) -> Result<AssetIndex, String> {
    let response = http_client()?
        .get(download_source::metadata(&reference.url, sources))
        .send()
        .await
        .map_err(|e| network_error("读取资源索引", e))?;
    if !response.status().is_success() {
        return Err(format!("读取资源索引失败 HTTP {}", response.status().as_u16()));
    }
    response
        .json()
        .await
        .map_err(|e| format!("资源索引无法解析：{e}"))
}
