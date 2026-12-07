use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, State};

use crate::{
    auth::{
        account::{Account, AccountView},
        microsoft::{self, PollOutcome},
    },
    db::Db,
    error::Result,
    state::AppState,
};

#[derive(Serialize)]
pub struct DeviceCodeInfo {
    pub user_code: String,
    pub verification_uri: String,
    pub message: String,
}

async fn run_auth_flow(
    network: std::sync::Arc<crate::network::NetworkManager>,
    db: Db,
    credentials: crate::credentials::CredentialStore,
    device_code: String,
    interval: u64,
) -> Result<AccountView> {
    let mut interval = interval.max(1);
    let token = loop {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        match microsoft::poll_token(&network, &device_code).await? {
            PollOutcome::Pending => continue,
            PollOutcome::SlowDown => {
                interval += 5;
                continue;
            }
            PollOutcome::Token(token) => break token,
        }
    };

    let mc = microsoft::authenticate_minecraft(&network, &token.access_token).await?;
    let account = Account {
        account_type: crate::auth::account::AccountType::Microsoft,
        api_root: None,
        id: mc.uuid.clone(),
        name: mc.name,
        mc_access_token: mc.access_token,
        refresh_token: token.refresh_token,
        expires_at: chrono::Utc::now().timestamp() + mc.expires_in,
    };

    tracing::info!(account = %account.name, uuid = %account.id, "microsoft sign-in completed");
    db.save_account(&credentials, &account, true)?;
    Ok(AccountView {
        account_type: crate::auth::account::AccountType::Microsoft,
        id: mc.uuid,
        name: account.name,
        active: true,
    })
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn auth_begin(app: AppHandle, state: State<'_, AppState>) -> Result<DeviceCodeInfo> {
    crate::auth::mojang_proxy::detect(&state.network).await;
    let device = microsoft::request_device_code(&state.network).await?;
    tracing::info!(
        verification_uri = %device.verification_uri,
        interval = device.interval,
        "device code issued"
    );
    let info = DeviceCodeInfo {
        user_code: device.user_code.clone(),
        verification_uri: device.verification_uri.clone(),
        message: device.message.clone(),
    };

    let network = state.network.clone();
    let db = state.db.clone();
    let credentials = state.credentials.clone();
    let device_code = device.device_code.clone();
    let interval = device.interval;

    tokio::spawn(async move {
        match run_auth_flow(network, db, credentials, device_code, interval).await {
            Ok(view) => {
                let _ = app.emit(
                    "auth:state",
                    json!({ "status": "success", "account": view }),
                );
            }
            Err(e) => {
                tracing::error!(error = %e, "microsoft sign-in failed");
                let _ = app.emit(
                    "auth:state",
                    json!({ "status": "error", "message": e.to_string() }),
                );
            }
        }
    });

    Ok(info)
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn list_accounts(state: State<AppState>) -> Result<Vec<AccountView>> {
    state.db.list_account_views()
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub fn set_active_account(state: State<AppState>, account_id: String) -> Result<()> {
    if state.db.set_active_account_id(&account_id)? {
        tracing::info!("active account changed");
    }
    Ok(())
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub fn remove_account(state: State<AppState>, account_id: String) -> Result<()> {
    let remaining = state.db.remove_account_metadata(&account_id)?;
    state
        .db
        .delete_account_credentials(&state.credentials, &account_id)?;
    tracing::info!(remaining, "account removed");
    Ok(())
}

#[derive(Serialize)]
pub struct YggdrasilProfileView {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct YggdrasilLoginResult {
    pub server_name: String,
    pub profiles: Vec<YggdrasilProfileView>,
    pub pending_token: String,
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn create_offline_account(state: State<'_, AppState>, name: String) -> Result<AccountView> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::error::Error::other("player name cannot be empty"));
    }
    let id = crate::auth::account::uuid_for_name(name);
    let account = Account {
        account_type: crate::auth::account::AccountType::Offline,
        api_root: None,
        id: id.clone(),
        name: name.to_string(),
        mc_access_token: crate::auth::account::offline_token(name),
        refresh_token: String::new(),
        expires_at: i64::MAX,
    };
    state.db.save_account(&state.credentials, &account, true)?;
    tracing::info!(account = name, uuid = %id, "offline account created");
    Ok(AccountView {
        account_type: crate::auth::account::AccountType::Offline,
        id,
        name: name.to_string(),
        active: true,
    })
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn yggdrasil_begin(
    state: State<'_, AppState>,
    api_root: String,
    username: String,
    password: String,
) -> Result<YggdrasilLoginResult> {
    let api_root = crate::auth::yggdrasil::normalize_api_root(&api_root)?;
    let metadata = crate::auth::yggdrasil::fetch_metadata(&state.network, &api_root).await?;
    let client_token = uuid::Uuid::new_v4().simple().to_string();
    let result = crate::auth::yggdrasil::authenticate(
        &state.network,
        &api_root,
        username.trim(),
        &password,
        &client_token,
    )
    .await?;
    let profiles = result
        .profiles
        .iter()
        .map(|profile| YggdrasilProfileView {
            id: profile.id.clone(),
            name: profile.name.clone(),
        })
        .collect();
    let pending = serde_json::json!({
        "api_root": api_root,
        "server_name": metadata.server_name,
        "access_token": result.access_token,
        "client_token": result.client_token,
        "profiles": result.profiles,
    })
    .to_string();
    Ok(YggdrasilLoginResult {
        server_name: metadata.server_name,
        profiles,
        pending_token: pending,
    })
}

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub fn yggdrasil_finish(
    state: State<'_, AppState>,
    pending: String,
    profile_id: String,
) -> Result<AccountView> {
    #[derive(Deserialize)]
    struct Pending {
        api_root: String,
        access_token: String,
        client_token: String,
        profiles: Vec<crate::auth::yggdrasil::Profile>,
    }
    let pending: Pending = serde_json::from_str(&pending)
        .map_err(|e| crate::error::Error::other(format!("invalid login state: {e}")))?;
    let profile = pending
        .profiles
        .into_iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| crate::error::Error::other("character not found"))?;
    let account = Account {
        account_type: crate::auth::account::AccountType::Yggdrasil,
        api_root: Some(pending.api_root),
        id: profile.id.clone(),
        name: profile.name.clone(),
        mc_access_token: pending.access_token,
        refresh_token: pending.client_token,
        expires_at: i64::MAX,
    };
    state.db.save_account(&state.credentials, &account, true)?;
    tracing::info!(account = %profile.name, uuid = %profile.id, "yggdrasil sign-in completed");
    Ok(AccountView {
        account_type: crate::auth::account::AccountType::Yggdrasil,
        id: profile.id,
        name: profile.name,
        active: true,
    })
}
