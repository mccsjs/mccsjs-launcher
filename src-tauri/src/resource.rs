//! 资源发现与安装

use crate::auth::{http_client, network_error};
use crate::install::download::{download_file, DownloadTask};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::path::{Path, PathBuf};

const API: &str = "https://api.modrinth.com/v2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Mod,
    ResourcePack,
    Shader,
    World,
    DataPack,
}

impl ResourceKind {
    pub fn from_str(value: &str) -> Self {
        match value {
            "resourcepack" => Self::ResourcePack,
            "shader" => Self::Shader,
            "world" => Self::World,
            "datapack" => Self::DataPack,
            _ => Self::Mod,
        }
    }

    fn project_type(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::ResourcePack => "resourcepack",
            Self::Shader => "shader",
            Self::World => "world",
            Self::DataPack => "datapack",
        }
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::ResourcePack => "resourcepacks",
            Self::Shader => "shaderpacks",
            Self::World => "saves",
            Self::DataPack => "datapacks",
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
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub date_modified: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub gallery: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub hits: Vec<ResourceHit>,
    pub total: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledResource {
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Deserialize)]
struct VersionFile {
    filename: String,
    url: String,
    size: u64,
    primary: bool,
    hashes: serde_json::Value,
}

#[derive(Clone, Deserialize)]
struct Dependency {
    version_id: Option<String>,
    project_id: Option<String>,
    dependency_type: String,
}

#[derive(Clone, Deserialize)]
struct ProjectVersion {
    loaders: Vec<String>,
    game_versions: Vec<String>,
    files: Vec<VersionFile>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<ResourceHit>,
    #[serde(default)]
    total_hits: u64,
}

pub async fn search(
    query: &str,
    kind: ResourceKind,
    sort: &str,
    offset: u32,
    version: Option<&str>,
    loader: Option<&str>,
) -> Result<SearchResult, String> {
    let mut groups = vec![format!("[\"project_type:{}\"]", kind.project_type())];
    if let Some(value) = version.filter(|v| !v.is_empty()) {
        groups.push(format!("[\"versions:{}\"]", value));
    }
    if let Some(value) = loader.filter(|v| !v.is_empty() && *v != "原版") {
        let tag = match value {
            "Fabric" => "fabric",
            "Forge" => "forge",
            "NeoForge" => "neoforge",
            "Quilt" => "quilt",
            _ => "",
        };
        if !tag.is_empty() {
            groups.push(format!("[\"categories:{}\"]", tag));
        }
    }
    let facets = format!("[{}]", groups.join(","));
    let order = if sort == "relevance" || sort == "updated" || sort == "created" {
        sort
    } else {
        "downloads"
    };

    let response = http_client()?
        .get(format!("{API}/search"))
        .query(&[
            ("query", query.trim()),
            ("facets", facets.as_str()),
            ("limit", "20"),
            ("offset", &offset.to_string()),
            ("sort", order),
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
    Ok(SearchResult {
        hits: body.hits,
        total: body.total_hits,
    })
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

fn pick_file(
    versions: &[ProjectVersion],
    version: &str,
    loader: &str,
) -> Result<(usize, VersionFile), String> {
    let tags = loader_tags(loader);
    let index = versions.iter().position(|item| {
        let version_ok = item.game_versions.iter().any(|value| value == version);
        let loader_ok =
            tags.is_empty() || tags.iter().any(|tag| item.loaders.iter().any(|value| value == tag));
        version_ok && loader_ok
    });

    let Some(index) = index else {
        return Err(if tags.is_empty() {
            format!("没有找到适配 {version} 的版本")
        } else {
            format!("没有找到适配 {version} 和 {loader} 的版本")
        });
    };

    let mut files = versions[index].files.clone();
    if let Some(position) = files.iter().position(|file| file.primary) {
        return Ok((index, files.remove(position)));
    }
    files
        .into_iter()
        .next()
        .map(|file| (index, file))
        .ok_or_else(|| "这个版本没有可下载的文件".to_string())
}

async fn fetch_versions(project_id: &str) -> Result<Vec<ProjectVersion>, String> {
    let response = http_client()?
        .get(format!("{API}/project/{project_id}/version"))
        .query(&[("limit", "30")])
        .send()
        .await
        .map_err(|e| network_error("读取资源版本", e))?;

    if !response.status().is_success() {
        return Err(format!("读取资源版本失败 HTTP {}", response.status().as_u16()));
    }

    response
        .json()
        .await
        .map_err(|e| format!("资源版本无法解析：{e}"))
}

async fn fetch_version(version_id: &str) -> Result<ProjectVersion, String> {
    let response = http_client()?
        .get(format!("{API}/version/{version_id}"))
        .send()
        .await
        .map_err(|e| network_error("读取依赖版本", e))?;

    if !response.status().is_success() {
        return Err(format!("读取依赖版本失败 HTTP {}", response.status().as_u16()));
    }

    response
        .json()
        .await
        .map_err(|e| format!("依赖版本无法解析：{e}"))
}

async fn save_file(directory: &Path, file: VersionFile) -> Result<String, String> {
    let sha1 = file
        .hashes
        .get("sha1")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());
    let name = file.filename.clone();
    download_file(DownloadTask {
        url: file.url,
        path: directory.join(&name),
        sha1,
        size: Some(file.size),
    })
    .await?;
    Ok(name)
}

fn download_project<'a>(
    directory: &'a Path,
    project_id: &'a str,
    version: &'a str,
    loader: &'a str,
    visited: &'a mut HashSet<String>,
    names: &'a mut Vec<String>,
) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
    if !visited.insert(project_id.to_string()) {
        return Ok(());
    }

    let versions = fetch_versions(project_id).await?;
    let (index, file) = pick_file(&versions, version, loader)?;
    names.push(save_file(directory, file).await?);

    // 只装必需依赖
    let required: Vec<Dependency> = versions[index]
        .dependencies
        .iter()
        .filter(|item| item.dependency_type == "required")
        .cloned()
        .collect();

    for dependency in required {
        if let Some(version_id) = dependency.version_id {
            let detail = fetch_version(&version_id).await?;
            let mut files = detail.files;
            let primary = files.iter().position(|file| file.primary);
            let file = if let Some(index) = primary {
                Some(files.remove(index))
            } else {
                files.into_iter().next()
            };
            if let Some(file) = file {
                names.push(save_file(directory, file).await?);
            }
        } else if let Some(id) = dependency.project_id {
            download_project(directory, &id, version, loader, visited, names).await?;
        }
    }

    Ok(())
    })
}

pub async fn install(
    game_directory: &Path,
    project_id: &str,
    kind: ResourceKind,
    version: &str,
    loader: &str,
) -> Result<Vec<String>, String> {
    let folder = game_directory.join(kind.folder());
    std::fs::create_dir_all(&folder).map_err(|e| format!("无法创建资源目录：{e}"))?;
    let mut visited = HashSet::new();
    let mut names = Vec::new();
    download_project(
        &folder,
        project_id,
        version,
        loader,
        &mut visited,
        &mut names,
    )
    .await?;
    Ok(names)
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
