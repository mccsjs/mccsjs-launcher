mod commands;
mod jobs;

use tauri::Manager;
use tauri_specta::{collect_commands, Builder};

fn builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        commands::app_cmds::paths_info,
        commands::app_cmds::open_game_dir,
        commands::app_cmds::open_version_dir,
        commands::app_cmds::version_delete,
        commands::app_cmds::game_log_tail,
        commands::app_cmds::instance_info,
        commands::loader_cmds::loaders_versions,
        commands::loader_cmds::loader_install,
        commands::mod_cmds::mods_list,
        commands::mod_cmds::mods_set_enabled,
        commands::mod_cmds::mods_delete,
        commands::mod_cmds::mods_open_dir,
        commands::mod_cmds::modrinth_search,
        commands::mod_cmds::modrinth_install,
        commands::auth_cmds::account_list,
        commands::auth_cmds::auth_add_offline,
        commands::auth_cmds::auth_logout,
        commands::auth_cmds::auth_device_code_start,
        commands::install_cmds::versions_installed,
        commands::install_cmds::versions_remote,
        commands::install_cmds::install_version,
        commands::launch_cmds::launch_game,
        commands::launch_cmds::task_cancel,
        commands::settings_cmds::settings_get,
        commands::settings_cmds::settings_set,
    ])
}

pub fn export_bindings() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/api/bindings.ts");
    builder()
        .export(specta_typescript::Typescript::default(), path)
        .expect("绑定导出失败");
}

pub fn run() {
    #[cfg(debug_assertions)]
    export_bindings();

    let builder = builder();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(jobs::JobRegistry::default())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("启动失败");
}
