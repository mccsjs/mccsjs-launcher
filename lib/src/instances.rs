use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::models::InstanceInfo;
use crate::{paths, AppError, AppResult};

/// 校验版本名
pub fn validate_version_id(version_id: &str) -> AppResult<()> {
    let valid = !version_id.is_empty()
        && version_id.len() <= 64
        && !version_id.contains("..")
        && !version_id.contains(['/', '\\'])
        && version_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'));
    if valid {
        Ok(())
    } else {
        Err(AppError::new("invalid_id", "版本名不合法"))
    }
}

pub fn version_dir(version_id: &str) -> AppResult<PathBuf> {
    validate_version_id(version_id)?;
    Ok(paths::game_dir().join("versions").join(version_id))
}

pub fn delete_version(version_id: &str) -> AppResult<()> {
    let dir = version_dir(version_id)?;
    if !dir.is_dir() {
        return Err(AppError::new("gone", "版本不存在"));
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

pub fn loader_kind(version_id: &str) -> &'static str {
    if version_id.starts_with("fabric-loader-") {
        "fabric"
    } else if version_id.starts_with("quilt-loader-") {
        "quilt"
    } else if version_id.contains("neoforge") {
        "neoforge"
    } else if version_id.contains("forge") {
        "forge"
    } else {
        "vanilla"
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct InheritMini {
    #[serde(default)]
    inherits_from: Option<String>,
}

pub fn instance_info(version_id: &str) -> AppResult<InstanceInfo> {
    validate_version_id(version_id)?;
    let mut current = version_id.to_string();
    for _ in 0..10 {
        let path = version_dir(&current)?.join(format!("{current}.json"));
        let text =
            std::fs::read_to_string(&path).map_err(|_| AppError::new("instances", "版本不存在"))?;
        let mini: InheritMini =
            serde_json::from_str(&text).map_err(|e| AppError::new("instances", e.to_string()))?;
        match mini.inherits_from {
            Some(parent) => current = parent,
            None => break,
        }
    }
    Ok(InstanceInfo {
        version_id: version_id.to_string(),
        game_version: current,
        loader: loader_kind(version_id).to_string(),
    })
}

pub fn game_log_tail(version_id: &str, lines: u32) -> AppResult<String> {
    let path = version_dir(version_id)?.join("logs").join("game.log");
    let mut file =
        std::fs::File::open(&path).map_err(|_| AppError::new("logs", "日志文件不存在"))?;
    let length = file.metadata().map(|m| m.len()).unwrap_or(0);
    const WINDOW: u64 = 256 * 1024;
    if length > WINDOW {
        let _ = file.seek(SeekFrom::Start(length - WINDOW));
    }
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer)?;
    let text = String::from_utf8_lossy(&buffer);
    let limit = lines.clamp(1, 2000) as usize;
    let mut tail: Vec<&str> = text.lines().rev().take(limit).collect();
    tail.reverse();
    Ok(tail.join("\n"))
}
