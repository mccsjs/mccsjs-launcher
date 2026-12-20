use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
};

use futures::future::{AbortHandle, Abortable, Aborted};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::{
    config::Instance,
    db::ContentFile,
    error::{Error, Result},
    files::FileManager,
    modpack::{self, ManualDownload, MrFile, MrHashes, MrIndex},
    search::{curseforge, modrinth},
    state::AppState,
    tasks::{TaskKind, TaskSpec},
};

use super::PackPreviewFormat;

#[derive(Debug, Clone, Serialize)]
pub struct PackPreview {
    pub format: PackPreviewFormat,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub game_version: String,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub declared_files: usize,
    pub override_files: usize,
    pub override_bytes: u64,
    pub warnings: Vec<String>,
    pub importable: bool,
}

#[derive(Deserialize)]
struct CfManifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    minecraft: CfMinecraft,
    #[serde(default)]
    files: Vec<CfEntry>,
}

#[derive(Deserialize, Default)]
struct CfMinecraft {
    #[serde(default)]
    version: String,
    #[serde(rename = "modLoaders", default)]
    mod_loaders: Vec<CfLoader>,
}

#[derive(Deserialize)]
struct CfLoader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    primary: bool,
}

#[derive(Deserialize)]
struct CfEntry {
    #[serde(rename = "projectID")]
    project_id: i64,
    #[serde(rename = "fileID")]
    file_id: i64,
    #[serde(default = "required_by_default")]
    required: bool,
}

#[derive(Deserialize)]
struct McbbsManifest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    addons: Vec<McbbsAddon>,
    #[serde(default)]
    files: Vec<McbbsFile>,
}

#[derive(Deserialize)]
struct McbbsAddon {
    #[serde(default)]
    id: String,
    #[serde(default)]
    version: String,
}

#[derive(Deserialize)]
struct McbbsFile {
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default, alias = "projectID", alias = "projectId")]
    project_id: Option<i64>,
    #[serde(default, alias = "fileID", alias = "fileId")]
    file_id: Option<i64>,
}

fn required_by_default() -> bool {
    true
}

enum Parsed {
    Mrpack(MrIndex),
    Curseforge(CfManifest),
    Mcbbs(McbbsManifest),
}

struct Archive {
    parsed: Parsed,
    base: String,
    override_files: usize,
    override_bytes: u64,
}

fn split_loader(id: &str) -> Option<(String, String)> {
    let (name, version) = id.split_once('-')?;
    let name = name.trim().to_lowercase();
    if version.trim().is_empty() {
        return None;
    }
    match name.as_str() {
        "fabric" | "quilt" | "forge" | "neoforge" => Some((name, version.trim().to_string())),
        _ => None,
    }
}

fn detect_base(names: &[String]) -> String {
    let mut base: Option<&str> = None;
    for name in names {
        if name.is_empty() || name.starts_with("__MACOSX/") {
            continue;
        }
        let Some((first, _)) = name.split_once('/') else {
            return String::new();
        };
        match base {
            Some(existing) if existing != first => return String::new(),
            None => base = Some(first),
            _ => {}
        }
    }
    base.map(|name| format!("{name}/")).unwrap_or_default()
}

fn manifest_base(names: &[String]) -> String {
    const MANIFESTS: [&str; 3] = ["modrinth.index.json", "mcbbs.packmeta", "manifest.json"];
    let mut dirs: Vec<&str> = Vec::new();
    for name in names {
        let Some((dir, rest)) = name.split_once('/') else {
            continue;
        };
        if rest.contains('/') || !MANIFESTS.contains(&rest) {
            continue;
        }
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if dirs.len() == 1 {
        format!("{}/", dirs[0])
    } else {
        String::new()
    }
}

fn read_archive(files: &FileManager, path: &Path) -> Result<Archive> {
    let handle = files.open_external(path)?;
    let mut zip = zip::ZipArchive::new(handle)
        .map_err(|error| Error::other(format!("打开整合包失败：{error}")))?;

    let mut entries: Vec<(String, u64)> = Vec::with_capacity(zip.len().min(20_000));
    for index in 0..zip.len() {
        let Ok(entry) = zip.by_index_raw(index) else {
            continue;
        };
        let Ok(name) = entry.name() else {
            continue;
        };
        entries.push((name.replace('\\', "/"), entry.size()));
    }
    let names: Vec<String> = entries.iter().map(|(name, _)| name.clone()).collect();
    let mut base = detect_base(&names);
    if base.is_empty()
        && !["modrinth.index.json", "mcbbs.packmeta", "manifest.json"]
            .iter()
            .any(|marker| names.iter().any(|name| name == marker))
    {
        base = manifest_base(&names);
    }

    let overrides = format!("{base}overrides/");
    let client_overrides = format!("{base}client-overrides/");
    let mut override_files = 0usize;
    let mut override_bytes = 0u64;
    for (name, size) in &entries {
        if name.ends_with('/') {
            continue;
        }
        if name.starts_with(&overrides) || name.starts_with(&client_overrides) {
            override_files += 1;
            override_bytes += size;
        }
    }

    let mut raw = String::new();
    let mut read = |zip: &mut zip::ZipArchive<std::fs::File>, name: &str| -> Option<()> {
        let index = crate::drops::find_entry_index(zip, name)?;
        let mut entry = zip.by_index(index).ok()?;
        entry.read_to_string(&mut raw).ok()?;
        Some(())
    };
    if read(&mut zip, &format!("{base}modrinth.index.json")).is_some() {
        let index: MrIndex = serde_json::from_str(&raw)?;
        return Ok(Archive {
            parsed: Parsed::Mrpack(index),
            base,
            override_files,
            override_bytes,
        });
    }

    if read(&mut zip, &format!("{base}mcbbs.packmeta")).is_some() {
        let manifest: McbbsManifest = serde_json::from_str(&raw)?;
        return Ok(Archive {
            parsed: Parsed::Mcbbs(manifest),
            base,
            override_files,
            override_bytes,
        });
    }

    if read(&mut zip, &format!("{base}manifest.json")).is_some() {
        let value: serde_json::Value = serde_json::from_str(&raw)?;
        if value
            .get("addons")
            .and_then(|entry| entry.as_array())
            .is_some_and(|addons| !addons.is_empty())
        {
            let manifest: McbbsManifest = serde_json::from_value(value)?;
            return Ok(Archive {
                parsed: Parsed::Mcbbs(manifest),
                base,
                override_files,
                override_bytes,
            });
        }
        let manifest: CfManifest = serde_json::from_value(value)?;
        return Ok(Archive {
            parsed: Parsed::Curseforge(manifest),
            base,
            override_files,
            override_bytes,
        });
    }

    Err(Error::other(
        "此文件不是整合包。支持 Modrinth .mrpack、CurseForge 导出和 MCBBS 整合包。",
    ))
}

fn preview(archive: &Archive, has_curseforge_key: bool) -> PackPreview {
    let mut warnings = Vec::new();

    match &archive.parsed {
        Parsed::Mrpack(index) => {
            let game_version = index.dependencies.get("minecraft").cloned();
            let loader = match modpack::loader_from_dependencies(&index.dependencies) {
                Ok(loader) => loader,
                Err(error) => {
                    warnings.push(error.to_string());
                    None
                }
            };
            let declared = index.files.len();
            let unreachable = index
                .files
                .iter()
                .filter(|file| file.downloads.is_empty())
                .count();
            if unreachable > 0 {
                warnings.push(format!("{unreachable} 个文件没有下载地址，将被跳过"));
            }
            if game_version.is_none() {
                warnings.push("整合包未声明 Minecraft 版本。".to_string());
            }

            PackPreview {
                format: PackPreviewFormat::Mrpack,
                name: index.name.clone(),
                version: None,
                author: None,
                game_version: game_version.clone().unwrap_or_default(),
                loader: loader.as_ref().map(|(name, _)| name.clone()),
                loader_version: loader.as_ref().map(|(_, version)| version.clone()),
                declared_files: declared,
                override_files: archive.override_files,
                override_bytes: archive.override_bytes,
                importable: game_version.is_some(),
                warnings,
            }
        }
        Parsed::Curseforge(manifest) => {
            let loader = manifest
                .minecraft
                .mod_loaders
                .iter()
                .find(|entry| entry.primary)
                .or_else(|| manifest.minecraft.mod_loaders.first())
                .and_then(|entry| split_loader(&entry.id));
            if loader.is_none() && !manifest.minecraft.mod_loaders.is_empty() {
                warnings.push(format!(
                    "不支持的加载器：{}",
                    manifest.minecraft.mod_loaders[0].id
                ));
            }
            let optional = manifest.files.iter().filter(|file| !file.required).count();
            if optional > 0 {
                warnings.push(format!("{optional} 个可选文件也将一并安装"));
            }
            if !has_curseforge_key {
                warnings.push("未配置 CurseForge API 密钥，导入前请在设置中填写。".to_string());
            }

            PackPreview {
                format: PackPreviewFormat::Curseforge,
                name: manifest.name.clone(),
                version: manifest.version.clone(),
                author: manifest.author.clone().filter(|text| !text.is_empty()),
                game_version: manifest.minecraft.version.clone(),
                loader: loader.as_ref().map(|(name, _)| name.clone()),
                loader_version: loader.as_ref().map(|(_, version)| version.clone()),
                declared_files: manifest.files.len(),
                override_files: archive.override_files,
                override_bytes: archive.override_bytes,
                importable: !manifest.minecraft.version.is_empty(),
                warnings,
            }
        }
        Parsed::Mcbbs(manifest) => {
            let mut addon_warnings = Vec::new();
            let (game, loader, loader_version) =
                addon_versions(&manifest.addons, &mut addon_warnings);
            warnings.extend(addon_warnings);
            if game.is_none() {
                warnings.push("整合包未声明 Minecraft 版本。".to_string());
            }
            let declared = manifest
                .files
                .iter()
                .filter(|file| {
                    file.kind
                        .as_deref()
                        .is_none_or(|kind| kind.eq_ignore_ascii_case("curse"))
                        && file.project_id.is_some()
                        && file.file_id.is_some()
                })
                .count();
            if declared > 0 && !has_curseforge_key {
                warnings.push("未配置 CurseForge API 密钥，导入前请在设置中填写。".to_string());
            }
            PackPreview {
                format: PackPreviewFormat::Mcbbs,
                name: manifest.name.clone().unwrap_or_default(),
                version: manifest.version.clone(),
                author: None,
                game_version: game.clone().unwrap_or_default(),
                loader,
                loader_version,
                declared_files: declared,
                override_files: archive.override_files,
                override_bytes: archive.override_bytes,
                importable: game.is_some(),
                warnings,
            }
        }
    }
}

fn addon_versions(
    addons: &[McbbsAddon],
    warnings: &mut Vec<String>,
) -> (Option<String>, Option<String>, Option<String>) {
    let mut game = None;
    let mut loader: Option<(String, String)> = None;
    for addon in addons {
        let id = addon.id.to_ascii_lowercase();
        match id.as_str() {
            "game" => {
                if game.is_none() {
                    game = Some(addon.version.clone());
                }
            }
            "forge" | "neoforge" | "fabric" | "quilt" => {
                if loader.is_some() {
                    warnings.push("整合包声明了多个加载器，只使用第一个。".to_string());
                } else {
                    loader = Some((id, addon.version.clone()));
                }
            }
            "optifine" | "liteloader" | "lite_loader" => {
                warnings.push("已忽略 OptiFine / LiteLoader 组件。".to_string());
            }
            other => warnings.push(format!("不支持的加载器组件 {other}，已忽略。")),
        }
    }
    let (loader, version) = match loader {
        Some((loader, version)) => (Some(loader), (!version.is_empty()).then_some(version)),
        None => (None, None),
    };
    (game, loader, version)
}

pub async fn inspect_pack(state: &AppState, path: &Path) -> Result<PackPreview> {
    let files = state.files.clone();
    let has_key = crate::search::curseforge::key(state).is_ok();
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        read_archive(&files, &path).map(|archive| preview(&archive, has_key))
    })
    .await
    .map_err(|error| Error::other(format!("检查整合包失败：{error}")))?
}

fn directory_for(class_id: Option<u32>, file_name: &str) -> &'static str {
    if class_id.is_some() {
        let kind = curseforge::kind_for_class_id(class_id);
        return match kind {
            crate::search::ContentKind::World => "saves",
            other => other.as_str(),
        };
    }
    if file_name.ends_with(".jar") {
        "mods"
    } else {
        "resourcepacks"
    }
}

struct Resolved {
    index: MrIndex,
    links: Vec<(String, String, ContentFile)>,
    skipped: Vec<String>,
    manual_downloads: Vec<ManualDownload>,
}

fn manifest_index(manifest: &CfManifest) -> MrIndex {
    let loader = manifest
        .minecraft
        .mod_loaders
        .iter()
        .find(|entry| entry.primary)
        .or_else(|| manifest.minecraft.mod_loaders.first())
        .and_then(|entry| split_loader(&entry.id));
    let mut dependencies = HashMap::new();
    dependencies.insert("minecraft".to_string(), manifest.minecraft.version.clone());
    if let Some((name, version)) = &loader {
        let key = match name.as_str() {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            other => other,
        };
        dependencies.insert(key.to_string(), version.clone());
    }
    MrIndex {
        name: if manifest.name.is_empty() {
            "已导入整合包".to_string()
        } else {
            manifest.name.clone()
        },
        dependencies,
        files: Vec::new(),
    }
}

async fn resolve_curseforge(state: &AppState, manifest: &CfManifest) -> Result<Resolved> {
    let loader = manifest
        .minecraft
        .mod_loaders
        .iter()
        .find(|entry| entry.primary)
        .or_else(|| manifest.minecraft.mod_loaders.first())
        .and_then(|entry| split_loader(&entry.id));

    let mut dependencies = HashMap::new();
    dependencies.insert("minecraft".to_string(), manifest.minecraft.version.clone());
    if let Some((name, version)) = &loader {
        let key = match name.as_str() {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            other => other,
        };
        dependencies.insert(key.to_string(), version.clone());
    }

    let file_ids: Vec<i64> = manifest.files.iter().map(|file| file.file_id).collect();

    let resolved = curseforge::files(state, &file_ids).await?;
    let by_id: HashMap<u64, &curseforge::File> =
        resolved.iter().map(|file| (file.id, file)).collect();

    // 批量查项目元数据：classId 用于分目录，allowModDistribution 判断是否可直连 CF CDN
    let project_ids: Vec<String> = manifest
        .files
        .iter()
        .map(|file| file.project_id.to_string())
        .collect();
    let projects = match curseforge::projects_by_ids(state, &project_ids).await {
        Ok(projects) => projects,
        Err(error) => {
            tracing::warn!(error = %error, "无法获取整合包项目元数据，按文件名后缀分类");
            Vec::new()
        }
    };
    let class_by_project: HashMap<u64, Option<u32>> = projects
        .iter()
        .map(|project| (project.id, project.class_id))
        .collect();
    let restricted: std::collections::HashSet<u64> = projects
        .iter()
        .filter(|project| project.allow_mod_distribution == Some(false))
        .map(|project| project.id)
        .collect();
    if !restricted.is_empty() {
        tracing::info!(
            count = restricted.len(),
            "pack projects disable third-party distribution, will seek Modrinth mirrors"
        );
    }

    // 按 SHA1 批量查 Modrinth 同款：受限文件用作主源，其余登记为备用源
    let sha1s: Vec<String> = resolved
        .iter()
        .filter_map(|file| {
            file.hashes
                .iter()
                .find(|hash| hash.algo == 1)
                .map(|hash| hash.value.clone())
        })
        .collect();
    let modrinth_matches = if sha1s.is_empty() {
        HashMap::new()
    } else {
        match modrinth::versions_by_hash(state, &sha1s).await {
            Ok(matches) => {
                tracing::info!(
                    queried = sha1s.len(),
                    matched = matches.len(),
                    "modrinth hash lookup for pack files"
                );
                matches
            }
            Err(error) => {
                tracing::warn!(error = %error, "modrinth hash lookup failed, no alternates");
                HashMap::new()
            }
        }
    };

    let now = chrono::Utc::now().timestamp();
    let mut files = Vec::new();
    let mut links = Vec::new();
    let mut skipped = Vec::new();
    let manual_downloads = Vec::new();

    for entry in &manifest.files {
        let Some(file) = by_id.get(&(entry.file_id as u64)) else {
            skipped.push(format!(
                "project {} (file {})",
                entry.project_id, entry.file_id
            ));
            continue;
        };
        let sha1 = file
            .hashes
            .iter()
            .find(|hash| hash.algo == 1)
            .map(|hash| hash.value.clone());
        let class_id = class_by_project.get(&(entry.project_id as u64)).copied().flatten();
        let kind = directory_for(class_id, &file.file_name);
        let path = format!("{kind}/{}", file.file_name);

        links.push((
            kind.to_string(),
            path.clone(),
            ContentFile {
                file_name: file.file_name.clone(),
                sha1: sha1.clone(),
                provider: Some("curseforge".to_string()),
                project_id: Some(entry.project_id.to_string()),
                version_id: Some(entry.file_id.to_string()),
                title: Some(file.display_name.clone()),
                icon_url: None,
                origin: "pack".to_string(),
                installed_at: now,
                ..Default::default()
            },
        ));

        let modrinth_url = sha1
            .as_ref()
            .and_then(|s| modrinth_matches.get(s))
            .and_then(|version| {
                version
                    .files
                    .iter()
                    .find(|f| f.primary)
                    .or_else(|| version.files.first())
                    .map(|f| f.url.clone())
            });
        if restricted.contains(&(entry.project_id as u64)) {
            // 作者关闭第三方分发：CF CDN 必然 403，直接用 Modrinth 同款替代
            if let Some(url) = modrinth_url.clone() {
                tracing::info!(
                    file = %file.file_name,
                    "using Modrinth mirror for distribution-restricted pack file"
                );
                files.push(MrFile {
                    path,
                    hashes: MrHashes {
                        sha1,
                        expected: None,
                    },
                    downloads: vec![url],
                    file_size: file.file_length,
                    env: None,
                    local_source: None,
                    preserve: false,
                });
                continue;
            }
            tracing::warn!(
                file = %file.file_name,
                "distribution-restricted file has no Modrinth mirror, will fail"
            );
        }
        if let Some(url) = file.download_url.clone() {
            // Modrinth 同款作为备用下载源，主源 403/404 时自动切换
            if let Some(backup) = modrinth_url {
                crate::download::mirror::register_alternate(&url, &backup);
            }
            files.push(MrFile {
                path,
                hashes: MrHashes {
                    sha1,
                    expected: None,
                },
                downloads: vec![url],
                file_size: file.file_length,
                env: None,
                local_source: None,
                preserve: false,
            });
        } else {
            skipped.push(format!(
                "{} (project {}, file {})",
                file.file_name, entry.project_id, entry.file_id
            ));
        }
    }

    Ok(Resolved {
        index: MrIndex {
            name: if manifest.name.is_empty() {
                "已导入整合包".to_string()
            } else {
                manifest.name.clone()
            },
            dependencies,
            files,
        },
        links,
        skipped,
        manual_downloads,
    })
}

pub(crate) async fn plan_curseforge_archive(
    state: &AppState,
    path: &Path,
) -> Result<(
    MrIndex,
    Vec<(String, String, ContentFile)>,
    Vec<String>,
    Vec<ManualDownload>,
)> {
    let archive = {
        let files = state.files.clone();
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || read_archive(&files, &path))
            .await
            .map_err(|error| Error::other(format!("解析整合包任务失败：{error}")))??
    };
    let Parsed::Curseforge(manifest) = archive.parsed else {
        return Err(Error::other("所选 CurseForge 版本不是 CurseForge 整合包。"));
    };
    let resolved = resolve_curseforge(state, &manifest).await?;
    Ok((
        resolved.index,
        resolved.links,
        resolved.skipped,
        resolved.manual_downloads,
    ))
}

pub struct PreparedImport {
    instance: Instance,
    instance_dir: std::path::PathBuf,
    staged_archive: Option<PathBuf>,
    index: MrIndex,
    links: Vec<(String, String, ContentFile)>,
    skipped: Vec<String>,
    pending_cf: Option<CfManifest>,
    task: crate::tasks::TaskHandle,
}

enum ImportOrigin {
    Archive(PathBuf),
    Packwiz { source: String, revision: String },
}

fn import_payload(
    origin: &ImportOrigin,
    staged_archive: Option<&Path>,
    name_override: Option<&str>,
    instance_id: &str,
) -> String {
    let mut value = serde_json::json!({
        "instance_id": instance_id,
        "name": name_override,
    });
    match origin {
        ImportOrigin::Archive(_) => {
            value["origin"] = serde_json::json!("archive");
            value["path"] = serde_json::json!(
                staged_archive.map(|path| path.to_string_lossy().into_owned())
            );
        }
        ImportOrigin::Packwiz { source, .. } => {
            value["origin"] = serde_json::json!("packwiz");
            value["source"] = serde_json::json!(source);
        }
    }
    value.to_string()
}

#[derive(Debug, Deserialize)]
struct ImportRetryPayload {
    origin: String,
    instance_id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    source: Option<String>,
}

pub async fn prepare_retry_import(
    app: &AppHandle,
    state: &AppState,
    payload: &str,
) -> Result<PreparedImport> {
    let payload: ImportRetryPayload = serde_json::from_str(payload)
        .map_err(|error| Error::other(format!("重试信息无效：{error}")))?;
    // 实例已不存在时重建，已下载文件从内容缓存复用
    let instance = state
        .db
        .list_instances(&state.files)?
        .into_iter()
        .find(|instance| instance.id == payload.instance_id);
    match payload.origin.as_str() {
        "archive" => {
            let path = payload
                .path
                .as_deref()
                .map(PathBuf::from)
                .ok_or_else(|| Error::other("缺少整合包文件，请重新导入。"))?;
            if !path.is_file() {
                return Err(Error::other("整合包缓存已不存在，请重新导入。"));
            }
            prepare_import_with_existing(
                app,
                state,
                &path,
                payload.name,
                instance,
                Some(path.clone()),
            )
            .await
        }
        "packwiz" => {
            let source = payload
                .source
                .as_deref()
                .ok_or_else(|| Error::other("缺少 packwiz 地址，请重新导入。"))?;
            prepare_packwiz_import_with_existing(app, state, source, payload.name, instance).await
        }
        other => Err(Error::other(format!("未知导入来源：{other}"))),
    }
}


struct ResolvedImport {
    index: MrIndex,
    links: Vec<(String, String, ContentFile)>,
    skipped: Vec<String>,
    pending_cf: Option<CfManifest>,
    origin: ImportOrigin,
}

impl PreparedImport {
    pub fn instance(&self) -> &Instance {
        &self.instance
    }
}

pub async fn prepare_import(
    app: &AppHandle,
    state: &AppState,
    path: &Path,
    name_override: Option<String>,
) -> Result<PreparedImport> {
    prepare_import_with_existing(app, state, path, name_override, None, None).await
}

async fn prepare_import_with_existing(
    app: &AppHandle,
    state: &AppState,
    path: &Path,
    name_override: Option<String>,
    existing: Option<Instance>,
    staged_override: Option<PathBuf>,
) -> Result<PreparedImport> {
    let archive = {
        let files = state.files.clone();
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || read_archive(&files, &path))
            .await
            .map_err(|error| Error::other(format!("解析整合包任务失败：{error}")))??
    };

    let mut import_path = path.to_path_buf();
    if !archive.base.is_empty() {
        let files = state.files.clone();
        let source = path.to_path_buf();
        let base = archive.base.clone();
        import_path =
            tokio::task::spawn_blocking(move || normalize_archive(&files, &source, &base))
                .await
                .map_err(|error| Error::other(format!("整理整合包目录失败：{error}")))??;
    }

    let outcome: Result<PreparedImport> = async {
        let mut pending_cf: Option<CfManifest> = None;
        let (index, links, skipped) = match archive.parsed {
            Parsed::Mrpack(index) => (index, Vec::new(), Vec::new()),
            Parsed::Curseforge(manifest) => {
                let index = manifest_index(&manifest);
                pending_cf = Some(manifest);
                (index, Vec::new(), Vec::new())
            }
            Parsed::Mcbbs(manifest) => {
                let mut warnings = Vec::new();
                let (game, loader, loader_version) =
                    addon_versions(&manifest.addons, &mut warnings);
                let game = game.ok_or_else(|| Error::other("整合包未声明 Minecraft 版本。"))?;
                for warning in warnings {
                    tracing::warn!(%warning, "mcbbs package warning");
                }
                let name = manifest.name.unwrap_or_default();
                let files: Vec<CfEntry> = manifest
                    .files
                    .iter()
                    .filter(|file| {
                        file.kind
                            .as_deref()
                            .is_none_or(|kind| kind.eq_ignore_ascii_case("curse"))
                    })
                    .filter_map(|file| {
                        Some(CfEntry {
                            project_id: file.project_id?,
                            file_id: file.file_id?,
                            required: true,
                        })
                    })
                    .collect();
                if files.is_empty() {
                    let mut dependencies = HashMap::new();
                    dependencies.insert("minecraft".to_string(), game);
                    if let (Some(loader), Some(version)) = (loader, loader_version) {
                        let key = match loader.as_str() {
                            "fabric" => "fabric-loader",
                            "quilt" => "quilt-loader",
                            other => other,
                        };
                        dependencies.insert(key.to_string(), version);
                    }
                    (
                        MrIndex {
                            name,
                            dependencies,
                            files: Vec::new(),
                        },
                        Vec::new(),
                        Vec::new(),
                    )
                } else {
                    let manifest = CfManifest {
                        name,
                        version: manifest.version,
                        author: None,
                        minecraft: CfMinecraft {
                            version: game,
                            mod_loaders: loader
                                .map(|name| {
                                    vec![CfLoader {
                                        id: format!(
                                            "{name}-{}",
                                            loader_version.clone().unwrap_or_default()
                                        ),
                                        primary: true,
                                    }]
                                })
                                .unwrap_or_default(),
                        },
                        files,
                    };
                    let index = manifest_index(&manifest);
                    pending_cf = Some(manifest);
                    (index, Vec::new(), Vec::new())
                }
            }
        };

        prepare_resolved_import(
            app,
            state,
            ResolvedImport {
                index,
                links,
                skipped,
                pending_cf,
                origin: ImportOrigin::Archive(import_path.clone()),
            },
            name_override,
            existing,
            staged_override,
        )
        .await
    }
    .await;
    if import_path != path {
        let _ = std::fs::remove_file(&import_path);
    }
    outcome
}

fn normalize_archive(files: &FileManager, source: &Path, base: &str) -> Result<PathBuf> {
    let mut archive = zip::ZipArchive::new(files.open_external(source)?)
        .map_err(|error| Error::other(format!("打开整合包失败：{error}")))?;
    let dest = files
        .paths()
        .cache()
        .join("modpacks")
        .join(format!("drop-{}.zip", uuid::Uuid::new_v4()));
    files.ensure_dir(
        dest.parent()
            .ok_or_else(|| Error::other("整合包临时目录无效。"))?,
    )?;
    let mut writer = zip::ZipWriter::new(files.create(&dest)?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name() else {
            continue;
        };
        let name = name.replace('\\', "/");
        let Some(rest) = name.strip_prefix(base) else {
            continue;
        };
        if rest.is_empty() || name.ends_with('/') || entry.enclosed_name().is_none() {
            continue;
        }
        writer
            .start_file(rest.to_string(), options)
            .map_err(|error| Error::other(format!("写入整合包失败：{error}")))?;
        std::io::copy(&mut entry, &mut writer)?;
    }
    writer
        .finish()
        .map_err(|error| Error::other(format!("写入整合包失败：{error}")))?;
    Ok(dest)
}

pub async fn prepare_packwiz_import(
    app: &AppHandle,
    state: &AppState,
    source: &str,
    name_override: Option<String>,
) -> Result<PreparedImport> {
    prepare_packwiz_import_with_existing(app, state, source, name_override, None).await
}

async fn prepare_packwiz_import_with_existing(
    app: &AppHandle,
    state: &AppState,
    source: &str,
    name_override: Option<String>,
    existing: Option<Instance>,
) -> Result<PreparedImport> {
    let resolved = super::packwiz::resolve(state, source).await?;
    prepare_resolved_import(
        app,
        state,
        ResolvedImport {
            index: resolved.index,
            links: resolved.links,
            skipped: Vec::new(),
            pending_cf: None,
            origin: ImportOrigin::Packwiz {
                source: resolved.source,
                revision: resolved.revision,
            },
        },
        name_override,
        existing,
        None,
    )
    .await
}

async fn prepare_resolved_import(
    app: &AppHandle,
    state: &AppState,
    resolved: ResolvedImport,
    name_override: Option<String>,
    existing: Option<Instance>,
    staged_override: Option<PathBuf>,
) -> Result<PreparedImport> {
    let ResolvedImport {
        index,
        links,
        skipped,
        pending_cf,
        origin,
    } = resolved;
    let game_version = index
        .dependencies
        .get("minecraft")
        .filter(|version| !version.is_empty())
        .cloned()
        .ok_or_else(|| Error::other("整合包未声明 Minecraft 版本。"))?;
    let loader = modpack::loader_from_dependencies(&index.dependencies)?;

    let reuse_staged = staged_override.is_some();
    let staged_archive = match staged_override {
        Some(path) => Some(path),
        None => matches!(&origin, ImportOrigin::Archive(_)).then(|| {
            state
                .paths
                .cache()
                .join("modpacks")
                .join(format!("import-{}.zip", uuid::Uuid::new_v4()))
        }),
    };
    let copy_archive = staged_archive.is_some() && !reuse_staged;

    let (instance, instance_dir) = match existing {
        Some(instance) => {
            let dir = PathBuf::from(&instance.dir);
            (instance, dir)
        }
        None => {
            let base = name_override
                .clone()
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| index.name.clone());
            let name = modpack::unique_instance_name(state, &base)?;
            let id = uuid::Uuid::new_v4().to_string();
            let instance_dir = state.paths.new_instance_dir(&name);
            let instance = Instance {
                dir: instance_dir.display().to_string(),
                dir_override: Some(instance_dir.display().to_string()),
                logo: None,
                id,
                name,
                version_id: game_version,
                created_at: chrono::Utc::now(),
                min_memory_mb: None,
                max_memory_mb: None,
                java_path: None,
                last_played_at: None,
                playtime_secs: 0,
                loader: loader.as_ref().map(|(name, _)| name.clone()),
                loader_version: loader.as_ref().map(|(_, version)| version.clone()),
                launch_version_id: None,
                pack_provider: None,
                pack_project_id: None,
                pack_version_id: match &origin {
                    ImportOrigin::Archive(_) => None,
                    ImportOrigin::Packwiz { revision, .. } => Some(revision.clone()),
                },
                import_source: matches!(&origin, ImportOrigin::Packwiz { .. })
                    .then(|| "packwiz".to_string()),
                import_source_id: match &origin {
                    ImportOrigin::Archive(_) => None,
                    ImportOrigin::Packwiz { source, .. } => Some(source.clone()),
                },
                banner_id: None,
                notes: None,
                wrapper_command: None,
                pre_launch_command: None,
                post_exit_command: None,
                adjunct_loaders: None,
                auto_cover: true,
                cover_screenshot: None,
                jvm_args: None,
                jvm_args_mode: None,
                env_vars: None,
                env_vars_mode: None,
            };
            (instance, instance_dir)
        }
    };

    let payload = import_payload(&origin, staged_archive.as_deref(), name_override.as_deref(), &instance.id);

    let task = state.tasks.start(
        app,
        TaskKind::ModpackInstall,
        TaskSpec {
            title: instance.name.clone(),
            subtitle: Some(format!(
                "{}{}",
                instance.version_id,
                instance
                    .loader
                    .as_deref()
                    .map(|loader| format!(" · {loader}"))
                    .unwrap_or_default()
            )),
            instance_id: Some(instance.id.clone()),
            payload: Some(payload),
            ..Default::default()
        },
    )?;

    let setup = async {
        if copy_archive {
            if let (ImportOrigin::Archive(source), Some(staged)) = (&origin, staged_archive.as_ref()) {
                state.files.copy_external_into(source, staged).await?;
            }
        }
        state.files.ensure_dir(&instance_dir)?;
        state.db.insert_instance(&instance)?;
        Result::<()>::Ok(())
    }
    .await;
    if let Err(error) = setup {
        if let Some(staged) = &staged_archive {
            let _ = state.files.remove_file_if_exists(staged);
        }
        let _ = state.db.delete_instance(&instance.id);
        let _ = state.files.remove_instance_path(&instance_dir);
        task.fail(&error);
        return Err(error);
    }

    Ok(PreparedImport {
        instance,
        instance_dir,
        staged_archive,
        index,
        links,
        skipped,
        pending_cf,
        task,
    })
}

pub async fn finish_import(app: &AppHandle, state: &AppState, prepared: PreparedImport) {
    let PreparedImport {
        instance,
        instance_dir,
        staged_archive,
        index,
        links,
        skipped,
        pending_cf,
        task,
    } = prepared;

    let mut links = links;
    let mut skipped = skipped;
    // 核心安装与内容下载并行；内容失败或取消时中止核心安装
    let (abort, registration) = AbortHandle::new_pair();
    let core_task = task.background();
    let core = Abortable::new(
        modpack::install_pack_core(app, state, &instance, &core_task),
        registration,
    );
    let content_abort = abort.clone();
    let content = async {
        let result = match &pending_cf {
            Some(manifest) => {
                let resolved = resolve_curseforge(state, manifest).await?;
                links = resolved.links;
                skipped = resolved.skipped;
                skipped.extend(
                    resolved
                        .manual_downloads
                        .iter()
                        .map(|download| download.file_name.clone()),
                );
                modpack::install_pack_files(
                    state,
                    None,
                    &instance,
                    &instance_dir,
                    staged_archive.as_deref(),
                    &resolved.index,
                    String::new(),
                    &task,
                )
                .await
            }
            None => {
                modpack::install_pack_files(
                    state,
                    None,
                    &instance,
                    &instance_dir,
                    staged_archive.as_deref(),
                    &index,
                    String::new(),
                    &task,
                )
                .await
            }
        };
        if result.is_err() {
            content_abort.abort();
        }
        result
    };
    let (core_result, content_result) = tokio::join!(core, content);
    let outcome = match content_result {
        Ok(mut artifacts) => match core_result {
            Ok(Ok(launch_id)) => {
                artifacts.launch_id = launch_id;
                Ok(artifacts)
            }
            Ok(Err(error)) => Err(error),
            Err(Aborted) => Err(Error::Cancelled),
        },
        Err(error) => Err(error),
    };

    let artifacts = match outcome {
        Ok(artifacts) => artifacts,
        Err(error) => {
            let _ = state.db.delete_instance_content_files(&instance.id);
            match &error {
                Error::Cancelled => {
                    if let Some(staged) = &staged_archive {
                        let _ = state.files.remove_file_if_exists(staged);
                    }
                    let _ = state.db.delete_instance(&instance.id);
                    let _ = state.files.remove_instance_path(&instance_dir);
                    task.cancelled();
                }
                other => {
                    tracing::warn!(
                        instance = %instance.id,
                        %other,
                        "pack install failed, kept the instance and downloaded files for retry"
                    );
                    task.fail(other);
                }
            }
            return;
        }
    };
    if let Some(staged) = &staged_archive {
        let _ = state.files.remove_file_if_exists(staged);
    }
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
        task.fail(&error);
        return;
    }

    let persist = (|| {
        state
            .db
            .set_launch_version(&instance.id, &artifacts.launch_id)?;
        for (kind, path, file) in &links {
            if artifacts.preserved.contains(path) || artifacts.failed_paths.contains(path) {
                continue;
            }
            state.db.record_content_file(&instance.id, kind, file)?;
        }
        Result::<()>::Ok(())
    })();
    if let Err(error) = persist {
        let _ = state.db.delete_instance_content_files(&instance.id);
        tracing::warn!(instance = %instance.id, %error, "pack install metadata failed, kept for retry");
        task.fail(&error);
        return;
    }
    let linkable: Vec<(String, String)> = artifacts
        .linkable
        .iter()
        .filter(|(path, _)| !artifacts.failed_paths.contains(path))
        .cloned()
        .collect();
    modpack::link_modrinth_pack_files(state, crate::search::resolve::Target(&instance.id), &linkable)
        .await;
    skipped.extend(artifacts.failed_paths.iter().cloned());
    if !skipped.is_empty() {
        tracing::warn!(count = skipped.len(), "pack files without a download url");
    }

    if crate::meta::media::instance_logo(&state.files, &instance.id).is_none() {
        assign_pack_icon(state, &instance, &instance_dir).await;
        state.media_cache.lock().unwrap().remove(&instance.id);
        let _ = app.emit("instance:cover", &instance.id);
    }

    task.succeed();
}

/// 整合包自带图标优先，找不到再查远程
async fn assign_pack_icon(
    state: &AppState,
    instance: &crate::config::Instance,
    instance_dir: &std::path::Path,
) {
    let local = ["icon.png", "PCL/Logo.png"]
        .iter()
        .map(|name| instance_dir.join(name))
        .find(|path| state.files.is_file(path).unwrap_or(false));
    if let Some(icon) = local {
        match crate::meta::media::set_instance_logo(
            &state.files,
            &instance.id,
            &icon.to_string_lossy(),
        )
        .await
        {
            Ok(logo) => {
                tracing::info!(instance_id = %instance.id, logo = %logo, "local pack icon assigned");
                return;
            }
            Err(error) => tracing::warn!(%error, "could not use local pack icon"),
        }
    }
    assign_remote_logo(state, instance).await;
}

async fn assign_remote_logo(state: &AppState, instance: &crate::config::Instance) {
    let mut icon_url: Option<String> = None;
    if let Ok(entries) = state.db.all_content_files(&instance.id) {
        if let Some(project) = entries
            .iter()
            .filter_map(|(_, file)| file.project_id.clone())
            .next()
        {
            for name in ["modrinth", "curseforge"] {
                if let Ok(provider) = crate::search::Provider::parse(name) {
                    if let Ok(list) =
                        crate::search::resolve_projects(state, provider, &[project.clone()]).await
                    {
                        if let Some(summary) = list.first() {
                            if let Some(url) = summary.icon_url.clone() {
                                icon_url = Some(url);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    let logo = if let Some(url) = icon_url {
        crate::meta::media::fetch_instance_logo(&state.network, &state.files, &instance.id, &url)
            .await
    } else {
        crate::meta::media::auto_logo(
            &state.network,
            &state.files,
            &instance.id,
            &instance.version_id,
        )
        .await
    };
    if let Some(logo) = logo {
        tracing::info!(instance_id = %instance.id, logo = %logo, "pack icon assigned");
    }
}

#[cfg(test)]
mod tests {
    use crate::{modpack::MrIndex, packs::PackPreviewFormat};

    use super::{directory_for, preview, split_loader, Archive, CfManifest, Parsed};

    #[test]
    fn archive_previews_keep_their_provider_formats() {
        let mrpack = Archive {
            parsed: Parsed::Mrpack(
                serde_json::from_str::<MrIndex>(
                    r#"{"name":"Modrinth pack","dependencies":{"minecraft":"1.21.1"}}"#,
                )
                .unwrap(),
            ),
            base: String::new(),
            override_files: 0,
            override_bytes: 0,
        };
        let curseforge = Archive {
            parsed: Parsed::Curseforge(
                serde_json::from_str::<CfManifest>(
                    r#"{
                        "name":"CurseForge pack",
                        "minecraft":{"version":"1.21.1","modLoaders":[]},
                        "files":[]
                    }"#,
                )
                .unwrap(),
            ),
            base: String::new(),
            override_files: 0,
            override_bytes: 0,
        };

        assert_eq!(preview(&mrpack, true).format, PackPreviewFormat::Mrpack);
        assert_eq!(
            preview(&curseforge, true).format,
            PackPreviewFormat::Curseforge
        );
    }

    #[test]
    fn parses_curseforge_loader_ids() {
        assert_eq!(
            split_loader("forge-14.23.5.2847"),
            Some(("forge".to_string(), "14.23.5.2847".to_string()))
        );
        assert_eq!(
            split_loader("neoforge-21.0.14"),
            Some(("neoforge".to_string(), "21.0.14".to_string()))
        );
        assert_eq!(split_loader("liteloader-1.2"), None);
        assert_eq!(split_loader("forge"), None);
    }

    #[test]
    fn routes_files_by_class() {
        assert_eq!(directory_for(Some(12), "pack.zip"), "resourcepacks");
        assert_eq!(directory_for(Some(6552), "shader.zip"), "shaderpacks");
        assert_eq!(directory_for(Some(6945), "datapack.zip"), "datapacks");
        assert_eq!(directory_for(Some(17), "world.zip"), "saves");
        assert_eq!(directory_for(Some(6), "mod.jar"), "mods");
        assert_eq!(directory_for(None, "sodium.jar"), "mods");
        // 无 classId 时按后缀猜测仍是旧行为
        assert_eq!(directory_for(None, "shader.zip"), "resourcepacks");
    }
}
