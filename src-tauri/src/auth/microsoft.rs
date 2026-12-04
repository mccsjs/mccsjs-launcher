//! 微软登录

use super::{http_client, network_error, AuthOutcome};
use crate::model::{Account, AccountKind};
use crate::vault::SecretBundle;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;

const AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const DEVICE_CODE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

const SCOPE: &str = "XboxLive.signin offline_access";

/// 内置应用 ID
pub const BUILT_IN_CLIENT_ID: &str = "8a6c2c60-3091-4d2a-989d-ada54a926b03";

/// 取生效的应用 ID
pub fn effective_client_id(configured: &str) -> String {
    let value = configured.trim();
    if !value.is_empty() {
        return value.to_string();
    }
    // 本机开发覆盖 仅编译期生效 不写入配置与发布包
    if let Some(override_id) = option_env!("MCL_DEV_CLIENT_ID") {
        let override_id = override_id.trim();
        if !override_id.is_empty() {
            return override_id.to_string();
        }
    }
    BUILT_IN_CLIENT_ID.trim().to_string()
}

/// 浏览器登录材料
pub struct BrowserLogin {
    pub auth_url: String,
    pub redirect_uri: String,
}

/// 生成 verifier
pub fn new_verifier() -> String {
    let mut raw = String::with_capacity(64);
    for _ in 0..2 {
        raw.push_str(&uuid::Uuid::new_v4().simple().to_string());
    }
    raw
}

fn challenge_for(verifier: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest.as_ref())
}

/// 拼出浏览器授权地址
pub fn build_browser_login(client_id: &str, port: u16, state: &str, verifier: &str) -> BrowserLogin {
    let redirect_uri = format!("http://localhost:{port}");
    let challenge = challenge_for(verifier);
    let auth_url = format!(
        "{AUTHORIZE_URL}?client_id={client_id}&response_type=code&redirect_uri={redirect}&response_mode=form_post&scope={scope}&state={state}&prompt=select_account&code_challenge={challenge}&code_challenge_method=S256",
        redirect = url_encode(&redirect_uri),
        scope = url_encode(SCOPE),
        state = url_encode(state),
        challenge = challenge,
    );
    BrowserLogin {
        auth_url,
        redirect_uri,
    }
}

fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// 授权码换令牌
pub async fn exchange_code(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<AuthOutcome, String> {
    let response = http_client()?
        .post(TOKEN_URL)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
            ("scope", SCOPE),
        ])
        .send()
        .await
        .map_err(|e| network_error("换取登录令牌", e))?;

    if !response.status().is_success() {
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        let code = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let detail = body
            .get("error_description")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        return Err(explain_token_error(code, detail));
    }

    let token: TokenResponse = response
        .json()
        .await
        .map_err(|e| format!("令牌内容无法解析：{e}"))?;
    complete_login(token).await
}

fn explain_token_error(code: &str, detail: &str) -> String {
    let text = detail.split('\n').next().unwrap_or_default();
    if code == "invalid_grant" {
        return "授权码已失效或已被使用，请重新登录".to_string();
    }
    if detail.contains("AADSTS50011") {
        return "回调地址没有登记。请在 Azure 应用里添加重定向 URI http://localhost".to_string();
    }
    if detail.contains("AADSTS7000218") {
        return "应用没有开启公共客户端流，请在身份验证页里允许".to_string();
    }
    if detail.contains("AADSTS70008") {
        return "授权码已过期，请重新登录".to_string();
    }
    if text.is_empty() {
        format!("换取令牌失败：{code}")
    } else {
        text.to_string()
    }
}

/// 设备码提示
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePrompt {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    #[serde(default = "default_interval")]
    interval: u64,
}

fn default_interval() -> u64 {
    5
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct OAuthError {
    error: String,
    #[serde(default)]
    error_description: String,
}

/// 轮询结果
pub enum PollResult {
    /// 等待授权
    Pending,
    /// 放慢轮询
    SlowDown,
    /// 完成
    Ready(Box<AuthOutcome>),
    /// 失败
    Failed(String),
}

pub fn validate_client_id(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err("请先填写微软应用 ID".to_string());
    }
    // 只做宽松校验
    let shaped = value.len() == 36 && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if !shaped {
        return Err("微软应用 ID 应该是 36 位、由十六进制和连字符组成的编号".to_string());
    }
    Ok(value.to_string())
}

/// 申请设备码
pub async fn begin(client_id: &str) -> Result<(String, DevicePrompt), String> {
    let response = http_client()?
        .post(DEVICE_CODE_URL)
        .form(&[("client_id", client_id), ("scope", SCOPE)])
        .send()
        .await
        .map_err(|e| network_error("申请登录码", e))?;

    if !response.status().is_success() {
        return Err(format!(
            "申请登录码被拒绝（HTTP {}），请确认应用 ID 有效且已允许公共客户端流",
            response.status().as_u16()
        ));
    }

    let body: DeviceCodeResponse = response
        .json()
        .await
        .map_err(|e| format!("登录码内容无法解析：{e}"))?;

    let prompt = DevicePrompt {
        user_code: body.user_code,
        verification_uri: body.verification_uri,
        expires_in: body.expires_in,
        interval: body.interval.max(3),
    };
    Ok((body.device_code, prompt))
}

/// 轮询一次
pub async fn poll(client_id: &str, device_code: &str) -> PollResult {
    let client = match http_client() {
        Ok(value) => value,
        Err(message) => return PollResult::Failed(message),
    };

    let response = match client
        .post(TOKEN_URL)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ])
        .send()
        .await
    {
        Ok(value) => value,
        Err(error) => return PollResult::Failed(network_error("查询授权结果", error)),
    };

    if response.status().is_success() {
        let token: TokenResponse = match response.json().await {
            Ok(value) => value,
            Err(error) => return PollResult::Failed(format!("令牌内容无法解析：{error}")),
        };
        return match complete_login(token).await {
            Ok(outcome) => PollResult::Ready(Box::new(outcome)),
            Err(message) => PollResult::Failed(message),
        };
    }

    let error: OAuthError = match response.json().await {
        Ok(value) => value,
        Err(_) => return PollResult::Failed("授权服务返回了无法识别的内容，请稍后重试".to_string()),
    };

    match error.error.as_str() {
        "authorization_pending" => PollResult::Pending,
        "slow_down" => PollResult::SlowDown,
        "expired_token" => PollResult::Failed("登录码已过期，请重新开始登录".to_string()),
        "authorization_declined" => PollResult::Failed("授权被取消".to_string()),
        "bad_verification_code" => PollResult::Failed("登录码无效，请重新开始登录".to_string()),
        _ => {
            let detail = if error.error_description.is_empty() {
                error.error
            } else {
                format!("{}（{}）", error.error_description, error.error)
            };
            PollResult::Failed(format!("授权失败：{detail}"))
        }
    }
}

/// 刷新令牌
pub async fn refresh(client_id: &str, refresh_token: &str) -> Result<AuthOutcome, String> {
    let response = http_client()?
        .post(TOKEN_URL)
        .form(&[
            ("client_id", client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("scope", SCOPE),
        ])
        .send()
        .await
        .map_err(|e| network_error("刷新登录状态", e))?;

    if !response.status().is_success() {
        return Err("登录状态已失效，请重新登录".to_string());
    }

    let token: TokenResponse = response
        .json()
        .await
        .map_err(|e| format!("刷新结果无法解析：{e}"))?;
    complete_login(token).await
}

/// 完整认证链
async fn complete_login(token: TokenResponse) -> Result<AuthOutcome, String> {
    let client = http_client()?;
    let refresh_token = token.refresh_token.clone();

    let (xbl_token, _) = xbox_authenticate(&client, &token.access_token).await?;
    let (xsts_token, user_hash) = xsts_authorize(&client, &xbl_token).await?;
    let (minecraft_token, expires_in) = minecraft_login(&client, &user_hash, &xsts_token).await?;
    let profile = minecraft_profile(&client, &minecraft_token).await?;

    let expires_at = expires_in.map(|seconds| crate::now_seconds() + seconds);

    let account = Account::new(
        format!("ms-{}", profile.id),
        AccountKind::Microsoft,
        profile.name,
        profile.id,
        None,
        true,
    );

    Ok(AuthOutcome {
        account,
        secret: SecretBundle {
            access_token: Some(minecraft_token),
            refresh_token,
            client_token: None,
            expires_at,
        },
    })
}

async fn xbox_authenticate(
    client: &reqwest::Client,
    ms_token: &str,
) -> Result<(String, String), String> {
    let body = serde_json::json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={ms_token}")
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    });

    let response = client
        .post(XBL_URL)
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error("Xbox 认证", e))?;

    if !response.status().is_success() {
        return Err(format!(
            "Xbox 认证未通过（HTTP {}），请稍后重试",
            response.status().as_u16()
        ));
    }

    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Xbox 认证结果无法解析：{e}"))?;

    Ok((read_token(&value)?, read_user_hash(&value)?))
}

async fn xsts_authorize(
    client: &reqwest::Client,
    xbl_token: &str,
) -> Result<(String, String), String> {
    let body = serde_json::json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl_token]
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    });

    let response = client
        .post(XSTS_URL)
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error("Xbox 授权", e))?;

    if !response.status().is_success() {
        // 具体原因在 XErr 里
        let detail: serde_json::Value = response.json().await.unwrap_or_default();
        let code = detail.get("XErr").and_then(|v| v.as_u64()).unwrap_or(0);
        return Err(xsts_message(code));
    }

    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Xbox 授权结果无法解析：{e}"))?;

    let user_hash = value
        .get("DisplayClaims")
        .and_then(|v| v.get("xui"))
        .and_then(|v| v.as_array())
        .and_then(|list| list.first())
        .and_then(|v| v.get("uhs"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    Ok((read_token(&value)?, user_hash))
}

fn read_token(value: &serde_json::Value) -> Result<String, String> {
    value
        .get("Token")
        .and_then(|v| v.as_str())
        .map(|v| v.to_string())
        .ok_or_else(|| "认证服务没有返回令牌".to_string())
}

fn read_user_hash(value: &serde_json::Value) -> Result<String, String> {
    value
        .get("DisplayClaims")
        .and_then(|v| v.get("xui"))
        .and_then(|v| v.as_array())
        .and_then(|list| list.first())
        .and_then(|v| v.get("uhs"))
        .and_then(|v| v.as_str())
        .map(|v| v.to_string())
        .ok_or_else(|| "认证服务没有返回用户标识".to_string())
}

fn xsts_message(code: u64) -> String {
    match code {
        2148916227 => "这个微软账户已被 Xbox Live 封禁，无法登录".to_string(),
        2148916233 => "这个微软账户还没有 Xbox 档案。请先到 xbox.com 创建档案再回来登录".to_string(),
        2148916235 => "当前所在地区不支持 Xbox Live，暂时无法登录".to_string(),
        2148916236 | 2148916237 => "这个账户需要先完成成人身份验证".to_string(),
        2148916238 => "这是未成年账户，需要家庭组的管理者先把它加入家庭组".to_string(),
        0 => "Xbox 授权未通过，请稍后重试".to_string(),
        other => format!("Xbox 授权未通过（错误码 {other}）"),
    }
}

async fn minecraft_login(
    client: &reqwest::Client,
    user_hash: &str,
    xsts_token: &str,
) -> Result<(String, Option<u64>), String> {
    let body = serde_json::json!({
        "identityToken": format!("XBL3.0 x={user_hash};{xsts_token}")
    });

    let response = client
        .post(MC_LOGIN_URL)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error("换取 Minecraft 令牌", e))?;

    if !response.status().is_success() {
        let status = response.status().as_u16();
        let detail = response.text().await.unwrap_or_default();
        let detail = detail.trim();
        let detail: String = detail.chars().take(160).collect();
        return Err(if detail.is_empty() {
            format!("换取 Minecraft 令牌失败（HTTP {status}）")
        } else {
            format!("换取 Minecraft 令牌失败（HTTP {status}）：{detail}")
        });
    }

    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Minecraft 令牌无法解析：{e}"))?;

    let token = value
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Minecraft 没有返回访问令牌".to_string())?
        .to_string();
    let expires_in = value.get("expires_in").and_then(|v| v.as_u64());
    Ok((token, expires_in))
}

struct Profile {
    id: String,
    name: String,
}

async fn minecraft_profile(client: &reqwest::Client, token: &str) -> Result<Profile, String> {
    let response = client
        .get(MC_PROFILE_URL)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| network_error("读取 Minecraft 档案", e))?;

    if response.status().as_u16() == 404 {
        return Err("这个账户没有 Java 版档案，无法作为正版账户使用".to_string());
    }
    if !response.status().is_success() {
        return Err(format!(
            "读取 Minecraft 档案失败（HTTP {}）",
            response.status().as_u16()
        ));
    }

    let value: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Minecraft 档案无法解析：{e}"))?;

    let id = value
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Minecraft 档案缺少玩家 ID".to_string())?
        .to_string();
    let name = value
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Minecraft 档案缺少玩家名称".to_string())?
        .to_string();

    Ok(Profile { id, name })
}
