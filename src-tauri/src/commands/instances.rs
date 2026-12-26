use std::path::Path;

use tauri::{AppHandle, Emitter, State};

use crate::{
    config::{Instance, MemoryLimits},
    error::{Error, Result},
    install,
    java::{self, JavaStatus},
    loaders,
    meta::{
        banners, covers,
        manifest::{self, VersionEntry},
        media::{self, VersionMedia},
    },
    search,
    state::AppState,
};

use super::find_instance;

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn list_instances(state: State<AppState>) -> Result<Vec<Instance>> {
    state.db.list_instances(&state.files)
}

#[tauri::command]
pub fn get_instance_launch_command(state: State<AppState>, instance_id: String) -> Result<String> {
    crate::cli::launch_command(&state, &instance_id)
}

#[tauri::command]
pub fn get_instance_organization(
    state: State<AppState>,
) -> Result<crate::db::InstanceOrganization> {
    state.db.instance_organization()
}

#[tauri::command]
pub fn create_instance_group(
    state: State<AppState>,
    name: String,
) -> Result<crate::db::InstanceGroup> {
    state.db.create_instance_group(&name)
}

#[tauri::command]
pub fn rename_instance_group(
    state: State<AppState>,
    group_id: String,
    name: String,
) -> Result<crate::db::InstanceGroup> {
    state.db.rename_instance_group(&group_id, &name)
}

#[tauri::command]
pub fn delete_instance_group(state: State<AppState>, group_id: String) -> Result<()> {
    state.db.delete_instance_group(&group_id)
}

#[tauri::command]
pub fn move_instance_to_group(
    state: State<AppState>,
    instance_id: String,
    group_id: Option<String>,
) -> Result<()> {
    state
        .db
        .move_instance_to_group(&instance_id, group_id.as_deref())
}

#[tauri::command]
pub fn reorder_instance_groups(state: State<AppState>, group_ids: Vec<String>) -> Result<()> {
    state.db.reorder_instance_groups(&group_ids)
}

#[tauri::command]
pub fn reorder_group_instances(
    state: State<AppState>,
    group_id: Option<String>,
    instance_ids: Vec<String>,
) -> Result<()> {
    state
        .db
        .reorder_group_instances(group_id.as_deref(), &instance_ids)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn create_instance(
    state: State<'_, AppState>,
    name: String,
    version_id: String,
    loader: Option<String>,
    loader_version: Option<String>,
) -> Result<Instance> {
    if let Some(loader) = loader.as_deref() {
        loaders::Loader::parse(loader)?;
        if loader_version.is_none() {
            return Err(Error::other("需要加载器版本"));
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let game_dir = state.paths.new_instance_dir(&name);
    let instance = Instance {
        dir: game_dir.display().to_string(),
        dir_override: Some(game_dir.display().to_string()),
        logo: None,
        id,
        name,
        version_id,
        created_at: chrono::Utc::now(),
        min_memory_mb: None,
        max_memory_mb: None,
        java_path: None,
        last_played_at: None,
        playtime_secs: 0,
        loader,
        loader_version,
        launch_version_id: None,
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
        jvm_args: None,
        jvm_args_mode: None,
        env_vars: None,
        env_vars_mode: None,
        pack_provider: None,
        pack_project_id: None,
        pack_version_id: None,
    };
    state.files.ensure_dir(&game_dir)?;
    state.db.insert_instance(&instance)?;

    let network = state.network.clone();
    let files = state.files.clone();
    let auto_id = instance.id.clone();
    let auto_version = instance.version_id.clone();
    tokio::spawn(async move {
        if let Some(logo) = crate::meta::media::auto_logo(&network, &files, &auto_id, &auto_version).await {
            tracing::info!(instance_id = %auto_id, logo = %logo, "auto logo assigned");
        }
    });

    tracing::info!(
        instance_id = %instance.id,
        name = %instance.name,
        version_id = %instance.version_id,
        loader = ?instance.loader,
        "instance created"
    );
    Ok(instance)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn list_loader_versions(
    state: State<'_, AppState>,
    loader: String,
    game_version: String,
) -> Result<Vec<String>> {
    let loader = loaders::Loader::parse(&loader)?;
    loaders::list_loader_versions(&state.network, loader, &game_version).await
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
#[allow(clippy::too_many_arguments)]
pub fn update_instance(
    state: State<AppState>,
    instance_id: String,
    name: String,
    min_memory_mb: Option<u32>,
    max_memory_mb: Option<u32>,
    java_path: Option<String>,
    java_mode: String,
    java_range: Option<String>,
    loader: Option<String>,
    loader_version: Option<String>,
    version_id: String,
    jvm_args: Option<String>,
    jvm_args_mode: Option<String>,
    env_vars: Option<String>,
    env_vars_mode: Option<String>,
) -> Result<Instance> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(Error::other("实例名称不能为空。"));
    }
    if version_id.trim().is_empty() {
        return Err(Error::other("游戏版本不能为空。"));
    }
    if let Some(loader) = loader.as_deref() {
        loaders::Loader::parse(loader)?;
        if loader_version.is_none() {
            return Err(Error::other("需要加载器版本"));
        }
    }
    let mode = match java_mode.trim() {
        "" => {
            if java_path.as_deref().is_some_and(|path| !path.trim().is_empty()) {
                java::JavaMode::Forced
            } else {
                java::JavaMode::Auto
            }
        }
        "auto" => java::JavaMode::Auto,
        "range" => java::JavaMode::Range,
        "version_folder" => java::JavaMode::VersionFolder,
        "forced" => java::JavaMode::Forced,
        other => return Err(Error::other(format!("未知的 Java 模式 {other}"))),
    };
    if mode == java::JavaMode::Range {
        let value = java_range.as_deref().unwrap_or_default().trim();
        if value.is_empty() || java::JavaRange::parse(value).is_none() {
            return Err(Error::other("Java 版本范围格式不正确。"));
        }
    }
    let existing = find_instance(&state, &instance_id)?;
    let mut settings = state.db.load_settings()?;
    MemoryLimits::resolve(&settings, min_memory_mb, max_memory_mb)?;
    let needs_reset = existing.loader != loader
        || existing.loader_version != loader_version
        || existing.version_id != version_id;
    if needs_reset && existing.pack_project_id.is_some() {
        return Err(Error::other(
            "此实例跟随整合包，游戏版本和加载器由整合包决定。请先解除关联。",
        ));
    }
    state.db.update_instance_settings(
        &instance_id,
        &name,
        min_memory_mb,
        max_memory_mb,
        java_path,
        loader,
        loader_version,
        &version_id,
        jvm_args
            .map(|value| value.trim().to_string())
            .filter(|v| !v.is_empty()),
        jvm_args_mode,
        env_vars
            .map(|value| value.trim().to_string())
            .filter(|v| !v.is_empty()),
        env_vars_mode,
        needs_reset,
    )?;
    if mode == java::JavaMode::Auto {
        settings.instance_java_modes.remove(&instance_id);
        settings.instance_java_ranges.remove(&instance_id);
    } else {
        settings.instance_java_modes.insert(instance_id.clone(), mode);
        if mode == java::JavaMode::Range {
            settings.instance_java_ranges.insert(
                instance_id.clone(),
                java_range.unwrap_or_default().trim().to_string(),
            );
        } else {
            settings.instance_java_ranges.remove(&instance_id);
        }
    }
    state.db.save_settings(&settings)?;
    if existing.version_id != version_id {
        state.media_cache.lock().unwrap().remove(&instance_id);
    }
    if needs_reset {
        let _ = state.db.delete_instance_link(&instance_id);
    }
    tracing::info!(needs_reset, "instance updated");
    find_instance(&state, &instance_id)
}

#[tauri::command]
#[tracing::instrument(skip(state, wrapper, pre_launch, post_exit), err)]
pub fn set_instance_launch_tools(
    state: State<AppState>,
    instance_id: String,
    wrapper: String,
    pre_launch: String,
    post_exit: String,
) -> Result<()> {
    let kept = |value: &str| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    state.db.set_instance_launch_tools(
        &instance_id,
        kept(&wrapper).as_deref(),
        kept(&pre_launch).as_deref(),
        kept(&post_exit).as_deref(),
    )
}

#[tauri::command]
#[tracing::instrument(skip(state, notes), err)]
pub fn set_instance_notes(
    state: State<AppState>,
    instance_id: String,
    notes: String,
) -> Result<()> {
    let trimmed = notes.trim();
    state
        .db
        .set_instance_notes(&instance_id, (!trimmed.is_empty()).then_some(trimmed))
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn delete_instance(state: State<'_, AppState>, instance_id: String) -> Result<()> {
    crate::snapshots::ensure_no_pending_restore(&state, &instance_id)?;
    let owned = state
        .db
        .list_instances(&state.files)?
        .into_iter()
        .find(|instance| instance.id == instance_id)
        .map(|instance| std::path::PathBuf::from(instance.dir))
        .filter(|path| {
            is_deletable_instance_dir(
                path,
                &state.paths.versions(),
                &state.paths.minecraft_versions(),
            )
        });
    state.db.delete_instance(&instance_id)?;
    let _ = state.db.delete_instance_link(&instance_id);
    if let Some(path) = owned {
        let _ = state.files.remove_instance_path(&path);
    }
    crate::snapshots::delete_instance_data(&state, &instance_id).await?;
    media::clear_custom_banner(&state.files, &instance_id).await;
    state.media_cache.lock().unwrap().remove(&instance_id);
    state.db.delete_instance_content_files(&instance_id)?;
    tracing::info!("instance deleted");
    Ok(())
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub async fn repair_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<crate::instance_ops::RepairReport> {
    let instance = find_instance(&state, &instance_id)?;
    crate::instance_ops::repair(&app, &state, instance).await
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub async fn duplicate_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Instance> {
    let instance = find_instance(&state, &instance_id)?;
    crate::instance_ops::duplicate(&app, &state, instance).await
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn get_instance_media(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<Option<VersionMedia>> {
    if let Some(cached) = state.media_cache.lock().unwrap().get(&instance_id) {
        return Ok(cached.clone());
    }

    let result = match banners::media_for_instance(&state.files, &state.db, &instance_id) {
        Some(banner) => Some(banner),
        None => {
            let instance = find_instance(&state, &instance_id)?;
            let notes = {
                let cached = state.patch_notes.lock().unwrap().clone();
                match cached {
                    Some(notes) => notes,
                    None => {
                        let notes = media::fetch_notes(&state.network, &state.files).await?;
                        *state.patch_notes.lock().unwrap() = Some(notes.clone());
                        notes
                    }
                }
            };
            media::media_for(&state.network, &state.files, &notes, &instance.version_id).await
        }
    };

    state
        .media_cache
        .lock()
        .unwrap()
        .insert(instance_id, result.clone());
    Ok(result)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn set_instance_banner(
    state: State<'_, AppState>,
    instance_id: String,
    source_path: String,
) -> Result<VersionMedia> {
    find_instance(&state, &instance_id)?;
    let entry = banners::import(&state.files, &state.db, &source_path).await?;
    state
        .db
        .set_instance_banner_id(&instance_id, Some(&entry.id))?;
    state.db.set_instance_cover_screenshot(&instance_id, None)?;
    let media = banners::media_for_instance(&state.files, &state.db, &instance_id)
        .ok_or_else(|| crate::error::Error::other("导入后背景消失了。"))?;
    state
        .media_cache
        .lock()
        .unwrap()
        .insert(instance_id, Some(media.clone()));
    Ok(media)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn list_banner_library(state: State<'_, AppState>) -> Result<Vec<banners::BannerEntry>> {
    banners::list(&state.files, &state.db)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn add_banner_to_library(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<banners::BannerEntry> {
    banners::import(&state.files, &state.db, &source_path).await
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn delete_banner(state: State<'_, AppState>, banner_id: String) -> Result<()> {
    let affected = state.db.banner_users(&banner_id).unwrap_or_default();
    banners::remove(&state.files, &state.db, &banner_id).await?;
    if !affected.is_empty() {
        state.media_cache.lock().unwrap().clear();
    }
    Ok(())
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn apply_banner(
    state: State<'_, AppState>,
    instance_id: String,
    banner_id: String,
) -> Result<VersionMedia> {
    find_instance(&state, &instance_id)?;
    state
        .db
        .set_instance_banner_id(&instance_id, Some(&banner_id))?;
    state.db.set_instance_cover_screenshot(&instance_id, None)?;
    let media = banners::media_for_instance(&state.files, &state.db, &instance_id)
        .ok_or_else(|| crate::error::Error::other("该背景已不在素材库中。"))?;
    state
        .media_cache
        .lock()
        .unwrap()
        .insert(instance_id, Some(media.clone()));
    Ok(media)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn clear_instance_banner(state: State<'_, AppState>, instance_id: String) -> Result<()> {
    state.db.set_instance_banner_id(&instance_id, None)?;
    state.db.set_instance_cover_screenshot(&instance_id, None)?;
    state.db.set_instance_auto_cover(&instance_id, false)?;
    media::clear_custom_banner(&state.files, &instance_id).await;
    state.media_cache.lock().unwrap().remove(&instance_id);
    Ok(())
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn apply_screenshot_cover(
    state: State<'_, AppState>,
    instance_id: String,
    name: String,
) -> Result<VersionMedia> {
    let instance = find_instance(&state, &instance_id)?;
    let path = covers::screenshot_path(&instance, &name)
        .ok_or_else(|| Error::other("找不到这张截图。"))?;
    tracing::debug!(path = %path.display(), "screenshot cover selected");
    state.db.set_instance_banner_id(&instance_id, None)?;
    state
        .db
        .set_instance_cover_screenshot(&instance_id, Some(&name))?;
    let media = banners::media_for_instance(&state.files, &state.db, &instance_id)
        .ok_or_else(|| Error::other("选择截图后背景消失了。"))?;
    state
        .media_cache
        .lock()
        .unwrap()
        .insert(instance_id, Some(media.clone()));
    Ok(media)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn set_instance_auto_cover(
    state: State<'_, AppState>,
    instance_id: String,
    enabled: bool,
) -> Result<()> {
    find_instance(&state, &instance_id)?;
    state.db.set_instance_auto_cover(&instance_id, enabled)?;
    state.media_cache.lock().unwrap().remove(&instance_id);
    Ok(())
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn clear_screenshot_cover(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<()> {
    find_instance(&state, &instance_id)?;
    state.db.set_instance_cover_screenshot(&instance_id, None)?;
    state.media_cache.lock().unwrap().remove(&instance_id);
    Ok(())
}

#[tauri::command]
pub async fn set_instance_logo(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    source_path: String,
) -> Result<String> {
    find_instance(&state, &instance_id)?;
    let _ = banners::import(&state.files, &state.db, &source_path).await;
    let logo = media::set_instance_logo(&state.files, &instance_id, &source_path).await?;
    state.media_cache.lock().unwrap().remove(&instance_id);
    let _ = app.emit("instance:cover", &instance_id);
    Ok(logo)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn apply_logo(
    state: State<'_, AppState>,
    instance_id: String,
    banner_id: String,
) -> Result<String> {
    find_instance(&state, &instance_id)?;
    let record = state
        .db
        .banner(&banner_id)?
        .ok_or_else(|| Error::other("该图片已不在素材库中。"))?;
    if record.kind != "image" {
        return Err(Error::other("图标必须是图片。"));
    }
    let path = banners::library_path(&state.files, &record);
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("png")
        .to_string();
    let bytes = state.files.read_async(&path).await?;
    media::write_logo(&state.files, &instance_id, &extension, &bytes).await
}

#[tauri::command]
pub async fn clear_instance_logo(state: State<'_, AppState>, instance_id: String) -> Result<()> {
    media::clear_instance_logo(&state.files, &instance_id).await;
    Ok(())
}

#[tauri::command]
pub async fn backfill_pack_logos(state: State<'_, AppState>) -> Result<Vec<Instance>> {
    let instances = state.db.list_instances(&state.files)?;

    for instance in &instances {
        if instance.logo.is_some() {
            continue;
        }
        let (Some(provider), Some(project_id)) = (
            instance.pack_provider.as_deref(),
            instance.pack_project_id.as_deref(),
        ) else {
            continue;
        };
        let Ok(provider) = search::Provider::parse(provider) else {
            continue;
        };
        let icon = search::resolve_projects(&state, provider, &[project_id.to_string()])
            .await
            .ok()
            .and_then(|mut list| list.pop())
            .and_then(|summary| summary.icon_url);
        if let Some(icon) = icon {
            media::fetch_instance_logo(&state.network, &state.files, &instance.id, &icon).await;
        }
    }

    state.db.list_instances(&state.files)
}

fn version_jar_exists(state: &AppState, id: &str, depth: u8) -> bool {
    if state
        .files
        .is_file(state.paths.version_jar(id))
        .unwrap_or(false)
    {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let Ok(bytes) = state.files.read(state.paths.version_json(id)) else {
        return false;
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return false;
    };
    let next = json
        .get("jar")
        .or_else(|| json.get("inheritsFrom"))
        .and_then(|v| v.as_str());
    match next {
        Some(next_id) if next_id != id => version_jar_exists(state, next_id, depth - 1),
        _ => false,
    }
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn list_installed_versions(state: State<AppState>) -> Result<Vec<String>> {
    let mut installed = Vec::new();
    let entries = match state.files.read_dir(state.paths.versions()) {
        Ok(entries) => entries,
        Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(installed)
        }
        Err(error) => return Err(error),
    };
    for path in entries {
        let id = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if state
            .files
            .is_file(state.paths.version_json(&id))
            .unwrap_or(false)
            && version_jar_exists(&state, &id, 3)
        {
            installed.push(id);
        }
    }
    for (_, link) in state.db.list_instance_links()? {
        if std::path::Path::new(&link.version_json).is_file() {
            installed.push(link.version_id);
        }
    }
    installed.sort();
    installed.dedup();
    Ok(installed)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn list_versions(
    state: State<'_, AppState>,
    include_snapshots: bool,
) -> Result<Vec<VersionEntry>> {
    let manifest = manifest::fetch(&state.network, &state.files).await?;
    let versions = manifest
        .versions
        .into_iter()
        .filter(|v| include_snapshots || v.kind == "release")
        .collect();
    Ok(versions)
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub async fn install_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<()> {
    let instance = find_instance(&state, &instance_id)?;
    if let Some(link) = state.db.instance_link(&instance.id)? {
        let missing = !std::path::Path::new(&link.version_json).is_file();
        return Err(Error::other(if missing {
            "链接的源版本已不存在，请删除实例后重新链接。"
        } else {
            "此实例是链接实例，由源启动器维护，无需安装。"
        }));
    }
    let task = state.tasks.start(
        &app,
        crate::tasks::TaskKind::GameInstall,
        crate::tasks::TaskSpec {
            title: instance.name.clone(),
            subtitle: Some(format!(
                "{}{}",
                instance.version_id,
                instance
                    .loader
                    .as_deref()
                    .map(|l| format!(" · {l}"))
                    .unwrap_or_default()
            )),
            instance_id: Some(instance.id.clone()),
            ..Default::default()
        },
    )?;

    let result = async {
        let launch_id = match (&instance.loader, &instance.launch_version_id) {
            (Some(_), None) => {
                let id = loaders::install_loader(&app, &state, &instance, &task).await?;
                state.db.set_launch_version(&instance.id, &id)?;
                id
            }
            (_, Some(id)) => id.clone(),
            (None, None) => instance.version_id.clone(),
        };
        install::install_version(&app, &state, &instance.id, &launch_id, &task).await?;
        loaders::materialize_adjuncts(&state, &instance).await?;
        Ok(())
    }
    .await;

    if let Err(error) = &result {
        if instance.launch_version_id.is_none() {
            let _ = state.db.delete_instance_content_files(&instance.id);
            let _ = state.db.delete_instance(&instance.id);
            let _ = state.files.remove_instance_path(&instance.dir);
            tracing::info!(instance_id = %instance.id, %error, "failed install removed instance");
        }
    }
    task.finish(&result);
    if result.is_ok() {
        let network = state.network.clone();
        let files = state.files.clone();
        let auto_id = instance.id.clone();
        let auto_version = instance.version_id.clone();
        tokio::spawn(async move {
            if let Some(logo) =
                crate::meta::media::auto_logo(&network, &files, &auto_id, &auto_version).await
            {
                tracing::info!(instance_id = %auto_id, logo = %logo, "auto logo assigned");
            }
        });
    }
    result
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn get_java_status(
    state: State<'_, AppState>,
    instance_id: String,
) -> Result<JavaStatus> {
    let instance = find_instance(&state, &instance_id)?;
    let version = if let Some(link) = state.db.instance_link(&instance.id)? {
        let roots = crate::paths::VersionRoots::linked(
            std::path::Path::new(&link.root),
            &state.paths.version_roots(),
        );
        install::load_merged_version_from(&state, &roots, &link.version_id).await?
    } else {
        install::load_version_json(&state, &instance.version_id).await?
    };
    let settings = state.db.load_settings()?;
    let choice = java::select_for_instance(&state.files, &instance, &version, &settings).await;
    let required_major = java::install_major_for(&choice.range);
    let ok = choice
        .java
        .as_ref()
        .is_some_and(|value| settings.ignore_java_checks || choice.range.contains(&value.version));

    Ok(JavaStatus {
        required_major,
        required_range: choice.range.label(),
        found: choice.java,
        ok,
    })
}

fn is_deletable_instance_dir(
    path: &Path,
    managed_versions: &Path,
    minecraft_versions: &Path,
) -> bool {
    [managed_versions, minecraft_versions]
        .iter()
        .any(|root| path.starts_with(root) && path != *root)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::is_deletable_instance_dir;

    #[test]
    fn delete_allows_managed_and_portable_instance_dirs() {
        let managed = Path::new("E:/mcl/meta/versions");
        let portable = Path::new("E:/.minecraft/versions");
        assert!(is_deletable_instance_dir(
            Path::new("E:/mcl/meta/versions/1.20.1-forge"),
            managed,
            portable
        ));
        assert!(is_deletable_instance_dir(
            Path::new("E:/.minecraft/versions/Nirvana-0.6-fix2 破晓之日"),
            managed,
            portable
        ));
    }

    #[test]
    fn delete_rejects_external_and_root_paths() {
        let managed = Path::new("E:/mcl/meta/versions");
        let portable = Path::new("E:/.minecraft/versions");
        assert!(!is_deletable_instance_dir(
            Path::new("E:/other/instances/pack"),
            managed,
            portable
        ));
        assert!(!is_deletable_instance_dir(portable, managed, portable));
        assert!(!is_deletable_instance_dir(
            Path::new("E:/.minecraft/versions-backup/pack"),
            managed,
            portable
        ));
    }
}
