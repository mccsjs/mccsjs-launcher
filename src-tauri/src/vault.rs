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

    fn field_name(account_id: &str, field: &str) -> String {
        format!("{account_id}:{field}")
    }

    const CHUNK: usize = 2000;

    fn write_field(account_id: &str, field: &str, value: &str) -> Result<(), String> {
        let chars: Vec<char> = value.chars().collect();
        let count = chars.len().div_ceil(CHUNK).max(1);
        for index in 0..count {
            let start = index * CHUNK;
            let end = (start + CHUNK).min(chars.len());
            let part: String = chars[start..end].iter().collect();
            let name = if count == 1 {
                field_name(account_id, field)
            } else {
                format!("{}:{}:{}", account_id, field, index)
            };
            let entry = keyring_core::Entry::new(SERVICE, &name)
                .map_err(|e| format!("无法定位凭据条目：{e}"))?;
            entry
                .set_password(&part)
                .map_err(|e| format!("无法写入系统凭据库：{e}"))?;
        }
        write_field_count(account_id, field, count)?;
        Ok(())
    }

    fn write_field_count(account_id: &str, field: &str, count: usize) -> Result<(), String> {
        let entry = keyring_core::Entry::new(SERVICE, &format!("{}:{}:count", account_id, field))
            .map_err(|e| format!("无法定位凭据条目：{e}"))?;
        entry
            .set_password(&count.to_string())
            .map_err(|e| format!("无法写入系统凭据库：{e}"))
    }

    fn read_field(account_id: &str, field: &str) -> Option<String> {
        let count_entry = keyring_core::Entry::new(SERVICE, &format!("{}:{}:count", account_id, field)).ok()?;
        let count: usize = count_entry.get_password().ok()?.parse().ok()?;
        let mut result = String::new();
        for index in 0..count {
            let name = if count == 1 {
                field_name(account_id, field)
            } else {
                format!("{}:{}:{}", account_id, field, index)
            };
            let entry = keyring_core::Entry::new(SERVICE, &name).ok()?;
            result.push_str(&entry.get_password().ok()?);
        }
        Some(result)
    }

    fn delete_field(account_id: &str, field: &str) {
        let count = keyring_core::Entry::new(SERVICE, &format!("{}:{}:count", account_id, field))
            .ok()
            .and_then(|entry| entry.get_password().ok())
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(1);
        for index in 0..count {
            let name = if count == 1 {
                field_name(account_id, field)
            } else {
                format!("{}:{}:{}", account_id, field, index)
            };
            if let Ok(entry) = keyring_core::Entry::new(SERVICE, &name) {
                let _ = entry.delete_credential();
            }
        }
        if let Ok(entry) = keyring_core::Entry::new(SERVICE, &format!("{}:{}:count", account_id, field)) {
            let _ = entry.delete_credential();
        }
    }

    #[cfg(test)]
mod tests {
    use super::SecretBundle;

    #[test]
    fn bundle_roundtrip() {
        let bundle = SecretBundle {
            access_token: Some("x".repeat(5000)),
            refresh_token: Some("y".repeat(6000)),
            client_token: Some("z".repeat(100)),
            expires_at: Some(1234567890),
        };
        let json = serde_json::to_string(&bundle).unwrap();
        let restored: SecretBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.access_token, bundle.access_token);
        assert_eq!(restored.refresh_token, bundle.refresh_token);
    }
}

pub fn save(account_id: &str, bundle: &SecretBundle) -> Result<(), String> {
        ready()?;
        let fields = [
            ("access_token", bundle.access_token.as_deref()),
            ("refresh_token", bundle.refresh_token.as_deref()),
            ("client_token", bundle.client_token.as_deref()),
        ];
        for (field, value) in fields {
            if let Some(value) = value {
                write_field(account_id, field, value)?;
            } else {
                delete_field(account_id, field);
            }
        }
        if let Some(deadline) = bundle.expires_at {
            write_field(account_id, "expires_at", &deadline.to_string())?;
        } else {
            delete_field(account_id, "expires_at");
        }
        Ok(())
    }

    pub fn load(account_id: &str) -> Result<Option<SecretBundle>, String> {
        ready()?;
        let access = read_field(account_id, "access_token");
        let refresh = read_field(account_id, "refresh_token");
        let client = read_field(account_id, "client_token");
        let expires = read_field(account_id, "expires_at");
        if access.is_some() || refresh.is_some() || client.is_some() {
            return Ok(Some(SecretBundle {
                access_token: access,
                refresh_token: refresh,
                client_token: client,
                expires_at: expires.and_then(|value| value.parse().ok()),
            }));
        }

        let legacy = keyring_core::Entry::new(SERVICE, account_id)
            .map_err(|e| format!("无法定位凭据条目：{e}"))?;
        match legacy.get_password() {
            Ok(payload) => serde_json::from_str(&payload)
                .map(Some)
                .map_err(|e| format!("凭据内容无法解析：{e}")),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("无法读取系统凭据库：{error}")),
        }
    }

    pub fn remove(account_id: &str) -> Result<(), String> {
        ready()?;
        for field in ["access_token", "refresh_token", "client_token", "expires_at"] {
            delete_field(account_id, field);
        }
        if let Ok(entry) = keyring_core::Entry::new(SERVICE, account_id) {
            match entry.delete_credential() {
                Ok(()) | Err(keyring_core::Error::NoEntry) => {}
                Err(error) => return Err(format!("无法清理系统凭据：{error}")),
            }
        }
        Ok(())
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
