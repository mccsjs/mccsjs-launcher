//! 认证入口

pub mod callback;
pub mod microsoft;
pub mod offline;
pub mod yggdrasil;

use crate::model::Account;
use crate::vault::SecretBundle;

/// 认证结果
pub struct AuthOutcome {
    pub account: Account,
    pub secret: SecretBundle,
}

/// HTTP 客户端
pub fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("mccsjs-launcher/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| format!("无法初始化网络组件：{e}"))
}

/// 网络错误提示
pub fn network_error(context: &str, error: reqwest::Error) -> String {
    if error.is_timeout() {
        format!("{context}超时，请检查网络或代理设置")
    } else if error.is_connect() {
        format!("{context}时无法连接服务器，请检查网络或代理设置")
    } else {
        format!("{context}失败：{error}")
    }
}


/// 解码 Base64
pub fn decode_base64(value: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(value)
        .map_err(|e| format!("皮肤信息解码失败：{e}"))
}
