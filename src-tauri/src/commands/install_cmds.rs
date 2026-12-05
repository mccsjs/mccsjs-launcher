use std::collections::HashSet;

use mcl_core::events::TaskProgress;
use mcl_core::meta;
use mcl_core::models::VersionSummary;
use mcl_core::{install, storage, AppResult};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::jobs::JobRegistry;

#[tauri::command]
#[specta::specta]
pub fn versions_installed() -> AppResult<Vec<VersionSummary>> {
    Ok(meta::installed_versions())
}

#[tauri::command]
#[specta::specta]
pub async fn versions_remote() -> AppResult<Vec<VersionSummary>> {
    let http = mcl_core::auth::http_client();
    let manifest = meta::fetch_manifest(&http).await?;
    let installed: HashSet<String> = meta::installed_versions()
        .into_iter()
        .map(|version| version.id)
        .collect();
    Ok(manifest
        .versions
        .into_iter()
        .map(|version| VersionSummary {
            installed: installed.contains(&version.id),
            id: version.id,
            version_type: version.version_type,
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn install_version(
    app: AppHandle,
    registry: State<'_, JobRegistry>,
    version_id: String,
) -> AppResult<()> {
    let job_id = format!("install:{version_id}");
    let cancel = registry.register(&job_id);
    let settings = storage::load_config();
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let client = mcl_core::auth::http_client();
        let emit_app = app_handle.clone();
        let emit_id = job_id.clone();
        let result = install::install_version(
            &client,
            &version_id,
            settings.download_concurrency.max(1) as usize,
            cancel,
            move |progress| {
                let _ = emit_app.emit(
                    "task://progress",
                    TaskProgress {
                        id: emit_id.clone(),
                        stage: format!("下载 {}/{}", progress.done, progress.total),
                        current: progress.bytes_done,
                        total: progress.bytes_total,
                    },
                );
            },
        )
        .await;
        app_handle.state::<JobRegistry>().finish(&job_id);
        match result {
            Ok(()) => {
                let _ = app_handle.emit(
                    "task://done",
                    serde_json::json!({ "id": job_id, "ok": true, "message": "" }),
                );
            }
            Err(err) => {
                let _ = app_handle.emit(
                    "task://done",
                    serde_json::json!({ "id": job_id, "ok": false, "message": err.message }),
                );
            }
        }
    });
    Ok(())
}
