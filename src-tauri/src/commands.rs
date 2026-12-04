//! 命令层

use crate::auth::{callback, microsoft, offline, yggdrasil, AuthOutcome};
use crate::curseforge;
use crate::install;
use crate::install::manifest::VersionSummary;
use crate::resource::{self, ResourceKind};
use crate::model::{Account, AccountKind, AccountStatus, AppSnapshot, Instance, LauncherData};
use crate::store;
use crate::vault;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::State;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// 一次等待中的登录
enum LoginKind {
    Browser,
    Device {
        device_code: String,
        client_id: String,
        expires_at: u64,
    },
}

enum LoginState {
    Waiting,
    Ready(Box<AuthOutcome>),
    Failed(String),
}

struct PendingLogin {
    kind: LoginKind,
    state: LoginState,
}

pub struct LauncherState {
    pub data_directory: PathBuf,
    pub data: Arc<Mutex<LauncherData>>,
    logins: Arc<Mutex<HashMap<String, PendingLogin>>>,
    install_progress: install::ProgressMap,
    install_cancel: install::CancelSet,
}

impl LauncherState {
    pub fn new(data_directory: PathBuf, data: LauncherData) -> Self {
        Self {
            data_directory,
            data: Arc::new(Mutex::new(data)),
            logins: Arc::new(Mutex::new(HashMap::new())),
            install_progress: Arc::new(Mutex::new(HashMap::new())),
            install_cancel: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn snapshot(&self) -> Result<AppSnapshot, String> {
        let data = self
            .data
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;
        Ok(AppSnapshot {
            data_directory: self.data_directory.to_string_lossy().into_owned(),
            game_directory: data.game_directory.clone(),
            selected_instance_id: data.selected_instance_id.clone(),
            instances: data.instances.clone(),
            accounts: data.accounts.clone(),
            selected_account_id: data.selected_account_id.clone(),
            microsoft_login_ready: !microsoft::effective_client_id(&data.microsoft_client_id).is_empty(),
            microsoft_client_id: data.microsoft_client_id.clone(),
        })
    }

    fn save(&self, data: &LauncherData) -> Result<(), String> {
        store::persist(&self.data_directory.join("launcher.json"), data)
    }

    /// 提交认证结果
    fn commit_account(&self, outcome: AuthOutcome) -> Result<AppSnapshot, String> {
        let AuthOutcome { account, secret } = outcome;

        if secret.access_token.is_some()
            || secret.refresh_token.is_some()
            || secret.client_token.is_some()
        {
            vault::save(&account.id, &secret)?;
        }

        let mut data = self
            .data
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;

        let mut next = data.clone();
        match next.accounts.iter_mut().find(|item| item.id == account.id) {
            Some(existing) => {
                let added_at = existing.added_at;
                *existing = account.clone();
                existing.added_at = added_at;
            }
            None => next.accounts.insert(0, account.clone()),
        }
        next.selected_account_id = Some(account.id.clone());
        self.save(&next)?;
        *data = next;
        drop(data);
        self.snapshot()
    }
}

fn make_id() -> (String, u64) {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    (format!("instance-{millis}-{seq}"), millis)
}

fn safe_name(value: &str) -> Result<String, String> {
    let name = value.trim();
    if name.is_empty() {
        return Err("请填写实例名称".to_string());
    }
    if name.chars().count() > 28 {
        return Err("实例名称不能超过 28 个字符".to_string());
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("实例名称包含无效字符".to_string());
    }
    Ok(name.to_string())
}

fn color_for(index: usize) -> &'static str {
    ["#7b9b67", "#698da1", "#bf8d5e", "#8c7e9d"][index % 4]
}

// 实例

#[tauri::command]
pub fn get_app_state(state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    state.snapshot()
}

#[tauri::command]
pub fn create_instance(
    name: String,
    version: String,
    loader: String,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let name = safe_name(&name)?;
    let version = version.trim().to_string();
    if version.is_empty()
        || version.len() > 32
        || version
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || ".-_".contains(c)))
    {
        return Err("请选择有效的 Minecraft 版本".to_string());
    }
    let allowed_loaders = ["原版", "Fabric", "Forge", "NeoForge", "Quilt"];
    if !allowed_loaders.contains(&loader.as_str()) {
        return Err("不支持的模组加载器".to_string());
    }

    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let (id, created_at) = make_id();
    let instance_path = PathBuf::from(&data.game_directory).join("instances").join(&id);
    fs::create_dir_all(&instance_path).map_err(|e| format!("无法创建实例目录：{e}"))?;
    let instance = crate::model::Instance {
        id: id.clone(),
        name,
        version,
        loader,
        color: color_for(data.instances.len()).to_string(),
        created_at,
        game_directory: instance_path.to_string_lossy().into_owned(),
        installed: false,
    };
    let mut next = data.clone();
    next.instances.insert(0, instance);
    next.selected_instance_id = Some(id);
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

#[tauri::command]
pub fn select_instance(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    if !data.instances.iter().any(|instance| instance.id == id) {
        return Err("找不到这个实例".to_string());
    }
    let mut next = data.clone();
    next.selected_instance_id = Some(id);
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

#[tauri::command]
pub fn delete_instance(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(index) = data.instances.iter().position(|instance| instance.id == id) else {
        return Err("找不到这个实例".to_string());
    };
    // 只删记录与空目录
    let mut next = data.clone();
    let instance = next.instances.remove(index);
    if next.selected_instance_id.as_deref() == Some(&id) {
        next.selected_instance_id = next.instances.first().map(|item| item.id.clone());
    }
    state.save(&next)?;
    *data = next;
    let directory = PathBuf::from(instance.game_directory);
    if directory.is_dir()
        && fs::read_dir(&directory)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false)
    {
        let _ = fs::remove_dir(directory);
    }
    drop(data);
    state.snapshot()
}

#[tauri::command]
pub fn set_game_directory(path: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let value = path.trim();
    if value.is_empty() {
        return Err("请选择游戏目录".to_string());
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err("游戏目录必须是绝对路径".to_string());
    }
    fs::create_dir_all(&path).map_err(|e| format!("无法创建游戏目录：{e}"))?;
    let canonical = fs::canonicalize(&path).unwrap_or(path);
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let mut next = data.clone();
    next.game_directory = canonical.to_string_lossy().into_owned();
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

// 账户

#[tauri::command]
pub fn set_microsoft_client_id(
    client_id: String,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let value = client_id.trim().to_string();
    if !value.is_empty() {
        microsoft::validate_client_id(&value)?;
    }
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let mut next = data.clone();
    next.microsoft_client_id = value;
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginLoginResponse {
    /// 登录方式
    pub mode: &'static str,
    pub session_id: String,
    pub auth_url: Option<String>,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub expires_in: Option<u64>,
    pub interval: Option<u64>,
}

#[tauri::command]
pub async fn begin_microsoft_login(
    prefer: Option<String>,
    state: State<'_, LauncherState>,
) -> Result<BeginLoginResponse, String> {
    let client_id = {
        let data = state
            .data
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;
        microsoft::effective_client_id(&data.microsoft_client_id)
    };
    if client_id.is_empty() {
        return Err("还没有配置微软应用 ID".to_string());
    }

    // 优先浏览器，失败退设备码
    if prefer.as_deref() != Some("device") {
        if let Some(response) = start_browser_login(&state, &client_id) {
            return Ok(response);
        }
    }

    let (device_code, prompt) = microsoft::begin(&client_id).await?;
    let session_id = uuid::Uuid::new_v4().to_string();
    state
        .logins
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .insert(
            session_id.clone(),
            PendingLogin {
                kind: LoginKind::Device {
                    device_code,
                    client_id,
                    expires_at: crate::now_seconds() + prompt.expires_in,
                },
                state: LoginState::Waiting,
            },
        );

    Ok(BeginLoginResponse {
        mode: "device",
        session_id,
        auth_url: None,
        user_code: Some(prompt.user_code),
        verification_uri: Some(prompt.verification_uri),
        expires_in: Some(prompt.expires_in),
        interval: Some(prompt.interval),
    })
}

fn start_browser_login(state: &LauncherState, client_id: &str) -> Option<BeginLoginResponse> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let mut listeners = vec![listener];
    // v6 也监听
    if let Ok(v6) = std::net::TcpListener::bind(("::1", port)) {
        listeners.push(v6);
    }

    let session_id = uuid::Uuid::new_v4().to_string();
    let state_token = uuid::Uuid::new_v4().to_string();
    let verifier = microsoft::new_verifier();
    let login = microsoft::build_browser_login(client_id, port, &state_token, &verifier);

    state.logins.lock().ok()?.insert(
        session_id.clone(),
        PendingLogin {
            kind: LoginKind::Browser,
            state: LoginState::Waiting,
        },
    );

    let logins = state.logins.clone();
    let session = session_id.clone();
    let redirect_uri = login.redirect_uri.clone();
    let task_client_id = client_id.to_string();
    tauri::async_runtime::spawn(async move {
        let result = match callback::wait_for_code(listeners, &state_token).await {
            Ok(code) => {
                microsoft::exchange_code(&task_client_id, &code, &verifier, &redirect_uri).await
            }
            Err(message) => Err(message),
        };
        if let Ok(mut guard) = logins.lock() {
            if let Some(item) = guard.get_mut(&session) {
                item.state = match result {
                    Ok(outcome) => LoginState::Ready(Box::new(outcome)),
                    Err(message) => LoginState::Failed(message),
                };
            }
        }
    });

    Some(BeginLoginResponse {
        mode: "browser",
        session_id,
        auth_url: Some(login.auth_url),
        user_code: None,
        verification_uri: None,
        expires_in: Some(300),
        interval: Some(2),
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollLoginResponse {
    /// 轮询状态
    pub state: &'static str,
    pub message: Option<String>,
    pub snapshot: Option<AppSnapshot>,
}

fn poll_failed(message: &str) -> PollLoginResponse {
    PollLoginResponse {
        state: "failed",
        message: Some(message.to_string()),
        snapshot: None,
    }
}

#[tauri::command]
pub async fn poll_microsoft_login(
    session_id: String,
    state: State<'_, LauncherState>,
) -> Result<PollLoginResponse, String> {
    enum Next {
        Wait,
        Device {
            client_id: String,
            device_code: String,
            expires_at: u64,
        },
        Done(Box<AuthOutcome>),
        Failed(String),
    }

    let next = {
        let mut logins = state
            .logins
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;
        let Some(item) = logins.get_mut(&session_id) else {
            return Ok(poll_failed("登录会话已结束，请重新开始"));
        };
        match std::mem::replace(&mut item.state, LoginState::Waiting) {
            LoginState::Ready(outcome) => {
                logins.remove(&session_id);
                Next::Done(outcome)
            }
            LoginState::Failed(message) => {
                logins.remove(&session_id);
                Next::Failed(message)
            }
            LoginState::Waiting => match &item.kind {
                LoginKind::Device {
                    client_id,
                    device_code,
                    expires_at,
                } => Next::Device {
                    client_id: client_id.clone(),
                    device_code: device_code.clone(),
                    expires_at: *expires_at,
                },
                LoginKind::Browser => Next::Wait,
            },
        }
    };

    match next {
        Next::Wait => Ok(PollLoginResponse {
            state: "pending",
            message: None,
            snapshot: None,
        }),
        Next::Done(outcome) => {
            let snapshot = state.commit_account(*outcome)?;
            Ok(PollLoginResponse {
                state: "done",
                message: None,
                snapshot: Some(snapshot),
            })
        }
        Next::Failed(message) => Ok(poll_failed(&message)),
        Next::Device {
            client_id,
            device_code,
            expires_at,
        } => {
            if crate::now_seconds() > expires_at {
                let _ = state.logins.lock().map(|mut map| map.remove(&session_id));
                return Ok(poll_failed("登录码已过期，请重新开始登录"));
            }
            match microsoft::poll(&client_id, &device_code).await {
                microsoft::PollResult::Pending => Ok(PollLoginResponse {
                    state: "pending",
                    message: None,
                    snapshot: None,
                }),
                microsoft::PollResult::SlowDown => Ok(PollLoginResponse {
                    state: "slow",
                    message: None,
                    snapshot: None,
                }),
                microsoft::PollResult::Ready(outcome) => {
                    let _ = state.logins.lock().map(|mut map| map.remove(&session_id));
                    let snapshot = state.commit_account(*outcome)?;
                    Ok(PollLoginResponse {
                        state: "done",
                        message: None,
                        snapshot: Some(snapshot),
                    })
                }
                microsoft::PollResult::Failed(message) => {
                    let _ = state.logins.lock().map(|mut map| map.remove(&session_id));
                    Ok(poll_failed(&message))
                }
            }
        }
    }
}

#[tauri::command]
pub fn cancel_microsoft_login(session_id: String, state: State<'_, LauncherState>) -> Result<(), String> {
    state
        .logins
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .remove(&session_id);
    Ok(())
}

#[tauri::command]
pub fn login_offline(name: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let outcome = offline::login(&name)?;
    state.commit_account(outcome)
}

#[tauri::command]
pub async fn login_third_party(
    server: String,
    username: String,
    password: String,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let outcome = yggdrasil::authenticate(&server, &username, &password).await?;
    state.commit_account(outcome)
}

#[tauri::command]
pub fn select_account(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    if !data.accounts.iter().any(|account| account.id == id) {
        return Err("找不到这个账户".to_string());
    }
    let mut next = data.clone();
    next.selected_account_id = Some(id);
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

#[tauri::command]
pub fn remove_account(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(index) = data.accounts.iter().position(|account| account.id == id) else {
        return Err("找不到这个账户".to_string());
    };
    let mut next = data.clone();
    next.accounts.remove(index);
    if next.selected_account_id.as_deref() == Some(&id) {
        next.selected_account_id = next.accounts.first().map(|item| item.id.clone());
    }
    state.save(&next)?;
    *data = next;
    drop(data);
    // 凭据清理失败不阻断
    if let Err(message) = vault::remove(&id) {
        return Err(format!("账户已移除，但系统凭据没能清理干净：{message}"));
    }
    state.snapshot()
}

#[tauri::command]
pub async fn refresh_account(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let (account, client_id) = {
        let data = state
            .data
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;
        let Some(account) = data.accounts.iter().find(|item| item.id == id).cloned() else {
            return Err("找不到这个账户".to_string());
        };
        (account, microsoft::effective_client_id(&data.microsoft_client_id))
    };

    let secret = vault::load(&id)?.unwrap_or_default();

    let outcome = match account.kind {
        AccountKind::Offline => {
            return Ok(state.snapshot()?);
        }
        AccountKind::Microsoft => {
            if client_id.is_empty() {
                return Err("请先填写微软应用 ID".to_string());
            }
            let refresh_token = secret
                .refresh_token
                .as_deref()
                .ok_or_else(|| "缺少刷新凭据，请重新登录".to_string())?;
            microsoft::refresh(&client_id, refresh_token).await?
        }
        AccountKind::ThirdParty => {
            let root = account
                .provider
                .as_deref()
                .ok_or_else(|| "账户缺少认证服务器地址，请重新登录".to_string())?;
            yggdrasil::refresh(root, &secret).await?
        }
    };

    state.commit_account(outcome)
}

#[tauri::command]
pub async fn list_versions(state: State<'_, LauncherState>) -> Result<Vec<VersionSummary>, String> {
    install::manifest::versions(&state.data_directory).await
}

#[tauri::command]
pub fn start_install(
    id: String,
    state: State<'_, LauncherState>,
) -> Result<install::InstallProgress, String> {
    let instance = {
        let data = state
            .data
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;
        data.instances
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .ok_or_else(|| "找不到这个实例".to_string())?
    };

    if let Ok(mut set) = state.install_cancel.lock() {
        set.remove(&id);
    }
    let initial = install::InstallProgress {
        stage: "准备".to_string(),
        done: 0,
        total: 0,
        message: String::new(),
    };
    if let Ok(mut map) = state.install_progress.lock() {
        map.insert(id.clone(), initial.clone());
    }

    let data = state.data.clone();
    let progress = state.install_progress.clone();
    let cancel = state.install_cancel.clone();
    let data_directory = state.data_directory.clone();
    let game_directory = PathBuf::from(&instance.game_directory);
    let install_id = id.clone();

    tauri::async_runtime::spawn(async move {
        let result = install::install(
            &data_directory,
            &game_directory,
            &instance,
            progress.clone(),
            cancel.clone(),
        )
        .await;
        if let Ok(mut set) = cancel.lock() {
            set.remove(&install_id);
        }
        match result {
            Ok(()) => {
                if let Ok(mut guard) = data.lock() {
                    if let Some(item) = guard.instances.iter_mut().find(|item| item.id == install_id) {
                        item.installed = true;
                    }
                    let next = guard.clone();
                    drop(guard);
                    let _ = crate::store::persist(&data_directory.join("launcher.json"), &next);
                }
            }
            Err(message) => {
                if let Ok(mut map) = progress.lock() {
                    map.insert(
                        install_id,
                        install::InstallProgress {
                            stage: "failed".to_string(),
                            done: 0,
                            total: 0,
                            message,
                        },
                    );
                }
            }
        }
    });

    Ok(initial)
}

#[tauri::command]
pub fn get_install_progress(
    id: String,
    state: State<'_, LauncherState>,
) -> Result<Option<install::InstallProgress>, String> {
    Ok(state
        .install_progress
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .get(&id)
        .cloned())
}

#[tauri::command]
pub fn cancel_install(id: String, state: State<'_, LauncherState>) -> Result<(), String> {
    state
        .install_cancel
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .insert(id);
    Ok(())
}

fn instance_for(id: &str, state: &LauncherState) -> Result<Instance, String> {
    state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .instances
        .iter()
        .find(|item| item.id == id)
        .cloned()
        .ok_or_else(|| "找不到这个实例".to_string())
}

#[tauri::command]
pub async fn search_resources(
    query: String,
    kind: String,
    sort: Option<String>,
    offset: Option<u32>,
    version: Option<String>,
    loader: Option<String>,
) -> Result<resource::SearchResult, String> {
    resource::search(
        &query,
        ResourceKind::from_str(&kind),
        sort.as_deref().unwrap_or("downloads"),
        offset.unwrap_or(0),
        version.as_deref(),
        loader.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn install_resource(
    instance_id: String,
    project_id: String,
    kind: String,
    state: State<'_, LauncherState>,
) -> Result<Vec<String>, String> {
    let instance = instance_for(&instance_id, &state)?;
    let directory = PathBuf::from(&instance.game_directory);
    let category = ResourceKind::from_str(&kind);
    resource::install(
        &directory,
        &project_id,
        category,
        &instance.version,
        &instance.loader,
    )
    .await
}

#[tauri::command]
pub fn list_installed_resources(
    instance_id: String,
    kind: String,
    state: State<'_, LauncherState>,
) -> Result<Vec<resource::InstalledResource>, String> {
    let instance = instance_for(&instance_id, &state)?;
    resource::installed(&PathBuf::from(&instance.game_directory), ResourceKind::from_str(&kind))
}

#[tauri::command]
pub fn remove_resource(
    instance_id: String,
    kind: String,
    name: String,
    state: State<'_, LauncherState>,
) -> Result<(), String> {
    let instance = instance_for(&instance_id, &state)?;
    resource::remove(&PathBuf::from(&instance.game_directory), ResourceKind::from_str(&kind), &name)
}

#[tauri::command]
pub fn set_curseforge_key(key: String) -> Result<(), String> {
    curseforge::save_key(&key)
}

#[tauri::command]
pub fn has_curseforge_key() -> bool {
    curseforge::has_key()
}

#[tauri::command]
pub async fn search_curseforge(
    query: String,
    kind: String,
    offset: Option<u32>,
    version: Option<String>,
) -> Result<curseforge::SearchResult, String> {
    let key = curseforge::configured_key().ok_or_else(|| "还没有配置 CurseForge API Key".to_string())?;
    curseforge::search(&key, &query, ResourceKind::from_str(&kind), offset.unwrap_or(0), version.as_deref()).await
}

#[tauri::command]
pub async fn install_curseforge(
    instance_id: String,
    project_id: u32,
    kind: String,
    state: State<'_, LauncherState>,
) -> Result<Vec<String>, String> {
    let key = curseforge::configured_key().ok_or_else(|| "还没有配置 CurseForge API Key".to_string())?;
    let instance = instance_for(&instance_id, &state)?;
    curseforge::install(
        &key,
        &PathBuf::from(&instance.game_directory),
        project_id,
        ResourceKind::from_str(&kind),
        &instance.version,
        &instance.loader,
    )
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDetail {
    pub description: String,
    pub gallery: Vec<String>,
    pub team: Vec<String>,
    pub versions: Vec<String>,
    pub dependencies: Vec<String>,
}

#[tauri::command]
pub async fn resource_detail(
    source: String,
    project_id: String,
) -> Result<ResourceDetail, String> {
    let client = crate::auth::http_client()?;
    let mut detail = ResourceDetail {
        description: String::new(),
        gallery: Vec::new(),
        team: Vec::new(),
        versions: Vec::new(),
        dependencies: Vec::new(),
    };

    if source == "curseforge" {
        let key = curseforge::configured_key()
            .ok_or_else(|| "还没有配置 CurseForge API Key".to_string())?;
        let meta: serde_json::Value = client
            .get(format!("https://api.curseforge.com/v1/mods/{project_id}"))
            .header("x-api-key", key.clone())
            .send()
            .await
            .map_err(|e| crate::auth::network_error("读取项目信息", e))?
            .json()
            .await
            .map_err(|e| format!("项目信息无法解析：{e}"))?;
        let data = meta.get("data").unwrap_or(&meta);
        detail.description = data
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        detail.team = data
            .get("authors")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|a| a.get("name").and_then(|v| v.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        detail.gallery = data
            .get("attachments")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|a| a.get("url").and_then(|v| v.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let files: serde_json::Value = client
            .get(format!("https://api.curseforge.com/v1/mods/{project_id}/files?pageSize=20"))
            .header("x-api-key", key)
            .send()
            .await
            .map_err(|e| crate::auth::network_error("读取版本列表", e))?
            .json()
            .await
            .map_err(|e| format!("版本列表无法解析：{e}"))?;
        if let Some(list) = files.get("data").and_then(|v| v.as_array()) {
            for file in list {
                if let Some(name) = file.get("displayName").and_then(|v| v.as_str()) {
                    detail.versions.push(name.to_string());
                }
            }
        }
    } else {
        let meta: serde_json::Value = client
            .get(format!("https://api.modrinth.com/v2/project/{project_id}"))
            .send()
            .await
            .map_err(|e| crate::auth::network_error("读取项目信息", e))?
            .json()
            .await
            .map_err(|e| format!("项目信息无法解析：{e}"))?;
        detail.description = meta
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        detail.gallery = meta
            .get("gallery")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|item| {
                        item.get("url")
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                            .or_else(|| item.as_str().map(str::to_string))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let members: serde_json::Value = client
            .get(format!("https://api.modrinth.com/v2/project/{project_id}/members"))
            .send()
            .await
            .map_err(|e| crate::auth::network_error("读取团队信息", e))?
            .json()
            .await
            .unwrap_or_default();
        detail.team = members
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|item| item.get("username").and_then(|v| v.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
    }

    Ok(detail)
}

#[tauri::command]
pub async fn resource_versions(source: String, project_id: String) -> Result<Vec<String>, String> {
    let client = crate::auth::http_client()?;
    let url = if source == "curseforge" {
        format!("https://api.curseforge.com/v1/mods/{project_id}/files?pageSize=20")
    } else {
        format!("https://api.modrinth.com/v2/project/{project_id}/version?limit=20")
    };
    let mut request = client.get(&url);
    if source == "curseforge" {
        let key = curseforge::configured_key()
            .ok_or_else(|| "还没有配置 CurseForge API Key".to_string())?;
        request = request.header("x-api-key", key);
    }
    let response = request
        .send()
        .await
        .map_err(|e| crate::auth::network_error("读取版本列表", e))?;
    if !response.status().is_success() {
        return Err(format!("读取版本列表失败 HTTP {}", response.status().as_u16()));
    }
    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("版本列表无法解析：{e}"))?;
    let items = value
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array());
    Ok(items
        .map(|list| {
            list.iter()
                .filter_map(|item| {
                    item.get("displayName")
                        .or_else(|| item.get("version_number"))
                        .and_then(|v| v.as_str())
                        .map(|v| v.to_string())
                })
                .collect()
        })
        .unwrap_or_default())
}

/// 校正账户状态
pub fn reconcile_status(accounts: &mut [Account]) {
    for account in accounts.iter_mut() {
        if account.kind == AccountKind::Offline {
            account.status = AccountStatus::Ready;
            continue;
        }
        account.status = match vault::load(&account.id) {
            Ok(Some(secret)) if secret.access_token.is_some() || secret.refresh_token.is_some() => {
                if secret.is_expired() {
                    AccountStatus::Expired
                } else {
                    AccountStatus::Ready
                }
            }
            Ok(Some(_)) => AccountStatus::NeedsLogin,
            Ok(None) => AccountStatus::NeedsLogin,
            // 读取失败保持原状
            Err(_) => account.status,
        };
    }
}
