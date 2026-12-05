use mcl_core::models::{InstanceInfo, PathsInfo};
use mcl_core::{instances, paths, AppError, AppResult};

fn open_path(path: &std::path::Path) -> AppResult<()> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| AppError::new("open", e.to_string()))
}

#[tauri::command]
#[specta::specta]
pub fn paths_info() -> PathsInfo {
    PathsInfo {
        game_dir: paths::game_dir().display().to_string(),
        data_dir: paths::data_dir().display().to_string(),
    }
}

#[tauri::command]
#[specta::specta]
pub fn open_game_dir() -> AppResult<()> {
    open_path(&paths::game_dir())
}

#[tauri::command]
#[specta::specta]
pub fn open_version_dir(version_id: String) -> AppResult<()> {
    open_path(&instances::version_dir(&version_id)?)
}

#[tauri::command]
#[specta::specta]
pub fn version_delete(version_id: String) -> AppResult<()> {
    instances::delete_version(&version_id)
}

#[tauri::command]
#[specta::specta]
pub fn instance_info(version_id: String) -> AppResult<InstanceInfo> {
    instances::instance_info(&version_id)
}

#[tauri::command]
#[specta::specta]
pub fn game_log_tail(version_id: String, lines: u32) -> AppResult<String> {
    instances::game_log_tail(&version_id, lines)
}
