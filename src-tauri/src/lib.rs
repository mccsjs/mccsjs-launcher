//! mccsjs Launcher

mod auth;
mod commands;
mod download_source;
mod curseforge;
mod install;
mod java;
mod resource;
mod model;
mod store;
mod transfer;
mod vault;

use commands::LauncherState;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

/// 读取本机 .env
fn load_env_file() {
    let mut candidates = vec![PathBuf::from(".env")];
    if let Ok(current) = std::env::current_dir() {
        candidates.push(current.join(".env"));
        if let Some(parent) = current.parent() {
            candidates.push(parent.join(".env"));
        }
    }
    if cfg!(debug_assertions) {
        candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env"));
    }
    for path in candidates {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if key.is_empty() || std::env::var_os(key).is_some() {
                continue;
            }
            let value = value.trim().trim_matches('"').trim_matches('\'');
            unsafe { std::env::set_var(key, value) };
        }
        break;
    }
}

/// 当前 Unix 秒
pub fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    load_env_file();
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
            commands::save_java_settings,
            commands::clear_java_default,
            commands::get_skin_image,
            commands::discover_java,
            commands::add_java,
            commands::validate_java,
            commands::set_java_default,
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
            commands::set_download_sources,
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
            commands::resource_versions,
            commands::resource_meta,
            commands::rename_instance,
            commands::toggle_instance_pin,
            commands::set_instance_group,
            commands::clone_instance,
            commands::mark_instance_played,
            commands::open_instance_directory,
            commands::create_instance_group,
            commands::rename_instance_group,
            commands::delete_instance_group
        ])
        .run(tauri::generate_context!())
        .expect("mccsjs Launcher 启动失败");
}
