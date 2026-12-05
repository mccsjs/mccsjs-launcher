//! 数据模型

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 账户来源
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    /// 微软正版
    Microsoft,
    /// 离线档案
    Offline,
    /// 第三方认证源
    ThirdParty,
}

/// 账户可用状态
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountStatus {
    /// 可用
    Ready,
    /// 已过期
    Expired,
    /// 缺少凭据
    NeedsLogin,
}

fn default_true() -> bool {
    true
}

fn default_status() -> AccountStatus {
    AccountStatus::NeedsLogin
}

/// 公开元数据，不含令牌
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub kind: AccountKind,
    /// 游戏名
    pub name: String,
    /// 32 位 UUID
    pub uuid: String,
    /// 认证源地址
    #[serde(default)]
    pub provider: Option<String>,
    /// 是否拥有 Java 版
    #[serde(default = "default_true")]
    pub owns_java: bool,
    pub added_at: u64,
    #[serde(default = "default_status")]
    pub status: AccountStatus,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    #[serde(default)]
    pub loader_version: Option<String>,
    pub color: String,
    pub created_at: u64,
    pub game_directory: String,
    pub installed: bool,
    /// 最近游玩时间
    #[serde(default)]
    pub last_played: Option<u64>,
    /// 是否置顶
    #[serde(default)]
    pub pinned: bool,
    /// 所属分组
    #[serde(default)]
    pub group: Option<String>,
}

/// 实例分组
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceGroup {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherData {
    pub game_directory: String,
    pub selected_instance_id: Option<String>,
    pub instances: Vec<Instance>,
    /// 账户列表
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub selected_account_id: Option<String>,
    /// 微软应用 ID
    #[serde(default)]
    pub microsoft_client_id: String,
    /// 实例分组
    #[serde(default)]
    pub instance_groups: Vec<InstanceGroup>,
    /// 下载源
    #[serde(default)]
    pub download_sources: DownloadSources,
    /// Java 默认路径
    #[serde(default)]
    pub java_defaults: HashMap<String, String>,
    /// Java 启动参数
    #[serde(default)]
    pub java_arguments: Vec<String>,
    /// 自动分配内存
    #[serde(default = "default_true")]
    pub auto_memory: bool,
    /// 手动内存上限
    #[serde(default)]
    pub memory_mb: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSources {
    #[serde(default = "default_source")]
    pub metadata: String,
    #[serde(default = "default_source")]
    pub files: String,
    #[serde(default = "default_source")]
    pub modrinth: String,
    #[serde(default = "default_source")]
    pub curseforge: String,
}

fn default_source() -> String {
    "auto".to_string()
}

impl Default for DownloadSources {
    fn default() -> Self {
        Self {
            metadata: default_source(),
            files: default_source(),
            modrinth: default_source(),
            curseforge: default_source(),
        }
    }
}

/// 状态快照
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub data_directory: String,
    pub game_directory: String,
    pub selected_instance_id: Option<String>,
    pub instances: Vec<Instance>,
    pub accounts: Vec<Account>,
    pub selected_account_id: Option<String>,
    pub microsoft_client_id: String,
    pub microsoft_login_ready: bool,
    /// 实例分组
    pub instance_groups: Vec<InstanceGroup>,
    /// 下载源
    pub download_sources: DownloadSources,
    /// Java 默认路径
    pub java_defaults: HashMap<String, String>,
    /// Java 启动参数
    pub java_arguments: Vec<String>,
    /// 自动分配内存
    pub auto_memory: bool,
    /// 手动内存上限
    pub memory_mb: u64,
}

impl Account {
    pub fn new(
        id: String,
        kind: AccountKind,
        name: String,
        uuid: String,
        provider: Option<String>,
        owns_java: bool,
    ) -> Self {
        Self {
            id,
            kind,
            name,
            uuid,
            provider,
            owns_java,
            added_at: crate::now_seconds(),
            status: AccountStatus::Ready,
        }
    }
}
