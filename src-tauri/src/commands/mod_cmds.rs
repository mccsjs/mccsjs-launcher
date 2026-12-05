use mcl_core::mods::{self, LocalMod, ModHit};
use mcl_core::{auth, AppResult};

#[tauri::command]
#[specta::specta]
pub fn mods_list(version_id: String) -> AppResult<Vec<LocalMod>> {
    mods::list(&version_id)
}

#[tauri::command]
#[specta::specta]
pub fn mods_set_enabled(version_id: String, file_name: String, enabled: bool) -> AppResult<()> {
    mods::set_enabled(&version_id, &file_name, enabled)
}

#[tauri::command]
#[specta::specta]
pub fn mods_delete(version_id: String, file_name: String) -> AppResult<()> {
    mods::delete(&version_id, &file_name)
}

#[tauri::command]
#[specta::specta]
pub fn mods_open_dir(version_id: String) -> AppResult<()> {
    mods::open_dir(&version_id)
}

#[tauri::command]
#[specta::specta]
pub async fn modrinth_search(
    query: String,
    game_version: String,
    loader: String,
) -> AppResult<Vec<ModHit>> {
    let client = auth::http_client();
    mods::modrinth_search(&client, &query, &game_version, &loader).await
}

#[tauri::command]
#[specta::specta]
pub async fn modrinth_install(
    version_id: String,
    project_id: String,
    game_version: String,
    loader: String,
) -> AppResult<u32> {
    let client = auth::http_client();
    mods::modrinth_install(&client, &version_id, &project_id, &game_version, &loader).await
}
