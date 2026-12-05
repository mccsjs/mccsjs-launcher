use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::models::{Account, Settings};
use crate::paths;
use crate::{AppError, AppResult};

/// 账户注册表
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountRegistry {
    pub schema_version: u32,
    pub active: Option<String>,
    pub accounts: Vec<Account>,
}

impl Default for AccountRegistry {
    fn default() -> Self {
        Self {
            schema_version: 1,
            active: None,
            accounts: Vec::new(),
        }
    }
}

pub fn load_accounts() -> AccountRegistry {
    let path = paths::accounts_file();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return AccountRegistry::default();
    };
    match serde_json::from_str(&text) {
        Ok(registry) => registry,
        Err(_) => {
            let _ = std::fs::rename(&path, path.with_extension("json.bak"));
            AccountRegistry::default()
        }
    }
}

pub fn save_accounts(registry: &AccountRegistry) -> AppResult<()> {
    let path = paths::accounts_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(registry)
        .map_err(|e| AppError::new("storage", e.to_string()))?;
    write_atomic(&path, &text)
}

pub fn upsert_account(account: Account) -> AppResult<()> {
    let mut registry = load_accounts();
    registry.active = Some(account.uuid.clone());
    match registry
        .accounts
        .iter_mut()
        .find(|a| a.uuid == account.uuid)
    {
        Some(existing) => *existing = account,
        None => registry.accounts.push(account),
    }
    save_accounts(&registry)
}

pub fn remove_account(uuid: &str) -> AppResult<()> {
    let mut registry = load_accounts();
    registry.accounts.retain(|a| a.uuid != uuid);
    if registry.active.as_deref() == Some(uuid) {
        registry.active = registry.accounts.first().map(|a| a.uuid.clone());
    }
    save_accounts(&registry)
}

fn write_atomic(path: &Path, data: &str) -> AppResult<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// 配置文件
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigFile {
    pub schema_version: u32,
    #[serde(flatten)]
    pub settings: Settings,
}

impl Default for ConfigFile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            settings: Settings::default(),
        }
    }
}

pub fn load_config() -> Settings {
    let path = paths::config_file();
    let settings = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<ConfigFile>(&text).ok())
        .map(|file| file.settings)
        .unwrap_or_default();
    crate::mirror::set_mode(crate::mirror::MirrorMode::from_setting(&settings.mirror));
    settings
}

pub fn save_config(settings: &Settings) -> AppResult<()> {
    crate::mirror::set_mode(crate::mirror::MirrorMode::from_setting(&settings.mirror));
    let path = paths::config_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = ConfigFile {
        schema_version: 1,
        settings: settings.clone(),
    };
    let text =
        serde_json::to_string_pretty(&file).map_err(|e| AppError::new("storage", e.to_string()))?;
    write_atomic(&path, &text)
}
