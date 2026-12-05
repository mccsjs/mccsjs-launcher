//! 资源发现与安装

use crate::download_source;
use crate::model::DownloadSources;
use crate::install::download::{download_file, DownloadTask};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::path::{Path, PathBuf};

const API: &str = "https://api.modrinth.com/v2";
const API_V3: &str = "https://api.modrinth.com/v3";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Modpack,
    Mod,
    ResourcePack,
    Shader,
    World,
    DataPack,
    Server,
}

impl ResourceKind {
    pub fn from_str(value: &str) -> Self {
        match value {
            "modpack" => Self::Modpack,
            "resourcepack" => Self::ResourcePack,
            "shader" => Self::Shader,
            "world" => Self::World,
            "datapack" => Self::DataPack,
            "server" => Self::Server,
            _ => Self::Mod,
        }
    }

    fn project_type(self) -> &'static str {
        match self {
            Self::Modpack => "modpack",
            Self::Mod => "mod",
            Self::ResourcePack => "resourcepack",
            Self::Shader => "shader",
            Self::World => "world",
            Self::DataPack => "datapack",
            Self::Server => "server",
        }
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::ResourcePack => "resourcepacks",
            Self::Shader => "shaderpacks",
            Self::World => "saves",
            Self::DataPack => "datapacks",
            Self::Modpack | Self::Server => "",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct ResourceHit {
    pub project_id: String,
    pub slug: String,
    #[serde(alias = "name")]
    pub title: String,
    #[serde(alias = "summary")]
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
    /// v3 搜索返回的主封面图
    #[serde(default)]
    pub featured_gallery: Option<String>,
    /// v3 搜索返回的项目主题色
    #[serde(default)]
    pub color: Option<u64>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub players_online: Option<u64>,
    #[serde(default)]
    pub players_max: Option<u64>,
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
    sources: &DownloadSources,
) -> Result<SearchResult, String> {
    if kind == ResourceKind::Server {
        return search_servers(query, sort, offset, sources).await;
    }
    let mut groups = vec![format!("[\"project_types:{}\"]", kind.project_type())];
    if let Some(value) = version.filter(|v| !v.is_empty()) {
        groups.push(format!("[\"game_versions:{}\"]", value));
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
    let order = match sort {
        "relevance" => "relevance",
        "updated" => "updated",
        "newest" | "created" => "newest",
        _ => "downloads",
    };

    let params = vec![
        ("query", query.trim().to_string()),
        ("facets", facets),
        ("limit", "18".to_string()),
        ("offset", offset.to_string()),
        ("sort", order.to_string()),
    ];
    let pairs: Vec<(&str, String)> = params.iter().map(|(k, v)| (*k, v.clone())).collect();
    let response = download_source::get(
        download_source::modrinth(&format!("{API_V3}/search"), sources),
        &pairs,
        &[],
    )
    .await?;

    if !response.status().is_success() {
        return Err(format!("资源搜索失败 HTTP {}", response.status().as_u16()));
    }

    let body: SearchResponse = response
        .json()
        .await
        .map_err(|e| format!("搜索结果无法解析：{e}"))?;
    let hits = body
        .hits
        .into_iter()
        .map(|mut hit| {
            if let Some(featured) = hit.featured_gallery.take().filter(|url| !url.is_empty()) {
                hit.gallery.retain(|url| url != &featured);
                hit.gallery.insert(0, featured);
            }
            hit
        })
        .collect();
    Ok(SearchResult {
        hits,
        total: body.total_hits,
    })
}

#[derive(Deserialize)]
struct ServerSearchResponse {
    #[serde(default)]
    hits: Vec<RawServerHit>,
    #[serde(default)]
    total_hits: u64,
}

#[derive(Deserialize)]
struct RawServerHit {
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    display_categories: Vec<String>,
    #[serde(default)]
    featured_gallery: Option<String>,
    #[serde(default)]
    gallery: Vec<String>,
    #[serde(default)]
    date_modified: Option<String>,
    #[serde(default)]
    minecraft_java_server: Option<RawJavaServer>,
}

#[derive(Deserialize)]
struct RawJavaServer {
    #[serde(default)]
    address: String,
    #[serde(default)]
    ping: Option<RawPing>,
}

#[derive(Deserialize)]
struct RawPing {
    #[serde(default)]
    data: Option<RawPingData>,
}

#[derive(Deserialize)]
struct RawPingData {
    #[serde(default)]
    players_online: Option<u64>,
    #[serde(default)]
    players_max: Option<u64>,
}

async fn search_servers(
    query: &str,
    sort: &str,
    offset: u32,
    sources: &DownloadSources,
) -> Result<SearchResult, String> {
    let order = match sort {
        "relevance" => "relevance",
        "updated" => "updated",
        "newest" | "created" => "newest",
        _ => "downloads",
    };
    let params = vec![
        ("query", query.trim().to_string()),
        ("facets", "[[\"project_types:minecraft_java_server\"]]".to_string()),
        ("limit", "18".to_string()),
        ("offset", offset.to_string()),
        ("index", order.to_string()),
    ];
    let pairs: Vec<(&str, String)> = params.iter().map(|(k, v)| (*k, v.clone())).collect();
    let response = download_source::get(
        download_source::modrinth(&format!("{API_V3}/search"), sources),
        &pairs,
        &[],
    )
    .await?;
    if !response.status().is_success() {
        return Err(format!("服务器搜索失败 HTTP {}", response.status().as_u16()));
    }

    let body: ServerSearchResponse = response
        .json()
        .await
        .map_err(|e| format!("服务器结果无法解析：{e}"))?;

    let hits = body
        .hits
        .into_iter()
        .filter_map(|item| {
            let java = item.minecraft_java_server?;
            let address = java.address.trim().to_string();
            if address.is_empty() {
                return None;
            }
            let ping = java.ping.and_then(|p| p.data);
            let mut gallery = Vec::new();
            if let Some(image) = item.featured_gallery.filter(|v| !v.is_empty()) {
                gallery.push(image);
            }
            gallery.extend(item.gallery);
            Some(ResourceHit {
                project_id: item.project_id,
                slug: item.slug,
                title: item.name,
                description: item.summary,
                icon_url: item.icon_url.filter(|v| !v.is_empty()),
                downloads: item.downloads,
                author: item.author,
                date_modified: item.date_modified.unwrap_or_default(),
                categories: item.display_categories,
                gallery,
                featured_gallery: None,
                color: None,
                address: Some(address),
                players_online: ping.as_ref().and_then(|p| p.players_online),
                players_max: ping.as_ref().and_then(|p| p.players_max),
            })
        })
        .collect();

    Ok(SearchResult {
        hits,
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

async fn fetch_versions(
    project_id: &str,
    sources: &DownloadSources,
) -> Result<Vec<ProjectVersion>, String> {
    let response = download_source::get(
        download_source::modrinth(&format!("{API}/project/{project_id}/version"), sources),
        &[("limit", "30".to_string())],
        &[],
    )
    .await?;

    if !response.status().is_success() {
        return Err(format!("读取资源版本失败 HTTP {}", response.status().as_u16()));
    }

    response
        .json()
        .await
        .map_err(|e| format!("资源版本无法解析：{e}"))
}

async fn fetch_version(version_id: &str, sources: &DownloadSources) -> Result<ProjectVersion, String> {
    let response = download_source::get(
        download_source::modrinth(&format!("{API}/version/{version_id}"), sources),
        &[],
        &[],
    )
    .await?;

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
        urls: vec![file.url],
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
    sources: &'a DownloadSources,
    visited: &'a mut HashSet<String>,
    names: &'a mut Vec<String>,
) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
    if !visited.insert(project_id.to_string()) {
        return Ok(());
    }

    let versions = fetch_versions(project_id, sources).await?;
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
            let detail = fetch_version(&version_id, sources).await?;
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
            download_project(directory, &id, version, loader, sources, visited, names).await?;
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
    sources: &DownloadSources,
) -> Result<Vec<String>, String> {
    let folder_name = kind.folder();
    if folder_name.is_empty() {
        return Err(if kind == ResourceKind::Modpack {
            "整合包安装还没接入".to_string()
        } else {
            "服务器不能安装到实例".to_string()
        });
    }
    let folder = game_directory.join(folder_name);
    std::fs::create_dir_all(&folder).map_err(|e| format!("无法创建资源目录：{e}"))?;
    let mut visited = HashSet::new();
    let mut names = Vec::new();
    download_project(
        &folder,
        project_id,
        version,
        loader,
        sources,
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
