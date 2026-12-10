pub mod liteloader;
pub mod optifine;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use tauri::AppHandle;

use crate::{
    config::Instance,
    download::{self, DownloadSpec},
    error::{Error, Result},
    files::FileManager,
    install, java,
    network::NetworkManager,
    paths::{DataRoot, Paths},
    state::AppState,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Loader {
    Fabric,
    Quilt,
    Neoforge,
    Forge,
    LegacyFabric,
    Babric,
    Cleanroom,
    LiteLoader,
    Optifine,
}

impl Loader {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "fabric" => Ok(Loader::Fabric),
            "quilt" => Ok(Loader::Quilt),
            "neoforge" => Ok(Loader::Neoforge),
            "forge" => Ok(Loader::Forge),
            "legacyfabric" => Ok(Loader::LegacyFabric),
            "babric" => Ok(Loader::Babric),
            "cleanroom" => Ok(Loader::Cleanroom),
            "liteloader" => Ok(Loader::LiteLoader),
            "optifine" => Ok(Loader::Optifine),
            other => Err(Error::other(format!("未知的加载器 {other}"))),
        }
    }
}

const CLEANROOM_MAVEN: &str =
    "https://repo.cleanroommc.com/releases/com/cleanroommc/cleanroom/maven-metadata.xml";
const CLEANROOM_RELEASES: &str =
    "https://api.github.com/repos/CleanroomMC/Cleanroom/releases?per_page=100";

#[derive(Deserialize)]
struct FabricLoaderEntry {
    loader: FabricLoaderVersion,
}

#[derive(Deserialize)]
struct FabricLoaderVersion {
    version: String,
}

#[derive(Deserialize)]
struct MavenMetadata {
    versioning: MavenVersioning,
}

#[derive(Deserialize)]
struct MavenVersioning {
    versions: MavenVersions,
}

#[derive(Deserialize)]
struct MavenVersions {
    #[serde(rename = "version", default)]
    values: Vec<String>,
}

#[derive(Deserialize)]
struct ForgePromotions {
    promos: HashMap<String, String>,
}

#[derive(Deserialize)]
struct LegacyFabricMetadata {
    loader: Vec<LegacyFabricLoaderEntry>,
}

#[derive(Deserialize)]
struct LegacyFabricLoaderEntry {
    version: String,
    #[serde(default)]
    game: Vec<String>,
}

async fn fetch_json<T: serde::de::DeserializeOwned>(
    client: &NetworkManager,
    url: &str,
) -> Result<T> {
    client
        .send(client.get(url))
        .await?
        .error_for_status()?
        .json()
        .await
}

async fn fetch_maven_versions(client: &NetworkManager, url: &str) -> Result<Vec<String>> {
    let bytes = client
        .send(client.get(url))
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let metadata: MavenMetadata = quick_xml::de::from_reader(bytes.as_ref())
        .map_err(|error| Error::other(format!("解析 Maven 元数据失败：{error}")))?;
    Ok(metadata.versioning.versions.values)
}

fn neoforge_prefix(game_version: &str) -> String {
    match game_version.strip_prefix("1.") {
        Some(rest) if rest.contains('.') => format!("{rest}."),
        Some(rest) => format!("{rest}.0."),
        None => format!("{game_version}."),
    }
}

#[tracing::instrument(skip(client), fields(loader = ?loader), err)]
pub async fn list_loader_versions(
    client: &NetworkManager,
    loader: Loader,
    game_version: &str,
) -> Result<Vec<String>> {
    let inner = list_loader_versions_inner(client, loader, game_version).await;
    match inner {
        Ok(versions) => Ok(versions),
        Err(Error::HttpStatus(status)) if status == reqwest::StatusCode::NOT_FOUND => Ok(Vec::new()),
        Err(Error::HttpResponse { status, .. }) if status == reqwest::StatusCode::NOT_FOUND => {
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    }
}

async fn list_loader_versions_inner(
    client: &NetworkManager,
    loader: Loader,
    game_version: &str,
) -> Result<Vec<String>> {
    match loader {
        Loader::Fabric => {
            let url = format!("https://meta.fabricmc.net/v2/versions/loader/{game_version}");
            let entries: Vec<FabricLoaderEntry> = fetch_json(client, &url).await?;
            Ok(entries.into_iter().map(|e| e.loader.version).collect())
        }
        Loader::Quilt => {
            let url = format!("https://meta.quiltmc.org/v3/versions/loader/{game_version}");
            let entries: Vec<FabricLoaderEntry> = fetch_json(client, &url).await?;
            Ok(entries.into_iter().map(|e| e.loader.version).collect())
        }
        Loader::Neoforge => {
            let mut versions: Vec<String> = fetch_maven_versions(
                client,
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml",
            )
            .await?
            .into_iter()
            .filter(|version| version.starts_with(&neoforge_prefix(game_version)))
            .collect();
            versions.reverse();
            Ok(versions)
        }
        Loader::Forge => {
            let data: ForgePromotions = fetch_json(
                client,
                "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
            )
            .await?;
            let mut versions = Vec::new();
            if let Some(v) = data.promos.get(&format!("{game_version}-recommended")) {
                versions.push(v.clone());
            }
            if let Some(v) = data.promos.get(&format!("{game_version}-latest")) {
                if !versions.contains(v) {
                    versions.push(v.clone());
                }
            }
            Ok(versions)
        }
        Loader::LegacyFabric => {
            let data: LegacyFabricMetadata =
                fetch_json(client, "https://meta.legacyfabric.net/v2/versions/").await?;
            Ok(data
                .loader
                .into_iter()
                .filter(|entry| entry.game.iter().any(|g| g == game_version))
                .map(|entry| entry.version)
                .collect())
        }
        Loader::Cleanroom => {
            if game_version != "1.12.2" {
                return Ok(Vec::new());
            }
            Ok(cleanroom_versions(client).await)
        }
        Loader::LiteLoader => {
            liteloader::list_versions(client, game_version)
                .await
                .or_else(|_| Ok(Vec::new()))
        }
        Loader::Optifine => {
            optifine::list_versions(client, game_version)
                .await
                .or_else(|_| Ok(Vec::new()))
        }
        Loader::Babric => {
            if game_version != "b1.7.3" {
                return Ok(Vec::new());
            }
            let url =
                "https://maven.glass-launcher.net/babric/babric/fabric-loader/maven-metadata.xml";
            let text = match client.send(client.get(url)).await {
                Ok(resp) => resp.text().await.unwrap_or_default(),
                Err(_) => String::new(),
            };
            let mut versions: Vec<String> = text
                .lines()
                .filter_map(|line| {
                    let trimmed = line.trim();
                    trimmed
                        .strip_prefix("<version>")
                        .and_then(|v| v.strip_suffix("</version>"))
                        .map(|s| s.trim().to_string())
                })
                .collect();
            if versions.is_empty() {
                Ok(vec!["0.15.6-babric.2".to_string()])
            } else {
                versions.reverse();
                Ok(versions)
            }
        }
    }
}

#[tracing::instrument(skip(state), err)]
async fn install_profile_json(state: &AppState, url: &str) -> Result<String> {
    let profile: serde_json::Value = fetch_json(&state.network, url).await?;
    let id = profile
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::other("加载器配置缺少 id。"))?
        .to_string();
    state
        .files
        .write_atomic_async(
            state.paths.version_json(&id),
            serde_json::to_vec_pretty(&profile)?,
        )
        .await?;
    tracing::info!(version_id = %id, "loader profile written");
    Ok(id)
}

fn installer_target(paths: &Paths, expected_id: &str) -> PathBuf {
    if paths.versions() == paths.default_for(DataRoot::Versions)
        && paths.libraries() == paths.default_for(DataRoot::Libraries)
    {
        paths.root.clone()
    } else {
        paths.cache().join("installers").join(expected_id)
    }
}

fn stage_installer_target(
    files: &FileManager,
    paths: &Paths,
    target: &Path,
    version_id: &str,
) -> Result<()> {
    let profiles = target.join("launcher_profiles.json");
    if !files.exists(&profiles)? {
        files.write_atomic(&profiles, b"{\"profiles\":{}}")?;
    }
    if target == paths.root {
        return Ok(());
    }

    let staged = target.join("versions").join(version_id);
    for (source, destination) in [
        (
            paths.version_json(version_id),
            staged.join(format!("{version_id}.json")),
        ),
        (
            paths.version_jar(version_id),
            staged.join(format!("{version_id}.jar")),
        ),
    ] {
        if files.is_file(&source)? {
            files.link_or_copy(&source, &destination)?;
        }
    }
    tracing::info!(
        version_id,
        target = %target.display(),
        "staged the game version for the loader installer"
    );
    Ok(())
}

fn adopt_tree(files: &FileManager, source: &Path, destination: &Path) -> Result<()> {
    if !files.exists(source)? {
        return Ok(());
    }
    for entry in files.read_dir(source)? {
        let Some(name) = entry.file_name() else {
            continue;
        };
        let target = destination.join(name);
        if files.metadata(&entry)?.is_dir() {
            adopt_tree(files, &entry, &target)?;
        } else {
            files.link_or_copy(&entry, &target)?;
        }
    }
    Ok(())
}

fn adopt_installer_output(
    files: &FileManager,
    paths: &Paths,
    target: &Path,
    version_id: &str,
) -> Result<()> {
    if target == paths.root {
        return Ok(());
    }

    adopt_tree(
        files,
        &target.join("versions").join(version_id),
        &paths.version_dir(version_id),
    )?;
    adopt_tree(files, &target.join("libraries"), &paths.libraries())?;
    files.remove_managed_dir_all_if_exists(target)?;
    tracing::info!(
        version_id,
        "moved the loader installer output into the managed folders"
    );
    Ok(())
}

#[tracing::instrument(skip_all, fields(installer = installer_name), err)]
async fn run_cleanroom_installer(
    app: &AppHandle,
    state: &AppState,
    instance: &Instance,
    installer_url: &str,
    installer_name: &str,
    task: &crate::tasks::TaskHandle,
) -> Result<String> {
    install::install_version(app, state, &instance.id, &instance.version_id, task).await?;
    task.stage("loader-installer");
    task.reset_progress();

    let installer_dir = state.paths.cache().join("installers");
    let installer_path = installer_dir.join(installer_name);
    download::download_one(
        &state.network,
        &state.files,
        &DownloadSpec {
            url: installer_url.to_string(),
            dest: installer_path.clone(),
            sha1: None,
            sha256: None,
            size: None,
        },
    )
    .await?;

    let target = installer_target(&state.paths, installer_name);
    let files = state.files.clone();
    let paths = state.paths.clone();
    let staged_target = target.clone();
    let staged_version = instance.version_id.clone();
    tokio::task::spawn_blocking(move || {
        stage_installer_target(&files, &paths, &staged_target, &staged_version)
    })
    .await
    .map_err(|error| Error::other(format!("准备任务失败：{error}")))??;

    // Cleanroom 需要 Java 25；回退到可用的最高版本。
    let mut java = None;
    for major in [25, 21, 17, 8] {
        if let Some(found) = java::find_for_major(&state.files, major, None).await {
            java = Some(found);
            break;
        }
    }
    let java = java.ok_or_else(|| Error::other("未找到可运行 Cleanroom 安装器的 Java。"))?;

    let mut command = tokio::process::Command::new(&java.path);
    crate::process::hide_window(&mut command);
    let output = command
        .arg("-jar")
        .arg(&installer_path)
        .arg("--installClient")
        .arg(&target)
        .current_dir(&installer_dir)
        .output()
        .await?;

    let found = find_installed_version(&state.files, &target, &instance.version_id)?;
    let version_id = found.ok_or_else(|| {
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Error::other(format!("Cleanroom 安装失败：{text}"))
    })?;

    let files = state.files.clone();
    let paths = state.paths.clone();
    let installed = version_id.clone();
    let adopt_target = target.clone();
    tokio::task::spawn_blocking(move || {
        adopt_installer_output(&files, &paths, &adopt_target, &installed)
    })
    .await
    .map_err(|error| Error::other(format!("接管安装结果任务失败：{error}")))??;

    tracing::info!(version_id = %version_id, "cleanroom installed");
    Ok(version_id)
}

/// 在 installer 产物目录里查找继承指定原版版本的加载器版本。
fn find_installed_version(
    files: &FileManager,
    target: &Path,
    game_version: &str,
) -> Result<Option<String>> {
    let versions = target.join("versions");
    if !files.exists(&versions)? {
        return Ok(None);
    }
    for entry in files.read_dir(&versions)? {
        let Some(name) = entry.file_name() else {
            continue;
        };
        if name == game_version {
            continue;
        }
        let text_name = name.to_string_lossy();
        let json_path = versions.join(&name).join(format!("{text_name}.json"));
        if !files.is_file(&json_path)? {
            continue;
        }
        let Ok(bytes) = files.read(&json_path) else {
            continue;
        };
        #[derive(Deserialize)]
        struct Partial {
            #[serde(default)]
            id: String,
            #[serde(default)]
            inherits_from: Option<String>,
        }
        let Ok(parsed) = serde_json::from_slice::<Partial>(&bytes) else {
            continue;
        };
        let inherits = parsed.inherits_from.as_deref() == Some(game_version);
        let cleanroom = parsed.id.to_ascii_lowercase().contains("cleanroom");
        if inherits || cleanroom {
            return Ok(Some(text_name.into_owned()));
        }
    }
    Ok(None)
}

fn read_installer_profile(installer_path: &Path) -> Result<Option<serde_json::Value>> {
    let Ok(bytes) = std::fs::read(installer_path) else {
        return Ok(None);
    };
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| Error::other(format!("打开安装器压缩包失败：{error}")))?;
    let Ok(mut entry) = archive.by_name("install_profile.json") else {
        return Ok(None);
    };
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entry, &mut text)
        .map_err(|error| Error::other(format!("读取安装器配置失败：{error}")))?;
    Ok(Some(
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null),
    ))
}

fn read_zip_text(installer_path: &Path, name: &str) -> Option<String> {
    let Ok(bytes) = std::fs::read(installer_path) else {
        return None;
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
        return None;
    };
    let Ok(mut entry) = archive.by_name(name) else {
        return None;
    };
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entry, &mut text).ok()?;
    Some(text)
}

fn extract_zip_entry(installer_path: &Path, name: &str, destination: &Path) -> Result<()> {
    let Ok(bytes) = std::fs::read(installer_path) else {
        return Err(Error::other(format!("读取安装器压缩包失败：{name}")));
    };
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| Error::other(format!("打开安装器压缩包失败：{error}")))?;
    let mut entry = archive
        .by_name(name)
        .map_err(|error| Error::other(format!("安装器压缩包缺少 {name}：{error}")))?;
    let created = std::fs::File::create(destination)
        .map_err(|error| Error::other(format!("写入 {name} 失败：{error}")))?;
    let mut writer = std::io::BufWriter::new(created);
    let mut buffer = Vec::new();
    std::io::Read::read_to_end(&mut entry, &mut buffer)
        .map_err(|error| Error::other(format!("解压 {name} 失败：{error}")))?;
    std::io::Write::write_all(&mut writer, &buffer)?;
    std::io::Write::flush(&mut writer)?;
    Ok(())
}

async fn prefetch_installer_libraries(
    state: &AppState,
    profile: &serde_json::Value,
    task: &crate::tasks::TaskHandle,
) -> Result<()> {
    let Some(libraries) = profile.get("libraries").and_then(|value| value.as_array()) else {
        return Ok(());
    };
    let mut specs = Vec::new();
    for library in libraries {
        let Some(downloads) = library.get("downloads") else {
            continue;
        };
        let Some(artifact) = downloads.get("artifact") else {
            continue;
        };
        let Some(path) = artifact.get("path").and_then(|value| value.as_str()) else {
            continue;
        };
        let Some(url) = artifact.get("url").and_then(|value| value.as_str()) else {
            continue;
        };
        let destination = state.paths.libraries().join(path);
        if state.files.is_file(&destination)? {
            continue;
        }
        state
            .files
            .ensure_dir(destination.parent().unwrap_or(Path::new(".")))?;
        specs.push(DownloadSpec {
            url: url.to_string(),
            dest: destination,
            sha1: artifact
                .get("sha1")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            sha256: None,
            size: None,
        });
    }
    if specs.is_empty() {
        return Ok(());
    }
    task.set_total(specs.len() as u64, 0);
    let report = download::download_many_reporting(
        &state.network,
        &state.files,
        specs,
        64,
        |progress| {
            task.progress(
                progress.completed as u64,
                progress.total as u64,
                progress.downloaded_bytes,
                progress.total_bytes,
            );
        },
        None,
        None,
        None,
    )
    .await?;
    for (dest, error) in &report.failed {
        tracing::warn!(path = %dest.display(), error = %error, "prefetch library failed");
    }
    Ok(())
}

async fn run_installer_processors(
    state: &AppState,
    installer_path: &Path,
    target: &Path,
    java_path: &Path,
    expected_id: &str,
    profile: &serde_json::Value,
    task: &crate::tasks::TaskHandle,
) -> Result<()> {
    let Some(processors) = profile.get("processors").and_then(|value| value.as_array()) else {
        return Err(Error::other("安装器配置缺少 processors"));
    };
    if processors.is_empty() {
        return Err(Error::other("安装器没有 processors"));
    }
    let libraries = state.paths.libraries();
    task.stage("预取库");
    prefetch_installer_libraries(state, profile, task).await?;
    task.set_total(processors.len() as u64, 0);
    let mut steps = 0;

    for processor in processors {
        let Some(jar) = processor.get("jar").and_then(|value| value.as_str()) else {
            continue;
        };
        let jar_name = Path::new(jar)
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "processor.jar".to_string());
        let jar_path = state.paths.cache().join("installers").join(&jar_name);
        extract_zip_entry(installer_path, jar, &jar_path)?;

        if let Some(outputs) = processor.get("outputs").and_then(|value| value.as_array()) {
            for output in outputs {
                let Some(from) = output.get("from").and_then(|value| value.as_str()) else {
                    continue;
                };
                let Some(to) = output.get("to").and_then(|value| value.as_str()) else {
                    continue;
                };
                let destination = target.join(to);
                state
                    .files
                    .ensure_dir(destination.parent().unwrap_or(Path::new(".")))?;
                extract_zip_entry(installer_path, from, &destination)?;
            }
        }

        let args: Vec<String> = processor
            .get("args")
            .and_then(|value| value.as_array())
            .map(|value| {
                value
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let mut rendered = Vec::with_capacity(args.len());
        for arg in &args {
            rendered.push(
                arg.replace("ROOT", &target.to_string_lossy())
                    .replace("LIBRARY_DIR", &libraries.to_string_lossy()),
            );
        }
        let mut command = tokio::process::Command::new(java_path);
        crate::process::hide_window(&mut command);
        let status = command
            .arg("-jar")
            .arg(&jar_path)
            .args(&rendered)
            .status()
            .await?;
        if !status.success() {
            return Err(Error::other(format!(
                "加载器 processor 失败（退出码 {}）",
                status.code().unwrap_or(-1)
            )));
        }
        steps += 1;
        task.progress(steps, processors.len() as u64, 0, 0);
    }

    let version_entry = profile
        .get("json")
        .and_then(|value| value.as_str())
        .unwrap_or("version.json");
    let Some(version_text) = read_zip_text(installer_path, version_entry) else {
        return Err(Error::other("安装器压缩包缺少版本 json"));
    };
    let version_target = target.join("versions").join(expected_id);
    state.files.ensure_dir(&version_target)?;
    state.files.write_atomic(
        &version_target.join(format!("{expected_id}.json")),
        version_text.as_bytes(),
    )?;
    Ok(())
}

async fn run_installer_java(
    java_path: &Path,
    installer_path: &Path,
    target: &Path,
    installer_dir: &Path,
    task: &crate::tasks::TaskHandle,
) -> Result<()> {
    task.stage("安装加载器");
    let mut command = tokio::process::Command::new(java_path);
    crate::process::hide_window(&mut command);
    let output = command
        .arg("-jar")
        .arg(installer_path)
        .arg("--installClient")
        .arg(target)
        .current_dir(installer_dir)
        .output()
        .await?;
    if !output.status.success() {
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        return Err(Error::other(format!("加载器安装失败：{text}")));
    }
    Ok(())
}

#[tracing::instrument(skip_all, fields(installer = installer_name, expected_id), err)]
async fn run_installer(
    app: &AppHandle,
    state: &AppState,
    instance: &Instance,
    installer_url: &str,
    installer_name: &str,
    expected_id: &str,
    task: &crate::tasks::TaskHandle,
) -> Result<String> {
    install::install_version(app, state, &instance.id, &instance.version_id, task).await?;

    task.stage("loader-installer");
    task.reset_progress();

    let installer_dir = state.paths.cache().join("installers");
    let installer_path = installer_dir.join(installer_name);
    download::download_one(
        &state.network,
        &state.files,
        &DownloadSpec {
            url: installer_url.to_string(),
            dest: installer_path.clone(),
            sha1: None,
            sha256: None,
            size: None,
        },
    )
    .await?;

    let target = installer_target(&state.paths, expected_id);
    let files = state.files.clone();
    let paths = state.paths.clone();
    let staged_target = target.clone();
    let staged_version = instance.version_id.clone();
    tokio::task::spawn_blocking(move || {
        stage_installer_target(&files, &paths, &staged_target, &staged_version)
    })
    .await
    .map_err(|error| Error::other(format!("准备任务失败：{error}")))??;

    let vanilla = install::load_merged_version(state, &instance.version_id).await?;
    let java = java::find_for_major(&state.files, vanilla.required_java_major(), None)
        .await
        .ok_or_else(|| Error::other("未找到可用于运行加载器安装器的 Java。"))?;

    if let Some(profile) = read_installer_profile(&installer_path)? {
        if let Err(error) = run_installer_processors(
            state,
            &installer_path,
            &target,
            Path::new(&java.path),
            expected_id,
            &profile,
            task,
        )
        .await
        {
            tracing::warn!(error = %error, "直接执行 processors 失败，回退到安装器进程");
            run_installer_java(
                Path::new(&java.path),
                &installer_path,
                &target,
                &installer_dir,
                task,
            )
            .await?;
        }
    } else {
        run_installer_java(
            Path::new(&java.path),
            &installer_path,
            &target,
            &installer_dir,
            task,
        )
        .await?;
    }

    let files = state.files.clone();
    let paths = state.paths.clone();
    let installed = expected_id.to_string();
    tokio::task::spawn_blocking(move || {
        adopt_installer_output(&files, &paths, &target, &installed)
    })
    .await
    .map_err(|error| Error::other(format!("接管安装结果任务失败：{error}")))??;

    if !state.files.is_file(state.paths.version_json(expected_id))? {
        tracing::error!(
            expected_id,
            path = %state.paths.version_json(expected_id).display(),
            "loader installer produced no version json"
        );
        return Err(Error::other(format!(
            "加载器安装失败（{expected_id}）：未生成版本 json"
        )));
    }

    tracing::info!(version_id = expected_id, "loader installed");
    Ok(expected_id.to_string())
}

async fn cleanroom_versions(client: &NetworkManager) -> Vec<String> {
    let text = match client.send(client.get(CLEANROOM_MAVEN)).await {
        Ok(response) => response.text().await.unwrap_or_default(),
        Err(_) => String::new(),
    };
    let mut versions: Vec<String> = text
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("<version>")
                .and_then(|value| value.strip_suffix("</version>"))
                .map(|value| value.trim().to_string())
        })
        .filter(|value| !value.is_empty())
        .collect();
    if versions.is_empty() {
        let releases = match client.send(client.get(CLEANROOM_RELEASES)).await {
            Ok(response) => response.text().await.unwrap_or_default(),
            Err(_) => String::new(),
        };
        #[derive(Deserialize)]
        struct Release {
            tag_name: String,
            draft: bool,
        }
        if let Ok(parsed) = serde_json::from_str::<Vec<Release>>(&releases) {
            versions = parsed
                .into_iter()
                .filter(|release| !release.draft)
                .map(|release| release.tag_name)
                .collect();
        }
    }
    versions.reverse();
    versions
}

#[tracing::instrument(
    skip_all,
    fields(instance_id = %instance.id, loader = ?instance.loader, loader_version = ?instance.loader_version),
    err
)]
/// 原版客户端就绪后物化 OptiFine 库（需要时运行 patcher）。
pub async fn materialize_adjuncts(state: &AppState, instance: &Instance) -> Result<()> {
    let game = &instance.version_id;
    let version = if instance.loader.as_deref() == Some("optifine") {
        instance.loader_version.clone()
    } else {
        adjunct_version(instance, "optifine")
    };
    if let Some(version) = version {
        if instance.loader.is_some() && instance.loader.as_deref() != Some("optifine") {
            let mods = std::path::PathBuf::from(&instance.dir).join("mods");
            optifine::install_as_mod(state, game, &version, &mods).await?;
        } else {
            optifine::install_libraries(state, game, &version).await?;
        }
    }
    Ok(())
}

pub async fn install_loader(
    app: &AppHandle,
    state: &AppState,
    instance: &Instance,
    task: &crate::tasks::TaskHandle,
) -> Result<String> {
    let game = &instance.version_id;
    task.stage("loader-profile");

    let base_id = match instance.loader.as_deref() {
        None => {
            // 无主加载器：仅装 LiteLoader 附加层
            if let Some(version) = adjunct_version(instance, "optifine") {
                optifine::build_profile(state, game, &version).await?
            } else if let Some(version) = adjunct_version(instance, "liteloader") {
                liteloader::build_profile(state, game, &version, game).await?
            } else {
                return Ok(game.clone());
            }
        }
        Some(name) => {
            let loader = Loader::parse(name)?;
            let loader_version = instance
                .loader_version
                .clone()
                .ok_or_else(|| Error::other("实例未设置加载器版本。"))?;
            match loader {
                Loader::LiteLoader => {
                    liteloader::build_profile(state, game, &loader_version, game).await?
                }
                Loader::Optifine => optifine::build_profile(state, game, &loader_version).await?,
                other => {
                    install_primary_loader(app, state, instance, other, &loader_version, game, task)
                        .await?
                }
            }
        }
    };

    // 主加载器之上追加 LiteLoader 附加层。
    if let Some(version) = adjunct_version(instance, "liteloader") {
        if instance.loader.as_deref() != Some("liteloader") {
            return liteloader::build_profile(state, game, &version, &base_id).await;
        }
    }
    Ok(base_id)
}

fn adjunct_version(instance: &Instance, kind: &str) -> Option<String> {
    let raw = instance.adjunct_loaders.as_deref()?;
    let parsed: serde_json::Value = serde_json::from_str(raw).ok()?;
    parsed
        .get(kind)
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
}

#[allow(clippy::too_many_arguments)]
async fn install_primary_loader(
    app: &AppHandle,
    state: &AppState,
    instance: &Instance,
    loader: Loader,
    loader_version: &str,
    game: &str,
    task: &crate::tasks::TaskHandle,
) -> Result<String> {
    match loader {
        Loader::Fabric => {
            let url = format!(
                "https://meta.fabricmc.net/v2/versions/loader/{game}/{loader_version}/profile/json"
            );
            install_profile_json(state, &url).await
        }
        Loader::Quilt => {
            let url = format!(
                "https://meta.quiltmc.org/v3/versions/loader/{game}/{loader_version}/profile/json"
            );
            install_profile_json(state, &url).await
        }
        Loader::Neoforge => {
            let url = format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/neoforge-{loader_version}-installer.jar"
            );
            let name = format!("neoforge-{loader_version}-installer.jar");
            let expected = format!("neoforge-{loader_version}");
            run_installer(app, state, instance, &url, &name, &expected, task).await
        }
        Loader::Forge => {
            let full = format!("{game}-{loader_version}");
            let url = format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{full}/forge-{full}-installer.jar"
            );
            let name = format!("forge-{full}-installer.jar");
            let expected = format!("{game}-forge-{loader_version}");
            run_installer(app, state, instance, &url, &name, &expected, task).await
        }
        Loader::LegacyFabric => {
            let url = format!(
                "https://meta.legacyfabric.net/v2/versions/loader/{game}/{loader_version}/profile/json"
            );
            install_profile_json(state, &url).await
        }
        Loader::Babric => {
            let url = format!(
                "https://meta.babric.dev/v2/versions/loader/{game}/{loader_version}/profile/json"
            );
            install_profile_json(state, &url).await
        }
        Loader::Cleanroom => {
            let url = format!(
                "https://repo.cleanroommc.com/releases/com/cleanroommc/cleanroom/{loader_version}/cleanroom-{loader_version}-installer.jar"
            );
            let name = format!("cleanroom-{loader_version}-installer.jar");
            run_cleanroom_installer(app, state, instance, &url, &name, task).await
        }
        Loader::LiteLoader => liteloader::build_profile(state, game, loader_version, game).await,
        Loader::Optifine => optifine::build_profile(state, game, loader_version).await,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::{
        adopt_installer_output, installer_target, neoforge_prefix, stage_installer_target,
    };
    use crate::files::FileManager;
    use crate::paths::{DataRoot, Paths};

    fn relocated(slots: &[DataRoot]) -> (PathBuf, Paths, FileManager) {
        let base = std::env::temp_dir().join(format!("mccsjs-loaders-{}", uuid::Uuid::new_v4()));
        let root = base.join("data");
        let overrides = slots
            .iter()
            .map(|slot| (*slot, base.join("elsewhere").join(slot.directory())))
            .collect::<BTreeMap<_, _>>();
        for path in overrides.values() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        let paths = Paths::relocated(root, overrides);
        let files = FileManager::new(paths.clone()).unwrap();
        (base, paths, files)
    }

    #[test]
    fn neoforge_prefixes() {
        assert_eq!(neoforge_prefix("1.21.1"), "21.1.");
        assert_eq!(neoforge_prefix("1.21"), "21.0.");
        assert_eq!(neoforge_prefix("26.1.2"), "26.1.2.");
    }

    #[test]
    fn installs_into_the_launcher_root_by_default() {
        let root = std::env::temp_dir().join(format!("mccsjs-loaders-{}", uuid::Uuid::new_v4()));
        let paths = Paths::plain(root.clone());
        let files = FileManager::new(paths.clone()).unwrap();
        let id = "neoforge-26.2.0.59";
        let target = installer_target(&paths, id);
        assert_eq!(target, paths.root);

        stage_installer_target(&files, &paths, &target, "26.2").unwrap();
        files.write_atomic(paths.version_json(id), b"{}").unwrap();
        adopt_installer_output(&files, &paths, &target, id).unwrap();

        assert!(files
            .is_file(paths.root.join("launcher_profiles.json"))
            .unwrap());
        assert!(files.is_file(paths.version_json(id)).unwrap());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn adopts_installer_output_when_folders_are_relocated() {
        let (base, paths, files) = relocated(&[DataRoot::Versions, DataRoot::Libraries]);
        let id = "neoforge-26.2.0.59";
        let target = installer_target(&paths, id);
        assert_ne!(target, paths.root);

        files
            .write_atomic(paths.version_json("26.2"), b"{}")
            .unwrap();
        files
            .write_atomic(paths.version_jar("26.2"), b"minecraft")
            .unwrap();
        stage_installer_target(&files, &paths, &target, "26.2").unwrap();

        let staged = target.join("versions").join("26.2");
        assert_eq!(files.read(staged.join("26.2.json")).unwrap(), b"{}");
        assert_eq!(files.read(staged.join("26.2.jar")).unwrap(), b"minecraft");
        assert!(files
            .is_file(target.join("launcher_profiles.json"))
            .unwrap());

        files
            .write_atomic(
                target.join("versions").join(id).join(format!("{id}.json")),
                b"{\"id\":\"neoforge-26.2.0.59\"}",
            )
            .unwrap();
        files
            .write_atomic(
                target.join("libraries/net/neoforged/neoforge/26.2.0.59/neoforge-26.2.0.59.jar"),
                b"loader",
            )
            .unwrap();

        adopt_installer_output(&files, &paths, &target, id).unwrap();

        assert!(files.is_file(paths.version_json(id)).unwrap());
        assert_eq!(
            files
                .read(
                    paths
                        .libraries()
                        .join("net/neoforged/neoforge/26.2.0.59/neoforge-26.2.0.59.jar")
                )
                .unwrap(),
            b"loader"
        );
        assert!(!files.exists(&target).unwrap());
        std::fs::remove_dir_all(base).ok();
    }
}
