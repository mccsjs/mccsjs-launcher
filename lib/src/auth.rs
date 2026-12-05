use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{AppError, AppResult};

/// 微软应用 ID
const CLIENT_ID: &str = "8a6c2c60-3091-4d2a-989d-ada54a926b03";
const SCOPE: &str = "XboxLive.signin offline_access";
const DEVICE_CODE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const KEYRING_SERVICE: &str = "red.ghs.mcl";

/// 设备码信息
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuth {
    pub user_code: String,
    pub verification_uri: String,
    pub message: String,
    pub expires_in: u32,
    pub interval: u32,
}

pub struct DeviceFlow {
    pub device_code: String,
    pub auth: DeviceAuth,
}

/// 登录会话
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub uuid: String,
    pub name: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
}

#[derive(Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: u64,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct OAuthError {
    error: String,
    #[serde(default)]
    error_description: String,
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("mccsjs-launcher/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("HTTP 客户端失败")
}

pub async fn refresh_session(
    http: &reqwest::Client,
    session: &Session,
) -> AppResult<(Session, String)> {
    let response = http
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT_ID),
            ("refresh_token", session.refresh_token.as_str()),
            ("scope", SCOPE),
        ])
        .send()
        .await
        .map_err(net)?;
    let status = response.status();
    let text = response.text().await.map_err(net)?;
    if !status.is_success() {
        return Err(AppError::new("auth_expired", "登录已过期，请重新登录"));
    }
    let tokens: TokenResponse =
        serde_json::from_str(&text).map_err(|e| AppError::new("auth_failed", e.to_string()))?;
    let (uhs, xsts_token) = xbox_chain(http, &tokens.access_token).await?;
    let mc_token = mc_login(http, &uhs, &xsts_token).await?;
    let refresh_token = if tokens.refresh_token.is_empty() {
        session.refresh_token.clone()
    } else {
        tokens.refresh_token
    };
    let updated = Session {
        uuid: session.uuid.clone(),
        name: session.name.clone(),
        access_token: tokens.access_token,
        refresh_token,
        expires_at: now() + tokens.expires_in,
    };
    save_session(&updated)?;
    Ok((updated, mc_token))
}

fn net(err: reqwest::Error) -> AppError {
    AppError::new("network", err.to_string())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub async fn begin_device_code(http: &reqwest::Client) -> AppResult<DeviceFlow> {
    let response = http
        .post(DEVICE_CODE_URL)
        .form(&[("client_id", CLIENT_ID), ("scope", SCOPE)])
        .send()
        .await
        .map_err(net)?;
    let status = response.status();
    let text = response.text().await.map_err(net)?;
    if !status.is_success() {
        let detail = serde_json::from_str::<OAuthError>(&text)
            .map(|e| e.error_description)
            .unwrap_or(text);
        return Err(AppError::new("auth_device_code", detail));
    }
    let raw: DeviceCodeResponse = serde_json::from_str(&text)
        .map_err(|e| AppError::new("auth_device_code", e.to_string()))?;
    Ok(DeviceFlow {
        device_code: raw.device_code,
        auth: DeviceAuth {
            user_code: raw.user_code,
            verification_uri: raw.verification_uri,
            message: raw.message,
            expires_in: raw.expires_in as u32,
            interval: raw.interval as u32,
        },
    })
}

pub async fn wait_for_login(
    http: &reqwest::Client,
    device_code: &str,
    mut interval: u64,
    expires_in: u64,
) -> AppResult<Session> {
    let deadline = now() + expires_in;
    loop {
        if now() >= deadline {
            return Err(AppError::new("auth_expired", "登录超时"));
        }
        tokio::time::sleep(Duration::from_secs(interval)).await;
        let response = http
            .post(TOKEN_URL)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", CLIENT_ID),
                ("device_code", device_code),
            ])
            .send()
            .await
            .map_err(net)?;
        let status = response.status();
        let text = response.text().await.map_err(net)?;
        if status.is_success() {
            let tokens: TokenResponse = serde_json::from_str(&text)
                .map_err(|e| AppError::new("auth_failed", e.to_string()))?;
            return complete_login(http, tokens).await;
        }
        let err = serde_json::from_str::<OAuthError>(&text).unwrap_or(OAuthError {
            error: "unknown".into(),
            error_description: text,
        });
        match err.error.as_str() {
            "authorization_pending" => continue,
            "slow_down" => {
                interval += 5;
                continue;
            }
            "expired_token" => return Err(AppError::new("auth_expired", "登录超时")),
            "authorization_declined" => return Err(AppError::new("auth_declined", "已取消登录")),
            _ => return Err(AppError::new("auth_failed", err.error_description)),
        }
    }
}

async fn complete_login(http: &reqwest::Client, tokens: TokenResponse) -> AppResult<Session> {
    let (uhs, xsts_token) = xbox_chain(http, &tokens.access_token).await?;
    let mc_token = mc_login(http, &uhs, &xsts_token).await?;
    let (uuid, name) = mc_profile(http, &mc_token).await?;
    Ok(Session {
        uuid,
        name,
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        expires_at: now() + tokens.expires_in,
    })
}

#[derive(Deserialize)]
struct XblResponse {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    display_claims: DisplayClaims,
}

#[derive(Deserialize)]
struct DisplayClaims {
    xui: Vec<Xui>,
}

#[derive(Deserialize)]
struct Xui {
    uhs: String,
}

#[derive(Deserialize)]
struct XstsError {
    #[serde(rename = "XErr")]
    x_err: u64,
}

async fn xbox_chain(http: &reqwest::Client, ms_token: &str) -> AppResult<(String, String)> {
    let body = serde_json::json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={ms_token}")
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    });
    let response = http
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .json(&body)
        .send()
        .await
        .map_err(net)?;
    if !response.status().is_success() {
        return Err(AppError::new("auth_xbox", "Xbox 认证失败"));
    }
    let xbl: XblResponse = response.json().await.map_err(net)?;
    let uhs = xbl
        .display_claims
        .xui
        .first()
        .map(|x| x.uhs.clone())
        .ok_or_else(|| AppError::new("auth_xbox", "缺少用户标识"))?;

    let body = serde_json::json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl.token]
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    });
    let response = http
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .json(&body)
        .send()
        .await
        .map_err(net)?;
    if !response.status().is_success() {
        let text = response.text().await.unwrap_or_default();
        let xerr = serde_json::from_str::<XstsError>(&text)
            .ok()
            .map(|e| e.x_err);
        let message = match xerr {
            Some(2148916233) => "该微软账户未注册 Xbox",
            Some(2148916235) => "该地区不支持 Xbox 服务",
            Some(2148916238) => "未成年账户需家庭批准",
            _ => "Xbox 授权失败",
        };
        return Err(AppError::new("auth_xsts", message));
    }
    let xsts: XblResponse = response.json().await.map_err(net)?;
    Ok((uhs, xsts.token))
}

async fn mc_login(http: &reqwest::Client, uhs: &str, xsts_token: &str) -> AppResult<String> {
    #[derive(Deserialize)]
    struct McResponse {
        access_token: String,
    }
    let body = serde_json::json!({
        "identityToken": format!("XBL3.0 x={uhs};{xsts_token}")
    });
    let response = http
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&body)
        .send()
        .await
        .map_err(net)?;
    if !response.status().is_success() {
        return Err(AppError::new("auth_microsoft", "Minecraft 认证失败"));
    }
    let mc: McResponse = response.json().await.map_err(net)?;
    Ok(mc.access_token)
}

async fn mc_profile(http: &reqwest::Client, token: &str) -> AppResult<(String, String)> {
    #[derive(Deserialize)]
    struct Profile {
        id: String,
        name: String,
    }
    let response = http
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(token)
        .send()
        .await
        .map_err(net)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(AppError::new("no_game", "该账号未拥有 Minecraft"));
    }
    if !response.status().is_success() {
        return Err(AppError::new("auth_profile", "档案获取失败"));
    }
    let profile: Profile = response.json().await.map_err(net)?;
    Ok((profile.id, profile.name))
}

pub fn save_session(session: &Session) -> AppResult<()> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &session.uuid)
        .map_err(|e| AppError::new("keyring", e.to_string()))?;
    let data =
        serde_json::to_string(session).map_err(|e| AppError::new("keyring", e.to_string()))?;
    entry
        .set_password(&data)
        .map_err(|e| AppError::new("keyring", e.to_string()))
}

pub fn load_session(uuid: &str) -> AppResult<Option<Session>> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, uuid)
        .map_err(|e| AppError::new("keyring", e.to_string()))?;
    match entry.get_password() {
        Ok(data) => Ok(serde_json::from_str(&data).ok()),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::new("keyring", e.to_string())),
    }
}

pub fn delete_session(uuid: &str) -> AppResult<()> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, uuid)
        .map_err(|e| AppError::new("keyring", e.to_string()))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AppError::new("keyring", e.to_string())),
    }
}

/// 离线 UUID
pub fn offline_uuid(name: &str) -> String {
    let mut bytes = md5::compute(format!("OfflinePlayer:{name}").as_bytes()).0;
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
