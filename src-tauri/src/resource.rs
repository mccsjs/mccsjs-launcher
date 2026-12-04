//! 资源发现与安装

use crate::auth::{http_client, network_error};
use crate::install::download::{download_file, DownloadTask};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const API: &str = "https://api.modrinth.com/v2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Mod,
    ResourcePack,
    Shader,
}

impl ResourceKind {
    pub fn from_str(value: &str) -> Self {
        match value {
            "resourcepack" => Self::ResourcePack,
            "shader" => Self::Shader,
            _ => Self::Mod,
        }
    }

    fn project_type(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::ResourcePack => "resourcepack",
            Self::Shader => "shader",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::ResourcePack => "resourcepacks",
            Self::Shader => "shaderpacks",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub downloads: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledResource {
    pub name: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct VersionFile {
    filename: String,
    url: String,
    size: u64,
    primary: bool,
    hashes: serde_json::Value,
}

#[derive(Deserialize)]
struct ProjectVersion {
    loaders: Vec<String>,
    game_versions: Vec<String>,
    files: Vec<VersionFile>,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<ResourceHit>,
}

pub async fn search(query: &str, kind: ResourceKind) -> Result<Vec<ResourceHit>, String> {
    let facets = format!("[[\"project_type:{}\"]]", kind.project_type());
    let response = http_client()?
        .get(format!("{API}/search"))
        .query(&[
            ("query", query.trim()),
            ("facets", facets.as_str()),
            ("limit", "20"),
            ("sort", "downloads"),
        ])
        .send()
        .await
        .map_err(|e| network_error("搜索资源", e))?;

    if !response.status().is_success() {
        return Err(format!("资源搜索失败 HTTP {}", response.status().as_u16()));
    }

    let body: SearchResponse = response
        .json()
        .await
        .map_err(|e| format!("搜索结果无法解析：{e}"))?;
    Ok(body.hits)
}

fn loader_tags(loader: &str) -> Vec<&'static str> {
    match loader {
        "Fabric" => vec!["fabric"],
        "Forge" => vec!["forge"],
        "NeoForge" => vec!["neoforge"],
        "Quilt" => vec!["quilt"],
        _ => Vec::new(),
    }
}

fn pick_file(versions: Vec<ProjectVersion>, version: &str, loader: &str) -> Result<VersionFile, String> {
    let tags = loader_tags(loader);
    let matched = versions.into_iter().find(|item| {
        let version_ok = item.game_versions.iter().any(|value| value == version);
        let loader_ok = tags.is_empty() || tags.iter().any(|tag| item.loaders.iter().any(|value| value == tag));
        version_ok && loader_ok
    });

    let matched = matched.ok_or_else(|| {
        if tags.is_empty() {
            format!("没有找到适配 {version} 的版本")
        } else {
            format!("没有找到适配 {version} 和 {loader} 的版本")
        }
    })?;

    let mut files = matched.files;
    if let Some(index) = files.iter().position(|file| file.primary) {
        return Ok(files.remove(index));
    }
    files
        .into_iter()
        .next()
        .ok_or_else(|| "这个版本没有可下载的文件".to_string())
}

pub async fn install(
    game_directory: &Path,
    project_id: &str,
    kind: ResourceKind,
    version: &str,
    loader: &str,
) -> Result<String, String> {
    let response = http_client()?
        .get(format!("{API}/project/{project_id}/version"))
        .query(&[("limit", "30")])
        .send()
        .await
        .map_err(|e| network_error("读取资源版本", e))?;

    if !response.status().is_success() {
        return Err(format!("读取资源版本失败 HTTP {}", response.status().as_u16()));
    }

    let versions: Vec<ProjectVersion> = response
        .json()
        .await
        .map_err(|e| format!("资源版本无法解析：{e}"))?;
    let file = pick_file(versions, version, loader)?;

    let folder = game_directory.join(kind.folder());
    let target = folder.join(&file.filename);
    let sha1 = file
        .hashes
        .get("sha1")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());

    download_file(DownloadTask {
        url: file.url,
        path: target,
        sha1,
        size: Some(file.size),
    })
    .await?;

    Ok(file.filename)
}

pub fn installed(game_directory: &Path, kind: ResourceKind) -> Result<Vec<InstalledResource>, String> {
    let folder = game_directory.join(kind.folder());
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in std::fs::read_dir(&folder).map_err(|e| format!("无法读取资源目录：{e}"))? {
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        if !(lower.ends_with(".jar") || lower.ends_with(".zip")) {
            continue;
        }
        let size = entry.metadata().map(|value| value.len()).unwrap_or(0);
        items.push(InstalledResource { name, size });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

pub fn remove(game_directory: &Path, kind: ResourceKind, name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return Err("资源名称无效".to_string());
    }
    let target: PathBuf = game_directory.join(kind.folder()).join(name);
    if !target.is_file() {
        return Err("找不到这个文件".to_string());
    }
    std::fs::remove_file(&target).map_err(|e| format!("无法删除资源文件：{e}"))
}
