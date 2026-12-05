//! 加载器安装

use crate::install::download::DownloadTask;
use crate::install::manifest::VersionDetails;
use crate::install::ProgressMap;
use crate::model::DownloadSources;
use serde::Deserialize;
use std::path::Path;

#[derive(Clone, Deserialize)]
struct LoaderEntry {
    loader: LoaderInfo,
}

#[derive(Clone, Deserialize)]
struct LoaderInfo {
    version: String,
    #[serde(default)]
    stable: bool,
    #[serde(default)]
    maven: String,
}

#[derive(Clone, Deserialize)]
struct Library {
    name: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    md5: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Profile {
    id: String,
    #[serde(default)]
    inherits_from: Option<String>,
    #[serde(default)]
    main_class: Option<String>,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    arguments: Option<serde_json::Value>,
}

fn maven_path(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let file = if parts.len() >= 4 {
        format!("{artifact}-{version}-{}.jar", parts[3])
    } else {
        format!("{artifact}-{version}.jar")
    };
    Some(format!("{group}/{artifact}/{version}/{file}"))
}

async fn fetch_json(url: &str) -> Result<serde_json::Value, String> {
    let response = crate::download_source::get(
        crate::download_source::candidates(url, "auto", "loader"),
        &[],
        &[],
    )
    .await?;
    response
        .json()
        .await
        .map_err(|e| format!("加载器元数据无法解析：{e}"))
}

fn pick_version(entries: &[LoaderEntry], requested: Option<&str>) -> Result<String, String> {
    if let Some(value) = requested.filter(|value| !value.is_empty()) {
        if entries.iter().any(|entry| entry.loader.version == value) {
            return Ok(value.to_string());
        }
        return Err(format!("找不到加载器版本 {value}"));
    }
    entries
        .iter()
        .find(|entry| entry.loader.stable)
        .or_else(|| entries.first())
        .map(|entry| entry.loader.version.clone())
        .ok_or_else(|| "这个游戏版本没有可用的加载器".to_string())
}

fn library_url(library: &Library) -> Option<String> {
    let base = library.url.as_deref().unwrap_or("https://libraries.minecraft.net/");
    let relative = maven_path(&library.name)?;
    Some(format!("{}{}", base.trim_end_matches('/'), format!("/{relative}")))
}

async fn save_libraries(
    profile: &Profile,
    libraries_root: &Path,
    sources: &DownloadSources,
) -> Result<(), String> {
    let mut tasks = Vec::new();
    for library in &profile.libraries {
        let relative = maven_path(&library.name);
        let Some(relative) = relative else { continue };
        let Some(url) = library_url(library) else { continue };
        let hash = library
            .sha1
            .clone()
            .or_else(|| library.md5.clone())
            .filter(|value| value.len() == 40);
        tasks.push(DownloadTask {
            urls: crate::download_source::file(&url, sources),
            path: libraries_root.join(relative),
            sha1: hash,
            size: library.size,
        });
    }
    crate::install::download::download_many(tasks, 4, || {}).await
}

fn merge_profile(base: &VersionDetails, profile: &Profile) -> Result<VersionDetails, String> {
    let mut merged = base.clone();
    let mut libraries = base.libraries.clone();
    for item in &profile.libraries {
        if !libraries
            .iter()
            .any(|existing| existing.name == item.name)
        {
            libraries.push(crate::install::manifest::Library {
                name: item.name.clone(),
                downloads: None,
                rules: None,
                natives: None,
                url: item.url.clone(),
                extract: None,
            });
        }
    }
    merged.libraries = libraries;
    if let Some(main) = &profile.main_class {
        merged.main_class = Some(main.clone());
    }
    merged.id = profile.id.clone();
    Ok(merged)
}

/// 安装加载器
pub async fn install(
    loader: &str,
    requested: Option<&str>,
    game_version: &str,
    game_directory: &Path,
    sources: &DownloadSources,
    progress: &ProgressMap,
    instance_id: &str,
) -> Result<String, String> {
    let (meta, template) = match loader {
        "Fabric" => (
            format!("https://meta.fabricmc.net/v2/versions/loader/{game_version}"),
            "https://meta.fabricmc.net/v2/versions/loader/{game_version}/{version}/profile/json",
        ),
        "Quilt" => (
            format!("https://meta.quiltmc.org/v3/versions/loader/{game_version}"),
            "https://meta.quiltmc.org/v3/versions/loader/{game_version}/{version}/profile/json",
        ),
        "Forge" | "NeoForge" => {
            return Err(format!("{loader} 安装还没接入 请暂时选择原版 Fabric 或 Quilt"))
        }
        _ => return Err("不支持的加载器".to_string()),
    };

    let manifest = fetch_json(&meta).await?;
    let entries: Vec<LoaderEntry> = serde_json::from_value(manifest)
        .map_err(|e| format!("加载器清单无法解析：{e}"))?;
    let version = pick_version(&entries, requested)?;

    if let Ok(mut map) = progress.lock() {
        if let Some(value) = map.get_mut(instance_id) {
            value.message = format!("正在准备 {loader} {version}");
        }
    }

    let profile_url = template.replace("{version}", &version);
    let value = fetch_json(&profile_url).await?;
    let profile: Profile = serde_json::from_value(value)
        .map_err(|e| format!("加载器配置无法解析：{e}"))?;

    let libraries_root = game_directory.join("libraries");
    std::fs::create_dir_all(&libraries_root)
        .map_err(|e| format!("无法创建加载器库目录：{e}"))?;
    save_libraries(&profile, &libraries_root, sources).await?;

    let version_root = game_directory.join("versions").join(&profile.id);
    std::fs::create_dir_all(&version_root)
        .map_err(|e| format!("无法创建加载器版本目录：{e}"))?;

    let base_path = game_directory
        .join("versions")
        .join(game_version)
        .join(format!("{game_version}.json"));
    let base_bytes = std::fs::read(&base_path)
        .map_err(|e| format!("找不到原版版本信息：{e}"))?;
    let base: VersionDetails = serde_json::from_slice(&base_bytes)
        .map_err(|e| format!("原版版本信息无法解析：{e}"))?;
    let merged = merge_profile(&base, &profile)?;
    let bytes = serde_json::to_vec_pretty(&merged)
        .map_err(|e| format!("加载器版本信息无法保存：{e}"))?;
    std::fs::write(version_root.join(format!("{}.json", profile.id)), bytes)
        .map_err(|e| format!("无法保存加载器版本信息：{e}"))?;

    Ok(profile.id)
}
