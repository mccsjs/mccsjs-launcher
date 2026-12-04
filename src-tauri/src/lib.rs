//! mccsjs Launcher

mod auth;
mod commands;
mod curseforge;
mod install;
mod resource;
mod model;
mod store;
mod vault;

use commands::LauncherState;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

/// 当前 Unix 秒
pub fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 注册 ring 后端
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_directory = app.path().app_data_dir()?;
            fs::create_dir_all(&data_directory)?;
            let mut data = store::load(&data_directory);
            // 校正账户状态
            commands::reconcile_status(&mut data.accounts);
            app.manage(LauncherState::new(data_directory, data));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::create_instance,
            commands::select_instance,
            commands::delete_instance,
            commands::set_game_directory,
            commands::set_microsoft_client_id,
            commands::begin_microsoft_login,
            commands::poll_microsoft_login,
            commands::cancel_microsoft_login,
            commands::login_offline,
            commands::login_third_party,
            commands::select_account,
            commands::remove_account,
            commands::refresh_account,
            commands::list_versions,
            commands::start_install,
            commands::get_install_progress,
            commands::cancel_install,
            commands::search_resources,
            commands::install_resource,
            commands::list_installed_resources,
            commands::remove_resource,
            commands::set_curseforge_key,
            commands::has_curseforge_key,
            commands::search_curseforge,
            commands::install_curseforge,
            commands::resource_detail,
            commands::resource_versions
        ])
        .run(tauri::generate_context!())
        .expect("mccsjs Launcher 启动失败");
}
