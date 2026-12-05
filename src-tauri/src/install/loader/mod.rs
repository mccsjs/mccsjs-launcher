//! 加载器安装调度

pub mod fabric;
pub mod forge;
pub mod installer;
pub mod neoforge;

use crate::install::ProgressMap;
use crate::model::DownloadSources;
use std::path::Path;

/// 安装加载器
pub async fn install(
    loader: &str,
    requested: Option<&str>,
    game_version: &str,
    game_directory: &Path,
    sources: &DownloadSources,
    progress: &ProgressMap,
    instance_id: &str,
) -> Result<String, String> {
    match loader {
        "Fabric" | "Quilt" => {
            fabric::install(loader, requested, game_version, game_directory, sources, progress, instance_id).await
        }
        "Forge" => tokio::task::block_in_place(|| forge::install(requested, game_version, game_directory, sources)),
        "NeoForge" => tokio::task::block_in_place(|| neoforge::install(requested, game_version, game_directory, sources)),
        _ => Err("不支持的加载器".to_string()),
    }
}
