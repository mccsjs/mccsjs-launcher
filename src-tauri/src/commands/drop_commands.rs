use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::{
    config::Instance,
    drops::{self, DroppedPath},
    error::{Error, Result},
    migrate::ImportMode,
    state::AppState,
    tasks::{TaskKind, TaskSpec},
};

#[derive(Debug, Clone, Serialize)]
pub struct ModCompatibility {
    pub compatible: bool,
    pub mod_loader: Option<String>,
    pub instance_loader: Option<String>,
    pub reason: Option<String>,
}

#[tauri::command]
pub async fn check_mod_compatibility(
    state: State<'_, AppState>,
    instance_id: String,
    path: String,
) -> Result<ModCompatibility> {
    let instance = crate::commands::find_instance(&state, &instance_id)?;
    let files = state.files.clone();
    let path = path.clone();
    tokio::task::spawn_blocking(move || {
        let mod_loader = crate::search::identify::mod_loader(&files, Path::new(&path));
        let instance_loader = instance.loader.clone();
        let compatible = match (&mod_loader, &instance_loader) {
            (Some(mod_l), Some(inst_l)) => mod_l == inst_l,
            _ => true,
        };
        let reason = if !compatible {
            Some(format!(
                "模组面向 {}，实例使用 {}",
                mod_loader.unwrap_or("未知"),
                instance_loader.as_deref().unwrap_or("未知")
            ))
        } else {
            None
        };
        Ok::<ModCompatibility, Error>(ModCompatibility {
            compatible,
            mod_loader: mod_loader.map(str::to_string),
            instance_loader,
            reason,
        })
    })
    .await
    .map_err(|error| Error::other(format!("检查模组兼容性失败：{error}")))?
}

#[tauri::command]
pub async fn inspect_drop_paths(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<DroppedPath>> {
    let files = state.files.clone();
    tokio::task::spawn_blocking(move || drops::inspect_paths(&files, &paths))
        .await
        .map_err(|error| Error::other(format!("检查拖入内容失败：{error}")))
}

#[tauri::command]
pub async fn materialize_drop_entry(
    state: State<'_, AppState>,
    outer: String,
    entry: String,
) -> Result<String> {
    let files = state.files.clone();
    let cache = state.paths.cache();
    tokio::task::spawn_blocking(move || {
        drops::materialize_entry(&files, &cache, Path::new(&outer), &entry)
    })
    .await
    .map_err(|error| Error::other(format!("解压整合包失败：{error}")))?
}

#[tauri::command]
pub fn release_drop_temp(state: State<'_, AppState>, path: String) -> Result<()> {
    drops::release_temp(&state.paths.cache(), Path::new(&path))
}

#[tauri::command]
pub async fn install_drop_folder_content(
    state: State<'_, AppState>,
    instance_id: String,
    kind: String,
    path: String,
    world: Option<String>,
) -> Result<String> {
    crate::commands::find_instance(&state, &instance_id)?;
    let source = PathBuf::from(&path);
    if !state.files.is_external_dir(&source) {
        return Err(Error::other("内容文件夹不存在。"));
    }
    let folder = source
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .filter(|name| {
            !name.is_empty() && !name.contains("..") && !name.contains('/') && !name.contains('\\')
        })
        .ok_or_else(|| Error::other("内容文件夹名称无效。"))?;
    let game = state.paths.game_dir(&instance_id);
    let target_root = match kind.as_str() {
        "mods" | "resourcepacks" | "shaderpacks" | "schematics" => game.join(&kind),
        "datapacks" => {
            let world = world
                .filter(|name| {
                    !name.trim().is_empty()
                        && !name.contains("..")
                        && !name.contains('/')
                        && !name.contains('\\')
                })
                .ok_or_else(|| Error::other("请选择要安装数据包的世界。"))?;
            game.join("saves").join(world).join("datapacks")
        }
        other => return Err(Error::other(format!("未知的内容类型 {other}"))),
    };
    let target = target_root.join(&folder);
    let files = state.files.clone();
    tokio::task::spawn_blocking(move || {
        if target.exists() {
            std::fs::remove_dir_all(&target)?;
        }
        drops::copy_dir(&files, &source, &target)?;
        Ok::<String, Error>(folder)
    })
    .await
    .map_err(|error| Error::other(format!("安装内容失败：{error}")))?
}

#[tauri::command]
pub async fn import_dropped_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    name: Option<String>,
    mode: Option<String>,
) -> Result<Instance> {
    let mode = match mode.as_deref() {
        Some(value) => ImportMode::parse(value)?,
        None => ImportMode::Copy,
    };
    let archive = PathBuf::from(&path)
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("zip"));
    let task = state.tasks.start(
        &app,
        TaskKind::InstanceImport,
        TaskSpec {
            title: "正在导入实例".to_string(),
            subtitle: Some("来自拖入的文件".to_string()),
            ..Default::default()
        },
    )?;
    let files = state.files.clone();
    let db = state.db.clone();
    let result = tokio::task::spawn_blocking(move || {
        let result = drops::import_instance(
            &files,
            &db,
            Path::new(&path),
            name,
            mode,
            archive,
            &task,
        );
        task.finish(&result);
        result
    })
    .await
    .map_err(|error| Error::other(format!("导入实例任务失败：{error}")))?;
    result
}
