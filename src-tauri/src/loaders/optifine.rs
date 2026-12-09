use std::io::Read;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use crate::{
    download::{self, DownloadSpec},
    error::{Error, Result},
    network::NetworkManager,
    state::AppState,
};

const BASE: &str = "https://bmclapi2.bangbang93.com/optifine";
pub const PREFIX: &str = "OptiFine_";
const TWEAK: &str = "optifine.OptiFineTweaker";
const WRAPPER_MAIN: &str = "net.minecraft.launchwrapper.Launch";
const FALLBACK_WRAPPER: &str = "net.minecraft:launchwrapper:1.12";
const TWEAK_ENTRY: &str = "optifine/OptiFineTweaker.class";
const WRAPPER_ENTRY: &str = "net/minecraft/launchwrapper/Launch.class";

#[derive(serde::Deserialize)]
struct Entry {
    mcversion: String,
    #[serde(rename = "type")]
    kind: String,
    patch: String,
}

impl Entry {
    fn id(&self) -> String {
        format!("{}_{}", self.kind, self.patch)
    }
    fn url(&self) -> String {
        format!("{BASE}/{}/{}/{}", self.mcversion, self.kind, self.patch)
    }
}

async fn entries(client: &NetworkManager, game: &str) -> Result<Vec<Entry>> {
    let url = format!("{BASE}/{game}");
    let response = client.send(client.get(&url)).await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let response = response.error_for_status()?;
    let bytes = response.bytes().await?;
    let parsed: Vec<Entry> = serde_json::from_slice(&bytes)
        .map_err(|e| Error::other(format!("invalid OptiFine metadata: {e}")))?;
    Ok(parsed
        .into_iter()
        .filter(|entry| entry.mcversion == game)
        .collect())
}

/// 列出游戏的 OptiFine 版本。
pub async fn list_versions(client: &NetworkManager, game: &str) -> Result<Vec<String>> {
    Ok(entries(client, game)
        .await?
        .into_iter()
        .map(|entry| format!("{PREFIX}{}", entry.id()))
        .collect())
}

/// 归一化整合包里的版本字符串。
pub fn normalize_id(game: &str, requested: &str) -> String {
    let mut value = requested.trim();
    if let Some(stripped) = value.strip_prefix(PREFIX) {
        value = stripped;
    }
    if let Some(rest) = value
        .strip_prefix(game)
        .and_then(|rest| rest.strip_prefix('_'))
    {
        value = rest;
    }
    value.to_string()
}

fn library_name(game: &str, of_id: &str) -> String {
    format!("optifine:OptiFine:{game}_{of_id}")
}

struct InstallerInfo {
    wrapper_library: String,
    wrapper_entry: Option<String>,
    needs_patching: bool,
}

fn inspect_installer(path: &Path) -> Result<InstallerInfo> {
    let file = std::fs::File::open(path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| Error::other(format!("OptiFine installer is invalid: {e}")))?;

    let mut wrapper_version = None;
    if let Ok(mut entry) = archive.by_name("launchwrapper-of.txt") {
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        let version = text.trim().to_string();
        if !version.is_empty() {
            wrapper_version = Some(version);
        }
    }
    if wrapper_version.is_none() {
        wrapper_version = archive
            .file_names()
            .filter_map(|name| name.ok())
            .find_map(|name| {
                name.strip_prefix("launchwrapper-of-")
                    .and_then(|rest| rest.strip_suffix(".jar"))
                    .map(str::to_string)
            });
    }
    let needs_patching = archive.by_name("optifine/Patcher.class").is_ok();

    let (wrapper_library, wrapper_entry) = match wrapper_version {
        Some(version) => (
            format!("optifine:launchwrapper-of:{version}"),
            Some(format!("launchwrapper-of-{version}.jar")),
        ),
        None => (FALLBACK_WRAPPER.to_string(), None),
    };
    Ok(InstallerInfo {
        wrapper_library,
        wrapper_entry,
        needs_patching,
    })
}

async fn ensure_installer(state: &AppState, game: &str, of_id: &str) -> Result<PathBuf> {
    let path = state
        .paths
        .cache()
        .join("optifine")
        .join(game)
        .join(format!("{PREFIX}{of_id}.jar"));
    if path.exists() {
        return Ok(path);
    }
    let found = entries(&state.network, game)
        .await?
        .into_iter()
        .find(|entry| entry.id() == of_id)
        .ok_or_else(|| Error::other(format!("OptiFine {of_id} 不适用于 {game}")))?;
    state.files.ensure_dir(path.parent().unwrap())?;
    download::download_one(
        &state.network,
        &state.files,
        &DownloadSpec {
            url: found.url(),
            dest: path.clone(),
            sha1: None,
            sha256: None,
            size: None,
        },
    )
    .await?;
    Ok(path)
}

/// 构造 OptiFine 的附加版本 json，继承原版。
pub async fn build_profile(state: &AppState, game: &str, version: &str) -> Result<String> {
    let of_id = normalize_id(game, version);
    let installer = ensure_installer(state, game, &of_id).await?;
    let info = tokio::task::spawn_blocking({
        let installer = installer.clone();
        move || inspect_installer(&installer)
    })
    .await
    .map_err(|e| Error::other(format!("inspect task failed: {e}")))??;

    let id = format!("{game}-{PREFIX}{of_id}");
    let profile = serde_json::json!({
        "id": id,
        "inheritsFrom": game,
        "mainClass": WRAPPER_MAIN,
        "type": "release",
        "libraries": [
            { "name": library_name(game, &of_id), "downloadable": false },
            { "name": info.wrapper_library, "downloadable": info.wrapper_entry.is_none() }
        ],
        "arguments": { "game": ["--tweakClass", TWEAK] }
    });
    state
        .files
        .write_atomic_async(
            state.paths.version_json(&id),
            serde_json::to_vec_pretty(&profile)?,
        )
        .await?;
    tracing::info!(version_id = %id, "optifine profile written");
    Ok(id)
}

fn extract_entry(installer: &Path, entry_name: &str, target: &Path) -> Result<()> {
    let file = std::fs::File::open(installer)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| Error::other(format!("OptiFine installer is invalid: {e}")))?;
    let mut entry = archive
        .by_name(entry_name)
        .map_err(|_| Error::other(format!("OptiFine installer missing {entry_name}")))?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut output = std::fs::File::create(target)?;
    std::io::copy(&mut entry, &mut output)?;
    Ok(())
}

fn valid_jar(path: &Path, required: &str) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return false;
    };
    let found = archive.by_name(required).is_ok();
    found
}

/// 在原版客户端下载完成后物化 OptiFine 库（需要 patcher 时执行 patch）。
pub async fn install_libraries(state: &AppState, game: &str, version: &str) -> Result<()> {
    let of_id = normalize_id(game, version);
    let installer = ensure_installer(state, game, &of_id).await?;
    let info = tokio::task::spawn_blocking({
        let installer = installer.clone();
        move || inspect_installer(&installer)
    })
    .await
    .map_err(|e| Error::other(format!("inspect task failed: {e}")))??;

    if let Some(entry) = info.wrapper_entry {
        let path = library_path(state, &info.wrapper_library)?;
        if !valid_jar(&path, WRAPPER_ENTRY) {
            extract_entry(&installer, &entry, &path)?;
        }
    }

    let target = library_path(state, &library_name(game, &of_id))?;
    if valid_jar(&target, TWEAK_ENTRY) {
        return Ok(());
    }
    let client = state.paths.version_jar(game);
    if info.needs_patching {
        let java = match crate::java::find_for_major(&state.files, 8, None).await {
            Some(java) => java,
            None => crate::java::find_for_major(&state.files, 21, None)
                .await
                .ok_or_else(|| Error::other("未找到可运行 OptiFine patcher 的 Java"))?,
        };
        let mut command = tokio::process::Command::new(&java.path);
        crate::process::hide_window(&mut command);
        let output = command
            .arg("-cp")
            .arg(&installer)
            .arg("optifine.Patcher")
            .arg(&client)
            .arg(&installer)
            .arg(&target)
            .output()
            .await?;
        if !output.status.success() {
            return Err(Error::other(format!(
                "OptiFine patcher 失败：{}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
    } else {
        state
            .files
            .write_atomic(&target, &std::fs::read(&installer)?)?;
    }
    if !valid_jar(&target, TWEAK_ENTRY) {
        return Err(Error::other("OptiFine patcher 未生成有效的库文件"));
    }
    Ok(())
}

fn library_path(state: &AppState, name: &str) -> Result<PathBuf> {
    let path = crate::meta::version::maven_path(name)
        .ok_or_else(|| Error::other(format!("invalid library name: {name}")))?;
    let full = state.paths.libraries().join(&path);
    if let Some(parent) = full.parent() {
        state.files.ensure_dir(parent)?;
    }
    Ok(full)
}

/// 把 OptiFine 作为 Forge/NeoForge 的 mod 安装到 mods 目录。
pub async fn install_as_mod(
    state: &AppState,
    game: &str,
    version: &str,
    mods_dir: &Path,
) -> Result<()> {
    let of_id = normalize_id(game, version);
    let installer = ensure_installer(state, game, &of_id).await?;
    let info = tokio::task::spawn_blocking({
        let installer = installer.clone();
        move || inspect_installer(&installer)
    })
    .await
    .map_err(|e| Error::other(format!("inspect task failed: {e}")))??;

    let target = mods_dir.join(format!("{PREFIX}{game}_{of_id}.jar"));
    if valid_jar(&target, TWEAK_ENTRY) {
        return Ok(());
    }
    state.files.ensure_dir(mods_dir)?;
    let client = state.paths.version_jar(game);
    if info.needs_patching {
        let java = match crate::java::find_for_major(&state.files, 8, None).await {
            Some(java) => java,
            None => crate::java::find_for_major(&state.files, 21, None)
                .await
                .ok_or_else(|| Error::other("未找到可运行 OptiFine patcher 的 Java"))?,
        };
        let mut command = tokio::process::Command::new(&java.path);
        crate::process::hide_window(&mut command);
        let output = command
            .arg("-cp")
            .arg(&installer)
            .arg("optifine.Patcher")
            .arg(&client)
            .arg(&installer)
            .arg(&target)
            .output()
            .await?;
        if !output.status.success() {
            return Err(Error::other(format!(
                "OptiFine patcher 失败：{}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
    } else {
        state
            .files
            .write_atomic(&target, &std::fs::read(&installer)?)?;
    }
    if !valid_jar(&target, TWEAK_ENTRY) {
        return Err(Error::other("OptiFine patcher 未生成有效的 mod 文件"));
    }
    Ok(())
}
