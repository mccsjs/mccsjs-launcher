use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use serde_json::Value;
use tauri::State;

use crate::{error::Result, state::AppState};

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScanReport {
    pub registered: Vec<String>,
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
}

#[derive(Default)]
struct Identity {
    version: String,
    loader: Option<String>,
    loader_version: Option<String>,
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub fn scan_local_versions(state: State<'_, AppState>) -> Result<ScanReport> {
    scan(&state)
}

pub fn scan(state: &AppState) -> Result<ScanReport> {
    let mut report = ScanReport {
        registered: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
    };
    let entries = match std::fs::read_dir(state.paths.minecraft_versions()) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(report),
        Err(error) => return Err(error.into()),
    };
    let instances = state.db.list_instances(&state.files)?;
    let known: HashSet<PathBuf> = instances
        .iter()
        .flat_map(|instance| {
            [
                instance.dir.as_str(),
                instance.dir_override.as_deref().unwrap_or(""),
            ]
        })
        .filter_map(|path| canonical(Path::new(path)))
        .collect();
    let referenced: HashSet<&str> = instances
        .iter()
        .flat_map(|instance| {
            [
                Some(instance.version_id.as_str()),
                instance.launch_version_id.as_deref(),
            ]
        })
        .flatten()
        .collect();
    let entries: Vec<_> = entries.flatten().collect();
    remove_stale_empty_dirs(&entries, &known);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.path().is_dir() {
            continue;
        }
        let dir = canonical(&entry.path()).unwrap_or_else(|| entry.path());
        if known.contains(&dir)
            || referenced.contains(name.as_str())
            || !dir.join(format!("{name}.json")).is_file()
        {
            continue;
        }
        match import_folder(&state, &dir, &name) {
            Ok(true) => report.registered.push(name),
            Ok(false) => report.skipped.push(name),
            Err(error) => {
                tracing::warn!(dir = %dir.display(), %error, "could not register local version");
                report.failed.push(name);
            }
        }
    }
    Ok(report)
}

fn canonical(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    Some(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// 清理安装失败或中断后留下的空实例目录
fn remove_stale_empty_dirs(entries: &[std::fs::DirEntry], known: &HashSet<PathBuf>) {
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.path().is_dir() {
            continue;
        }
        let dir = canonical(&entry.path()).unwrap_or_else(|| entry.path());
        if known.contains(&dir) || contains_any_file(&dir) {
            continue;
        }
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => tracing::info!(dir = %dir.display(), "removed stale empty instance folder"),
            Err(error) => {
                tracing::warn!(dir = %dir.display(), %error, "could not remove stale empty instance folder")
            }
        }
    }
}

fn contains_any_file(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return true;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            return true;
        };
        if metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
            return true;
        }
        if metadata.is_file() || (metadata.is_dir() && contains_any_file(&path)) {
            return true;
        }
    }
    false
}

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

const GAME_DIR_MARKERS: [&str; 4] = ["mods", "saves", "config", "options.txt"];

fn looks_like_game_dir(dir: &Path) -> bool {
    GAME_DIR_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

fn import_folder(state: &AppState, dir: &Path, name: &str) -> Result<bool> {
    let text = std::fs::read_to_string(dir.join(format!("{name}.json")))?;
    let json: Value = serde_json::from_str(&text)?;
    if json.get("patches").is_some() && json.get("time").is_none() {
        return Ok(false);
    }
    if !looks_like_game_dir(dir) {
        return Ok(false);
    }
    let identity = resolve_identity(state, &json, 0);
    if identity.version.is_empty() {
        return Ok(false);
    }
    let instance = crate::config::Instance {
        id: format!("local:{}", uuid::Uuid::new_v4()),
        name: name.to_string(),
        version_id: identity.version,
        created_at: chrono::Utc::now(),
        min_memory_mb: None,
        max_memory_mb: None,
        java_path: None,
        last_played_at: None,
        playtime_secs: 0,
        dir: dir.display().to_string(),
        dir_override: Some(dir.display().to_string()),
        logo: None,
        loader: identity.loader,
        loader_version: identity.loader_version,
        launch_version_id: Some(name.to_string()),
        pack_provider: None,
        pack_project_id: None,
        pack_version_id: None,
        jvm_args: None,
        jvm_args_mode: None,
        env_vars: None,
        env_vars_mode: None,
        import_source: Some("local".to_string()),
        import_source_id: None,
        banner_id: None,
        notes: None,
        wrapper_command: None,
        pre_launch_command: None,
        post_exit_command: None,
        adjunct_loaders: None,
        auto_cover: true,
        cover_screenshot: None,
    };
    state.db.insert_instance(&instance)?;
    let json_path = dir.join(format!("{name}.json"));
    let _ = state.db.set_instance_link(
        &instance.id,
        &crate::db::InstanceLink {
            root: state.paths.minecraft_dir().display().to_string(),
            version_id: name.to_string(),
            version_json: json_path.display().to_string(),
        },
    );
    Ok(true)
}

fn resolve_identity(state: &AppState, json: &Value, depth: usize) -> Identity {
    let mut identity = Identity::default();
    collect_identity(&mut identity, json);
    let Some(parent) = json.get("inheritsFrom").and_then(Value::as_str) else {
        if identity.version.is_empty() {
            identity.version = json
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
        }
        return identity;
    };
    if depth < 5 {
        if let Ok(text) = std::fs::read_to_string(state.paths.version_json(parent)) {
            if let Ok(parent_json) = serde_json::from_str::<Value>(&text) {
                let inherited = resolve_identity(state, &parent_json, depth + 1);
                if identity.version.is_empty() {
                    identity.version = inherited.version;
                }
                if identity.loader.is_none() {
                    identity.loader = inherited.loader;
                    identity.loader_version = inherited.loader_version;
                }
                return identity;
            }
        }
    }
    if identity.version.is_empty() {
        identity.version = parent.to_string();
    }
    identity
}

fn collect_identity(identity: &mut Identity, json: &Value) {
    if identity.version.is_empty() {
        if let Some(value) = json.get("minecraftVersion").and_then(Value::as_str) {
            if !value.trim().is_empty() {
                identity.version = value.trim().to_string();
            }
        }
    }
    if let Some(main) = json.get("mainClass").and_then(Value::as_str) {
        if main.contains("fabricmc") {
            identity.loader = Some("fabric".into());
        } else if main.contains("quiltmc") {
            identity.loader = Some("quilt".into());
        } else if main.contains("modlauncher") {
            identity.loader = Some("forge".into());
        }
    }
    if let Some(args) = json.pointer("/arguments/game").and_then(Value::as_array) {
        let mut iter = args.iter().filter_map(Value::as_str);
        while let Some(arg) = iter.next() {
            match arg {
                "--fml.mcVersion" => {
                    if let Some(version) = iter.next() {
                        identity.version = version.to_string();
                    }
                }
                "--fml.forgeVersion" => {
                    identity.loader = Some("forge".into());
                    identity.loader_version = iter.next().map(str::to_string);
                }
                "--fml.neoForgeVersion" => {
                    identity.loader = Some("neoforge".into());
                    identity.loader_version = iter.next().map(str::to_string);
                }
                _ => {}
            }
        }
    }
    let Some(libraries) = json.get("libraries").and_then(Value::as_array) else {
        return;
    };
    for library in libraries {
        let Some(name) = library.get("name").and_then(Value::as_str) else {
            continue;
        };
        let mut parts = name.splitn(3, ':');
        let (Some(group), Some(artifact), Some(version)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        match (group, artifact) {
            ("net.fabricmc", "intermediary")
            | ("net.legacyfabric", "intermediary")
            | ("net.minecraft", "client") if identity.version.is_empty() => {
                identity.version = version.to_string();
            }
            ("net.fabricmc", "fabric-loader") => {
                identity.loader = Some("fabric".into());
                identity.loader_version = Some(version.to_string());
            }
            ("org.quiltmc", "quilt-loader") => {
                identity.loader = Some("quilt".into());
                identity.loader_version = Some(version.to_string());
            }
            ("net.minecraftforge", "forge") | ("minecraftforge", "forge") => {
                identity.loader = Some("forge".into());
                if identity.loader_version.is_none() {
                    let tail = version.rsplit_once('-').map_or(version, |(_, tail)| tail);
                    identity.loader_version = Some(tail.to_string());
                }
                if identity.version.is_empty() {
                    identity.version = version
                        .split_once('-')
                        .map_or(version, |(head, _)| head)
                        .to_string();
                }
            }
            ("net.neoforged", "neoforge") => {
                identity.loader = Some("neoforge".into());
                identity.loader_version = Some(version.to_string());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::contains_any_file;

    #[test]
    fn detects_files_nested_in_instance_dirs() {
        let root = std::env::temp_dir().join(format!("mccsjs-compat-{}", uuid::Uuid::new_v4()));
        let nested = root.join("a").join("b");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(!contains_any_file(&root));
        std::fs::write(nested.join("x.txt"), b"x").unwrap();
        assert!(contains_any_file(&root));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn unreadable_dir_counts_as_content() {
        let missing = std::env::temp_dir().join(format!("mccsjs-missing-{}", uuid::Uuid::new_v4()));
        assert!(contains_any_file(&missing));
    }
}
