use std::path::PathBuf;

use crate::{config::Instance, error::Result, state::AppState};

/// 同步通用版本清单
pub fn sync_manifest(state: &AppState, instance: &Instance, launch_id: &str) {
    if let Err(error) = write_manifest(state, instance, launch_id) {
        tracing::warn!(%error, "could not write compatible version manifest");
    }
}

fn write_manifest(state: &AppState, instance: &Instance, launch_id: &str) -> Result<()> {
    let dir = instance
        .dir_override
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(&instance.dir));
    let Some(name) = dir.file_name().and_then(|value| value.to_str()) else {
        return Ok(());
    };
    if name == launch_id || !dir.is_dir() {
        return Ok(());
    }
    let path = dir.join(format!("{name}.json"));
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            if value.get("inheritsFrom").and_then(|v| v.as_str()) == Some(launch_id) {
                return Ok(());
            }
        }
    }
    let now = chrono::Utc::now().to_rfc3339();
    let manifest = serde_json::json!({
        "id": name,
        "inheritsFrom": launch_id,
        "time": now,
        "releaseTime": now,
        "type": "release",
        "libraries": []
    });
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    state.files.write_atomic(&path, &bytes)
}
