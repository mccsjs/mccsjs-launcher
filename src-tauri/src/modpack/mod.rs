use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Component, Path, PathBuf},
};

use md5::Md5;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use tauri::{AppHandle, Manager};

use crate::{
    config::Instance,
    db::ContentFile,
    download::{self, DownloadSpec},
    error::{Error, Result},
    install, loaders, packs,
    search::{self, Provider},
    state::AppState,
};

mod upgrade;

pub use upgrade::{
    check_modpack_upgrade, link_modpack, plan_modpack_upgrade, recover_interrupted_upgrades,
    upgrade_modpack, ModpackUpgrade, ModpackUpgradePlan,
};

const MODRINTH: &str = "https://api.modrinth.com/v2";

#[derive(Deserialize)]
pub(crate) struct MrIndex {
    pub name: String,
    #[serde(default)]
    pub dependencies: HashMap<String, String>,
    #[serde(default)]
    pub files: Vec<MrFile>,
}

#[derive(Deserialize)]
pub(crate) struct MrFile {
    pub path: String,
    #[serde(default)]
    pub hashes: MrHashes,
    #[serde(default)]
    pub downloads: Vec<String>,
    #[serde(rename = "fileSize", default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub env: Option<MrEnv>,
    #[serde(skip)]
    pub local_source: Option<PathBuf>,
    #[serde(skip)]
    pub preserve: bool,
}

#[derive(Deserialize, Default)]
pub(crate) struct MrHashes {
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(skip)]
    pub expected: Option<ExpectedHash>,
}

#[derive(Debug, Clone)]
pub(crate) enum ExpectedHash {
    Sha256(String),
    Sha512(String),
    Sha1(String),
    Md5(String),
    Murmur2(String),
}

impl ExpectedHash {
    pub(crate) fn parse(format: &str, value: &str) -> Result<Self> {
        let value = value.trim();
        if value.is_empty() {
            return Err(Error::other("整合包声明的哈希为空。"));
        }
        match format.trim().to_ascii_lowercase().as_str() {
            "sha256" => Ok(Self::Sha256(value.to_ascii_lowercase())),
            "sha512" => Ok(Self::Sha512(value.to_ascii_lowercase())),
            "sha1" => Ok(Self::Sha1(value.to_ascii_lowercase())),
            "md5" => Ok(Self::Md5(value.to_ascii_lowercase())),
            "murmur2" => Ok(Self::Murmur2(value.to_string())),
            other => Err(Error::other(format!("不支持的哈希格式：{other}"))),
        }
    }

    pub(crate) fn sha256(&self) -> Option<String> {
        match self {
            Self::Sha256(value) => Some(value.clone()),
            _ => None,
        }
    }

    pub(crate) fn sha1(&self) -> Option<String> {
        match self {
            Self::Sha1(value) => Some(value.clone()),
            _ => None,
        }
    }

    fn expected(&self) -> &str {
        match self {
            Self::Sha256(value)
            | Self::Sha512(value)
            | Self::Sha1(value)
            | Self::Md5(value)
            | Self::Murmur2(value) => value,
        }
    }

    fn actual(&self, bytes: &[u8]) -> String {
        match self {
            Self::Sha256(_) => hex::encode(Sha256::digest(bytes)),
            Self::Sha512(_) => hex::encode(Sha512::digest(bytes)),
            Self::Sha1(_) => crate::download::sha1_hex(bytes),
            Self::Md5(_) => hex::encode(Md5::digest(bytes)),
            Self::Murmur2(_) => crate::search::identify::curseforge_fingerprint(bytes).to_string(),
        }
    }

    pub(crate) fn verify(&self, bytes: &[u8], label: &str) -> Result<()> {
        self.verify_actual(self.actual(bytes), label)
    }

    fn verify_actual(&self, actual: String, label: &str) -> Result<()> {
        let matches = match self {
            Self::Murmur2(_) => actual == self.expected(),
            _ => actual.eq_ignore_ascii_case(self.expected()),
        };
        if matches {
            return Ok(());
        }
        Err(Error::Checksum {
            path: label.to_string(),
            expected: self.expected().to_string(),
            actual,
        })
    }

    pub(crate) fn needs_post_install_check(&self, copied_from_disk: bool) -> bool {
        match self {
            Self::Sha1(_) => false,
            Self::Sha256(_) => copied_from_disk,
            Self::Sha512(_) | Self::Md5(_) | Self::Murmur2(_) => true,
        }
    }

    fn verify_file(&self, files: &crate::files::FileManager, path: &Path) -> Result<()> {
        let mut file = files.open(path)?;
        let actual = match self {
            Self::Murmur2(_) => {
                crate::search::identify::curseforge_fingerprint_reader(&mut file)?.to_string()
            }
            Self::Sha256(_) => {
                let mut hasher = Sha256::new();
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    let read = file.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                }
                hex::encode(hasher.finalize())
            }
            Self::Sha512(_) => {
                let mut hasher = Sha512::new();
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    let read = file.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                }
                hex::encode(hasher.finalize())
            }
            Self::Sha1(_) => {
                let mut hasher = sha1_smol::Sha1::new();
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    let read = file.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                }
                hasher.digest().to_string()
            }
            Self::Md5(_) => {
                let mut hasher = Md5::new();
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    let read = file.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                }
                hex::encode(hasher.finalize())
            }
        };
        self.verify_actual(actual, &path.display().to_string())
    }
}

#[derive(Deserialize)]
pub(crate) struct MrEnv {
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub server: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ManualDownload {
    pub project_id: String,
    pub file_id: String,
    pub file_name: String,
    pub download_page_url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub instance_path: String,
    pub pack_archive: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ManualDownloadSource {
    pub project_id: String,
    pub file_id: String,
    pub path: String,
}

#[derive(Debug, Serialize)]
pub struct ModpackInstallPlan {
    pub manual_downloads: Vec<ManualDownload>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Client,
    #[allow(dead_code)]
    Server,
}

pub(crate) fn wanted_by(file: &MrFile, side: Side) -> bool {
    let flag = file.env.as_ref().and_then(|env| match side {
        Side::Client => env.client.as_deref(),
        Side::Server => env.server.as_deref(),
    });
    flag != Some("unsupported")
}

pub(crate) fn loader_from_dependencies(
    deps: &HashMap<String, String>,
) -> Result<Option<(String, String)>> {
    for (key, loader) in [
        ("fabric-loader", "fabric"),
        ("quilt-loader", "quilt"),
        ("neoforge", "neoforge"),
        ("forge", "forge"),
    ] {
        if let Some(version) = deps.get(key) {
            return Ok(Some((loader.to_string(), version.clone())));
        }
    }
    let known = [
        "minecraft",
        "fabric-loader",
        "quilt-loader",
        "neoforge",
        "forge",
        "optifine",
        "liteloader",
    ];
    if let Some(unknown) = deps.keys().find(|k| !known.contains(&k.as_str())) {
        return Err(Error::other(format!(
            "此整合包需要不受支持的加载器：{unknown}"
        )));
    }
    Ok(None)
}

pub(crate) fn adjunct_loaders_from_dependencies(deps: &HashMap<String, String>) -> Option<String> {
    let mut adjunct = serde_json::Map::new();
    if let Some(version) = deps.get("optifine") {
        adjunct.insert(
            "optifine".to_string(),
            serde_json::Value::String(version.clone()),
        );
    }
    if let Some(version) = deps.get("liteloader") {
        adjunct.insert(
            "liteloader".to_string(),
            serde_json::Value::String(version.clone()),
        );
    }
    if adjunct.is_empty() {
        None
    } else {
        serde_json::Value::Object(adjunct).to_string().into()
    }
}

pub(crate) fn sanitize_relative(path: &str) -> Result<PathBuf> {
    if path.contains('\\') {
        return Err(Error::other(format!("整合包中存在不安全的路径：{path}")));
    }
    let p = Path::new(path);
    if p.is_absolute() {
        return Err(Error::other(format!("整合包中存在不安全的路径：{path}")));
    }
    let mut out = PathBuf::new();
    for component in p.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return Err(Error::other(format!("整合包中存在不安全的路径：{path}"))),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(Error::other(format!("整合包中存在不安全的路径：{path}")));
    }
    Ok(out)
}

fn kind_for_path(path: &str) -> Option<&'static str> {
    if path.starts_with("mods/") {
        Some("mods")
    } else if path.starts_with("resourcepacks/") {
        Some("resourcepacks")
    } else if path.starts_with("shaderpacks/") {
        Some("shaderpacks")
    } else if path.starts_with("datapacks/") {
        Some("datapacks")
    } else if path.starts_with("saves/") {
        Some("worlds")
    } else {
        None
    }
}

fn unavailable_curseforge_files(files: &[String]) -> Error {
    let shown = files.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    let remaining = files.len().saturating_sub(5);
    let suffix = if remaining == 0 {
        String::new()
    } else {
        format!("，另有 {remaining} 个")
    };
    Error::other(format!(
        "CurseForge 未为 {} 个整合包文件提供下载。其作者可能已关闭第三方下载，因此 mccsjs 无法完整安装此整合包。请改用 CurseForge 客户端或换一个整合包。受影响：{shown}{suffix}。",
        files.len()
    ))
}

fn manual_key(project_id: &str, file_id: &str) -> String {
    format!("{project_id}:{file_id}")
}

fn matches_download_name(expected: &str, actual: &str) -> bool {
    if actual == expected {
        return true;
    }
    let expected = Path::new(expected);
    let actual = Path::new(actual);
    let Some(expected_stem) = expected.file_stem().and_then(|value| value.to_str()) else {
        return false;
    };
    if actual.extension() != expected.extension() {
        return false;
    }
    let Some(actual_stem) = actual.file_stem().and_then(|value| value.to_str()) else {
        return false;
    };
    let Some(number) = actual_stem
        .strip_prefix(expected_stem)
        .and_then(|rest| rest.strip_prefix(" (").or_else(|| rest.strip_prefix('(')))
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return false;
    };
    !number.is_empty() && number.chars().all(|character| character.is_ascii_digit())
}

fn sha1_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha1_smol::Sha1::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.digest().to_string())
}

pub(crate) fn validate_manual_download(
    downloads_dir: &Path,
    requirement: &ManualDownload,
    path: &Path,
) -> Result<()> {
    let downloads_dir = downloads_dir.canonicalize()?;
    let path = path.canonicalize()?;
    if path.parent() != Some(downloads_dir.as_path()) {
        return Err(Error::other("手动下载的文件必须来自系统下载文件夹。"));
    }
    let actual_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| Error::other("下载的文件名不是有效的 UTF-8。"))?;
    if !matches_download_name(&requirement.file_name, actual_name) {
        return Err(Error::other(format!(
            "预期 {}，实际为 {actual_name}。",
            requirement.file_name
        )));
    }
    let actual_size = path.metadata()?.len();
    if let Some(expected) = requirement.size {
        if actual_size != expected {
            return Err(Error::SizeMismatch {
                path: path.display().to_string(),
                expected,
                actual: actual_size,
            });
        }
    }
    if let Some(expected) = &requirement.sha1 {
        let actual = sha1_file(&path)?;
        if &actual != expected {
            return Err(Error::Checksum {
                path: path.display().to_string(),
                expected: expected.clone(),
                actual,
            });
        }
    }
    Ok(())
}

pub(crate) const CLIENT_OVERRIDES: [&str; 2] = ["overrides/", "client-overrides/"];

pub(crate) fn extract_overrides(
    files: &crate::files::FileManager,
    archive_path: &Path,
    dest: &Path,
    prefixes: [&str; 2],
) -> Result<()> {
    let file = files.open(archive_path)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| Error::other(format!("打开整合包压缩包失败：{e}")))?;

    for prefix in prefixes {
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| Error::other(format!("读取整合包条目失败：{e}")))?;
            let name = entry.name()?.to_string();
            let Some(rest) = name.strip_prefix(prefix) else {
                continue;
            };
            if rest.is_empty() || name.ends_with('/') {
                continue;
            }
            let relative = sanitize_relative(rest)?;
            let target = dest.join(relative);
            let mut buffer = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buffer)?;
            files.write_atomic(target, &buffer)?;
        }
    }
    Ok(())
}

pub(crate) fn read_index(
    files: &crate::files::FileManager,
    archive_path: &Path,
) -> Result<MrIndex> {
    let file = files.open(archive_path)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| Error::other(format!("打开整合包压缩包失败：{e}")))?;
    let index = crate::drops::find_entry_index(&mut zip, "modrinth.index.json")
        .ok_or_else(|| Error::other("不是 Modrinth 整合包：缺少 modrinth.index.json。"))?;
    let mut entry = zip
        .by_index(index)
        .map_err(|e| Error::other(format!("读取整合包清单失败：{e}")))?;
    let mut raw = String::new();
    entry.read_to_string(&mut raw)?;
    Ok(serde_json::from_str(&raw)?)
}

#[derive(Deserialize)]
struct HashVersion {
    project_id: String,
    id: String,
}

#[tracing::instrument(skip_all, fields(files = files.len()))]
pub(crate) async fn link_modrinth_pack_files(
    state: &AppState,
    target: crate::search::resolve::Target<'_>,
    files: &[(String, String)],
) {
    let hashes: Vec<String> = files.iter().map(|(_, sha1)| sha1.clone()).collect();
    if hashes.is_empty() {
        return;
    }

    let request = state
        .network
        .post(format!("{MODRINTH}/version_files"))
        .json(&serde_json::json!({ "hashes": hashes, "algorithm": "sha1" }));
    let Ok(resp) = state.network.send(request).await else {
        return;
    };
    let Ok(by_hash) = resp.json::<HashMap<String, HashVersion>>().await else {
        tracing::warn!("could not match pack files to modrinth projects");
        return;
    };

    let project_ids: Vec<String> = {
        let mut ids: Vec<String> = by_hash.values().map(|v| v.project_id.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    };
    let projects = search::resolve_projects(state, Provider::Modrinth, &project_ids)
        .await
        .unwrap_or_default();
    let project_info: HashMap<String, &search::ProjectSummary> =
        projects.iter().map(|p| (p.id.clone(), p)).collect();
    let installed: HashSet<(search::ContentKind, String)> = [
        search::ContentKind::Mod,
        search::ContentKind::ResourcePack,
        search::ContentKind::Shader,
    ]
    .into_iter()
    .flat_map(|kind| {
        target
            .installed(state, kind)
            .into_iter()
            .map(move |file| (kind, file.file_name))
    })
    .collect();

    let now = chrono::Utc::now().timestamp();
    for (path, sha1) in files {
        let Some(version) = by_hash.get(sha1) else {
            continue;
        };
        let Some(kind) = kind_for_path(path) else {
            continue;
        };
        let Some(file_name) = Path::new(path).file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        let Ok(kind) = crate::search::ContentKind::parse(kind) else {
            continue;
        };
        if installed.contains(&(kind, file_name.to_string())) {
            continue;
        }
        let info = project_info.get(&version.project_id);
        let result = target.record(
            state,
            kind,
            &crate::db::ContentFile {
                file_name: file_name.to_string(),
                sha1: Some(sha1.clone()),
                provider: Some("modrinth".to_string()),
                project_id: Some(version.project_id.clone()),
                version_id: Some(version.id.clone()),
                title: info.map(|i| i.title.clone()),
                icon_url: info.and_then(|i| i.icon_url.clone()),
                origin: "pack".to_string(),
                installed_at: now,
                ..Default::default()
            },
        );
        if let Err(error) = result {
            tracing::warn!(%error, file_name, "could not record a modpack file");
        }
    }
}

pub(super) struct PreparedPack {
    pub(super) target: search::ProjectVersion,
    pub(super) archive_path: PathBuf,
    pub(super) index: MrIndex,
    pub(super) curseforge_links: Vec<(String, String, ContentFile)>,
    pub(super) consumed_sources: Vec<PathBuf>,
}

pub(super) enum PreparePackOutcome {
    Ready(Box<PreparedPack>),
    NeedsDownloads(Vec<ManualDownload>),
}

async fn archive_requirement(
    state: &AppState,
    project_id: &str,
    version_id: &str,
    archive: &search::VersionFile,
) -> Result<ManualDownload> {
    let page = search::curseforge::project_download_pages(state, &[project_id.to_string()])
        .await?
        .remove(project_id)
        .ok_or_else(|| Error::other("CurseForge 未提供整合包的项目页面。"))?;
    Ok(ManualDownload {
        project_id: project_id.to_string(),
        file_id: version_id.to_string(),
        file_name: archive.file_name.clone(),
        download_page_url: format!("{}/download/{version_id}", page.trim_end_matches('/')),
        sha1: archive.sha1.clone(),
        size: archive.size,
        instance_path: String::new(),
        pack_archive: true,
    })
}

pub(super) async fn prepare_pack(
    app: &AppHandle,
    state: &AppState,
    provider: Provider,
    project_id: &str,
    version_id: &str,
    manual_sources: &[ManualDownloadSource],
    stage_manual_files: bool,
) -> Result<PreparePackOutcome> {
    let target = search::fetch_version(
        state,
        provider,
        project_id,
        search::ContentKind::Modpack,
        "",
        None,
        Some(version_id),
    )
    .await?;
    let archive = target
        .primary_file()
        .cloned()
        .ok_or_else(|| Error::other("此整合包版本没有可下载的文件。"))?;
    let archive_path = state
        .paths
        .cache()
        .join("modpacks")
        .join(&archive.file_name);
    let downloads_dir = app.path().download_dir()?;
    let by_key: HashMap<String, &ManualDownloadSource> = manual_sources
        .iter()
        .map(|source| (manual_key(&source.project_id, &source.file_id), source))
        .collect();
    let mut consumed_sources = Vec::new();
    let archive_read_path = if let Some(url) = archive.url.clone() {
        download::download_one(
            &state.network,
            &state.files,
            &DownloadSpec {
                url,
                dest: archive_path.clone(),
                sha1: archive.sha1.clone(),
                sha256: None,
                size: archive.size,
            },
        )
        .await?;
        archive_path.clone()
    } else if provider == Provider::Curseforge {
        let requirement = archive_requirement(state, project_id, version_id, &archive).await?;
        let Some(source) = by_key.get(&manual_key(project_id, version_id)) else {
            return Ok(PreparePackOutcome::NeedsDownloads(vec![requirement]));
        };
        let source_path = PathBuf::from(&source.path);
        validate_manual_download(&downloads_dir, &requirement, &source_path)?;
        if stage_manual_files {
            download::copy_verified(
                &state.files,
                &source_path,
                &archive_path,
                requirement.sha1.as_deref(),
                requirement.size,
            )
            .await?;
            consumed_sources.push(source_path);
            archive_path.clone()
        } else {
            source_path
        }
    } else {
        return Err(search::download_url(&target).unwrap_err());
    };

    let (index, curseforge_links, skipped, manual_downloads) = match provider {
        Provider::Modrinth => {
            let index = {
                let path = archive_read_path.clone();
                let files = state.files.clone();
                tokio::task::spawn_blocking(move || read_index(&files, &path))
                    .await
                    .map_err(|error| Error::other(format!("解析整合包任务失败：{error}")))??
            };
            (index, Vec::new(), Vec::new(), Vec::new())
        }
        Provider::Curseforge => packs::plan_curseforge_archive(state, &archive_read_path).await?,
        Provider::All => {
            return Err(Error::other("此操作需要指定具体来源"));
        }
    };
    if !skipped.is_empty() {
        return Err(unavailable_curseforge_files(&skipped));
    }

    let missing: Vec<ManualDownload> = manual_downloads
        .iter()
        .filter(|requirement| {
            !by_key.contains_key(&manual_key(&requirement.project_id, &requirement.file_id))
        })
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Ok(PreparePackOutcome::NeedsDownloads(missing));
    }

    let mut index = index;
    for requirement in &manual_downloads {
        let source = by_key
            .get(&manual_key(&requirement.project_id, &requirement.file_id))
            .expect("manual source checked above");
        let source_path = PathBuf::from(&source.path);
        validate_manual_download(&downloads_dir, requirement, &source_path)?;
        index.files.push(MrFile {
            path: requirement.instance_path.clone(),
            hashes: MrHashes {
                sha1: requirement.sha1.clone(),
                expected: None,
            },
            downloads: Vec::new(),
            file_size: requirement.size,
            env: None,
            local_source: stage_manual_files.then(|| source_path.clone()),
            preserve: false,
        });
        if stage_manual_files {
            consumed_sources.push(source_path);
        }
    }

    Ok(PreparePackOutcome::Ready(Box::new(PreparedPack {
        target,
        archive_path,
        index,
        curseforge_links,
        consumed_sources,
    })))
}

pub async fn plan_modpack_install(
    app: &AppHandle,
    state: &AppState,
    provider: Provider,
    project_id: &str,
    version_id: &str,
    manual_sources: &[ManualDownloadSource],
) -> Result<ModpackInstallPlan> {
    let outcome = prepare_pack(
        app,
        state,
        provider,
        project_id,
        version_id,
        manual_sources,
        false,
    )
    .await?;
    Ok(ModpackInstallPlan {
        manual_downloads: match outcome {
            PreparePackOutcome::Ready(_) => Vec::new(),
            PreparePackOutcome::NeedsDownloads(downloads) => downloads,
        },
    })
}

pub async fn find_manual_download(
    app: &AppHandle,
    requirement: &ManualDownload,
    started_at_ms: u64,
) -> Result<Option<String>> {
    if Path::new(&requirement.file_name)
        .file_name()
        .and_then(|value| value.to_str())
        != Some(requirement.file_name.as_str())
    {
        return Err(Error::other("CurseForge 返回了不安全的文件名。"));
    }
    let downloads_dir = app.path().download_dir()?;
    let requirement = requirement.clone();
    tokio::task::spawn_blocking(move || {
        let threshold = std::time::UNIX_EPOCH
            + std::time::Duration::from_millis(started_at_ms.saturating_sub(2_000));
        for entry in std::fs::read_dir(&downloads_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            if !matches_download_name(&requirement.file_name, name) {
                continue;
            }
            let metadata = path.metadata()?;
            if metadata
                .modified()
                .is_ok_and(|modified| modified < threshold)
            {
                continue;
            }
            if validate_manual_download(&downloads_dir, &requirement, &path).is_ok() {
                return Ok(Some(path.display().to_string()));
            }
        }
        Ok(None)
    })
    .await
    .map_err(|error| Error::other(format!("扫描下载文件夹失败：{error}")))?
}

#[tracing::instrument(skip(app, state), fields(provider = provider.as_str()), err)]
pub async fn install_modpack(
    app: &AppHandle,
    state: &AppState,
    provider: Provider,
    project_id: &str,
    version_id: &str,
    manual_sources: &[ManualDownloadSource],
) -> Result<Instance> {
    let outcome = prepare_pack(
        app,
        state,
        provider,
        project_id,
        version_id,
        manual_sources,
        true,
    )
    .await?;
    let PreparePackOutcome::Ready(prepared) = outcome else {
        return Err(Error::other("请先下载所有请求的 CurseForge 文件，再继续。"));
    };
    let PreparedPack {
        target,
        archive_path,
        index,
        curseforge_links,
        consumed_sources,
    } = *prepared;

    let game_version = index
        .dependencies
        .get("minecraft")
        .cloned()
        .ok_or_else(|| Error::other("整合包索引未声明 Minecraft 版本。"))?;
    let loader = loader_from_dependencies(&index.dependencies)?;
    tracing::info!(
        pack = %index.name,
        game_version = %game_version,
        loader = ?loader,
        pack_files = index.files.len(),
        "modpack index parsed"
    );

    let name = unique_instance_name(state, &index.name)?;

    let id = uuid::Uuid::new_v4().to_string();
    let instance_dir = state.paths.new_instance_dir(&name);
    let instance = Instance {
        dir: instance_dir.display().to_string(),
        dir_override: Some(instance_dir.display().to_string()),
        logo: None,
        id,
        name,
        version_id: game_version.clone(),
        created_at: chrono::Utc::now(),
        min_memory_mb: None,
        max_memory_mb: None,
        java_path: None,
        last_played_at: None,
        playtime_secs: 0,
        loader: loader.as_ref().map(|(l, _)| l.clone()),
        loader_version: loader.as_ref().map(|(_, v)| v.clone()),
        launch_version_id: None,
        pack_provider: Some(provider.as_str().to_string()),
        pack_project_id: Some(project_id.to_string()),
        pack_version_id: Some(target.id.clone()),
        import_source: None,
        import_source_id: None,
        banner_id: None,
        notes: None,
        wrapper_command: None,
        pre_launch_command: None,
        post_exit_command: None,
        adjunct_loaders: adjunct_loaders_from_dependencies(&index.dependencies),
        auto_cover: true,
        cover_screenshot: None,
        jvm_args: None,
        jvm_args_mode: None,
        env_vars: None,
        env_vars_mode: None,
    };
    

    let icon_url = search::resolve_projects(state, provider, &[project_id.to_string()])
        .await
        .ok()
        .and_then(|projects| projects.into_iter().next())
        .and_then(|project| project.icon_url);

    let task = state.tasks.start(
        app,
        crate::tasks::TaskKind::ModpackInstall,
        crate::tasks::TaskSpec {
            title: index.name.clone(),
            subtitle: Some(format!(
                "{}{}",
                instance.version_id,
                instance
                    .loader
                    .as_deref()
                    .map(|l| format!(" · {l}"))
                    .unwrap_or_default()
            )),
            icon_url,
            instance_id: Some(instance.id.clone()),
            project_id: Some(project_id.to_string()),
            ..Default::default()
        },
    )?;

    let setup = (|| {
        state.files.ensure_dir(&instance_dir)?;
        state.db.insert_instance(&instance)?;
        Result::<()>::Ok(())
    })();
    if let Err(error) = setup {
        let _ = state.db.delete_instance(&instance.id);
        let _ = state.files.remove_instance_path(&instance_dir);
        task.fail(&error);
        return Err(error);
    }
    tracing::info!(instance_id = %instance.id, name = %instance.name, "modpack instance created");

    let outcome = install_pack_body(
        app,
        state,
        Some((provider, project_id)),
        &instance,
        &instance_dir,
        Some(&archive_path),
        &index,
        &task,
    )
    .await;

    let artifacts = match outcome {
        Ok(artifacts) => artifacts,
        Err(e) => {
            let _ = state.db.delete_instance_content_files(&instance.id);
            let _ = state.db.delete_instance(&instance.id);
            let _ = state.files.remove_instance_path(&instance_dir);
            match &e {
                Error::Cancelled => task.cancelled(),
                other => task.fail(other),
            }
            return Err(e);
        }
    };
    if !artifacts.failed_paths.is_empty() {
        let mut missing = artifacts.failed_paths.iter().cloned().collect::<Vec<_>>();
        missing.sort();
        let sample = missing.iter().take(3).cloned().collect::<Vec<_>>().join("、");
        let error = Error::other(format!(
            "整合包有 {} 个文件下载失败，实例已保留，可稍后重试安装：{sample}",
            missing.len()
        ));
        tracing::warn!(
            instance = %instance.id,
            files = missing.len(),
            %error,
            "pack files incomplete"
        );
        let _ = state.db.delete_instance_content_files(&instance.id);
        task.fail(&error);
        return Err(error);
    }

    let persist = (|| {
        state
            .db
            .set_launch_version(&instance.id, &artifacts.launch_id)?;
        upgrade::write_pack_state(state, &instance_dir, &target.id, &index, &archive_path)?;
        for (kind, _, file) in &curseforge_links {
            state.db.record_content_file(&instance.id, kind, file)?;
        }
        Result::<()>::Ok(())
    })();
    if let Err(error) = persist {
        let _ = state.db.delete_instance_content_files(&instance.id);
        let _ = state.db.delete_instance(&instance.id);
        let _ = state.files.remove_instance_path(&instance_dir);
        task.fail(&error);
        return Err(error);
    }
    if provider == Provider::Modrinth {
        link_modrinth_pack_files(
            state,
            crate::search::resolve::Target(&instance.id),
            &artifacts.linkable,
        )
        .await;
    }
    task.succeed();
    for source in consumed_sources {
        if let Err(error) = std::fs::remove_file(&source) {
            tracing::warn!(
                path = %source.display(),
                %error,
                "could not remove consumed CurseForge download"
            );
        }
    }
    state
        .db
        .list_instances(&state.files)?
        .into_iter()
        .find(|i| i.id == instance.id)
        .ok_or_else(|| Error::other("安装整合包后实例消失了。"))
}

pub(crate) fn unique_instance_name(state: &AppState, base: &str) -> Result<String> {
    let taken: Vec<String> = state
        .db
        .list_instances(&state.files)?
        .into_iter()
        .map(|instance| instance.name)
        .collect();
    let mut name = base.to_string();
    let mut counter = 2;
    while taken.contains(&name) {
        name = format!("{base} ({counter})");
        counter += 1;
    }
    Ok(name)
}

pub(crate) struct PackInstallArtifacts {
    pub(crate) launch_id: String,
    pub(crate) linkable: Vec<(String, String)>,
    pub(crate) preserved: HashSet<String>,
    pub(crate) failed_paths: HashSet<String>,
}

pub(crate) async fn install_pack_core(
    app: &AppHandle,
    state: &AppState,
    instance: &Instance,
    task: &crate::tasks::TaskHandle,
) -> Result<String> {
    let launch_id = if instance.loader.is_some() {
        loaders::install_loader(app, state, instance, task).await?
    } else {
        instance.version_id.clone()
    };
    install::install_version(app, state, &instance.id, &launch_id, task).await?;
    loaders::materialize_adjuncts(state, instance).await?;
    Ok(launch_id)
}

pub(crate) async fn install_pack_files(
    state: &AppState,
    icon_source: Option<(Provider, &str)>,
    instance: &Instance,
    instance_dir: &Path,
    archive_path: Option<&Path>,
    index: &MrIndex,
    launch_id: String,
    task: &crate::tasks::TaskHandle,
) -> Result<PackInstallArtifacts> {
    task.stage("modpack-files");
    let mut specs = Vec::new();
    let mut local_specs = Vec::new();
    let mut dest_paths: std::collections::HashMap<std::path::PathBuf, String> =
        std::collections::HashMap::new();
    let mut linkable: Vec<(String, String)> = Vec::new();
    let mut integrity_checks = Vec::new();
    let mut preserved = HashSet::new();
    for file in &index.files {
        if !wanted_by(file, Side::Client) {
            continue;
        }
        let relative = sanitize_relative(&file.path)?;
        let destination = instance_dir.join(relative);
        if file.preserve && state.files.exists(&destination)? {
            preserved.insert(file.path.clone());
            continue;
        }
        if let Some(hash) = &file.hashes.expected {
            if hash.needs_post_install_check(file.local_source.is_some()) {
                integrity_checks.push((destination.clone(), hash.clone()));
            }
        }
        if let Some(source) = &file.local_source {
            local_specs.push((
                source.clone(),
                destination,
                file.hashes.sha1.clone(),
                file.file_size,
            ));
        } else if let Some(url) = file.downloads.first() {
            dest_paths.insert(destination.clone(), file.path.clone());
            specs.push(DownloadSpec {
                url: url.clone(),
                dest: destination,
                sha1: file.hashes.sha1.clone(),
                sha256: file.hashes.expected.as_ref().and_then(ExpectedHash::sha256),
                size: file.file_size,
            });
        } else {
            continue;
        }
        if let Some(sha1) = &file.hashes.sha1 {
            linkable.push((file.path.clone(), sha1.clone()));
        }
    }
    let concurrency = state.db.load_settings()?.concurrent_downloads;
    let specs = download::retain_missing(&state.files, specs, concurrency).await;
    let (seeded, specs) = tokio::task::spawn_blocking({
        let files = state.files.clone();
        let paths = state.paths.clone();
        move || {
            let mut seeded = Vec::new();
            let mut pending = Vec::new();
            for spec in specs {
                if download::content_cache::seed(&files, &paths, &spec) {
                    seeded.push(spec);
                } else {
                    pending.push(spec);
                }
            }
            (seeded, pending)
        }
    })
    .await
    .map_err(|error| Error::other(format!("内容缓存任务失败：{error}")))?;
    let seeded_bytes: u64 = seeded.iter().filter_map(|spec| spec.size).sum();
    tracing::info!(
        files = seeded.len(),
        bytes = seeded_bytes,
        "content cache reused for modpack"
    );
    let total_files = specs.len() + local_specs.len() + seeded.len();
    let total_bytes = specs.iter().filter_map(|spec| spec.size).sum::<u64>()
        + local_specs
            .iter()
            .filter_map(|(_, _, _, size)| *size)
            .sum::<u64>()
        + seeded_bytes;
    let network_known_bytes = specs.iter().filter_map(|spec| spec.size).sum::<u64>();
    task.set_total(total_files as u64, total_bytes);
    let cache_files = state.files.clone();
    let cache_paths = state.paths.clone();
    let on_success = |spec: &crate::download::DownloadSpec| {
        crate::download::content_cache::store(&cache_files, &cache_paths, spec);
    };
    // 失败文件自动补两轮，避免网络抖动造成缺文件
    const PACK_RETRY_PASSES: usize = 2;
    let all_specs = specs;
    let mut pending = all_specs.clone();
    let mut report = download::DownloadBatchReport::default();
    for pass in 0..=PACK_RETRY_PASSES {
        if pending.is_empty() {
            break;
        }
        let first_pass = pass == 0;
        let batch = pending.clone();
        report = download::download_many_reporting_with_success(
            &state.network,
            &state.files,
            batch,
            concurrency,
            |progress| {
                if first_pass {
                    task.progress(
                        progress.completed as u64 + seeded.len() as u64,
                        total_files as u64,
                        progress.downloaded_bytes + seeded_bytes,
                        total_bytes,
                    );
                }
            },
            Some(task.token()),
            Some(task.written()),
            Some(&|attempt, max, reason| task.note_retry(attempt, max, reason)),
            Some(&on_success),
        )
        .await?;
        if report.failed.is_empty() || pass == PACK_RETRY_PASSES {
            break;
        }
        let failed: HashSet<&PathBuf> = report.failed.iter().map(|(path, _)| path).collect();
        pending = all_specs
            .iter()
            .filter(|spec| failed.contains(&spec.dest))
            .cloned()
            .collect();
        tracing::warn!(
            files = pending.len(),
            pass = pass + 1,
            "modpack download retry pass"
        );
        tokio::time::sleep(std::time::Duration::from_secs(pass as u64 + 1)).await;
    }

    // 失败项按 SHA1 实时查 Modrinth 同款重试（CF CDN 403 的跨源兜底）
    if !report.failed.is_empty() {
        let retry_specs: Vec<DownloadSpec> = report
            .failed
            .iter()
            .filter_map(|(dest, _)| {
                all_specs.iter().find(|spec| &spec.dest == dest).cloned()
            })
            .collect();
        if !retry_specs.is_empty() {
            let sha1s: Vec<String> = retry_specs
                .iter()
                .filter_map(|spec| spec.sha1.clone())
                .collect();
            if let Ok(matches) = search::modrinth::versions_by_hash(state, &sha1s).await {
                let mut rescued = Vec::new();
                let mut fallback_specs = Vec::new();
                for spec in &retry_specs {
                    let mirror = spec.sha1.as_ref().and_then(|s| matches.get(s)).and_then(|v| {
                        v.files.iter().find(|f| f.primary).or_else(|| v.files.first())
                    });
                    if let Some(mirror) = mirror {
                        fallback_specs.push(DownloadSpec {
                            url: mirror.url.clone(),
                            dest: spec.dest.clone(),
                            sha1: spec.sha1.clone(),
                            sha256: spec.sha256.clone(),
                            size: spec.size,
                        });
                        rescued.push(spec.dest.clone());
                    }
                }
                if !fallback_specs.is_empty() {
                    tracing::info!(
                        count = fallback_specs.len(),
                        "retrying pack files via Modrinth mirrors"
                    );
                    let fallback = download::download_many_reporting(
                        &state.network,
                        &state.files,
                        fallback_specs,
                        concurrency,
                        |_| {},
                        Some(task.token()),
                        Some(task.written()),
                        None,
                    )
                    .await?;
                    let recovered: HashSet<&PathBuf> = fallback.failed.iter().map(|(p, _)| p).collect();
                    report.failed.retain(|(dest, _)| {
                        !rescued.contains(dest) || recovered.contains(dest)
                    });
                    for (dest, error) in &fallback.failed {
                        tracing::warn!(path = %dest.display(), error = %error, "Modrinth mirror also failed");
                    }
                }
            } else {
                tracing::warn!("Modrinth hash lookup failed during pack fallback");
            }
        }
    }

    let mut failed_paths = HashSet::new();
    for (dest, error) in &report.failed {
        tracing::warn!(path = %dest.display(), error = %error, "pack file skipped");
        if let Some(relative) = dest_paths.get(dest) {
            failed_paths.insert(relative.clone());
        }
    }

    {
        let paths = state.paths.clone();
        tokio::task::spawn_blocking(move || {
            crate::download::content_cache::prune(&paths);
        })
        .await
        .map_err(|error| Error::other(format!("内容缓存清理失败：{error}")))?;
    }

    let downloaded_files = total_files - local_specs.len();
    let mut copied_bytes = network_known_bytes;
    for (index, (source, destination, sha1, size)) in local_specs.iter().enumerate() {
        if task.token().is_cancelled() {
            return Err(Error::Cancelled);
        }
        let copied =
            download::copy_verified(&state.files, source, destination, sha1.as_deref(), *size)
                .await?;
        copied_bytes += copied;
        task.progress(
            (downloaded_files + index + 1) as u64,
            total_files as u64,
            copied_bytes,
            total_bytes,
        );
    }
    task.finish_phase();

    if !integrity_checks.is_empty() {
        let files = state.files.clone();
        let token = task.token();
        tokio::task::spawn_blocking(move || {
            for (path, hash) in integrity_checks {
                if token.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                hash.verify_file(&files, &path)?;
            }
            Result::<()>::Ok(())
        })
        .await
        .map_err(|error| Error::other(format!("校验文件任务失败：{error}")))??;
    }

    if let Some(archive_path) = archive_path {
        task.stage("modpack-overrides");
        let archive = archive_path.to_path_buf();
        let dest = instance_dir.to_path_buf();
        let files = state.files.clone();
        tokio::task::spawn_blocking(move || {
            extract_overrides(&files, &archive, &dest, CLIENT_OVERRIDES)
        })
        .await
        .map_err(|e| Error::other(format!("解压覆盖文件任务失败：{e}")))??;
    }

    if let Some((provider, project_id)) = icon_source {
        if let Some(icon_url) = search::resolve_projects(state, provider, &[project_id.to_string()])
            .await
            .ok()
            .and_then(|mut list| list.pop())
            .and_then(|summary| summary.icon_url)
        {
            crate::meta::media::fetch_instance_logo(
                &state.network,
                &state.files,
                &instance.id,
                &icon_url,
            )
            .await;
        }
    }

    Ok(PackInstallArtifacts {
        launch_id,
        linkable,
        preserved,
        failed_paths,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn install_pack_body(
    app: &AppHandle,
    state: &AppState,
    icon_source: Option<(Provider, &str)>,
    instance: &Instance,
    instance_dir: &Path,
    archive_path: Option<&Path>,
    index: &MrIndex,
    task: &crate::tasks::TaskHandle,
) -> Result<PackInstallArtifacts> {
    let launch_id = install_pack_core(app, state, instance, task).await?;
    install_pack_files(
        state,
        icon_source,
        instance,
        instance_dir,
        archive_path,
        index,
        launch_id,
        task,
    )
    .await
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        kind_for_path, loader_from_dependencies, matches_download_name, sanitize_relative,
        unavailable_curseforge_files, MrIndex,
    };

    #[test]
    fn mrpack_files_do_not_enable_packwiz_install_rules() {
        let index: MrIndex = serde_json::from_str(
            r#"{
                "name": "Modrinth pack",
                "files": [{
                    "path": "mods/sodium.jar",
                    "hashes": { "sha1": "abc123" },
                    "downloads": ["https://example.com/sodium.jar"]
                }]
            }"#,
        )
        .unwrap();

        let file = &index.files[0];
        assert_eq!(file.hashes.sha1.as_deref(), Some("abc123"));
        assert!(file.hashes.expected.is_none());
        assert!(!file.preserve);
        assert!(file.local_source.is_none());
    }

    #[test]
    fn rejects_unsafe_paths() {
        assert!(sanitize_relative("mods/sodium.jar").is_ok());
        assert!(sanitize_relative("config/deep/nested.toml").is_ok());
        assert!(sanitize_relative("../escape.jar").is_err());
        assert!(sanitize_relative("mods/../../escape.jar").is_err());
        assert!(sanitize_relative("/etc/passwd").is_err());
        assert!(sanitize_relative("").is_err());
    }

    #[test]
    fn maps_loaders_and_kinds() {
        let mut deps = HashMap::new();
        deps.insert("minecraft".to_string(), "26.2".to_string());
        deps.insert("fabric-loader".to_string(), "0.19.3".to_string());
        assert_eq!(
            loader_from_dependencies(&deps).unwrap(),
            Some(("fabric".to_string(), "0.19.3".to_string()))
        );
        assert_eq!(kind_for_path("mods/a.jar"), Some("mods"));
        assert_eq!(kind_for_path("shaderpacks/b.zip"), Some("shaderpacks"));
        assert_eq!(kind_for_path("datapacks/c.zip"), Some("datapacks"));
        assert_eq!(kind_for_path("saves/world.zip"), Some("worlds"));
        assert_eq!(kind_for_path("config/c.toml"), None);
    }

    #[test]
    fn explains_unavailable_curseforge_files() {
        let error = unavailable_curseforge_files(&[
            "first.jar (project 1, file 2)".to_string(),
            "second.jar (project 3, file 4)".to_string(),
        ]);
        let message = error.to_string();

        assert!(message.contains("作者可能已关闭第三方下载"));
        assert!(message.contains("first.jar"));
        assert!(message.contains("second.jar"));
        assert!(message.contains("无法完整安装此整合包"));
    }

    #[test]
    fn accepts_only_expected_browser_download_names() {
        assert!(matches_download_name("example.jar", "example.jar"));
        assert!(matches_download_name("example.jar", "example (1).jar"));
        assert!(matches_download_name("example.jar", "example(1).jar"));
        assert!(matches_download_name("example.jar", "example (42).jar"));
        assert!(!matches_download_name("example.jar", "example.part"));
        assert!(!matches_download_name("example.jar", "other.jar"));
        assert!(!matches_download_name("example.jar", "example (copy).jar"));
    }
}
