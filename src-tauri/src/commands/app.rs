use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::{
    config::LauncherSettings,
    error::{Error, Result},
    java, launch, logging,
    state::AppState,
    sysinfo_probe::{self, SystemStats, SystemUsage},
    update,
};

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn get_settings(state: State<AppState>) -> Result<LauncherSettings> {
    state.db.load_settings_view(&state.credentials)
}

#[derive(Serialize)]
pub struct AppInfo {
    pub version: String,
    pub build_channel: String,
    pub data_dir: String,
    pub default_jvm_args: String,
    pub jvm_placeholders: Vec<String>,
    pub arch: String,
    pub install_source: update::InstallSource,
    pub bundled_curseforge_key: bool,
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn get_app_info(state: State<AppState>) -> Result<AppInfo> {
    Ok(AppInfo {
        version: crate::build_info::display_version(),
        build_channel: crate::build_info::CHANNEL.to_string(),
        data_dir: state.paths.root.display().to_string(),
        default_jvm_args: crate::config::DEFAULT_JVM_ARGS.to_string(),
        jvm_placeholders: crate::launch::PLACEHOLDERS
            .iter()
            .map(|p| p.to_string())
            .collect(),
        arch: std::env::consts::ARCH.to_string(),
        install_source: update::install_source(),
        bundled_curseforge_key: crate::build_info::bundled_curseforge_key().is_some(),
    })
}

#[tauri::command]
pub fn take_open_packs() -> Vec<String> {
    crate::cli::take_open_packs()
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn list_javas(state: State<'_, AppState>) -> Result<Vec<java::JavaInfo>> {
    Ok(java::list_all(&state.files).await)
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn rescan_java(state: State<'_, AppState>) -> Result<Vec<java::JavaInfo>> {
    Ok(java::rescan(&state.files).await)
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub async fn install_java_runtime(
    app: AppHandle,
    state: State<'_, AppState>,
    major: u32,
    instance_id: Option<String>,
) -> Result<java::JavaInfo> {
    if !(8..=99).contains(&major) {
        return Err(Error::other("Java 主版本必须在 8 到 99 之间。"));
    }
    let platform = format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH);
    let task = state.tasks.start(
        &app,
        crate::tasks::TaskKind::JavaInstall,
        crate::tasks::TaskSpec {
            title: format!("Java {major}"),
            subtitle: Some(format!("Eclipse Temurin · {platform}")),
            ..Default::default()
        },
    )?;
    let result = async {
        let info = java::managed::install(&state.network, &state.files, major, &task).await?;
        if let Some(instance_id) = instance_id.as_deref() {
            state.db.set_instance_java_path(instance_id, &info.path)?;
        }
        Ok(info)
    }
    .await;
    task.finish(&result);
    result
}

#[derive(Serialize)]
pub struct MemoryStatus {
    pub total_mb: u64,
    pub available_mb: u64,
    pub allocated_mb: u32,
    pub automatic_mb: u32,
    pub mod_count: usize,
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn get_memory_status(
    state: State<AppState>,
    instance_id: Option<String>,
) -> Result<MemoryStatus> {
    let usage = sysinfo_probe::usage(&state.paths);
    let settings = state.db.load_settings()?;
    let mut mod_count = 0;
    let mut modded = false;
    let mut override_mb = None;
    if let Some(id) = instance_id {
        let instance = super::find_instance(&state, &id)?;
        mod_count = crate::config::memory::count_mods(Path::new(&instance.dir));
        modded = instance.loader.is_some();
        override_mb = instance.max_memory_mb;
    }
    let automatic_mb = crate::config::memory::automatic_memory_max_mb(
        usage.available_memory_mb as u64,
        mod_count,
        modded,
    );
    let allocated_mb = match override_mb {
        Some(value) => value,
        None if settings.auto_memory => automatic_mb,
        None => settings.max_memory_mb,
    };
    Ok(MemoryStatus {
        total_mb: usage.total_memory_mb as u64,
        available_mb: usage.available_memory_mb as u64,
        allocated_mb,
        automatic_mb,
        mod_count,
    })
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn optimize_memory() -> Result<crate::memory::MemoryOptimizationResult> {
    crate::memory::optimize().await
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn update_settings(state: State<AppState>, settings: LauncherSettings) -> Result<()> {
    settings.memory_limits()?;
    if logging::normalize_level(&settings.log_level) != logging::current_level() {
        logging::set_level(&settings.log_level)?;
    }
    if state
        .db
        .load_settings()
        .map(|current| current.pack_content_updates != settings.pack_content_updates)
        .unwrap_or(false)
    {
        state.db.clear_all_content_updates()?;
    }
    let runtime = state
        .db
        .save_settings_secure(&state.credentials, &settings)?;
    state.network.reconfigure(&runtime)
}

const HOME_BACKGROUND_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const HOME_BACKGROUND_MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Serialize)]
pub struct ImagePalette {
    pub accent: Option<String>,
    pub blur: Option<String>,
}

#[tauri::command]
#[tracing::instrument(skip_all)]
pub fn get_image_palette(path: String) -> ImagePalette {
    let Ok(img) = image::open(&path) else {
        return ImagePalette {
            accent: None,
            blur: None,
        };
    };
    let accent = {
        let small = img.resize_exact(32, 32, image::imageops::FilterType::Triangle);
        crate::meta::media::accent_from_pixels(&small.to_rgb8())
    };
    let blur = (|| -> Option<String> {
        let factor = (1280.0 / img.width().max(img.height()) as f32).min(1.0);
        let width = (img.width() as f32 * factor).round() as u32;
        let height = (img.height() as f32 * factor).round() as u32;
        let resized = img.resize_exact(width, height, image::imageops::FilterType::Triangle);
        let blurred = image::imageops::blur(&resized, 6.0);
        let mut out = std::io::Cursor::new(Vec::new());
        blurred.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
        let encoded = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            out.into_inner(),
        );
        Some(format!("data:image/jpeg;base64,{encoded}"))
    })();
    ImagePalette { accent, blur }
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn set_home_background(
    state: State<'_, AppState>,
    source_path: Option<String>,
) -> Result<LauncherSettings> {
    let mut settings = state.db.load_settings()?;
    let previous = settings.home_background.take();
    if let Some(source) = source_path {
        if source.trim().is_empty() {
            return Err(Error::other("未选择背景图片。"));
        }
        let source = Path::new(&source);
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_lowercase())
            .unwrap_or_default();
        if !HOME_BACKGROUND_EXTENSIONS.contains(&extension.as_str()) {
            return Err(Error::other(format!(
                "mccsjs cannot use .{extension} as a home background. Try png, jpg, webp or gif."
            )));
        }
        let size = state.files.external_symlink_metadata(source)?.len();
        if size > HOME_BACKGROUND_MAX_BYTES {
            return Err(Error::other(format!(
                "该文件为 {} MB。首页背景上限为 {} MB。",
                size / (1024 * 1024),
                HOME_BACKGROUND_MAX_BYTES / (1024 * 1024)
            )));
        }
        let bytes = state.files.read_external_async(source).await?;
        let destination = state.files.paths().home_background(&extension);
        if let Some(parent) = destination.parent() {
            state.files.ensure_dir_async(parent).await?;
        }
        state
            .files
            .write_atomic_async(&destination, bytes)
            .await?;
        settings.home_background = Some(destination.display().to_string());
    }
    state.db.save_settings(&settings)?;
    if let Some(previous) = previous {
        if settings.home_background.as_deref() != Some(previous.as_str()) {
            let _ = state
                .files
                .remove_file_if_exists_async(PathBuf::from(&previous))
                .await;
        }
    }
    Ok(settings)
}

#[derive(Debug, serde::Serialize)]
pub struct NetworkProbe {
    pub ok: bool,
    pub status: Option<u16>,
    pub millis: u64,
    pub via_proxy: bool,
    pub error: Option<String>,
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn test_network(state: State<'_, AppState>, url: Option<String>) -> Result<NetworkProbe> {
    let settings = state.runtime_settings()?;
    let target = url
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "https://api.modrinth.com/v2/tag/loader".to_string());
    let via_proxy = matches!(settings.proxy_mode.as_str(), "http" | "socks5");

    let started = std::time::Instant::now();
    let result = state.network.get(&target).send().await;
    let millis = started.elapsed().as_millis() as u64;

    Ok(match result {
        Ok(response) => NetworkProbe {
            ok: response.status().is_success(),
            status: Some(response.status().as_u16()),
            millis,
            via_proxy,
            error: (!response.status().is_success())
                .then(|| format!("server answered {}", response.status())),
        },
        Err(error) => NetworkProbe {
            ok: false,
            status: None,
            millis,
            via_proxy,
            error: Some(error.to_string()),
        },
    })
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub fn reset_launcher(app: AppHandle, state: State<AppState>, deep: bool) -> Result<()> {
    let running = state
        .running
        .lock()
        .unwrap()
        .values()
        .any(|handle| handle.status.lock().unwrap().state == "running");
    if running {
        return Err(Error::other("请先关闭游戏，再重置启动器。"));
    }

    let paths = state.files.paths().clone();
    let mut removed: Vec<PathBuf> = vec![
        paths.staging(),
        paths.root.join("media"),
        paths.skins(),
        paths.logs(),
        paths.root.join("mccsjs.db"),
        paths.root.join("mccsjs.db-wal"),
        paths.root.join("mccsjs.db-shm"),
    ];
    if deep {
        removed.extend([
            paths.versions(),
            paths.libraries(),
            paths.assets(),
            paths.runtimes(),
        ]);
    }

    for path in removed {
        let outcome = if path.is_dir() {
            std::fs::remove_dir_all(&path).map(|_| ())
        } else {
            std::fs::remove_file(&path).or_else(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(error)
                }
            })
        };
        if let Err(error) = outcome {
            tracing::warn!(path = %path.display(), error = %error, "could not remove during reset");
        }
    }

    tracing::warn!(deep, "launcher reset, restarting");
    app.restart()
}

#[derive(Serialize)]
pub struct AboutLinks {
    pub repository: String,
    pub issues: String,
    pub releases: String,
}

#[tauri::command]
pub fn get_about_links() -> AboutLinks {
    AboutLinks {
        repository: update::REPO_URL.to_string(),
        issues: format!("{}/issues/new", update::REPO_URL),
        releases: format!("{}/releases", update::REPO_URL),
    }
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub fn open_folder(app: AppHandle, state: State<AppState>, path: String) -> Result<()> {
    let target = PathBuf::from(path.trim());
    state.files.ensure_dir(&target)?;
    reveal(&app, &target)
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub fn open_file(app: AppHandle, state: State<AppState>, path: String) -> Result<()> {
    let target = PathBuf::from(path.trim());
    if !state.files.is_file(&target)? {
        return Err(Error::NotFound(target.display().to_string()));
    }
    reveal(&app, &target)
}

fn reveal(app: &AppHandle, target: &Path) -> Result<()> {
    tauri_plugin_opener::OpenerExt::opener(app)
        .open_path(target.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|error| Error::other(format!("无法打开 {}：{error}", target.display())))
}

const MAX_INSPECTED_PATHS: usize = 256;

#[derive(Serialize)]
pub struct PathKind {
    pub path: String,
    pub directory: bool,
    pub usable: bool,
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn inspect_paths(paths: Vec<String>) -> Result<Vec<PathKind>> {
    if paths.len() > MAX_INSPECTED_PATHS {
        return Err(Error::other(format!(
            "一次最多只能检查 {MAX_INSPECTED_PATHS} 个路径。"
        )));
    }

    Ok(paths
        .into_iter()
        .map(|path| {
            let metadata = (!path.trim().is_empty())
                .then(|| std::fs::symlink_metadata(&path).ok())
                .flatten()
                .filter(|meta| !meta.file_type().is_symlink());
            PathKind {
                directory: metadata.as_ref().is_some_and(|meta| meta.is_dir()),
                usable: metadata.is_some_and(|meta| meta.is_dir() || meta.is_file()),
                path,
            }
        })
        .collect())
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn get_system_stats(state: State<AppState>) -> Result<SystemStats> {
    Ok(sysinfo_probe::collect(&state.paths))
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn preview_launch_args(
    state: State<AppState>,
    settings: LauncherSettings,
) -> Result<launch::LaunchPreview> {
    launch::preview(&state.paths, &settings)
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn get_system_usage(state: State<AppState>) -> Result<SystemUsage> {
    Ok(sysinfo_probe::usage(&state.paths))
}
