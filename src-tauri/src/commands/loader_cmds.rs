use mcl_core::download::DownloadProgress;
use mcl_core::events::TaskProgress;
use mcl_core::{auth, install, loader, storage, AppResult};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::jobs::JobRegistry;

fn progress_emitter(app: AppHandle, id: String) -> impl FnMut(DownloadProgress) + Send + 'static {
    move |progress| {
        let _ = app.emit(
            "task://progress",
            TaskProgress {
                id: id.clone(),
                stage: format!("下载 {}/{}", progress.done, progress.total),
                current: progress.bytes_done,
                total: progress.bytes_total,
            },
        );
    }
}

#[tauri::command]
#[specta::specta]
pub async fn loaders_versions(kind: String, game_version: String) -> AppResult<Vec<String>> {
    let client = auth::http_client();
    loader::loader_versions(&client, &kind, &game_version).await
}

#[tauri::command]
#[specta::specta]
pub async fn loader_install(
    app: AppHandle,
    registry: State<'_, JobRegistry>,
    kind: String,
    game_version: String,
    loader_version: String,
) -> AppResult<String> {
    let instance = loader::instance_id(&kind, &game_version, &loader_version)?;
    let job_id = format!("install:{game_version}");
    let cancel = registry.register(&job_id);
    let settings = storage::load_config();
    let concurrency = settings.download_concurrency.max(1) as usize;
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let client = auth::http_client();
        let result = async {
            install::install_version(
                &client,
                &game_version,
                concurrency,
                cancel.clone(),
                progress_emitter(app_handle.clone(), job_id.clone()),
            )
            .await?;
            loader::install_loader(
                &client,
                &kind,
                &game_version,
                &loader_version,
                concurrency,
                cancel,
                progress_emitter(app_handle.clone(), job_id.clone()),
            )
            .await
        }
        .await;
        app_handle.state::<JobRegistry>().finish(&job_id);
        let (ok, message) = match result {
            Ok(_) => (true, String::new()),
            Err(err) => (false, err.message),
        };
        let _ = app_handle.emit(
            "task://done",
            serde_json::json!({ "id": job_id, "ok": ok, "message": message }),
        );
    });
    Ok(instance)
}
