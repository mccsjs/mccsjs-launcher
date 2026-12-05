//! 版本安装编排

pub mod download;
pub mod manifest;
pub mod rules;
pub mod loader;

use crate::download_source;
use crate::model::{DownloadSources, Instance};
use download::DownloadTask;
use manifest::{AssetIndex, VersionDetails, VersionSummary};
use rules::Host;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub message: String,
}

impl InstallProgress {
    fn new(stage: &str) -> Self {
        Self {
            stage: stage.to_string(),
            done: 0,
            total: 0,
            message: String::new(),
        }
    }
}

pub type ProgressMap = Arc<Mutex<HashMap<String, InstallProgress>>>;
pub type CancelSet = Arc<Mutex<HashSet<String>>>;

fn update(progress: &ProgressMap, id: &str, value: InstallProgress) {
    if let Ok(mut map) = progress.lock() {
        map.insert(id.to_string(), value);
    }
}

fn cancelled(cancel: &CancelSet, id: &str) -> bool {
    cancel
        .lock()
        .map(|set| set.contains(id))
        .unwrap_or(false)
}

fn download_task(urls: Vec<String>, path: PathBuf, sha1: Option<String>, size: Option<u64>) -> DownloadTask {
    DownloadTask {
        urls,
        path,
        sha1,
        size,
    }
}

fn maven_path(name: &str, classifier: Option<&str>) -> Option<String> {
    let name = name.split('@').next().unwrap_or(name);
    let parts: Vec<&str> = name.split(':').collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let extra = classifier.map(str::to_string).or_else(|| parts.get(3).map(|value| (*value).to_string()));
    let file = match extra {
        Some(value) => format!("{artifact}-{version}-{value}.jar"),
        None => format!("{artifact}-{version}.jar"),
    };
    Some(format!("{group}/{artifact}/{version}/{file}"))
}

fn maven_url(library: &manifest::Library, relative: &str) -> Option<String> {
    let base = library
        .url
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("https://libraries.minecraft.net/");
    Some(format!("{}{}", base.trim_end_matches('/'), format!("/{relative}")))
}

fn native_arch(host: &Host) -> &'static str {
    match host.arch {
        "x64" => "64",
        "x86" => "32",
        other => other,
    }
}

fn library_tasks(
    details: &VersionDetails,
    libraries_root: &Path,
    host: &Host,
    sources: &DownloadSources,
) -> Vec<DownloadTask> {
    let mut tasks = Vec::new();
    for library in &details.libraries {
        if !rules::allows(&library.rules, host) {
            continue;
        }
        let native = library.natives.as_ref().and_then(|map| {
            map.get(&format!("natives-{}", host.os))
                .map(|value| value.replace("${arch}", native_arch(host)))
        });

        if library.downloads.is_none() {
            let relative = maven_path(&library.name, native.as_deref());
            if let Some(relative) = relative {
                if let Some(url) = maven_url(library, &relative) {
                    let sha1 = details
                        .checksums
                        .as_ref()
                        .and_then(|map| map.get(&library.name))
                        .cloned();
                    tasks.push(download_task(download_source::file(&url, sources), libraries_root.join(relative), sha1, None));
                }
            }
            continue;
        }

        let downloads = library.downloads.as_ref().unwrap();

        if let Some(classifier) = native {
            if let Some(file) = downloads
                .classifiers
                .as_ref()
                .and_then(|map| map.get(&classifier))
            {
                let relative = file
                    .path
                    .clone()
                    .or_else(|| maven_path(&library.name, Some(&classifier)));
                if let Some(relative) = relative {
                    tasks.push(download_task(
                        download_source::file(&file.url, sources),
                        libraries_root.join(relative),
                        file.sha1.clone(),
                        file.size,
                    ));
                }
            }
            continue;
        }

        if let Some(file) = &downloads.artifact {
            let relative = file
                .path
                .clone()
                .or_else(|| maven_path(&library.name, None));
            if let Some(relative) = relative {
                tasks.push(download_task(
                    download_source::file(&file.url, sources),
                    libraries_root.join(relative),
                    file.sha1.clone(),
                    file.size,
                ));
            }
        }
    }
    tasks
}

fn asset_tasks(index: &AssetIndex, assets_root: &Path, sources: &DownloadSources) -> Vec<DownloadTask> {
    index
        .objects
        .iter()
        .map(|(name, object)| {
            let hash = &object.hash;
            let target = if name.len() >= 2 {
                assets_root
                    .join("objects")
                    .join(&hash[..2])
                    .join(hash)
            } else {
                assets_root.join("objects").join(hash)
            };
            download_task(
                download_source::file(
                    &format!(
                        "https://resources.download.minecraft.net/{}/{}",
                        &hash[..2.min(hash.len())],
                        hash
                    ),
                    sources,
                ),
                target,
                Some(hash.clone()),
                Some(object.size),
            )
        })
        .collect()
}

fn copy_legacy_assets(index: &AssetIndex, assets_root: &Path) -> Result<(), String> {
    let legacy_root = assets_root.join("legacy");
    for (name, object) in &index.objects {
        let hash = &object.hash;
        let source = assets_root
            .join("objects")
            .join(&hash[..2.min(hash.len())])
            .join(hash);
        let target = legacy_root.join(name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("无法创建旧版资源目录：{e}"))?;
        }
        if !source.is_file() {
            continue;
        }
        std::fs::copy(&source, &target).map_err(|e| format!("无法复制旧版资源：{e}"))?;
    }
    Ok(())
}

async fn download_batch(
    tasks: Vec<DownloadTask>,
    label: &str,
    id: &str,
    progress: &ProgressMap,
) -> Result<(), String> {
    let total = tasks.len();
    let done = Arc::new(Mutex::new(0usize));
    let view = progress.clone();
    let current = id.to_string();
    let name = label.to_string();

    download::download_many(tasks, 4, move || {
        let mut counter = done.lock().unwrap_or_else(|error| error.into_inner());
        *counter += 1;
        let finished = *counter;
        drop(counter);
        update(
            &view,
            &current,
            InstallProgress {
                stage: name.clone(),
                done: finished,
                total,
                message: String::new(),
            },
        );
    })
    .await
}

/// 完整安装流程
pub async fn install(
    data_directory: &Path,
    game_directory: &Path,
    instance: &Instance,
    progress: ProgressMap,
    cancel: CancelSet,
) -> Result<(), String> {
    let id = &instance.id;
    let version_id = &instance.version;
    let sources = crate::store::load(data_directory).download_sources;
    update(&progress, id, InstallProgress::new("读取版本清单"));

    let versions: Vec<VersionSummary> = manifest::versions(data_directory, &sources).await?;
    let selected = versions
        .iter()
        .find(|version| version.id == *version_id)
        .ok_or_else(|| format!("版本清单里找不到 {version_id}"))?;

    if cancelled(&cancel, id) {
        return Err("安装已取消".to_string());
    }

    update(&progress, id, InstallProgress::new("读取版本信息"));
    let details = manifest::version_details(&selected.url, &sources).await?;

    let version_root = game_directory.join("versions").join(version_id);
    let libraries_root = game_directory.join("libraries");
    let assets_root = game_directory.join("assets");
    std::fs::create_dir_all(&version_root).map_err(|e| format!("无法创建版本目录：{e}"))?;

    let version_json = serde_json::to_vec_pretty(&details).map_err(|e| format!("版本信息无法保存：{e}"))?;
    std::fs::write(version_root.join(format!("{version_id}.json")), version_json)
        .map_err(|e| format!("无法保存版本信息：{e}"))?;

    if cancelled(&cancel, id) {
        return Err("安装已取消".to_string());
    }

    let mut tasks = Vec::new();
    if let Some(client) = details
        .downloads
        .as_ref()
        .and_then(|map| map.get("client"))
    {
        tasks.push(download_task(
            download_source::file(&client.url, &sources),
            version_root.join(format!("{version_id}.jar")),
            client.sha1.clone(),
            client.size,
        ));
    }
    if let Some(mappings) = details
        .downloads
        .as_ref()
        .and_then(|map| map.get("client_mappings"))
    {
        tasks.push(download_task(
            download_source::file(&mappings.url, &sources),
            version_root.join(format!("{version_id}-mappings.txt")),
            mappings.sha1.clone(),
            mappings.size,
        ));
    }
    if let Some(logging) = details.logging.as_ref().and_then(|map| map.get("client")) {
        let file = &logging.file;
        tasks.push(download_task(
            download_source::file(&file.url, &sources),
            assets_root.join("log_configs").join(file.id.clone()),
            Some(file.sha1.clone()),
            Some(file.size),
        ));
    }
    tasks.extend(library_tasks(&details, &libraries_root, &rules::current_host(), &sources));
    download_batch(tasks, "下载游戏文件", id, &progress).await?;

    if cancelled(&cancel, id) {
        return Err("安装已取消".to_string());
    }

    update(&progress, id, InstallProgress::new("读取资源索引"));
    let reference = details
        .asset_index
        .clone()
        .ok_or_else(|| "版本信息缺少资源索引".to_string())?;
    let index = manifest::asset_index(&reference, &sources).await?;
    let index_json = serde_json::to_vec_pretty(&index).map_err(|e| format!("资源索引无法保存：{e}"))?;
    std::fs::create_dir_all(assets_root.join("indexes")).map_err(|e| format!("无法创建资源目录：{e}"))?;
    std::fs::write(assets_root.join("indexes").join(format!("{}.json", reference.id)), index_json)
        .map_err(|e| format!("无法保存资源索引：{e}"))?;

    if cancelled(&cancel, id) {
        return Err("安装已取消".to_string());
    }

    download_batch(asset_tasks(&index, &assets_root, &sources), "下载资源", id, &progress).await?;

    if details.assets == "legacy" {
        copy_legacy_assets(&index, &assets_root)
            .map_err(|e| format!("整理旧版资源失败：{e}"))?;
    }

    if instance.loader != "原版" {
        update(&progress, id, InstallProgress::new("安装加载器"));
        let profile = loader::install(
            &instance.loader,
            instance.loader_version.as_deref(),
            version_id,
            game_directory,
            &sources,
            &progress,
            id,
        )
        .await?;
        update(
            &progress,
            id,
            InstallProgress {
                stage: "完成".to_string(),
                done: 1,
                total: 1,
                message: profile,
            },
        );
        return Ok(());
    }



    update(
        &progress,
        id,
        InstallProgress {
            stage: "完成".to_string(),
            done: 1,
            total: 1,
            message: String::new(),
        },
    );
    Ok(())
}

