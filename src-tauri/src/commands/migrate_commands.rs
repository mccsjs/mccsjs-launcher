use std::path::PathBuf;

use tauri::{AppHandle, State};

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
                "Importing instance".to_string()
            } else {
                format!("Importing {} instances", ids.len())
            },
            subtitle: Some(format!("From {}", kind.label())),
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
