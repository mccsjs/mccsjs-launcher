use mcl_core::events::TaskProgress;
use mcl_core::models::{Account, AccountKind};
use mcl_core::{auth, instances, java, launch, storage, AppError, AppResult};
use tauri::{AppHandle, Emitter, State};

use crate::jobs::JobRegistry;

#[tauri::command]
#[specta::specta]
pub async fn launch_game(
    app: AppHandle,
    registry: State<'_, JobRegistry>,
    version_id: String,
) -> AppResult<u32> {
    instances::validate_version_id(&version_id)?;
    let loaded = mcl_core::meta::load_installed_version(&version_id)?;
    let version = loaded.json;
    let base_version = loaded.base_id;

    let accounts = storage::load_accounts();
    let active_id = accounts
        .active
        .ok_or_else(|| AppError::new("launch", "请先登录账户"))?;
    let account = accounts
        .accounts
        .into_iter()
        .find(|item| item.uuid == active_id)
        .ok_or_else(|| AppError::new("launch", "账户不存在"))?;
    let Account {
        uuid: account_uuid,
        name: player_name,
        kind,
    } = account;

    let settings = storage::load_config();
    let http = auth::http_client();
    let (uuid, access_token, user_type) = match kind {
        AccountKind::Microsoft => {
            let session = auth::load_session(&account_uuid)?
                .ok_or_else(|| AppError::new("launch", "请重新登录"))?;
            let (_, mc_token) = auth::refresh_session(&http, &session).await?;
            (session.uuid, mc_token, "msa".to_string())
        }
        AccountKind::Offline => (account_uuid.clone(), "0".to_string(), "legacy".to_string()),
    };

    let required = version
        .java_version
        .as_ref()
        .and_then(|j| j.major_version)
        .unwrap_or(8);
    let component = version
        .java_version
        .as_ref()
        .and_then(|j| j.component.clone());

    let java_job = format!("java:{version_id}");
    let cancel = registry.register(&java_job);
    let emit_app = app.clone();
    let emit_id = java_job.clone();
    let java_result = java::ensure_java(
        &http,
        required,
        component.as_deref(),
        settings.download_concurrency.max(1) as usize,
        cancel,
        move |progress| {
            let _ = emit_app.emit(
                "task://progress",
                TaskProgress {
                    id: emit_id.clone(),
                    stage: format!("Java {}/{}", progress.done, progress.total),
                    current: progress.bytes_done,
                    total: progress.bytes_total,
                },
            );
        },
    )
    .await;
    registry.finish(&java_job);
    let java_runtime = java_result?;

    let options = launch::LaunchOptions {
        version_id: version_id.clone(),
        base_version,
        java: java_runtime.path,
        memory_mb: settings.memory_mb,
        player_name,
        uuid,
        access_token,
        user_type,
    };

    let app_handle = app.clone();
    let exit_id = version_id.clone();
    let handle = launch::launch(&version, &options, move |code| {
        let _ = app_handle.emit(
            "launch://exited",
            serde_json::json!({ "versionId": exit_id, "code": code }),
        );
    })?;
    Ok(handle.pid)
}

#[tauri::command]
#[specta::specta]
pub fn task_cancel(registry: State<'_, JobRegistry>, id: String) -> AppResult<()> {
    registry.cancel(&id)
}
