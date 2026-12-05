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
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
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
        crate::transfer::init(&data_directory);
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
            instance_groups: data.instance_groups.clone(),
            download_sources: data.download_sources.clone(),
            java_defaults: data.java_defaults.clone(),
            java_arguments: data.java_arguments.clone(),
            auto_memory: data.auto_memory,
            memory_mb: data.memory_mb,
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
    if name.chars().count() > 48 {
        return Err("实例名称不能超过 48 个字符".to_string());
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("实例名称包含无效字符".to_string());
    }
    Ok(name.to_string())
}

fn clean_name(value: &str) -> String {
    let mut name: String = value
        .trim()
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    while name.ends_with('.') || name.ends_with(' ') {
        name.pop();
    }
    if name.is_empty() {
        "实例".to_string()
    } else {
        name
    }
}

fn unique_name(value: &str, used: &[String]) -> String {
    let lower = value.to_ascii_lowercase();
    if !used.iter().any(|name| name.eq_ignore_ascii_case(&lower)) {
        return value.to_string();
    }
    let mut index = 2;
    loop {
        let candidate = format!("{value} ({index})");
        let candidate_lower = candidate.to_ascii_lowercase();
        if !used.iter().any(|name| name.eq_ignore_ascii_case(&candidate_lower)) {
            return candidate;
        }
        index += 1;
    }
}

fn color_for(index: usize) -> &'static str {
    ["#7b9b67", "#698da1", "#bf8d5e", "#8c7e9d"][index % 4]
}

// 实例

/// 读取账户皮肤图片
#[tauri::command]
pub async fn get_skin_image(id: String, state: State<'_, LauncherState>) -> Result<Option<String>, String> {
    let account = {
        let data = state
            .data
            .lock()
            .map_err(|_| "启动器状态不可用".to_string())?;
        data.accounts
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .ok_or_else(|| "找不到这个账户".to_string())?
    };

    if account.kind == crate::model::AccountKind::Offline || account.uuid.len() < 32 {
        return Ok(None);
    }

    let url = if account.kind == crate::model::AccountKind::ThirdParty {
        let root = account
            .provider
            .as_deref()
            .ok_or_else(|| "账户缺少认证服务器地址".to_string())?;
        format!("{}/sessionserver/session/minecraft/profile/{}", root.trim_end_matches('/'), account.uuid)
    } else {
        format!("https://sessionserver.mojang.com/session/minecraft/profile/{}", account.uuid)
    };

    let client = crate::auth::http_client()?;
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("读取皮肤资料失败：{e}"))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("皮肤资料无法解析：{e}"))?;
    let encoded = body
        .get("properties")
        .and_then(|value| value.as_array())
        .and_then(|list| {
            list.iter().find(|item| {
                item.get("name").and_then(|v| v.as_str()) == Some("textures")
            })
        })
        .and_then(|item| item.get("value").and_then(|v| v.as_str()))
        .ok_or_else(|| "账户没有皮肤信息".to_string())?;
    let bytes = crate::auth::decode_base64(encoded)?;
    let textures: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("皮肤信息无法解析：{e}"))?;
    let skin = textures
        .get("textures")
        .and_then(|value| value.get("SKIN"))
        .and_then(|value| value.get("url"))
        .and_then(|value| value.as_str())
        .filter(|value| {
            value.starts_with("https://textures.minecraft.net/texture/")
                || value.starts_with("http://textures.minecraft.net/texture/")
        })
        .map(|value| value.replacen("http://", "https://", 1));
    let Some(skin) = skin else { return Ok(None) };

    let response = client
        .get(&skin)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("下载皮肤失败：{e}"))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("读取皮肤失败：{e}"))?;
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(Some(format!("data:image/png;base64,{encoded}")))
}

/// 保存 Java 设置
#[tauri::command]
pub fn save_java_settings(
    java_arguments: Vec<String>,
    auto_memory: bool,
    memory_mb: u64,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    data.java_arguments = java_arguments;
    data.auto_memory = auto_memory;
    data.memory_mb = memory_mb;
    let next = data.clone();
    drop(data);
    state.save(&next)?;
    state.snapshot()
}

/// 清除主版本默认
#[tauri::command]
pub fn clear_java_default(major: u32, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    data.java_defaults.remove(&major.to_string());
    let next = data.clone();
    drop(data);
    state.save(&next)?;
    state.snapshot()
}

#[tauri::command]
pub fn discover_java(deep: bool) -> Vec<crate::java::JavaRuntime> {
    crate::java::discover(deep)
}

#[tauri::command]
pub fn add_java(path: String) -> Result<crate::java::JavaRuntime, String> {
    crate::java::add(&path)
}

#[tauri::command]
pub fn validate_java(path: String) -> Result<u32, String> {
    crate::java::validate(&path)
}

#[tauri::command]
pub fn set_java_default(major: u32, path: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    if !PathBuf::from(&path).is_file() {
        return Err("Java 路径不存在".to_string());
    }
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    data.java_defaults.insert(major.to_string(), path);
    let next = data.clone();
    drop(data);
    state.save(&next)?;
    state.snapshot()
}

#[tauri::command]
pub fn get_app_state(state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    state.snapshot()
}

#[tauri::command]
pub fn create_instance(
    name: String,
    version: String,
    loader: String,
    loader_version: Option<String>,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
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

    let auto_name = if loader == "原版" {
        version.clone()
    } else {
        format!("{version} {loader}")
    };
    let name = if name.trim().is_empty() {
        clean_name(&auto_name)
    } else {
        safe_name(&name)?
    };
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let used: Vec<String> = data.instances.iter().map(|item| item.name.clone()).collect();
    let name = unique_name(&clean_name(&name), &used);
    let (id, created_at) = make_id();
    let instance_path = PathBuf::from(&data.game_directory).join("instances").join(&id);
    fs::create_dir_all(&instance_path).map_err(|e| format!("无法创建实例目录：{e}"))?;
    let instance = crate::model::Instance {
        id: id.clone(),
        name,
        version,
        loader,
        loader_version: loader_version
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        color: color_for(data.instances.len()).to_string(),
        created_at,
        game_directory: instance_path.to_string_lossy().into_owned(),
        installed: false,
        last_played: None,
        pinned: false,
        group: None,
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

/// 实例库：重命名实例
#[tauri::command]
pub fn rename_instance(id: String, name: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let name = safe_name(&name)?;
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(instance) = data.instances.iter_mut().find(|item| item.id == id) else {
        return Err("找不到这个实例".to_string());
    };
    instance.name = name;
    let next = data.clone();
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 实例库：置顶/取消置顶
#[tauri::command]
pub fn toggle_instance_pin(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(instance) = data.instances.iter_mut().find(|item| item.id == id) else {
        return Err("找不到这个实例".to_string());
    };
    instance.pinned = !instance.pinned;
    let next = data.clone();
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 移动实例分组
#[tauri::command]
pub fn set_instance_group(
    id: String,
    group: Option<String>,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let group = group.and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    });
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    if let Some(ref g) = group {
        let known = data.instance_groups.iter().any(|item| &item.name == g);
        if !known {
            return Err("目标分组不存在".to_string());
        }
    }
    let Some(instance) = data.instances.iter_mut().find(|item| item.id == id) else {
        return Err("找不到这个实例".to_string());
    };
    instance.group = group;
    let next = data.clone();
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 克隆实例记录
#[tauri::command]
pub fn clone_instance(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(source) = data.instances.iter().find(|item| item.id == id).cloned() else {
        return Err("找不到这个实例".to_string());
    };
    let (new_id, created_at) = make_id();
    let mut cloned = source.clone();
    cloned.id = new_id.clone();
    cloned.name = format!("{} 副本", source.name);
    cloned.created_at = created_at;
    cloned.last_played = None;
    cloned.pinned = false;
    cloned.game_directory = PathBuf::from(&data.game_directory)
        .join("instances")
        .join(&new_id)
        .to_string_lossy()
        .into_owned();
    let instance_path = PathBuf::from(&cloned.game_directory);
    fs::create_dir_all(&instance_path).map_err(|e| format!("无法创建实例目录：{e}"))?;
    let mut next = data.clone();
    next.instances.insert(0, cloned);
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 记录最近游玩
#[tauri::command]
pub fn mark_instance_played(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(instance) = data.instances.iter_mut().find(|item| item.id == id) else {
        return Err("找不到这个实例".to_string());
    };
    instance.last_played = Some(crate::now_seconds());
    let next = data.clone();
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 打开实例目录
#[tauri::command]
pub fn open_instance_directory(id: String, state: State<'_, LauncherState>) -> Result<(), String> {
    let data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(instance) = data.instances.iter().find(|item| item.id == id) else {
        return Err("找不到这个实例".to_string());
    };
    let directory = PathBuf::from(&instance.game_directory);
    if !directory.is_dir() {
        return Err("实例目录还不存在".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(directory)
            .spawn()
            .map_err(|e| format!("无法打开目录：{e}"))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("open")
            .arg(directory)
            .spawn()
            .map_err(|e| format!("无法打开目录：{e}"))?;
    }
    Ok(())
}

/// 实例库：新建分组
#[tauri::command]
pub fn create_instance_group(name: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let value = name.trim();
    if value.is_empty() || value.chars().count() > 16 {
        return Err("分组名称需为 1-16 个字符".to_string());
    }
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    if data.instance_groups.iter().any(|item| item.name == value) {
        return Err("已存在同名分组".to_string());
    }
    let group = crate::model::InstanceGroup {
        id: format!("group-{}", crate::now_seconds()),
        name: value.to_string(),
        color: color_for(data.instance_groups.len()).to_string(),
    };
    let mut next = data.clone();
    next.instance_groups.push(group);
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 实例库：重命名分组
#[tauri::command]
pub fn rename_instance_group(
    id: String,
    name: String,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let value = name.trim();
    if value.is_empty() || value.chars().count() > 16 {
        return Err("分组名称需为 1-16 个字符".to_string());
    }
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    if data.instance_groups.iter().any(|item| item.id != id && item.name == value) {
        return Err("已存在同名分组".to_string());
    }
    let Some(group) = data.instance_groups.iter_mut().find(|item| item.id == id) else {
        return Err("找不到这个分组".to_string());
    };
    group.name = value.to_string();
    let next = data.clone();
    state.save(&next)?;
    *data = next;
    drop(data);
    state.snapshot()
}

/// 删除实例分组
#[tauri::command]
pub fn delete_instance_group(id: String, state: State<'_, LauncherState>) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    let Some(group) = data.instance_groups.iter().find(|item| item.id == id) else {
        return Err("找不到这个分组".to_string());
    };
    let group_name = group.name.clone();
    for instance in &mut data.instances {
        if instance.group.as_deref() == Some(group_name.as_str()) {
            instance.group = None;
        }
    }
    data.instance_groups.retain(|item| item.id != id);
    let next = data.clone();
    state.save(&next)?;
    *data = next;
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
pub fn set_download_sources(
    metadata: String,
    files: String,
    modrinth: String,
    curseforge: String,
    state: State<'_, LauncherState>,
) -> Result<AppSnapshot, String> {
    let mut data = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?;
    data.download_sources = crate::model::DownloadSources {
        metadata: normalize_source(&metadata),
        files: normalize_source(&files),
        modrinth: normalize_source(&modrinth),
        curseforge: normalize_source(&curseforge),
    };
    let next = data.clone();
    drop(data);
    state.save(&next)?;
    state.snapshot()
}

fn normalize_source(value: &str) -> String {
    match value {
        "official_only" | "mirror_preferred" | "official_preferred" => value.to_string(),
        _ => "auto".to_string(),
    }
}

#[tauri::command]
pub async fn list_versions(state: State<'_, LauncherState>) -> Result<Vec<VersionSummary>, String> {
    let sources = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .download_sources
        .clone();
    install::manifest::versions(&state.data_directory, &sources).await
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
    state: State<'_, LauncherState>,
) -> Result<resource::SearchResult, String> {
    let sources = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .download_sources
        .clone();
    resource::search(
        &query,
        ResourceKind::from_str(&kind),
        sort.as_deref().unwrap_or("downloads"),
        offset.unwrap_or(0),
        version.as_deref(),
        loader.as_deref(),
        &sources,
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
    let sources = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .download_sources
        .clone();
    resource::install(
        &directory,
        &project_id,
        category,
        &instance.version,
        &instance.loader,
        &sources,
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
    sort: Option<String>,
    offset: Option<u32>,
    version: Option<String>,
    state: State<'_, LauncherState>,
) -> Result<curseforge::SearchResult, String> {
    let key = curseforge::configured_key().ok_or_else(|| "还没有配置 CurseForge API Key".to_string())?;
    let sources = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .download_sources
        .clone();
    curseforge::search(
        &key,
        &query,
        ResourceKind::from_str(&kind),
        sort.as_deref().unwrap_or("relevance"),
        offset.unwrap_or(0),
        version.as_deref(),
        &sources,
    )
    .await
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
    let sources = state
        .data
        .lock()
        .map_err(|_| "启动器状态不可用".to_string())?
        .download_sources
        .clone();
    curseforge::install(
        &key,
        &PathBuf::from(&instance.game_directory),
        project_id,
        ResourceKind::from_str(&kind),
        &instance.version,
        &instance.loader,
        &sources,
    )
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDetail {
    /// 项目完整介绍
    pub description: String,
    /// 介绍格式
    pub format: String,
    pub gallery: Vec<String>,
    pub team: Vec<String>,
    pub versions: Vec<String>,
    pub dependencies: Vec<String>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub published: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceVersion {
    pub name: String,
    pub date: String,
    pub downloads: u64,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub channel: String,
}

fn loader_display(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "fabric" => Some("Fabric"),
        "forge" => Some("Forge"),
        "neoforge" => Some("NeoForge"),
        "quilt" => Some("Quilt"),
        "liteloader" => Some("LiteLoader"),
        "cauldron" => Some("Cauldron"),
        "rift" => Some("Rift"),
        _ => None,
    }
}

fn cf_mod_loader_name(id: i64) -> Option<&'static str> {
    match id {
        1 => Some("Forge"),
        2 => Some("Cauldron"),
        3 => Some("LiteLoader"),
        4 => Some("Fabric"),
        5 => Some("Quilt"),
        6 => Some("NeoForge"),
        _ => None,
    }
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !value.is_empty() && !list.iter().any(|item| item == value) {
        list.push(value.to_string());
    }
}

fn cover_cache() -> &'static Mutex<HashMap<String, ((Option<String>, Option<String>), Instant)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, ((Option<String>, Option<String>), Instant)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn attribute_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(found) = lower[search..].find(name) {
        let start = search + found;
        let rest = lower[start + name.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            if let Some(quote) = rest.chars().next().filter(|value| *value == '"' || *value == '\'') {
                if let Some(end) = rest[1..].find(quote) {
                    return Some(rest[1..1 + end].to_string());
                }
            }
        }
        search = start + name.len();
    }
    None
}

fn is_badge_image(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    [
        "shields.io",
        "badge",
        "discord.com/api",
        "ko-fi.com",
        "patreon.com",
        "paypal.com",
        "buymeacoffee.com",
    ]
    .iter()
    .any(|token| lower.contains(token))
}

fn first_description_image(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut index = 0;
    while let Some(found) = lower[index..].find("<img") {
        let start = index + found;
        let end = lower[start..]
            .find('>')
            .map(|offset| start + offset)
            .unwrap_or(lower.len());
        if let Some(source) = attribute_value(&html[start..end], "src") {
            let url = source.trim();
            if url.starts_with("https://") && !is_badge_image(url) {
                return Some(url.to_string());
            }
        }
        if end >= lower.len() {
            break;
        }
        index = end + 1;
    }
    None
}

/// 补全封面与图标
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceMeta {
    pub cover: Option<String>,
    pub icon: Option<String>,
}

#[tauri::command]
pub async fn resource_meta(source: String, project_id: String) -> Result<ResourceMeta, String> {
    let cache_key = format!("meta:{source}:{project_id}");
    if let Ok(cache) = cover_cache().lock() {
        if let Some(((cover, icon), at)) = cache.get(&cache_key) {
            if at.elapsed() < Duration::from_secs(1800) {
                return Ok(ResourceMeta {
                    cover: cover.clone(),
                    icon: icon.clone(),
                });
            }
        }
    }

    let client = crate::auth::http_client()?;
    let mut cover = None;
    let mut icon = None;

    if source == "curseforge" {
        let key = curseforge::configured_key()
            .ok_or_else(|| "还没有配置 CurseForge API Key".to_string())?;
        let meta: serde_json::Value = client
            .get(format!("https://api.curseforge.com/v1/mods/{project_id}"))
            .header("x-api-key", key)
            .send()
            .await
            .map_err(|e| crate::auth::network_error("读取项目信息", e))?
            .json()
            .await
            .unwrap_or_default();
        if let Some(list) = meta
            .get("data")
            .and_then(|data| data.get("screenshots"))
            .and_then(|value| value.as_array())
        {
            cover = list.iter().find_map(|item| {
                item.get("url")
                    .and_then(|value| value.as_str())
                    .filter(|value| value.starts_with("https://"))
                    .map(str::to_string)
            });
        }
        icon = meta
            .get("data")
            .and_then(|data| data.get("logo"))
            .and_then(|logo| logo.get("url"))
            .and_then(|url| url.as_str())
            .map(str::to_string)
            .filter(|url| url.starts_with("https://"));
        if cover.is_none() {
            let response = client
                .get(format!(
                    "https://api.curseforge.com/v1/mods/{project_id}/description"
                ))
                .send()
                .await;
            if let Ok(response) = response {
                if response.status().is_success() {
                    if let Ok(body) = response.json::<serde_json::Value>().await {
                        if let Some(html) = body.get("data").and_then(|value| value.as_str()) {
                            cover = first_description_image(html);
                        }
                    }
                }
            }
        }
    } else {
        let response = client
            .get(format!("https://api.modrinth.com/v2/project/{project_id}"))
            .send()
            .await;
        if let Ok(response) = response {
            if response.status().is_success() {
                if let Ok(meta) = response.json::<serde_json::Value>().await {
                    if let Some(list) = meta.get("gallery").and_then(|value| value.as_array()) {
                        let pick = |featured: bool| {
                            list.iter()
                                .filter(|item| {
                                    item.get("featured")
                                        .and_then(|value| value.as_bool())
                                        .unwrap_or(false)
                                        == featured
                                })
                                .find_map(|item| {
                                    item.get("url")
                                        .and_then(|value| value.as_str())
                                        .filter(|value| value.starts_with("https://"))
                                        .map(str::to_string)
                                })
                        };
                        cover = pick(true).or_else(|| pick(false));
                    }
                    icon = meta
                        .get("icon_url")
                        .and_then(|url| url.as_str())
                        .map(str::to_string)
                        .filter(|url| url.starts_with("https://"));
                }
            }
        }
    }

    if let Ok(mut cache) = cover_cache().lock() {
        cache.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(1800));
        cache.insert(cache_key, ((cover.clone(), icon.clone()), Instant::now()));
    }
    Ok(ResourceMeta { cover, icon })
}

#[tauri::command]
pub async fn resource_detail(
    source: String,
    project_id: String,
) -> Result<ResourceDetail, String> {
    let client = crate::auth::http_client()?;
    let mut detail = ResourceDetail {
        description: String::new(),
        format: "markdown".to_string(),
        gallery: Vec::new(),
        team: Vec::new(),
        versions: Vec::new(),
        dependencies: Vec::new(),
        game_versions: Vec::new(),
        loaders: Vec::new(),
        published: String::new(),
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
        if let Ok(response) = client
            .get(format!(
                "https://api.curseforge.com/v1/mods/{project_id}/description"
            ))
            .header("x-api-key", key.clone())
            .send()
            .await
        {
            if response.status().is_success() {
                if let Ok(body) = response.json::<serde_json::Value>().await {
                    if let Some(html) = body.get("data").and_then(|v| v.as_str()) {
                        if !html.trim().is_empty() {
                            detail.description = html.to_string();
                        }
                    }
                }
            }
        }
        detail.format = "html".to_string();
        detail.published = data
            .get("dateCreated")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if let Some(categories) = data.get("categories").and_then(|v| v.as_array()) {
            for category in categories {
                if let Some(name) = category.get("name").and_then(|v| v.as_str()) {
                    if loader_display(name).is_some() {
                        push_unique(&mut detail.loaders, name);
                    }
                }
            }
        }
        if let Some(indexes) = data.get("latestFilesIndexes").and_then(|v| v.as_array()) {
            for index in indexes {
                if let Some(version) = index.get("gameVersion").and_then(|v| v.as_str()) {
                    push_unique(&mut detail.game_versions, version);
                }
                if let Some(loader) = index
                    .get("modLoader")
                    .and_then(|v| v.as_i64())
                    .and_then(cf_mod_loader_name)
                {
                    push_unique(&mut detail.loaders, loader);
                }
            }
        }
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
                if detail.game_versions.is_empty() {
                    if let Some(values) = file.get("gameVersions").and_then(|v| v.as_array()) {
                        for value in values {
                            if let Some(text) = value.as_str() {
                                if loader_display(text).is_none() {
                                    push_unique(&mut detail.game_versions, text);
                                }
                            }
                        }
                    }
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
            .get("body")
            .and_then(|v| v.as_str())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| meta.get("description").and_then(|v| v.as_str()))
            .unwrap_or_default()
            .to_string();
        detail.format = "markdown".to_string();
        detail.published = meta
            .get("published")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if let Some(values) = meta.get("game_versions").and_then(|v| v.as_array()) {
            detail.game_versions = values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect();
        }
        if let Some(values) = meta.get("loaders").and_then(|v| v.as_array()) {
            detail.loaders = values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect();
        }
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
pub async fn resource_versions(
    source: String,
    project_id: String,
) -> Result<Vec<ResourceVersion>, String> {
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
    let mut result = Vec::new();
    if let Some(list) = items {
        for item in list {
            if source == "curseforge" {
                let name = item
                    .get("displayName")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let mut game_versions = Vec::new();
                let mut loaders = Vec::new();
                if let Some(values) = item.get("gameVersions").and_then(|v| v.as_array()) {
                    for value in values {
                        if let Some(text) = value.as_str() {
                            if let Some(loader) = loader_display(text) {
                                push_unique(&mut loaders, loader);
                            } else {
                                push_unique(&mut game_versions, text);
                            }
                        }
                    }
                }
                let channel = match item.get("releaseType").and_then(|v| v.as_i64()) {
                    Some(2) => "beta",
                    Some(3) => "alpha",
                    _ => "release",
                };
                result.push(ResourceVersion {
                    name,
                    date: item
                        .get("fileDate")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    downloads: item.get("downloadCount").and_then(|v| v.as_u64()).unwrap_or(0),
                    game_versions,
                    loaders,
                    channel: channel.to_string(),
                });
            } else {
                result.push(ResourceVersion {
                    name: item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .or_else(|| item.get("version_number").and_then(|v| v.as_str()))
                        .unwrap_or_default()
                        .to_string(),
                    date: item
                        .get("date_published")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    downloads: item.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0),
                    game_versions: item
                        .get("game_versions")
                        .and_then(|v| v.as_array())
                        .map(|list| {
                            list.iter()
                                .filter_map(|value| value.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    loaders: item
                        .get("loaders")
                        .and_then(|v| v.as_array())
                        .map(|list| {
                            list.iter()
                                .filter_map(|value| value.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    channel: item
                        .get("version_type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("release")
                        .to_string(),
                });
            }
        }
    }
    Ok(result)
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
