use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use image::RgbImage;
use tauri::{AppHandle, Emitter, Manager};

use super::process::{LogLine, RunStatus};

const WORLD_MARKER: &str = "logged in with entity id";
const CAPTURE_AFTER_WORLD: Duration = Duration::from_secs(10 * 60);
const MAX_WIDTH: u32 = 1920;
const JPEG_QUALITY: u8 = 88;

pub fn spawn(
    app: AppHandle,
    instance_id: String,
    pid: u32,
    dir: PathBuf,
    logs: Arc<Mutex<Vec<LogLine>>>,
    status: Arc<Mutex<RunStatus>>,
) {
    tauri::async_runtime::spawn(async move {
        if !wait_for_world(&logs, &status).await {
            return;
        }
        tokio::time::sleep(CAPTURE_AFTER_WORLD).await;
        if !is_running(&status) {
            return;
        }
        let Some(state) = app.try_state::<crate::state::AppState>() else {
            return;
        };
        let enabled = state
            .db
            .list_instances(&state.files)
            .ok()
            .and_then(|list| list.into_iter().find(|item| item.id == instance_id))
            .is_some_and(|instance| instance.auto_cover);
        drop(state);
        if !enabled {
            return;
        }
        let saved = tokio::task::spawn_blocking(move || {
            let image = super::capture::capture_client(pid)?;
            save(&dir, image)
        })
        .await
        .ok()
        .flatten();
        if let Some(path) = saved {
            tracing::info!(instance_id = %instance_id, path = %path.display(), "auto cover screenshot saved");
            if let Some(state) = app.try_state::<crate::state::AppState>() {
                state.media_cache.lock().unwrap().remove(&instance_id);
            }
            let _ = app.emit("instance:cover", &instance_id);
        } else {
            tracing::debug!(instance_id = %instance_id, "auto cover screenshot skipped");
        }
    });
}

async fn wait_for_world(logs: &Arc<Mutex<Vec<LogLine>>>, status: &Arc<Mutex<RunStatus>>) -> bool {
    loop {
        if !is_running(status) {
            return false;
        }
        if logs
            .lock()
            .map(|lines| lines.iter().any(|line| line.line.contains(WORLD_MARKER)))
            .unwrap_or(false)
        {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn is_running(status: &Arc<Mutex<RunStatus>>) -> bool {
    status
        .lock()
        .map(|guard| guard.state == "running")
        .unwrap_or(false)
}

fn save(dir: &Path, image: RgbImage) -> Option<PathBuf> {
    let image = if image.width() > MAX_WIDTH {
        let height = (u64::from(image.height()) * u64::from(MAX_WIDTH)
            / u64::from(image.width()))
        .max(1) as u32;
        image::imageops::resize(
            &image,
            MAX_WIDTH,
            height,
            image::imageops::FilterType::Triangle,
        )
    } else {
        image
    };
    let folder = dir.join("screenshots");
    std::fs::create_dir_all(&folder).ok()?;
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let path = folder.join(format!("auto_cover_{stamp}.jpg"));
    let staging = path.with_extension("jpg.part");
    let result = (|| -> Option<()> {
        let file = std::fs::File::create(&staging).ok()?;
        let mut writer = std::io::BufWriter::new(file);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, JPEG_QUALITY);
        encoder.encode_image(&image).ok()?;
        writer.flush().ok()?;
        drop(writer);
        std::fs::rename(&staging, &path).ok()?;
        Some(())
    })();
    if result.is_none() {
        let _ = std::fs::remove_file(&staging);
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::save;

    #[test]
    fn saves_jpeg_into_screenshots_folder() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let dir = std::env::temp_dir().join(format!("mccsjs-autocover-{nanos}"));
        let image = image::RgbImage::from_pixel(64, 36, image::Rgb([12, 34, 56]));
        let path = save(&dir, image).unwrap();
        assert!(path.starts_with(dir.join("screenshots")));
        assert_eq!(path.extension().and_then(|v| v.to_str()), Some("jpg"));
        assert!(std::fs::metadata(&path).unwrap().len() > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
