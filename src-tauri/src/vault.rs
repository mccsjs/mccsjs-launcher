//! 凭据存取

use serde::{Deserialize, Serialize};

/// 服务名
const SERVICE: &str = "com.mccsjs.launcher";

/// 账户机密
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretBundle {
    /// 访问令牌
    #[serde(default)]
    pub access_token: Option<String>,
    /// 刷新令牌
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// 第三方令牌
    #[serde(default)]
    pub client_token: Option<String>,
    /// 过期时间，Unix 秒
    #[serde(default)]
    pub expires_at: Option<u64>,
}

impl SecretBundle {
    pub fn is_expired(&self) -> bool {
        match self.expires_at {
            // 提前 60 秒判定
            Some(deadline) => crate::now_seconds() + 60 >= deadline,
            None => false,
        }
    }
}

#[cfg(windows)]
mod backend {
    use super::*;
    use std::sync::OnceLock;

    fn ready() -> Result<(), String> {
        static INIT: OnceLock<Result<(), String>> = OnceLock::new();
        INIT.get_or_init(|| {
            let store = windows_native_keyring_store::Store::new()
                .map_err(|e| format!("无法打开系统凭据库：{e}"))?;
            keyring_core::set_default_store(store);
            Ok(())
        })
        .clone()
    }

    pub fn save(account_id: &str, bundle: &SecretBundle) -> Result<(), String> {
        ready()?;
        let entry = keyring_core::Entry::new(SERVICE, account_id)
            .map_err(|e| format!("无法定位凭据条目：{e}"))?;
        let payload =
            serde_json::to_string(bundle).map_err(|e| format!("无法整理凭据内容：{e}"))?;
        entry
            .set_password(&payload)
            .map_err(|e| format!("无法写入系统凭据库：{e}"))
    }

    pub fn load(account_id: &str) -> Result<Option<SecretBundle>, String> {
        ready()?;
        let entry = keyring_core::Entry::new(SERVICE, account_id)
            .map_err(|e| format!("无法定位凭据条目：{e}"))?;
        match entry.get_password() {
            Ok(payload) => serde_json::from_str(&payload)
                .map(Some)
                .map_err(|e| format!("凭据内容无法解析：{e}")),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("无法读取系统凭据库：{error}")),
        }
    }

    pub fn remove(account_id: &str) -> Result<(), String> {
        ready()?;
        let entry = keyring_core::Entry::new(SERVICE, account_id)
            .map_err(|e| format!("无法定位凭据条目：{e}"))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("无法清理系统凭据：{error}")),
        }
    }
}

#[cfg(not(windows))]
mod backend {
    use super::*;

    const UNSUPPORTED: &str = "当前平台还没有接入系统凭据库，无法安全保存登录凭据";

    pub fn save(_account_id: &str, _bundle: &SecretBundle) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    pub fn load(_account_id: &str) -> Result<Option<SecretBundle>, String> {
        Err(UNSUPPORTED.to_string())
    }

    pub fn remove(_account_id: &str) -> Result<(), String> {
        Ok(())
    }
}

pub fn save(account_id: &str, bundle: &SecretBundle) -> Result<(), String> {
    backend::save(account_id, bundle)
}

pub fn load(account_id: &str) -> Result<Option<SecretBundle>, String> {
    backend::load(account_id)
}

pub fn remove(account_id: &str) -> Result<(), String> {
    backend::remove(account_id)
}
