//! 配置读写

use crate::model::LauncherData;
use std::collections::HashMap;
use std::{fs, path::Path};

pub fn load(data_directory: &Path) -> LauncherData {
    let config = data_directory.join("launcher.json");
    let backup = data_directory.join("launcher.json.bak");
    for candidate in [&config, &backup] {
        if let Ok(contents) = fs::read(candidate) {
            if let Ok(data) = serde_json::from_slice::<LauncherData>(&contents) {
                return data;
            }
        }
    }
    default_data(data_directory)
}

pub fn default_data(data_directory: &Path) -> LauncherData {
    LauncherData {
        game_directory: data_directory.join("game").to_string_lossy().into_owned(),
        selected_instance_id: None,
        instances: Vec::new(),
        accounts: Vec::new(),
        selected_account_id: None,
        microsoft_client_id: String::new(),
        instance_groups: Vec::new(),
        download_sources: Default::default(),
        java_defaults: HashMap::new(),
        java_arguments: Vec::new(),
        auto_memory: true,
        memory_mb: 0,
    }
}

pub fn persist(path: &Path, data: &LauncherData) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "找不到启动器数据目录".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("无法创建数据目录：{e}"))?;
    let bytes = serde_json::to_vec_pretty(data).map_err(|e| format!("无法保存配置：{e}"))?;
    let temp = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    fs::write(&temp, bytes).map_err(|e| format!("无法写入配置：{e}"))?;

    if path.exists() {
        let _ = fs::remove_file(&backup);
        fs::rename(path, &backup).map_err(|e| format!("无法备份现有配置：{e}"))?;
    }
    if let Err(error) = fs::rename(&temp, path) {
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(&temp);
        return Err(format!("无法替换配置文件：{error}"));
    }
    let _ = fs::remove_file(backup);
    Ok(())
}
