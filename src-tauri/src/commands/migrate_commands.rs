use std::path::PathBuf;

use tauri::{AppHandle, Emitter, State};

use crate::{
    error::{Error, Result},
    migrate::{
        self, gamedir, ImportMode, LauncherKind, LauncherSource, MigrationOutcome, MigrationScan,
    },
    state::AppState,
    tasks::{TaskKind, TaskSpec},
};

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn detect_launchers(state: State<'_, AppState>) -> Result<Vec<LauncherSource>> {
    let files = state.files.clone();
    tokio::task::spawn_blocking(move || Ok(migrate::detect(&files)))
        .await
        .map_err(|error| Error::other(format!("launcher detection failed: {error}")))?
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn scan_launcher(
    state: State<'_, AppState>,
    kind: String,
    root: String,
) -> Result<MigrationScan> {
    let kind = LauncherKind::parse(&kind)?;
    let files = state.files.clone();
    let db = state.db.clone();
    let root = PathBuf::from(root);
    tokio::task::spawn_blocking(move || migrate::scan(&files, &db, kind, &root))
        .await
        .map_err(|error| Error::other(format!("launcher scan failed: {error}")))?
}

#[tauri::command]
#[tracing::instrument(err)]
pub async fn add_game_dir_source(kind: String, root: String) -> Result<LauncherSource> {
    let kind = LauncherKind::parse(&kind)?;
    if !kind.uses_game_dir() {
        return Err(Error::other("launcher does not use a game directory"));
    }
    let root = PathBuf::from(root);
    if !root.is_dir() {
        return Err(Error::other("folder does not exist"));
    }
    Ok(gamedir::source_for_path(kind, &root))
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn scan_game_dir(
    state: State<'_, AppState>,
    kind: String,
    root: String,
) -> Result<MigrationScan> {
    let kind = LauncherKind::parse(&kind)?;
    if !kind.uses_game_dir() {
        return Err(Error::other("launcher does not use a game directory"));
    }
    let files = state.files.clone();
    let db = state.db.clone();
    let root = PathBuf::from(root);
    tokio::task::spawn_blocking(move || migrate::scan(&files, &db, kind, &root))
        .await
        .map_err(|error| Error::other(format!("game dir scan failed: {error}")))?
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub async fn migrate_instances(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    root: String,
    ids: Vec<String>,
    mode: Option<String>,
) -> Result<MigrationOutcome> {
    let kind = LauncherKind::parse(&kind)?;
    let mode = match mode.as_deref() {
        Some(value) => ImportMode::parse(value)?,
        None => ImportMode::Copy,
    };
    if ids.is_empty() {
        return Err(Error::other("no instances were selected"));
    }

    let task = state.tasks.start(
        &app,
        TaskKind::InstanceImport,
        TaskSpec {
            title: if ids.len() == 1 {
                "正在导入实例".to_string()
            } else {
                format!("正在导入 {} 个实例", ids.len())
            },
            subtitle: Some(format!("来自 {}", kind.label())),
            ..Default::default()
        },
    )?;

    let files = state.files.clone();
    let db = state.db.clone();
    let root = PathBuf::from(root);

    let result = tokio::task::spawn_blocking(move || {
        let outcome = migrate::import(&files, &db, kind, &root, &ids, mode, &task);
        task.finish(&outcome);
        outcome
    })
    .await
    .map_err(|error| Error::other(format!("migration task failed: {error}")))?;

    result
}

#[derive(Debug, serde::Serialize)]
pub struct LinkRuntimeResult {
    pub source: Option<String>,
    pub linked: Vec<String>,
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn link_local_runtime(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<LinkRuntimeResult> {
    let instances = state.db.list_instances(&state.files)?;
    let mut source = None;
    for instance in instances {
        let Some(override_dir) = instance.dir_override else {
            continue;
        };
        let root = PathBuf::from(override_dir);
        for candidate in root.ancestors() {
            if state.paths.versions().starts_with(candidate) {
                continue;
            }
            if candidate.join("libraries").is_dir() && candidate.join("assets").is_dir() {
                source = Some(candidate.to_path_buf());
                break;
            }
        }
        if source.is_some() {
            break;
        }
    }
    let Some(source) = source else {
        return Ok(LinkRuntimeResult {
            source: None,
            linked: Vec::new(),
        });
    };

    let slots = [
        crate::paths::DataRoot::Versions,
        crate::paths::DataRoot::Libraries,
        crate::paths::DataRoot::Assets,
    ];
    let mut overrides = state.paths.overrides();
    let mut linked = Vec::new();
    for slot in slots {
        let target = source.join(slot.directory());
        if target.is_dir() {
            overrides.insert(slot, target);
            linked.push(slot.directory().to_string());
        }
    }
    if linked.is_empty() {
        return Ok(LinkRuntimeResult {
            source: Some(source.display().to_string()),
            linked,
        });
    }
    crate::paths::write_overrides(&state.paths.root, &overrides)?;
    state.paths.adopt(overrides);
    state.files.reopen()?;
    let _ = app.emit("data:relocated", crate::paths::DataRoot::Versions);
    Ok(LinkRuntimeResult {
        source: Some(source.display().to_string()),
        linked,
    })
}
