use mcl_core::models::Settings;
use mcl_core::{storage, AppResult};

#[tauri::command]
#[specta::specta]
pub fn settings_get() -> AppResult<Settings> {
    Ok(storage::load_config())
}

#[tauri::command]
#[specta::specta]
pub fn settings_set(settings: Settings) -> AppResult<()> {
    storage::save_config(&settings)
}
