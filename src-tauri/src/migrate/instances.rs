use std::path::PathBuf;

use crate::{db::Db, error::Result, paths::Paths};

fn game_dir_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "instance".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// 把旧版 `instances/<id>` 目录的实例迁到 `.minecraft/versions/<名>/`，
/// 与 PCL/HMCL 的通用目录格式对齐。
pub fn migrate_instances_to_versions(paths: &Paths, db: &Db) -> Result<()> {
    let files = crate::files::FileManager::new(paths.clone())?;
    let instances = db.list_instances(&files)?;
    for instance in instances {
        let dir = PathBuf::from(&instance.dir);
        let is_legacy = dir
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "instances");
        if !is_legacy {
            continue;
        }
        let target = {
            let mut candidate = paths.versions().join(game_dir_name(&instance.name));
            let mut suffix = 2;
            while candidate.exists() && candidate != dir {
                candidate = paths.versions().join(format!(
                    "{}-{}",
                    game_dir_name(&instance.name),
                    suffix
                ));
                suffix += 1;
            }
            candidate
        };
        if dir.exists() && !target.exists() {
            if let Err(error) = std::fs::rename(&dir, &target) {
                tracing::warn!(src = %dir.display(), dst = %target.display(), %error, "instance migration failed");
                continue;
            }
            tracing::info!(src = %dir.display(), dst = %target.display(), "migrated instance into .minecraft/versions");
        }
        let _ = db.set_instance_dir(&instance.id, &target.to_string_lossy());
    }
    Ok(())
}
