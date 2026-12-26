use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{config::Instance, meta::media::VersionMedia};

const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

pub fn screenshots_dir(instance: &Instance) -> PathBuf {
    Path::new(&instance.dir).join("screenshots")
}

pub fn is_screenshot_name(name: &str) -> bool {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.starts_with('.')
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(&format!(".{extension}")))
}

pub fn screenshot_path(instance: &Instance, name: &str) -> Option<PathBuf> {
    if !is_screenshot_name(name) {
        return None;
    }
    let path = screenshots_dir(instance).join(name);
    path.is_file().then_some(path)
}

fn newest_screenshot(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_screenshot_name(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let replace = best
            .as_ref()
            .is_none_or(|(best_time, best_path)| {
                modified > *best_time
                    || (modified == *best_time
                        && entry.file_name() > best_path.file_name().unwrap_or_default())
            });
        if replace {
            best = Some((modified, entry.path()));
        }
    }
    best.map(|(_, path)| path)
}

pub fn latest_screenshot(instance: &Instance) -> Option<PathBuf> {
    newest_screenshot(&screenshots_dir(instance))
}

fn media_from(path: PathBuf) -> VersionMedia {
    let accent = std::fs::read(&path)
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .and_then(|image| super::media::accent_from_pixels(&image.to_rgb8()));
    VersionMedia {
        image_url: path.display().to_string(),
        short_text: None,
        accent,
        local: true,
        kind: "image".to_string(),
    }
}

pub fn screenshot_cover(instance: &Instance) -> Option<VersionMedia> {
    if let Some(name) = instance.cover_screenshot.as_deref() {
        if let Some(path) = screenshot_path(instance, name) {
            return Some(media_from(path));
        }
    }
    if instance.auto_cover {
        return latest_screenshot(instance).map(media_from);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{is_screenshot_name, screenshot_cover};
    use crate::config::Instance;

    fn instance_at(dir: &std::path::Path) -> Instance {
        Instance {
            id: "test".to_string(),
            name: "test".to_string(),
            version_id: "1.21.1".to_string(),
            created_at: chrono::Utc::now(),
            min_memory_mb: None,
            max_memory_mb: None,
            java_path: None,
            last_played_at: None,
            playtime_secs: 0,
            dir: dir.display().to_string(),
            dir_override: None,
            logo: None,
            loader: None,
            loader_version: None,
            launch_version_id: None,
            pack_provider: None,
            pack_project_id: None,
            pack_version_id: None,
            jvm_args: None,
            jvm_args_mode: None,
            env_vars: None,
            env_vars_mode: None,
            import_source: None,
            import_source_id: None,
            banner_id: None,
            notes: None,
            wrapper_command: None,
            pre_launch_command: None,
            post_exit_command: None,
            adjunct_loaders: None,
            auto_cover: true,
            cover_screenshot: None,
        }
    }

    #[test]
    fn rejects_paths_and_unknown_extensions() {
        assert!(is_screenshot_name("2026-12-18_15.30.00.png"));
        assert!(is_screenshot_name("shot.JPG"));
        assert!(!is_screenshot_name("../secret.png"));
        assert!(!is_screenshot_name("sub/shot.png"));
        assert!(!is_screenshot_name("sub\\shot.png"));
        assert!(!is_screenshot_name("..png"));
        assert!(!is_screenshot_name(".hidden.png"));
        assert!(!is_screenshot_name("notes.txt"));
        assert!(!is_screenshot_name(""));
    }

    #[test]
    fn picks_pinned_then_auto_then_none() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let dir = std::env::temp_dir().join(format!("mccsjs-covers-{nanos}"));
        let shots = dir.join("screenshots");
        std::fs::create_dir_all(&shots).unwrap();
        std::fs::write(shots.join("shot.png"), b"png").unwrap();

        let mut instance = instance_at(&dir);
        let auto = screenshot_cover(&instance).unwrap();
        assert!(auto.image_url.ends_with("shot.png"));

        instance.cover_screenshot = Some("shot.png".to_string());
        let pinned = screenshot_cover(&instance).unwrap();
        assert_eq!(pinned.image_url, auto.image_url);

        instance.cover_screenshot = Some("missing.png".to_string());
        assert!(screenshot_cover(&instance).is_some());

        instance.cover_screenshot = None;
        instance.auto_cover = false;
        assert!(screenshot_cover(&instance).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
