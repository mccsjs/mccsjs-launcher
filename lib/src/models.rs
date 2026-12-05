use serde::{Deserialize, Serialize};
use specta::Type;

/// 账户类型
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AccountKind {
    Microsoft,
    Offline,
}

/// 账户
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub uuid: String,
    pub name: String,
    pub kind: AccountKind,
}

/// 版本摘要
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub id: String,
    pub version_type: String,
    pub installed: bool,
}

/// 设置
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub language: String,
    pub download_concurrency: u8,
    pub memory_mb: u32,
    pub mirror: String,
}

/// 路径信息
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PathsInfo {
    pub game_dir: String,
    pub data_dir: String,
}

/// 实例信息
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    pub version_id: String,
    pub game_version: String,
    pub loader: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "zh-CN".into(),
            download_concurrency: 16,
            memory_mb: 4096,
            mirror: "auto".into(),
        }
    }
}
