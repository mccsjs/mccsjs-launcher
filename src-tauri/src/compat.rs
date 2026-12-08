use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use serde_json::Value;
use tauri::State;

use crate::{config::Instance, error::Result, state::AppState};

/// 同步通用版本清单
pub fn sync_manifest(state: &AppState, instance: &Instance, launch_id: &str) {
    if let Err(error) = write_manifest(state, instance, launch_id) {
        tracing::warn!(%error, "could not write compatible version manifest");
    }
}

fn write_manifest(state: &AppState, instance: &Instance, launch_id: &str) -> Result<()> {
    let dir = instance
        .dir_override
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(&instance.dir));
    let Some(name) = dir.file_name().and_then(|value| value.to_str()) else {
        return Ok(());
    };
    if name == launch_id || !dir.is_dir() {
        return Ok(());
    }
    let path = dir.join(format!("{name}.json"));
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            if value.get("inheritsFrom").and_then(|v| v.as_str()) == Some(launch_id) {
                return Ok(());
            }
        }
    }
    let now = chrono::Utc::now().to_rfc3339();
    let manifest = serde_json::json!({
        "id": name,
        "inheritsFrom": launch_id,
        "time": now,
        "releaseTime": now,
        "type": "release",
        "libraries": []
    });
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    state.files.write_atomic(&path, &bytes)
}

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
    let entries = match std::fs::read_dir(state.paths.versions()) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(report),
        Err(error) => return Err(error.into()),
    };
    let known: HashSet<PathBuf> = state
        .db
        .list_instances(&state.files)?
        .iter()
        .flat_map(|instance| {
            [
                instance.dir.as_str(),
                instance.dir_override.as_deref().unwrap_or(""),
            ]
        })
        .filter_map(|path| canonical(Path::new(path)))
        .collect();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.path().is_dir() {
            continue;
        }
        let dir = canonical(&entry.path()).unwrap_or_else(|| entry.path());
        if known.contains(&dir) || !dir.join(format!("{name}.json")).is_file() {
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

fn import_folder(state: &AppState, dir: &Path, name: &str) -> Result<bool> {
    let text = std::fs::read_to_string(dir.join(format!("{name}.json")))?;
    let json: Value = serde_json::from_str(&text)?;
    if json.get("patches").is_some() && json.get("time").is_none() {
        return Ok(false);
    }
    if !dir.join(format!("{name}.jar")).is_file() {
        return Ok(false);
    }
    let identity = resolve_identity(state, &json, 0);
    if identity.version.is_empty() {
        return Ok(false);
    }
    let instance = Instance {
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
    };
    state.db.insert_instance(&instance)?;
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
            ("net.minecraft", "client") if identity.version.is_empty() => {
                identity.version = version.to_string();
            }
            _ => {}
        }
    }
}
