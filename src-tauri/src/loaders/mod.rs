pub mod liteloader;
pub mod optifine;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, OnceLock},
    time::{Duration, Instant},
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
    paths::Paths,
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
struct LauncherManifest {
    #[serde(rename = "gameVersions", default)]
    game_versions: Vec<LauncherGameVersion>,
}

#[derive(Deserialize)]
struct LauncherGameVersion {
    id: String,
    #[serde(default)]
    loaders: Vec<LauncherLoaderVersion>,
}

#[derive(Deserialize)]
struct LauncherLoaderVersion {
    id: String,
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

#[derive(Clone)]
enum RawOutcome {
    Bytes(Vec<u8>),
    NotFound,
    Failed(String),
}

impl RawOutcome {
    fn into_result(self) -> Result<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::NotFound => Err(Error::HttpStatus(reqwest::StatusCode::NOT_FOUND)),
            Self::Failed(text) => Err(Error::other(text)),
        }
    }
}

struct MetaCacheEntry {
    at: Instant,
    outcome: RawOutcome,
}

static META_CACHE: LazyLock<Mutex<HashMap<String, MetaCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static META_FLIGHT: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::OnceCell<Arc<RawOutcome>>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static META_CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

const META_TTL: Duration = Duration::from_secs(30 * 60);
const META_RETRY_DELAY: Duration = Duration::from_secs(5);

pub fn init_meta_cache_dir(paths: &crate::paths::Paths) {
    let dir = paths.cache().join("loader-meta");
    let _ = std::fs::create_dir_all(&dir);
    let _ = META_CACHE_DIR.set(dir);
}

fn meta_file(url: &str) -> Option<PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    META_CACHE_DIR
        .get()
        .map(|dir| dir.join(format!("{:016x}.bin", hasher.finish())))
}

fn load_disk(url: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(meta_file(url)?).ok()?;
    (bytes.first() == Some(&0)).then(|| bytes[1..].to_vec())
}

fn save_disk(url: &str, bytes: &[u8]) {
    if let Some(path) = meta_file(url) {
        let mut data = Vec::with_capacity(bytes.len() + 1);
        data.push(0);
        data.extend_from_slice(bytes);
        let _ = std::fs::write(path, data);
    }
}

fn is_not_found(error: &Error) -> bool {
    matches!(error, Error::HttpStatus(status) if *status == reqwest::StatusCode::NOT_FOUND)
        || matches!(error, Error::HttpResponse { status, .. } if *status == reqwest::StatusCode::NOT_FOUND)
        || matches!(error, Error::Http(response) if response.status() == Some(reqwest::StatusCode::NOT_FOUND))
}

async fn refresh_raw(client: &Arc<NetworkManager>, url: &str) -> RawOutcome {
    let fetched = crate::download::fetch_metadata(client, url).await;
    match fetched {
        Ok(bytes) => {
            save_disk(url, &bytes);
            RawOutcome::Bytes(bytes)
        }
        Err(error) if is_not_found(&error) => RawOutcome::NotFound,
        Err(error) => RawOutcome::Failed(error.to_string()),
    }
}

async fn fetch_raw(client: &Arc<NetworkManager>, url: &str) -> RawOutcome {
    let now = Instant::now();
    let (fresh, stale) = {
        let cache = META_CACHE.lock().unwrap();
        let mut fresh = None;
        let mut stale = None;
        if let Some(entry) = cache.get(url) {
            match &entry.outcome {
                RawOutcome::Bytes(_) if now.duration_since(entry.at) < META_TTL => {
                    fresh = Some(entry.outcome.clone());
                }
                RawOutcome::Bytes(_) => stale = Some(entry.outcome.clone()),
                _ if now.duration_since(entry.at) < META_RETRY_DELAY => {
                    fresh = Some(entry.outcome.clone());
                }
                _ => {}
            }
        }
        (fresh, stale)
    };
    if let Some(outcome) = fresh {
        return outcome;
    }

    let stale = match stale {
        Some(bytes) => Some(bytes),
        None => load_disk(url).map(RawOutcome::Bytes),
    };
    if stale.is_some() {
        let client = client.clone();
        let url = url.to_string();
        tokio::spawn(async move {
            let outcome = refresh_raw(&client, &url).await;
            if matches!(outcome, RawOutcome::Bytes(_)) {
                META_CACHE.lock().unwrap().insert(
                    url,
                    MetaCacheEntry {
                        at: Instant::now(),
                        outcome,
                    },
                );
            }
        });
        return stale.unwrap();
    }

    // 单飞复用请求
    let cell = {
        let mut flights = META_FLIGHT.lock().unwrap();
        flights
            .entry(url.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::OnceCell::new()))
            .clone()
    };
    let outcome = cell
        .get_or_init(|| async {
            let outcome = refresh_raw(client, url).await;
            META_CACHE.lock().unwrap().insert(
                url.to_string(),
                MetaCacheEntry {
                    at: Instant::now(),
                    outcome: outcome.clone(),
                },
            );
            Arc::new(outcome)
        })
        .await
        .clone();
    META_FLIGHT.lock().unwrap().remove(url);
    (*outcome).clone()
}

async fn fetch_json<T: serde::de::DeserializeOwned>(client: &Arc<NetworkManager>, url: &str) -> Result<T> {
    let bytes = fetch_raw(client, url).await.into_result()?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn fetch_maven_versions(client: &Arc<NetworkManager>, url: &str) -> Result<Vec<String>> {
    let bytes = fetch_raw(client, url).await.into_result()?;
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

/// 版本查询结果缓存：成功 30 分钟，失败抑制 5 秒
struct VersionCacheEntry {
    at: Instant,
    outcome: std::result::Result<Vec<String>, String>,
}

static LOADER_VERSION_CACHE: LazyLock<Mutex<HashMap<String, VersionCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const VERSION_CACHE_TTL: Duration = Duration::from_secs(30 * 60);
const VERSION_CACHE_RETRY_DELAY: Duration = Duration::from_secs(5);

fn fallback_url(loader: Loader) -> String {
    let name = match loader {
        Loader::Neoforge => "neo",
        Loader::LegacyFabric => "legacy_fabric",
        Loader::LiteLoader => "lite_loader",
        Loader::Fabric => "fabric",
        Loader::Quilt => "quilt",
        Loader::Forge => "forge",
        Loader::Cleanroom => "cleanroom",
        Loader::Optifine => "optifine",
        Loader::Babric => "babric",
    };
    let format = if loader == Loader::Quilt { 1 } else { 0 };
    format!("https://launcher-meta.modrinth.com/{name}/v{format}/manifest.json")
}

async fn fallback_versions(
    client: &Arc<NetworkManager>,
    loader: Loader,
    game_version: &str,
) -> Result<Vec<String>> {
    let url = fallback_url(loader);
    let bytes = fetch_raw(client, &url).await.into_result()?;
    let manifest: LauncherManifest = serde_json::from_slice(&bytes)?;
    let versions = manifest
        .game_versions
        .into_iter()
        .find(|entry| entry.id == game_version)
        .map(|entry| entry.loaders.into_iter().map(|loader| loader.id).collect())
        .unwrap_or_default();
    Ok(versions)
}

#[tracing::instrument(skip(client), fields(loader = ?loader), err)]
pub async fn list_loader_versions(
    client: &Arc<NetworkManager>,
    loader: Loader,
    game_version: &str,
) -> Result<Vec<String>> {
    let key = format!("{loader:?}:{game_version}");
    let now = Instant::now();
    let cached = LOADER_VERSION_CACHE
        .lock()
        .unwrap()
        .get(&key)
        .and_then(|entry| {
            let fresh = match &entry.outcome {
                Ok(_) => now.duration_since(entry.at) < VERSION_CACHE_TTL,
                Err(_) => now.duration_since(entry.at) < VERSION_CACHE_RETRY_DELAY,
            };
            fresh.then(|| entry.outcome.clone())
        });
    if let Some(outcome) = cached {
        return outcome.map_err(Error::other);
    }

    let inner = list_loader_versions_inner(client, loader, game_version).await;
    let inner = match inner {
        Ok(versions) => Ok(versions),
        Err(error) => match fallback_versions(client, loader, game_version).await {
            Ok(versions) if !versions.is_empty() => Ok(versions),
            _ => Err(error),
        },
    };
    let normalized = match inner {
        Ok(versions) => Ok(versions),
        Err(Error::HttpStatus(status)) if status == reqwest::StatusCode::NOT_FOUND => Ok(Vec::new()),
        Err(Error::HttpResponse { status, .. }) if status == reqwest::StatusCode::NOT_FOUND => {
            Ok(Vec::new())
        }
        Err(Error::Http(error)) if error.status() == Some(reqwest::StatusCode::NOT_FOUND) => {
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    };
    let outcome = match &normalized {
        Ok(versions) => Ok(versions.clone()),
        Err(error) => Err(error.to_string()),
    };
    LOADER_VERSION_CACHE
        .lock()
        .unwrap()
        .insert(key, VersionCacheEntry { at: Instant::now(), outcome });
    normalized
}

async fn list_loader_versions_inner(
    client: &Arc<NetworkManager>,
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
    paths.cache().join("installers").join(expected_id)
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
            size: installer_size(state, installer_url, &installer_path).await,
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

/// 探测安装器大小
async fn installer_size(state: &AppState, url: &str, path: &Path) -> Option<u64> {
    if state.files.is_file(path).unwrap_or(false) {
        return None;
    }
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        state.network.send_once(state.network.head(url)),
    )
    .await
    .ok()?
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.content_length()
}

/// 按 artifact 路径合并多个库的来源，保留首次出现
fn merge_library_sources<'a>(sources: &[&'a serde_json::Value]) -> Vec<&'a serde_json::Value> {
    let mut seen = std::collections::HashSet::new();
    let mut merged = Vec::new();
    for source in sources {
        let Some(libraries) = source.get("libraries").and_then(|value| value.as_array()) else {
            continue;
        };
        for library in libraries {
            let Some(path) = library
                .get("downloads")
                .and_then(|value| value.get("artifact"))
                .and_then(|value| value.get("path"))
                .and_then(|value| value.as_str())
            else {
                continue;
            };
            if seen.insert(path.to_string()) {
                merged.push(library);
            }
        }
    }
    merged
}

fn library_specs_from(
    state: &AppState,
    libraries: &[&serde_json::Value],
) -> Result<Vec<DownloadSpec>> {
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
            size: artifact.get("size").and_then(|value| value.as_u64()),
        });
    }
    Ok(specs)
}

/// 预取安装器 profile 与内置版本 json 的全部库，避免末轮孤立补库失败
async fn prefetch_installer_libraries(
    state: &AppState,
    sources: &[&serde_json::Value],
    task: &crate::tasks::TaskHandle,
) -> Result<()> {
    let libraries = merge_library_sources(sources);
    let specs = library_specs_from(state, &libraries)?;
    if specs.is_empty() {
        return Ok(());
    }
    task.set_total(
        specs.len() as u64,
        specs.iter().filter_map(|spec| spec.size).sum(),
    );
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

const PROCESSOR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10 * 60);
const PROCESSOR_OUTPUT_TAIL: usize = 40;

fn artifact_path(libraries: &Path, coordinate: &str) -> Option<PathBuf> {
    let (name, extension) = match coordinate.split_once('@') {
        Some((name, extension)) => (name, extension),
        None => (coordinate, "jar"),
    };
    let mut parts = name.split(':');
    let group = parts.next()?;
    let artifact = parts.next()?;
    let version = parts.next()?;
    let classifier = parts.next();
    let file = match classifier {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{extension}"),
        None => format!("{artifact}-{version}.{extension}"),
    };
    Some(
        libraries
            .join(group.replace('.', "/"))
            .join(artifact)
            .join(version)
            .join(file),
    )
}

struct ProcessorVars {
    values: HashMap<String, String>,
    libraries: PathBuf,
}

impl ProcessorVars {
    fn render(&self, argument: &str) -> String {
        if argument.len() >= 2 && argument.starts_with('\'') && argument.ends_with('\'') {
            return argument[1..argument.len() - 1].to_string();
        }
        let mut out = String::with_capacity(argument.len());
        let mut rest = argument;
        while let Some(current) = rest.chars().next() {
            match current {
                '{' => {
                    if let Some(end) = rest.find('}') {
                        let key = &rest[1..end];
                        if let Some(value) = self.values.get(key) {
                            out.push_str(value);
                            rest = &rest[end + 1..];
                            continue;
                        }
                    }
                    out.push('{');
                    rest = &rest[1..];
                }
                '[' => {
                    if let Some(end) = rest.find(']') {
                        let coordinate = &rest[1..end];
                        if let Some(path) = artifact_path(&self.libraries, coordinate) {
                            out.push_str(&path.to_string_lossy());
                            rest = &rest[end + 1..];
                            continue;
                        }
                    }
                    out.push('[');
                    rest = &rest[1..];
                }
                '\\' => {
                    let mut chars = rest.chars();
                    chars.next();
                    match chars.next() {
                        Some(next) => {
                            out.push(next);
                            rest = &rest[1 + next.len_utf8()..];
                        }
                        None => {
                            out.push('\\');
                            rest = &rest[1..];
                        }
                    }
                }
                other => {
                    out.push(other);
                    rest = &rest[other.len_utf8()..];
                }
            }
        }
        out
    }
}

fn manifest_main_class(jar: &Path) -> Result<String> {
    let bytes = std::fs::read(jar)
        .map_err(|error| Error::other(format!("读取 {} 失败：{error}", jar.display())))?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| Error::other(format!("打开 {} 失败：{error}", jar.display())))?;
    let mut entry = archive
        .by_name("META-INF/MANIFEST.MF")
        .map_err(|error| Error::other(format!("{} 缺少清单：{error}", jar.display())))?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entry, &mut text)
        .map_err(|error| Error::other(format!("读取 {} 清单失败：{error}", jar.display())))?;
    let mut unfolded = String::new();
    for line in text.lines() {
        match line.strip_prefix(' ') {
            Some(continuation) => unfolded.push_str(continuation),
            None => {
                unfolded.push('\n');
                unfolded.push_str(line);
            }
        }
    }
    for line in unfolded.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case("Main-Class") {
                return Ok(value.trim().to_string());
            }
        }
    }
    Err(Error::other(format!("{} 缺少 Main-Class", jar.display())))
}

fn output_pairs(processor: &serde_json::Value, vars: &ProcessorVars) -> Vec<(PathBuf, String)> {
    let Some(outputs) = processor.get("outputs").and_then(|value| value.as_object()) else {
        return Vec::new();
    };
    outputs
        .iter()
        .map(|(path, sha)| {
            (
                PathBuf::from(vars.render(path)),
                vars.render(sha.as_str().unwrap_or_default()),
            )
        })
        .collect()
}

fn outputs_are_valid(outputs: &[(PathBuf, String)]) -> bool {
    !outputs.is_empty()
        && outputs.iter().all(|(path, expected)| {
            std::fs::read(path)
                .map(|bytes| crate::download::sha1_hex(&bytes) == *expected)
                .unwrap_or(false)
        })
}

fn verify_outputs(outputs: &[(PathBuf, String)], processor: &str) -> Result<()> {
    for (path, expected) in outputs {
        let bytes = std::fs::read(path).map_err(|error| {
            Error::other(format!(
                "processor {processor} 未生成 {}：{error}",
                path.display()
            ))
        })?;
        if crate::download::sha1_hex(&bytes) != *expected {
            let _ = std::fs::remove_file(path);
            return Err(Error::other(format!(
                "processor {processor} 产物校验失败：{}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn tail_text(bytes: &[u8], lines: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let collected: Vec<&str> = text.lines().collect();
    let start = collected.len().saturating_sub(lines);
    collected[start..].join("\n")
}

fn resolve_processor_data(
    profile: &serde_json::Value,
    installer_path: &Path,
    work: &Path,
    libraries: &Path,
    values: &mut HashMap<String, String>,
) -> Result<()> {
    let Some(data) = profile.get("data").and_then(|value| value.as_object()) else {
        return Ok(());
    };
    for (key, entry) in data {
        let raw = match entry {
            serde_json::Value::String(text) => Some(text.as_str()),
            serde_json::Value::Object(map) => map.get("client").and_then(|value| value.as_str()),
            _ => None,
        };
        let Some(raw) = raw else { continue };
        let trimmed = raw.trim();
        let resolved = if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let coordinate = &trimmed[1..trimmed.len() - 1];
            let path = artifact_path(libraries, coordinate)
                .ok_or_else(|| Error::other(format!("无法解析库坐标 {coordinate}")))?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            path.to_string_lossy().into_owned()
        } else if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
            trimmed[1..trimmed.len() - 1].to_string()
        } else {
            let entry_name = trimmed.trim_start_matches('/');
            let destination = work.join(entry_name);
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)?;
            }
            extract_zip_entry(installer_path, entry_name, &destination)?;
            destination.to_string_lossy().into_owned()
        };
        values.insert(key.clone(), resolved);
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
    let runnable: Vec<&serde_json::Value> = processors
        .iter()
        .filter(|processor| {
            processor
                .get("sides")
                .and_then(|value| value.as_array())
                .map(|sides| sides.iter().any(|side| side.as_str() == Some("client")))
                .unwrap_or(true)
        })
        .collect();
    if runnable.is_empty() {
        return Err(Error::other("安装器没有可执行的 processors"));
    }

    let libraries = state.paths.libraries();
    let version_entry = profile
        .get("json")
        .and_then(|value| value.as_str())
        .unwrap_or("version.json")
        .trim_start_matches('/')
        .to_string();
    let version_text = read_zip_text(installer_path, &version_entry);
    let version_doc = version_text
        .as_deref()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok());
    if version_doc.is_none() {
        tracing::warn!(entry = %version_entry, "安装器版本 json 不可用，仅预取 profile 库");
    }

    task.stage("预取库");
    let mut sources: Vec<&serde_json::Value> = vec![profile];
    if let Some(doc) = &version_doc {
        sources.push(doc);
    }
    prefetch_installer_libraries(state, &sources, task).await?;

    let installer_stem = installer_path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "installer".to_string());
    let work = state
        .paths
        .cache()
        .join("installers")
        .join(format!("{installer_stem}-work"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;

    let minecraft_version = profile
        .get("minecraft")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    if minecraft_version.is_empty() {
        return Err(Error::other("安装器配置缺少 minecraft 版本"));
    }
    let vanilla_jar = state.paths.version_jar(&minecraft_version);
    if !state.files.is_file(&vanilla_jar)? {
        return Err(Error::other(format!(
            "缺少原版客户端 {}，无法执行 processors",
            vanilla_jar.display()
        )));
    }
    let isolated_jar = work.join("minecraft.jar");
    std::fs::copy(&vanilla_jar, &isolated_jar)?;

    let mut values: HashMap<String, String> = HashMap::new();
    values.insert("SIDE".to_string(), "client".to_string());
    values.insert("MINECRAFT_VERSION".to_string(), minecraft_version);
    values.insert("ROOT".to_string(), target.to_string_lossy().into_owned());
    values.insert(
        "INSTALLER".to_string(),
        installer_path.to_string_lossy().into_owned(),
    );
    values.insert(
        "LIBRARY_DIR".to_string(),
        libraries.to_string_lossy().into_owned(),
    );
    values.insert(
        "MINECRAFT_JAR".to_string(),
        isolated_jar.to_string_lossy().into_owned(),
    );
    resolve_processor_data(profile, installer_path, &work, &libraries, &mut values)?;

    let vars = ProcessorVars {
        values,
        libraries: libraries.clone(),
    };

    let total = runnable.len() as u64;
    task.set_total(total, 0);
    let mut steps = 0u64;

    for processor in runnable {
        if task.token().is_cancelled() {
            return Err(Error::Cancelled);
        }
        let Some(jar_coordinate) = processor.get("jar").and_then(|value| value.as_str()) else {
            continue;
        };
        let jar = artifact_path(&libraries, jar_coordinate)
            .ok_or_else(|| Error::other(format!("无法解析 processor 坐标 {jar_coordinate}")))?;
        if !state.files.is_file(&jar)? {
            return Err(Error::other(format!(
                "缺少 processor 库 {}（应已在预取阶段下载）",
                jar.display()
            )));
        }

        let outputs = output_pairs(processor, &vars);
        if outputs_are_valid(&outputs) {
            tracing::info!(processor = jar_coordinate, "processor 产物已有效，跳过");
            steps += 1;
            task.progress(steps, total, 0, 0);
            continue;
        }

        let mut classpath = vec![jar.clone()];
        for coordinate in processor
            .get("classpath")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        {
            let path = artifact_path(&libraries, coordinate)
                .ok_or_else(|| Error::other(format!("无法解析 classpath 坐标 {coordinate}")))?;
            if !state.files.is_file(&path)? {
                return Err(Error::other(format!(
                    "缺少 processor 依赖 {}（应已在预取阶段下载）",
                    path.display()
                )));
            }
            classpath.push(path);
        }
        let classpath = classpath
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";");
        let main_class = manifest_main_class(&jar)?;

        let rendered: Vec<String> = processor
            .get("args")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .map(|argument| vars.render(argument))
                    .collect()
            })
            .unwrap_or_default();

        let mut command = tokio::process::Command::new(java_path);
        crate::process::hide_window(&mut command);
        command.kill_on_drop(true);
        let output = tokio::time::timeout(
            PROCESSOR_TIMEOUT,
            command
                .arg("-cp")
                .arg(&classpath)
                .arg(&main_class)
                .args(&rendered)
                .output(),
        )
        .await;
        let output = match output {
            Ok(result) => result?,
            Err(_) => {
                return Err(Error::other(format!(
                    "processor {jar_coordinate} 超时（{} 分钟）",
                    PROCESSOR_TIMEOUT.as_secs() / 60
                )))
            }
        };
        if !output.status.success() {
            let mut text = tail_text(&output.stdout, PROCESSOR_OUTPUT_TAIL);
            let errors = tail_text(&output.stderr, PROCESSOR_OUTPUT_TAIL);
            if !errors.is_empty() {
                text.push('\n');
                text.push_str(&errors);
            }
            return Err(Error::other(format!(
                "processor {jar_coordinate} 失败（退出码 {}）：{text}",
                output.status.code().unwrap_or(-1)
            )));
        }
        verify_outputs(&outputs, jar_coordinate)?;
        steps += 1;
        task.progress(steps, total, 0, 0);
    }

    let Some(version_text) = version_text else {
        return Err(Error::other("安装器压缩包缺少版本 json"));
    };
    let version_target = state.paths.version_dir(expected_id);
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
    tracing::info!(installer = %installer_path.display(), "运行官方安装器进程");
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
    tracing::info!("官方安装器进程完成");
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
            size: installer_size(state, installer_url, &installer_path).await,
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
        adopt_installer_output, artifact_path, fallback_url, installer_target,
        merge_library_sources, neoforge_prefix, stage_installer_target, RawOutcome,
        LauncherManifest, Loader, ProcessorVars,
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
    fn fallback_urls_use_launcher_meta_names() {
        assert!(fallback_url(Loader::Neoforge).contains("/neo/v0/"));
        assert!(fallback_url(Loader::Quilt).contains("/quilt/v1/"));
        assert!(fallback_url(Loader::LegacyFabric).contains("/legacy_fabric/v0/"));
        assert!(fallback_url(Loader::LiteLoader).contains("/lite_loader/v0/"));
    }

    #[test]
    fn launcher_manifest_parses_scoped_loaders() {
        let json = r#"{"gameVersions":[{"id":"26.4","stable":true,"loaders":[{"id":"26.4.13-beta","url":"u","stable":false}]}]}"#;
        let manifest: LauncherManifest = serde_json::from_str(json).unwrap();
        let versions = manifest
            .game_versions
            .into_iter()
            .find(|entry| entry.id == "26.4")
            .map(|entry| entry.loaders.into_iter().map(|loader| loader.id).collect::<Vec<_>>())
            .unwrap_or_default();
        assert_eq!(versions, vec!["26.4.13-beta"]);
    }

    #[test]
    fn raw_not_found_keeps_404_status() {
        let error = RawOutcome::NotFound.into_result().unwrap_err();
        assert!(super::is_not_found(&error));
    }

    #[test]
    fn raw_bytes_and_failure_convert_back() {
        assert_eq!(RawOutcome::Bytes(vec![1, 2, 3]).into_result().unwrap(), vec![1, 2, 3]);
        assert!(RawOutcome::Failed("超时".into()).into_result().is_err());
    }

    #[test]
    fn adopts_installer_output_into_the_shared_library_by_default() {
        let root = std::env::temp_dir().join(format!("mccsjs-loaders-{}", uuid::Uuid::new_v4()));
        let paths = Paths::plain(root.clone());
        let files = FileManager::new(paths.clone()).unwrap();
        let id = "neoforge-26.2.0.59";
        let target = installer_target(&paths, id);
        assert_ne!(target, paths.root);

        files
            .write_atomic(paths.version_json("26.2"), b"{}")
            .unwrap();
        stage_installer_target(&files, &paths, &target, "26.2").unwrap();
        files
            .write_atomic(
                target.join("versions").join(id).join(format!("{id}.json")),
                b"{}",
            )
            .unwrap();
        adopt_installer_output(&files, &paths, &target, id).unwrap();

        assert!(files.is_file(paths.version_json(id)).unwrap());
        assert!(!files.exists(&target).unwrap());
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

    #[test]
    fn artifact_paths_follow_maven_layout() {
        let libraries = PathBuf::from("libs");
        assert!(artifact_path(&libraries, "net.minecraftforge:installertools:1.4.1")
            .unwrap()
            .ends_with("net/minecraftforge/installertools/1.4.1/installertools-1.4.1.jar"));
        assert!(
            artifact_path(&libraries, "net.minecraftforge:ForgeAutoRenamingTool:0.1.22:all")
                .unwrap()
                .ends_with(
                    "net/minecraftforge/ForgeAutoRenamingTool/0.1.22/ForgeAutoRenamingTool-0.1.22-all.jar"
                )
        );
        assert!(
            artifact_path(
                &libraries,
                "de.oceanlabs.mcp:mcp_config:1.20.1-20230612.114412:mappings@txt"
            )
            .unwrap()
            .ends_with(
                "de/oceanlabs/mcp/mcp_config/1.20.1-20230612.114412/mcp_config-1.20.1-20230612.114412-mappings.txt"
            )
        );
        assert!(artifact_path(&libraries, "broken").is_none());
    }

    #[test]
    fn processor_arguments_expand_placeholders_and_coordinates() {
        let mut values = std::collections::HashMap::new();
        values.insert("SIDE".to_string(), "client".to_string());
        values.insert("ROOT".to_string(), "C:/game".to_string());
        let vars = ProcessorVars {
            values,
            libraries: PathBuf::from("libs"),
        };
        assert_eq!(vars.render("{SIDE}"), "client");
        assert_eq!(vars.render("{ROOT}/run.sh"), "C:/game/run.sh");
        assert_eq!(vars.render("'de86b035'"), "de86b035");
        let rendered = vars
            .render("[net.minecraftforge:forge:1.20.1-47.4.18:client]")
            .replace('\\', "/");
        assert!(rendered.ends_with("net/minecraftforge/forge/1.20.1-47.4.18/forge-1.20.1-47.4.18-client.jar"));
        assert_eq!(vars.render("--output"), "--output");
    }

    #[test]
    fn merge_installer_library_sources_dedupes_by_path() {
        let profile = serde_json::json!({
            "libraries": [
                { "origin": "p1", "downloads": { "artifact": { "path": "a/one.jar" } } },
                { "origin": "p2", "downloads": { "artifact": { "path": "shared/x.jar" } } },
                { "origin": "p3", "name": "no-artifact" }
            ]
        });
        let version = serde_json::json!({
            "libraries": [
                { "origin": "v1", "downloads": { "artifact": { "path": "shared/x.jar" } } },
                { "origin": "v2", "downloads": { "artifact": { "path": "b/two.jar" } } }
            ]
        });
        let merged = merge_library_sources(&[&profile, &version]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0]["origin"], "p1");
        assert_eq!(merged[1]["origin"], "p2", "重复路径应保留首次出现");
        assert_eq!(merged[2]["origin"], "v2");
    }
}
