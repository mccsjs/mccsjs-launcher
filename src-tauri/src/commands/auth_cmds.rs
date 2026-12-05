use mcl_core::auth::{self, DeviceAuth};
use mcl_core::models::{Account, AccountKind};
use mcl_core::{storage, AppError, AppResult};
use tauri::{AppHandle, Emitter};

#[tauri::command]
#[specta::specta]
pub fn account_list() -> AppResult<Vec<Account>> {
    Ok(storage::load_accounts().accounts)
}

#[tauri::command]
#[specta::specta]
pub fn auth_add_offline(name: String) -> AppResult<Account> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(AppError::new("invalid_name", "名字不能为空"));
    }
    let account = Account {
        uuid: auth::offline_uuid(&name),
        name,
        kind: AccountKind::Offline,
    };
    storage::upsert_account(account.clone())?;
    Ok(account)
}

#[tauri::command]
#[specta::specta]
pub fn auth_logout(uuid: String) -> AppResult<()> {
    auth::delete_session(&uuid)?;
    storage::remove_account(&uuid)
}

#[tauri::command]
#[specta::specta]
pub async fn auth_device_code_start(app: AppHandle) -> AppResult<DeviceAuth> {
    let http = auth::http_client();
    let flow = auth::begin_device_code(&http).await?;
    let info = flow.auth.clone();
    let device_code = flow.device_code;
    let interval = u64::from(info.interval);
    let expires_in = u64::from(info.expires_in);

    tauri::async_runtime::spawn(async move {
        let result = auth::wait_for_login(&http, &device_code, interval, expires_in).await;
        match result {
            Ok(session) => {
                let account = Account {
                    uuid: session.uuid.clone(),
                    name: session.name.clone(),
                    kind: AccountKind::Microsoft,
                };
                let saved = auth::save_session(&session)
                    .and_then(|_| storage::upsert_account(account.clone()));
                match saved {
                    Ok(()) => {
                        let _ = app.emit("auth://complete", account);
                    }
                    Err(e) => {
                        let _ = app.emit("auth://error", e);
                    }
                }
            }
            Err(e) => {
                let _ = app.emit("auth://error", e);
            }
        }
    });

    Ok(info)
}
