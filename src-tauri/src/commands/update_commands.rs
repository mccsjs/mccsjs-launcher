use std::path::PathBuf;

use tauri::{AppHandle, State};

use crate::{
    error::Result,
    state::AppState,
    update::{self, UpdateInfo},
};

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn check_app_update(
    state: State<'_, AppState>,
    channel: String,
) -> Result<Option<UpdateInfo>> {
    let current = crate::build_info::display_version();
    update::check_update(&state.network, &channel, &current).await
}

#[tauri::command]
#[tracing::instrument(skip(app, state, info), err)]
pub async fn download_app_update(
    app: AppHandle,
    state: State<'_, AppState>,
    info: UpdateInfo,
) -> Result<PathBuf> {
    update::download_update(
        &state.network,
        &app,
        &info.download_url,
        info.sha256.as_deref(),
        info.size,
    )
    .await
}

#[tauri::command]
#[tracing::instrument(skip(path), err)]
pub fn install_app_update(path: String) -> Result<()> {
    update::install_update(std::path::Path::new(&path))
}
