use tauri::State;

use crate::{error::Result, state::AppState, tasks::TaskKind};

#[tauri::command]
pub fn list_tasks(state: State<AppState>) -> Vec<crate::tasks::Task> {
    state.tasks.list()
}

#[tauri::command]
pub fn clear_finished_tasks(state: State<AppState>) {
    state.tasks.clear_finished();
}

#[tauri::command]
pub fn cancel_task(state: State<AppState>, task_id: String) -> bool {
    state.tasks.cancel(&task_id)
}

fn sweep_partials(files: &crate::files::FileManager, dir: &std::path::Path) -> usize {
    let Ok(entries) = files.read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for path in entries {
        if files
            .metadata(&path)
            .is_ok_and(|metadata| metadata.is_dir())
        {
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".mccsjs-import-"))
            {
                if files.remove_managed_dir_all_if_exists(&path).is_ok() {
                    removed += 1;
                }
            } else {
                removed += sweep_partials(files, &path);
            }
        } else if path.extension().is_some_and(|e| e == "part")
            && files.remove_file_if_exists(&path).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

#[tauri::command]
pub fn recover_interrupted(state: State<AppState>) -> Result<Vec<crate::db::PendingOperation>> {
    let pending = state.db.pending_operations()?;
    let removed_partials = sweep_partials(&state.files, &state.paths.root);
    if removed_partials > 0 {
        tracing::info!(removed_partials, "removed interrupted download files");
    }
    if pending.is_empty() {
        return Ok(Vec::new());
    }

    // 中断的整合包实例保留磁盘内容，任务可在「下载」页重试
    for op in &pending {
        if op.kind == TaskKind::ModpackInstall {
            tracing::info!(task = %op.title, "interrupted modpack install kept for retry");
        }
    }

    state.db.clear_pending_operations()?;
    Ok(pending)
}

#[tauri::command]
#[tracing::instrument(skip(app, state), err)]
pub async fn retry_task(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<()> {
    let (kind, payload) = state.db.task_record(&task_id)?.ok_or_else(|| {
        crate::error::Error::NotFound(format!("任务 {task_id}"))
    })?;
    let payload = payload.ok_or_else(|| crate::error::Error::other("此任务不支持重试。"))?;
    match kind {
        TaskKind::ModpackInstall => {
            let prepared = crate::packs::prepare_retry_import(&app, &state, &payload).await?;
            crate::commands::pack_commands::finish_import_in_background(&app, prepared);
            Ok(())
        }
        other => Err(crate::error::Error::other(format!(
            "{} 任务不支持重试。",
            other.as_str()
        ))),
    }
}
