use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::download::{download_all, DownloadTask};
use crate::instances;
use crate::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalMod {
    pub file_name: String,
    pub size: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub downloads: u32,
    pub icon_url: Option<String>,
}

fn net(err: reqwest::Error) -> AppError {
    AppError::new("modrinth", err.to_string())
}

pub fn mods_dir(version_id: &str) -> AppResult<PathBuf> {
    Ok(instances::version_dir(version_id)?.join("mods"))
}

fn check_file_name(name: &str) -> AppResult<()> {
    if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
        return Err(AppError::new("invalid_name", "文件名不合法"));
    }
    Ok(())
}

pub fn list(version_id: &str) -> AppResult<Vec<LocalMod>> {
    let dir = mods_dir(version_id)?;
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let enabled = name.ends_with(".jar");
            if !enabled && !name.ends_with(".jar.disabled") {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(LocalMod {
                file_name: name,
                size: size.min(u64::from(u32::MAX)) as u32,
                enabled,
            });
        }
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(out)
}

pub fn set_enabled(version_id: &str, file_name: &str, enabled: bool) -> AppResult<()> {
    check_file_name(file_name)?;
    let dir = mods_dir(version_id)?;
    if enabled {
        if !file_name.ends_with(".jar.disabled") {
            return Ok(());
        }
        let target = dir.join(file_name.trim_end_matches(".disabled"));
        std::fs::rename(dir.join(file_name), target)?;
    } else {
        if !file_name.ends_with(".jar") {
            return Ok(());
        }
        let target = dir.join(format!("{file_name}.disabled"));
        std::fs::rename(dir.join(file_name), target)?;
    }
    Ok(())
}

pub fn delete(version_id: &str, file_name: &str) -> AppResult<()> {
    check_file_name(file_name)?;
    let path = mods_dir(version_id)?.join(file_name);
    std::fs::remove_file(path)?;
    Ok(())
}

pub fn open_dir(version_id: &str) -> AppResult<()> {
    let dir = mods_dir(version_id)?;
    std::fs::create_dir_all(&dir)?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| AppError::new("open", e.to_string()))
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct SearchHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    icon_url: Option<String>,
}

pub async fn modrinth_search(
    client: &reqwest::Client,
    query: &str,
    game_version: &str,
    loader: &str,
) -> AppResult<Vec<ModHit>> {
    let facets =
        format!(r#"[["project_type:mod"],["categories:{loader}"],["versions:{game_version}"]]"#);
    let response = client
        .get("https://api.modrinth.com/v2/search")
        .query(&[("query", query), ("limit", "20"), ("facets", &facets)])
        .send()
        .await
        .map_err(net)?;
    if !response.status().is_success() {
        return Err(AppError::new(
            "modrinth",
            format!("HTTP {}", response.status()),
        ));
    }
    let parsed: SearchResponse = response.json().await.map_err(net)?;
    Ok(parsed
        .hits
        .into_iter()
        .map(|hit| ModHit {
            project_id: hit.project_id,
            slug: hit.slug,
            title: hit.title,
            description: hit.description,
            downloads: hit.downloads.min(u64::from(u32::MAX)) as u32,
            icon_url: hit.icon_url,
        })
        .collect())
}

#[derive(Deserialize)]
struct VersionEntry {
    #[serde(default)]
    files: Vec<FileEntry>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct FileEntry {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    hashes: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Dependency {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    dependency_type: String,
}

async fn project_versions(
    client: &reqwest::Client,
    project_id: &str,
    game_version: &str,
    loader: &str,
) -> AppResult<Vec<VersionEntry>> {
    let url = format!("https://api.modrinth.com/v2/project/{project_id}/version");
    let game = format!(r#"["{game_version}"]"#);
    let loaders = format!(r#"["{loader}"]"#);
    let response = client
        .get(url)
        .query(&[("game_versions", game), ("loaders", loaders)])
        .send()
        .await
        .map_err(net)?;
    if !response.status().is_success() {
        return Err(AppError::new(
            "modrinth",
            format!("HTTP {}", response.status()),
        ));
    }
    response.json().await.map_err(net)
}

pub async fn modrinth_install(
    client: &reqwest::Client,
    version_id: &str,
    project_id: &str,
    game_version: &str,
    loader: &str,
) -> AppResult<u32> {
    let dir = mods_dir(version_id)?;
    std::fs::create_dir_all(&dir)?;

    let mut visited: HashSet<String> = HashSet::new();
    let mut queue = vec![project_id.to_string()];
    let mut tasks: Vec<DownloadTask> = Vec::new();
    while let Some(pid) = queue.pop() {
        if visited.len() >= 30 || !visited.insert(pid.clone()) {
            continue;
        }
        let Ok(versions) = project_versions(client, &pid, game_version, loader).await else {
            continue;
        };
        let Some(version) = versions.first() else {
            continue;
        };
        for dep in &version.dependencies {
            if dep.dependency_type == "required" {
                if let Some(dep_id) = &dep.project_id {
                    if !visited.contains(dep_id) {
                        queue.push(dep_id.clone());
                    }
                }
            }
        }
        let file = version
            .files
            .iter()
            .find(|file| file.primary)
            .or_else(|| version.files.first());
        let Some(file) = file else {
            continue;
        };
        let dest = dir.join(&file.filename);
        tasks.push(DownloadTask {
            url: file.url.clone(),
            dest,
            sha1: file.hashes.get("sha1").cloned(),
            size: None,
            label: file.filename.clone(),
        });
    }

    let count = tasks.len() as u32;
    let cancel = Arc::new(AtomicBool::new(false));
    download_all(client, tasks, 4, cancel, |_| {}).await?;
    Ok(count)
}
