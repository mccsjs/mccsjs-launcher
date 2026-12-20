use std::{io::Read, path::Path};

use tauri::AppHandle;

use crate::{
    download::{self, DownloadSpec},
    error::{Error, Result},
    meta::{
        manifest,
        version::{merge_versions, AssetIndex, NativeSpec, VersionJson},
    },
    state::AppState,
};

#[tracing::instrument(skip(state), err)]
pub async fn load_version_json(state: &AppState, version_id: &str) -> Result<VersionJson> {
    let path = state.paths.version_json(version_id);
    match state.files.read_async(&path).await {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(parsed) => {
                tracing::debug!("version json read from cache");
                return Ok(parsed);
            }
            Err(error) => tracing::warn!(path = %path.display(), %error, "version json is invalid"),
        },
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "version json could not be read")
        }
    }
    tracing::debug!("version json not cached, fetching from mojang");

    let manifest = manifest::fetch(&state.network, &state.files).await?;
    let entry = manifest
        .versions
        .iter()
        .find(|v| v.id == version_id)
        .ok_or_else(|| Error::NotFound(format!("版本 {version_id}")))?;

    let bytes = state
        .network
        .send(state.network.get(&entry.url))
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    state.files.write_atomic_async(&path, &bytes).await?;
    tracing::debug!(bytes = bytes.len(), "version json cached");
    Ok(serde_json::from_slice(&bytes)?)
}

pub async fn load_version_json_from(
    roots: &crate::paths::VersionRoots,
    version_id: &str,
) -> Result<VersionJson> {
    let path = roots.version_json(version_id);
    let text = std::fs::read_to_string(&path)
        .map_err(|error| Error::other(format!("读取版本 {} 失败：{error}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|error| Error::other(format!("解析版本 {} 失败：{error}", path.display())))
}

pub async fn load_merged_version_from(
    state: &AppState,
    roots: &crate::paths::VersionRoots,
    version_id: &str,
) -> Result<VersionJson> {
    let mut current = load_version_json_from(roots, version_id).await?;
    let mut depth = 0;
    while let Some(parent_id) = current.inherits_from.clone() {
        if depth > 5 {
            return Err(Error::other(format!("版本继承层级过深：{version_id}")));
        }
        let mut parent = match load_version_json_from(roots, &parent_id).await {
            Ok(parent) => parent,
            Err(_) => load_version_json(state, &parent_id).await?,
        };
        if parent.base_id.is_none() {
            parent.base_id = Some(parent.id.clone());
        }
        current = merge_versions(parent, current);
        depth += 1;
    }
    Ok(current)
}

pub async fn load_merged_version(state: &AppState, version_id: &str) -> Result<VersionJson> {
    let mut current = load_version_json(state, version_id).await?;
    let mut depth = 0;
    while let Some(parent_id) = current.inherits_from.clone() {
        if depth > 5 {
            return Err(Error::other(format!("版本继承层级过深：{version_id}")));
        }
        let mut parent = load_version_json(state, &parent_id).await?;
        if parent.base_id.is_none() {
            parent.base_id = Some(parent.id.clone());
        }
        current = merge_versions(parent, current);
        depth += 1;
    }
    if depth > 0 {
        tracing::debug!(version_id, depth, "merged inherited version json");
    }
    Ok(current)
}

/// natives 共享键：继承链根的原版版本 id
pub fn natives_key(version: &VersionJson) -> String {
    version
        .base_id
        .clone()
        .unwrap_or_else(|| version.id.clone())
}

pub async fn ensure_launch_jar(
    state: &AppState,
    version: &VersionJson,
) -> Result<std::path::PathBuf> {
    let source = state.paths.version_jar(version.client_jar_id());
    let destination = state.paths.version_jar(version.launch_jar_id());
    if source == destination {
        return Ok(source);
    }

    let source_metadata = state.files.metadata(&source)?;
    if state
        .files
        .metadata(&destination)
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() == source_metadata.len())
    {
        return Ok(destination);
    }

    state
        .files
        .link_or_copy_async(&source, &destination)
        .await?;
    tracing::info!(
        source = %source.display(),
        destination = %destination.display(),
        "created loader profile jar alias"
    );
    Ok(destination)
}

#[tracing::instrument(skip_all, fields(version_id = %version.id), err)]
async fn load_asset_index(
    state: &AppState,
    version: &VersionJson,
) -> Result<AssetIndex> {
    let asset_index = version
        .asset_index
        .as_ref()
        .ok_or_else(|| Error::other(format!("版本 {} 没有资源索引", version.id)))?;
    let path = state
        .paths
        .assets_indexes()
        .join(format!("{}.json", asset_index.id));
    if let Ok(bytes) = state.files.read_async(&path).await {
        if asset_index.sha1.is_empty() || crate::download::sha1_hex(&bytes) == asset_index.sha1 {
            if let Ok(parsed) = serde_json::from_slice(&bytes) {
                tracing::debug!(id = %asset_index.id, "asset index read from cache");
                return Ok(parsed);
            }
        }
    }
    tracing::info!(id = %asset_index.id, url = %asset_index.url, "downloading asset index");
    tracing::info!(url = %asset_index.url, "asset index request start");
    let response = state
        .network
        .send(state.network.get(&asset_index.url))
        .await?
        .error_for_status()?;
    let bytes = response.bytes().await?;
    if asset_index.sha1.is_empty() || crate::download::sha1_hex(&bytes) == asset_index.sha1 {
        state
            .files
            .write_atomic_async(&path, &bytes)
            .await?;
    } else {
        tracing::warn!(sha1 = %asset_index.sha1, "asset index checksum mismatch, keeping cache");
    }
    tracing::info!("asset index request done");
    Ok(serde_json::from_slice(&bytes)?)
}

#[tracing::instrument(skip_all, fields(count = natives.len(), dest = %dest.display()), err)]
pub(crate) fn extract_natives(
    files: &crate::files::FileManager,
    natives: &[NativeSpec],
    dest: &Path,
) -> Result<()> {
    files.ensure_dir(dest)?;
    for native in natives {
        let file = files.open(&native.spec.dest)?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|e| Error::other(format!("打开本地库压缩包失败：{e}")))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| Error::other(format!("读取本地库条目失败：{e}")))?;
            let name = entry.name()?.to_string();
            if entry.is_dir() || name.starts_with("META-INF/") {
                continue;
            }
            if native.exclude.iter().any(|ex| name.starts_with(ex)) {
                continue;
            }
            let out = dest.join(Path::new(&name).file_name().unwrap_or_default());
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            files.write_atomic(out, &buf)?;
        }
    }
    Ok(())
}

#[tracing::instrument(skip_all, fields(version_id = %version_id), err)]
pub async fn install_version(
    _app: &AppHandle,
    state: &AppState,
    _instance_id: &str,
    version_id: &str,
    task: &crate::tasks::TaskHandle,
) -> Result<()> {
    let started = std::time::Instant::now();
    task.stage("metadata");
    let version = load_merged_version(state, version_id).await?;
    let roots = state.paths.version_roots();

    let resolved = version.resolve_libraries(&roots);

    task.stage("assets-index");
    let asset_index = load_asset_index(state, &version).await?;

    let mut specs: Vec<DownloadSpec> = Vec::new();
    specs.extend(resolved.classpath.iter().cloned());
    specs.extend(resolved.natives.iter().map(|n| n.spec.clone()));
    specs.push(
        version
            .client_spec(&roots)
            .ok_or_else(|| Error::other(format!("版本 {} 没有客户端下载", version.id)))?,
    );
    specs.extend(asset_index.specs(&roots));

    let concurrency = state.db.load_settings()?.concurrent_downloads;
    let planned = specs.len();
    let specs = download::retain_missing(&state.files, specs, concurrency).await;
    tracing::info!(
        libraries = resolved.classpath.len(),
        natives = resolved.natives.len(),
        assets = asset_index.objects.len(),
        files = planned,
        missing = specs.len(),
        concurrency,
        "install plan resolved"
    );

    task.stage("downloading");
    task.set_total(
        specs.len() as u64,
        specs.iter().filter_map(|s| s.size).sum(),
    );
    if !specs.is_empty() {
        // 资源文件走共享 H2 批量，其余（客户端/依赖库/原生库）走原路径
        let assets_root = state.paths.assets_objects();
        let (asset_specs, other_specs): (Vec<_>, Vec<_>) = specs
            .into_iter()
            .partition(|spec| spec.dest.starts_with(&assets_root));
        let asset_total = asset_specs.len() as u64;
        let asset_bytes: u64 = asset_specs.iter().filter_map(|s| s.size).sum();
        let total = asset_total + other_specs.len() as u64;
        let total_bytes = asset_bytes + other_specs.iter().filter_map(|s| s.size).sum::<u64>();

        let asset_failed = download::download_assets(
            &state.network,
            &state.files,
            asset_specs,
            Some(task.token()),
            &|done, _, downloaded| {
                task.progress(done, total, downloaded, total_bytes);
            },
        )
        .await?;
        let report = download::download_many_reporting(
            &state.network,
            &state.files,
            other_specs,
            concurrency,
            |progress| {
                task.progress(
                    asset_total + progress.completed as u64,
                    total,
                    progress.downloaded_bytes + asset_bytes,
                    total_bytes,
                );
            },
            Some(task.token()),
            None,
            Some(&|attempt, max, reason| task.note_retry(attempt, max, reason)),
        )
        .await?;

        // 资源文件失败不阻塞安装，关键文件（客户端 jar、依赖库、原生库）失败才中止
        let asset_failures = asset_failed.len();
        for (dest, _) in &asset_failed {
            tracing::warn!(path = %dest.display(), "asset download failed, continuing");
        }
        if let Some((path, error)) = report.failed.first() {
            return Err(Error::other(format!(
                "{} 个关键文件下载失败（例如 {}：{error}）",
                report.failed.len(),
                path.display()
            )));
        }
        if asset_failures > 0 {
            tracing::warn!(count = asset_failures, "some assets failed to download");
        }
    }
    task.finish_phase();


    task.stage("natives");
    let natives = resolved.natives.clone();
    let natives_dir = state.paths.natives_dir(&natives_key(&version));
    let files = state.files.clone();
    tokio::task::spawn_blocking(move || extract_natives(&files, &natives, &natives_dir))
        .await
        .map_err(|e| Error::other(format!("解压本地库任务失败：{e}")))??;

    tracing::info!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        "install finished"
    );
    Ok(())
}
