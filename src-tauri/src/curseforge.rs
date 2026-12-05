//! 第三方资源发现与安装

use crate::download_source;
use crate::model::DownloadSources;
use crate::install::download::{download_file, DownloadTask};
use crate::resource::ResourceKind;
use crate::vault::{self, SecretBundle};
use serde::{Deserialize, Serialize};

const API: &str = "https://api.curseforge.com/v1";
const GAME_ID: u32 = 432;
const CREDENTIAL_ID: &str = "service-curseforge";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceHit {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub logo: Option<CfImage>,
    #[serde(default)]
    pub screenshots: Vec<CfImage>,
    #[serde(default)]
    pub download_count: u64,
    #[serde(default)]
    pub authors: Vec<CfAuthor>,
    #[serde(rename = "dateModified", default)]
    pub date_modified: String,
    #[serde(default)]
    pub categories: Vec<CfCategory>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfImage {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfAuthor {
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfCategory {
    #[serde(default)]
    pub name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub hits: Vec<ResourceHit>,
    pub total: u64,
}

#[derive(Deserialize)]
struct Pagination {
    #[serde(default)]
    total_count: u64,
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    data: Vec<ResourceHit>,
    #[serde(default)]
    pagination: Option<Pagination>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModFile {
    file_name: String,
    download_url: Option<String>,
    file_length: u64,
    hashes: Vec<FileHash>,
    game_versions: Vec<String>,
    #[serde(default)]
    dependencies: Vec<FileDependency>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileHash {
    value: String,
    algo: u32,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileDependency {
    mod_id: u32,
    #[serde(default)]
    relation_type: u32,
}

#[derive(Deserialize)]
struct FilesResponse {
    #[serde(default)]
    data: Vec<ModFile>,
}

pub fn configured_key() -> Option<String> {
    if let Ok(Some(bundle)) = vault::load(CREDENTIAL_ID) {
        if let Some(key) = bundle.access_token {
            if !key.trim().is_empty() {
                return Some(key);
            }
        }
    }
    std::env::var("MCL_CURSEFORGE_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
}

pub fn has_key() -> bool {
    configured_key().is_some()
}

pub fn save_key(key: &str) -> Result<(), String> {
    let value = key.trim();
    if value.is_empty() {
        return Err("请填写 API Key".to_string());
    }
    vault::save(
        CREDENTIAL_ID,
        &SecretBundle {
            access_token: Some(value.to_string()),
            ..Default::default()
        },
    )
}

fn class_id(kind: ResourceKind) -> u32 {
    match kind {
        ResourceKind::Modpack => 4471,
        ResourceKind::Mod => 6,
        ResourceKind::ResourcePack => 12,
        ResourceKind::Shader => 6552,
        ResourceKind::World => 17,
        ResourceKind::DataPack => 6945,
        ResourceKind::Server => 0,
    }
}

fn sort_field(sort: &str, query: &str) -> u32 {
    match sort {
        "updated" => 3,
        "newest" | "created" => 11,
        "downloads" => 6,
        _ if query.trim().is_empty() => 6,
        _ => 1,
    }
}

pub async fn search(
    key: &str,
    query: &str,
    kind: ResourceKind,
    sort: &str,
    offset: u32,
    version: Option<&str>,
    sources: &DownloadSources,
) -> Result<SearchResult, String> {
    if kind == ResourceKind::Server {
        return Err("CurseForge 不提供服务器列表".to_string());
    }
    let mut params = vec![
        ("gameId".to_string(), GAME_ID.to_string()),
        ("classId".to_string(), class_id(kind).to_string()),
        ("index".to_string(), offset.to_string()),
        ("pageSize".to_string(), "18".to_string()),
        ("searchFilter".to_string(), query.trim().to_string()),
        ("sortField".to_string(), sort_field(sort, query).to_string()),
        ("sortOrder".to_string(), "desc".to_string()),
    ];
    if let Some(value) = version.filter(|v| !v.is_empty()) {
        params.push(("gameVersion".to_string(), value.to_string()));
    }
    let pairs: Vec<(&str, String)> = params.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let response = download_source::get(
        download_source::curseforge(&format!("{API}/mods/search"), sources),
        &pairs,
        &[("x-api-key".to_string(), key.to_string())],
    )
    .await?;
    if !response.status().is_success() {
        return Err(format!("CurseForge 搜索失败 HTTP {}", response.status().as_u16()));
    }

    let body: SearchResponse = response
        .json()
        .await
        .map_err(|e| format!("搜索结果无法解析：{e}"))?;
    Ok(SearchResult {
        hits: body.data,
        total: body.pagination.map(|p| p.total_count).unwrap_or(0),
    })
}

async fn fetch_files(
    key: &str,
    mod_id: u32,
    version: &str,
    sources: &DownloadSources,
) -> Result<Vec<ModFile>, String> {
    let params = vec![
        ("gameVersion".to_string(), version.to_string()),
        ("pageSize".to_string(), "30".to_string()),
        ("sortField".to_string(), "3".to_string()),
        ("sortOrder".to_string(), "desc".to_string()),
    ];
    let response = download_source::get(
        download_source::curseforge(&format!("{API}/mods/{mod_id}/files"), sources),
        &params.iter().map(|(k, v)| (k.as_str(), v.clone())).collect::<Vec<_>>(),
        &[("x-api-key".to_string(), key.to_string())],
    )
    .await
    ?;

    if !response.status().is_success() {
        return Err(format!("读取文件列表失败 HTTP {}", response.status().as_u16()));
    }

    let body: FilesResponse = response
        .json()
        .await
        .map_err(|e| format!("文件列表无法解析：{e}"))?;
    Ok(body.data)
}

fn loader_matches(file: &ModFile, loader: &str) -> bool {
    if loader == "原版" {
        return true;
    }
    file.game_versions
        .iter()
        .any(|value| value.eq_ignore_ascii_case(loader))
}

fn sha1_of(file: &ModFile) -> Option<String> {
    file.hashes
        .iter()
        .find(|hash| hash.algo == 1)
        .map(|hash| hash.value.clone())
}

async fn save_file(directory: &std::path::Path, file: &ModFile) -> Result<String, String> {
    let url = file
        .download_url
        .clone()
        .ok_or_else(|| "这个文件不允许通过 API 下载".to_string())?;
    download_file(DownloadTask {
        urls: download_source::cf_file(&url),
        path: directory.join(&file.file_name),
        sha1: sha1_of(file),
        size: Some(file.file_length),
    })
    .await?;
    Ok(file.file_name.clone())
}

pub async fn install(
    key: &str,
    game_directory: &std::path::Path,
    mod_id: u32,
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

    let files = fetch_files(key, mod_id, version, sources).await?;
    let file = files
        .iter()
        .find(|item| loader_matches(item, loader) && item.download_url.is_some())
        .ok_or_else(|| format!("没有找到适配 {version} 和 {loader} 的文件"))?;

    let mut names = vec![save_file(&folder, file).await?];

    // 只装必需依赖 一次展开
    for dependency in &file.dependencies {
        if dependency.relation_type != 3 {
            continue;
        }
        let Ok(dep_files) = fetch_files(key, dependency.mod_id, version, sources).await else {
            continue;
        };
        if let Some(dep_file) = dep_files
            .iter()
            .find(|item| loader_matches(item, loader) && item.download_url.is_some())
        {
            if let Ok(name) = save_file(&folder, dep_file).await {
                names.push(name);
            }
        }
    }

    Ok(names)
}
