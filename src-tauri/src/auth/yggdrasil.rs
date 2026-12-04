//! 第三方认证源

use super::{http_client, network_error, AuthOutcome};
use crate::model::{Account, AccountKind};
use crate::vault::SecretBundle;
use serde_json::Value;

/// 规范服务器地址
pub fn normalize_root(raw: &str) -> Result<String, String> {
    let value = raw.trim().trim_end_matches('/');
    if value.is_empty() {
        return Err("请填写认证服务器地址".to_string());
    }
    if !(value.starts_with("http://") || value.starts_with("https://")) {
        return Err("认证服务器地址需要以 http:// 或 https:// 开头".to_string());
    }
    let value = value.strip_suffix("/authserver").unwrap_or(value);
    let value = value.trim_end_matches('/');
    if value.len() < "https://a.b".len() {
        return Err("认证服务器地址不完整".to_string());
    }
    Ok(value.to_string())
}

/// 带服务器指纹的 ID
fn account_id(root: &str, uuid: &str) -> String {
    let digest = md5::compute(root.as_bytes());
    let fingerprint: String = digest
        .0
        .iter()
        .take(3)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("tp-{fingerprint}-{uuid}")
}

fn new_client_token() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn describe_failure(status: u16, body: &Value) -> String {
    let message = body
        .get("errorMessage")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if !message.is_empty() {
        return message.to_string();
    }
    match status {
        403 => "认证被拒绝，请检查用户名与密码".to_string(),
        404 => "这个地址不是有效的认证服务器".to_string(),
        _ => format!("认证服务器返回了 HTTP {status}"),
    }
}

fn read_profile(body: &Value) -> Result<(String, String), String> {
    let profile = body
        .get("selectedProfile")
        .filter(|v| !v.is_null())
        .or_else(|| {
            body.get("availableProfiles")
                .and_then(|v| v.as_array())
                .and_then(|list| list.first())
        })
        .ok_or_else(|| "这个账户在认证服务器上没有可用的角色".to_string())?;

    let id = profile
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "认证结果缺少角色 ID".to_string())?
        .to_string();
    let name = profile
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "认证结果缺少角色名称".to_string())?
        .to_string();
    Ok((id, name))
}

fn bundle_from(body: &Value, fallback_client_token: &str) -> SecretBundle {
    SecretBundle {
        access_token: body
            .get("accessToken")
            .and_then(|v| v.as_str())
            .map(|v| v.to_string()),
        refresh_token: None,
        client_token: Some(
            body.get("clientToken")
                .and_then(|v| v.as_str())
                .unwrap_or(fallback_client_token)
                .to_string(),
        ),
        // 协议不返回有效期
        expires_at: None,
    }
}

/// 账号密码登录
pub async fn authenticate(
    raw_root: &str,
    username: &str,
    password: &str,
) -> Result<AuthOutcome, String> {
    let root = normalize_root(raw_root)?;
    let username = username.trim();
    if username.is_empty() {
        return Err("请填写账号".to_string());
    }
    if password.is_empty() {
        return Err("请填写密码".to_string());
    }

    let client_token = new_client_token();
    let body = serde_json::json!({
        "username": username,
        "password": password,
        "clientToken": client_token,
        "agent": { "name": "Minecraft", "version": 1 },
        "requestUser": false
    });

    let response = http_client()?
        .post(format!("{root}/authserver/authenticate"))
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error("连接认证服务器", e))?;

    let status = response.status().as_u16();
    let value: Value = response.json().await.unwrap_or(Value::Null);

    if !(200..300).contains(&status) {
        return Err(describe_failure(status, &value));
    }

    let (uuid, name) = read_profile(&value)?;
    let secret = bundle_from(&value, &client_token);

    if secret.access_token.is_none() {
        return Err("认证服务器没有返回访问令牌".to_string());
    }

    let account = Account::new(
        account_id(&root, &uuid),
        AccountKind::ThirdParty,
        name,
        uuid,
        Some(root),
        true,
    );

    Ok(AuthOutcome { account, secret })
}

/// 刷新令牌
pub async fn refresh(root: &str, secret: &SecretBundle) -> Result<AuthOutcome, String> {
    let access_token = secret
        .access_token
        .as_deref()
        .ok_or_else(|| "缺少访问令牌，请重新登录".to_string())?;
    let client_token = secret.client_token.clone().unwrap_or_else(new_client_token);

    let body = serde_json::json!({
        "accessToken": access_token,
        "clientToken": client_token,
        "requestUser": false
    });

    let response = http_client()?
        .post(format!("{root}/authserver/refresh"))
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error("刷新登录状态", e))?;

    let status = response.status().as_u16();
    let value: Value = response.json().await.unwrap_or(Value::Null);

    if !(200..300).contains(&status) {
        return Err(describe_failure(status, &value));
    }

    let (uuid, name) = read_profile(&value)?;
    let next = bundle_from(&value, &client_token);

    let account = Account::new(
        account_id(root, &uuid),
        AccountKind::ThirdParty,
        name,
        uuid,
        Some(root.to_string()),
        true,
    );

    Ok(AuthOutcome {
        account,
        secret: next,
    })
}
