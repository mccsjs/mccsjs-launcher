use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::Deserialize;

use crate::download::{download_all, DownloadProgress, DownloadTask};
use crate::instances;
use crate::meta::VersionJson;
use crate::{install, java, meta, paths, AppError, AppResult};

const FABRIC_LOADERS: &str = "https://meta.fabricmc.net/v2/versions/loader";
const QUILT_LOADERS: &str = "https://meta.quiltmc.org/v3/versions/loader";
const FORGE_METADATA: &str =
    "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
const NEOFORGE_METADATA: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const NEOFORGE_LEGACY_METADATA: &str =
    "https://maven.neoforged.net/releases/net/neoforged/forge/maven-metadata.xml";
const BMCLAPI_MAVEN: &str = "https://bmclapi2.bangbang93.com/maven";

#[derive(Deserialize)]
struct LoaderEntry {
    version: String,
    #[serde(default)]
    stable: bool,
}

fn check_kind(kind: &str) -> AppResult<()> {
    match kind {
        "fabric" | "quilt" | "forge" | "neoforge" => Ok(()),
        _ => Err(AppError::new("loader", "未知加载器类型")),
    }
}

pub fn instance_id(kind: &str, game: &str, loader_version: &str) -> AppResult<String> {
    check_kind(kind)?;
    let id = match kind {
        "forge" => format!("{game}-forge-{loader_version}"),
        "neoforge" => {
            if game == "1.20.1" {
                format!("neoforge-{game}-{loader_version}")
            } else {
                format!("neoforge-{loader_version}")
            }
        }
        _ => format!("{kind}-loader-{loader_version}-{game}"),
    };
    instances::validate_version_id(&id)?;
    Ok(id)
}

fn parse_versions_xml(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + 9..];
        let Some(end) = after.find("</version>") else {
            break;
        };
        out.push(after[..end].to_string());
        rest = &after[end + 10..];
    }
    out
}

fn newest_first(versions: &mut [String]) {
    versions.sort_by(|a, b| {
        let parse = |value: &str| -> Vec<u64> {
            value
                .split(['.', '-'])
                .map(|part| part.parse().unwrap_or(0))
                .collect()
        };
        parse(b).cmp(&parse(a))
    });
}

fn neoforge_game_version(version: &str) -> Option<String> {
    if let Some(snapshot) = version.strip_prefix("0.") {
        let snapshot = snapshot.rsplit_once('.')?.0;
        return Some(format!("1.0.{snapshot}"));
    }
    let components: Vec<&str> = version.split('.').collect();
    let major: u32 = components.first()?.parse().ok()?;
    let minor: u32 = components.get(1)?.parse().ok()?;
    if major >= 26 {
        let patch: u32 = components.get(2)?.parse().ok()?;
        if patch == 0 {
            Some(format!("{major}.{minor}"))
        } else {
            Some(format!("{major}.{minor}.{patch}"))
        }
    } else if minor == 0 {
        Some(format!("1.{major}"))
    } else {
        Some(format!("1.{major}.{minor}"))
    }
}

pub async fn loader_versions(
    client: &reqwest::Client,
    kind: &str,
    game: &str,
) -> AppResult<Vec<String>> {
    check_kind(kind)?;
    match kind {
        "fabric" | "quilt" => {
            let url = if kind == "fabric" {
                FABRIC_LOADERS
            } else {
                QUILT_LOADERS
            };
            let text = crate::mirror::fetch_text(client, url).await?;
            let mut entries: Vec<LoaderEntry> =
                serde_json::from_str(&text).map_err(|e| AppError::new("loader", e.to_string()))?;
            entries.sort_by_key(|entry| std::cmp::Reverse(entry.stable));
            Ok(entries.into_iter().map(|entry| entry.version).collect())
        }
        "forge" => {
            let text = crate::mirror::fetch_text(client, FORGE_METADATA).await?;
            let prefix = format!("{game}-");
            let mut versions: Vec<String> = parse_versions_xml(&text)
                .into_iter()
                .filter(|version| version.starts_with(&prefix))
                .map(|version| version[prefix.len()..].to_string())
                .collect();
            newest_first(&mut versions);
            Ok(versions)
        }
        "neoforge" => {
            let mut versions: Vec<String> = if game == "1.20.1" {
                let text = crate::mirror::fetch_text(client, NEOFORGE_LEGACY_METADATA).await?;
                parse_versions_xml(&text)
                    .into_iter()
                    .filter_map(|full| {
                        full.split_once('-')
                            .map(|(g, v)| (g.to_string(), v.to_string()))
                    })
                    .filter(|(g, _)| g == game)
                    .map(|(_, v)| v)
                    .collect()
            } else {
                let text = crate::mirror::fetch_text(client, NEOFORGE_METADATA).await?;
                parse_versions_xml(&text)
                    .into_iter()
                    .filter(|version| neoforge_game_version(version).as_deref() == Some(game))
                    .collect()
            };
            newest_first(&mut versions);
            Ok(versions)
        }
        _ => unreachable!(),
    }
}

pub async fn install_loader<F>(
    client: &reqwest::Client,
    kind: &str,
    game: &str,
    loader_version: &str,
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<String>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    check_kind(kind)?;
    if kind == "forge" || kind == "neoforge" {
        return install_with_installer(
            client,
            kind,
            game,
            loader_version,
            concurrency,
            cancel,
            on_progress,
        )
        .await;
    }

    let instance = instance_id(kind, game, loader_version)?;
    let profile_url = if kind == "fabric" {
        format!("https://meta.fabricmc.net/v2/versions/loader/{game}/{loader_version}/profile/json")
    } else {
        format!("https://meta.quiltmc.org/v3/versions/loader/{game}/{loader_version}/profile/json")
    };
    let raw = crate::mirror::fetch_text(client, &profile_url).await?;
    let profile: VersionJson =
        serde_json::from_str(&raw).map_err(|e| AppError::new("loader", e.to_string()))?;
    if profile.inherits_from.as_deref() != Some(game) {
        return Err(AppError::new("loader", "加载器档案不匹配游戏版本"));
    }

    let dir = paths::game_dir().join("versions").join(&instance);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(format!("{instance}.json")), &raw)?;
    install::install_libraries(client, &profile.libraries, concurrency, cancel, on_progress)
        .await?;
    Ok(instance)
}

fn ensure_launcher_profiles(game_dir: &std::path::Path) -> AppResult<()> {
    let path = game_dir.join("launcher_profiles.json");
    if path.exists() {
        return Ok(());
    }
    std::fs::write(path, r#"{"profiles":{},"settings":{},"version":3}"#)?;
    Ok(())
}

fn version_dir_names(game_dir: &std::path::Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(game_dir.join("versions")) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                names.push(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    names
}

async fn install_with_installer<F>(
    client: &reqwest::Client,
    kind: &str,
    game: &str,
    loader_version: &str,
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<String>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    let game_dir = paths::game_dir();
    let loaded = meta::load_installed_version(game)
        .map_err(|_| AppError::new("loader", "请先安装对应的原版版本"))?;
    let required = loaded
        .json
        .java_version
        .as_ref()
        .and_then(|j| j.major_version)
        .unwrap_or(17);
    let component = loaded
        .json
        .java_version
        .as_ref()
        .and_then(|j| j.component.clone());
    let java_runtime = java::ensure_java(
        client,
        required,
        component.as_deref(),
        concurrency,
        cancel.clone(),
        on_progress,
    )
    .await?;

    let (installer_url, predicted) = match kind {
        "forge" => {
            let file = format!("forge-{game}-{loader_version}-installer.jar");
            (
                format!(
                    "https://maven.minecraftforge.net/net/minecraftforge/forge/{game}-{loader_version}/{file}"
                ),
                format!("{game}-forge-{loader_version}"),
            )
        }
        "neoforge" => {
            if game == "1.20.1" {
                let full = format!("{game}-{loader_version}");
                let file = format!("forge-{full}-installer.jar");
                (
                    format!(
                        "https://maven.neoforged.net/releases/net/neoforged/forge/{full}/{file}"
                    ),
                    format!("neoforge-{full}"),
                )
            } else {
                let file = format!("neoforge-{loader_version}-installer.jar");
                (
                    format!(
                        "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/{file}"
                    ),
                    format!("neoforge-{loader_version}"),
                )
            }
        }
        _ => return Err(AppError::new("loader", "未知加载器类型")),
    };

    let file_name = installer_url
        .rsplit('/')
        .next()
        .unwrap_or("installer.jar")
        .to_string();
    let installer_path = paths::data_dir()
        .join("caches")
        .join("installers")
        .join(&file_name);
    let task = DownloadTask {
        url: installer_url,
        dest: installer_path.clone(),
        sha1: None,
        size: None,
        label: file_name,
    };
    download_all(client, vec![task], 1, cancel, |_| {}).await?;

    std::fs::create_dir_all(&game_dir)?;
    ensure_launcher_profiles(&game_dir)?;
    let before = version_dir_names(&game_dir);

    let mut success = false;
    let mut last_failure = String::new();
    for with_mirror in [false, true] {
        let java_path = java_runtime.path.clone();
        let run_dir = game_dir.clone();
        let installer = installer_path.clone();
        let output = tokio::task::spawn_blocking(move || {
            let mut command = std::process::Command::new(java_path);
            command
                .arg("-jar")
                .arg(&installer)
                .arg("--installClient")
                .arg(&run_dir)
                .current_dir(&run_dir);
            if with_mirror {
                command.args(["--mirror", BMCLAPI_MAVEN]);
            }
            command.output()
        })
        .await
        .map_err(|e| AppError::new("loader", e.to_string()))?
        .map_err(|e| AppError::new("loader", format!("安装器启动失败: {e}")))?;
        if output.status.success() {
            success = true;
            break;
        }
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        last_failure = text
            .chars()
            .rev()
            .take(400)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
    }
    if !success {
        return Err(AppError::new(
            "loader",
            format!("安装器失败: {last_failure}"),
        ));
    }

    let predicted_json = game_dir
        .join("versions")
        .join(&predicted)
        .join(format!("{predicted}.json"));
    if predicted_json.is_file() {
        return Ok(predicted);
    }
    let after = version_dir_names(&game_dir);
    after
        .into_iter()
        .find(|name| !before.contains(name) && name.contains("forge"))
        .ok_or_else(|| AppError::new("loader", "安装器未生成版本目录"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_neoforge_versions_to_game() {
        assert_eq!(neoforge_game_version("21.1.268").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_game_version("21.0.167").as_deref(), Some("1.21"));
        assert_eq!(neoforge_game_version("26.3.0.119").as_deref(), Some("26.3"));
        assert_eq!(neoforge_game_version("26.3.1.5").as_deref(), Some("26.3.1"));
    }

    #[test]
    fn builds_legacy_neoforge_ids() {
        let id = instance_id("neoforge", "1.20.1", "47.1.106").unwrap();
        assert_eq!(id, "neoforge-1.20.1-47.1.106");
        let id = instance_id("neoforge", "1.21.1", "21.1.268").unwrap();
        assert_eq!(id, "neoforge-21.1.268");
    }
}
