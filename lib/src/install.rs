use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Deserialize;

use crate::download::{download_all, DownloadProgress, DownloadTask};
use crate::meta::{self, Artifact, VersionJson};
use crate::paths;
use crate::{AppError, AppResult};

pub async fn install_version<F>(
    client: &reqwest::Client,
    version_id: &str,
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<()>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    let manifest = meta::fetch_manifest(client).await?;
    let entry = manifest
        .versions
        .into_iter()
        .find(|version| version.id == version_id)
        .ok_or_else(|| AppError::new("install", "版本不存在"))?;
    let raw = meta::fetch_version_raw(client, &entry).await?;
    let version: VersionJson =
        serde_json::from_str(&raw).map_err(|e| AppError::new("install", e.to_string()))?;

    let root = paths::game_dir();
    let version_dir = root.join("versions").join(version_id);
    std::fs::create_dir_all(&version_dir)?;
    std::fs::write(version_dir.join(format!("{version_id}.json")), &raw)?;

    let mut tasks: Vec<DownloadTask> = Vec::new();
    build_tasks(client, &version, version_id, &mut tasks).await?;
    download_all(client, tasks, concurrency, cancel, on_progress).await?;
    extract_natives(&version, &version_dir)?;
    Ok(())
}

#[derive(Deserialize)]
struct AssetIndexJson {
    #[serde(default)]
    objects: HashMap<String, AssetObject>,
}

#[derive(Deserialize)]
struct AssetObject {
    hash: String,
    size: u64,
}

fn add_library_task(
    tasks: &mut Vec<DownloadTask>,
    libraries: &Path,
    name: &str,
    artifact: &Artifact,
) {
    let path = meta::maven_path(name);
    let url = if artifact.url.is_empty() {
        format!("https://libraries.minecraft.net/{path}")
    } else {
        artifact.url.clone()
    };
    tasks.push(DownloadTask {
        url,
        dest: libraries.join(&path),
        sha1: artifact.sha1.clone(),
        size: artifact.size,
        label: path,
    });
}

async fn build_tasks(
    client: &reqwest::Client,
    version: &VersionJson,
    version_id: &str,
    tasks: &mut Vec<DownloadTask>,
) -> AppResult<()> {
    let root = paths::game_dir();
    let libraries = root.join("libraries");

    if let Some(client_artifact) = version.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        tasks.push(DownloadTask {
            url: client_artifact.url.clone(),
            dest: root
                .join("versions")
                .join(version_id)
                .join(format!("{version_id}.jar")),
            sha1: client_artifact.sha1.clone(),
            size: client_artifact.size,
            label: format!("{version_id}.jar"),
        });
    }

    for library in version
        .libraries
        .iter()
        .filter(|l| meta::library_allowed(l))
    {
        if let Some(downloads) = &library.downloads {
            if let Some(artifact) = &downloads.artifact {
                add_library_task(tasks, &libraries, &library.name, artifact);
            }
            if let (Some(natives), Some(classifiers)) = (&library.natives, &downloads.classifiers) {
                if let Some(classifier) = natives.get("windows") {
                    if let Some(artifact) = classifiers.get(classifier) {
                        let name = format!("{}:{}", library.name, classifier);
                        add_library_task(tasks, &libraries, &name, artifact);
                    }
                }
            }
        }
        if library
            .downloads
            .as_ref()
            .and_then(|d| d.artifact.as_ref())
            .is_none()
        {
            if let Some(base) = &library.url {
                let path = meta::maven_path(&library.name);
                tasks.push(DownloadTask {
                    url: format!("{}/{path}", base.trim_end_matches('/')),
                    dest: libraries.join(&path),
                    sha1: None,
                    size: None,
                    label: path,
                });
            }
        }
    }

    if let Some(logging) = version.logging.as_ref().and_then(|l| l.client.as_ref()) {
        if let Some(file) = &logging.file {
            let name = file
                .url
                .rsplit('/')
                .next()
                .unwrap_or("log4j.xml")
                .to_string();
            tasks.push(DownloadTask {
                url: file.url.clone(),
                dest: root.join("assets").join("log_configs").join(&name),
                sha1: file.sha1.clone(),
                size: file.size,
                label: name,
            });
        }
    }

    if let Some(index) = &version.asset_index {
        let Some(index_url) = &index.url else {
            return Err(AppError::new("install", "缺少资源索引"));
        };
        let text = crate::mirror::fetch_text(client, index_url).await?;
        let parsed: AssetIndexJson =
            serde_json::from_str(&text).map_err(|e| AppError::new("install", e.to_string()))?;
        for object in parsed.objects.values() {
            let prefix = &object.hash[..2];
            tasks.push(DownloadTask {
                url: format!(
                    "https://resources.download.minecraft.net/{prefix}/{}",
                    object.hash
                ),
                dest: root
                    .join("assets")
                    .join("objects")
                    .join(prefix)
                    .join(&object.hash),
                sha1: Some(object.hash.clone()),
                size: Some(object.size),
                label: format!("assets/{prefix}/{}", object.hash),
            });
        }
        tasks.push(DownloadTask {
            url: index_url.clone(),
            dest: root
                .join("assets")
                .join("indexes")
                .join(format!("{}.json", index.id)),
            sha1: index.sha1.clone(),
            size: index.size,
            label: format!("indexes/{}.json", index.id),
        });
    }
    Ok(())
}

pub async fn install_libraries<F>(
    client: &reqwest::Client,
    libraries: &[meta::Library],
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<()>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    let libraries_dir = paths::game_dir().join("libraries");
    let mut tasks = Vec::new();
    for library in libraries.iter().filter(|l| meta::library_allowed(l)) {
        if let Some(artifact) = library.downloads.as_ref().and_then(|d| d.artifact.as_ref()) {
            add_library_task(&mut tasks, &libraries_dir, &library.name, artifact);
        } else if let Some(base) = &library.url {
            let path = meta::maven_path(&library.name);
            tasks.push(DownloadTask {
                url: format!("{}/{path}", base.trim_end_matches('/')),
                dest: libraries_dir.join(&path),
                sha1: None,
                size: None,
                label: path,
            });
        }
    }
    download_all(client, tasks, concurrency, cancel, on_progress).await
}

fn extract_natives(version: &VersionJson, version_dir: &Path) -> AppResult<()> {
    let mut jars: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for library in version
        .libraries
        .iter()
        .filter(|l| meta::library_allowed(l))
    {
        let Some(natives) = &library.natives else {
            continue;
        };
        let Some(classifier) = natives.get("windows") else {
            continue;
        };
        let Some(downloads) = &library.downloads else {
            continue;
        };
        if downloads
            .classifiers
            .as_ref()
            .and_then(|c| c.get(classifier))
            .is_none()
        {
            continue;
        }
        let jar = paths::game_dir()
            .join("libraries")
            .join(meta::maven_path(&format!(
                "{}:{}",
                library.name, classifier
            )));
        let exclude = library
            .extract
            .as_ref()
            .map(|e| e.exclude.clone())
            .unwrap_or_default();
        jars.push((jar, exclude));
    }
    if jars.is_empty() {
        return Ok(());
    }
    let natives_dir = version_dir.join("natives");
    std::fs::create_dir_all(&natives_dir)?;
    for (jar, exclude) in jars {
        extract_zip(&jar, &natives_dir, &exclude)?;
    }
    Ok(())
}

fn extract_zip(jar: &Path, target: &Path, excludes: &[String]) -> AppResult<()> {
    let file = std::fs::File::open(jar)?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| AppError::new("install", e.to_string()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| AppError::new("install", e.to_string()))?;
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        let path_text = path.to_string_lossy().replace('\\', "/");
        if path_text.starts_with("META-INF/")
            || excludes
                .iter()
                .any(|prefix| path_text.starts_with(prefix.as_str()))
        {
            continue;
        }
        let out = target.join(&path);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out_file = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut out_file)?;
    }
    Ok(())
}

pub fn is_cancelled(cancel: &Arc<AtomicBool>) -> bool {
    cancel.load(Ordering::Relaxed)
}
