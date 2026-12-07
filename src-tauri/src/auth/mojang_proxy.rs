use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::Url;

use crate::network::NetworkManager;

static USE_MIRROR: AtomicBool = AtomicBool::new(false);

const SERVICES: [(&str, &str); 5] = [
    ("auth", "https://auth.msp.fallenbreath.me"),
    ("account", "https://account.msp.fallenbreath.me"),
    ("session", "https://session.msp.fallenbreath.me"),
    ("services", "https://services.msp.fallenbreath.me"),
    ("profiles", "https://profiles.msp.fallenbreath.me"),
];

pub fn use_mirror() -> bool {
    USE_MIRROR.load(Ordering::Relaxed)
}

pub fn set_use_mirror(value: bool) {
    USE_MIRROR.store(value, Ordering::Relaxed);
}

pub fn proxy_url(original: &str) -> Option<String> {
    let mut url = Url::parse(original).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let proxy_host = match host.as_str() {
        "authserver.mojang.com" => "auth.msp.fallenbreath.me",
        "sessionserver.mojang.com" => "session.msp.fallenbreath.me",
        "api.mojang.com" if url.path().starts_with("/users/profiles/minecraft") => {
            "profiles.msp.fallenbreath.me"
        }
        "api.mojang.com" => "account.msp.fallenbreath.me",
        "api.minecraftservices.com" => "services.msp.fallenbreath.me",
        _ => return None,
    };
    url.set_host(Some(proxy_host)).ok()?;
    Some(url.into())
}

pub fn resolve_url(original: &str) -> String {
    if use_mirror() {
        if let Some(mirror) = proxy_url(original) {
            return mirror;
        }
    }
    original.to_string()
}

/// 探测官方 Mojang 服务是否可达，不可达时切换到 Fallen 代理。
pub async fn detect(network: &NetworkManager) {
    let probe = "https://api.minecraftservices.com/publickeys";
    if probe_service(network, probe).await {
        set_use_mirror(false);
        return;
    }
    if probe_service(network, "https://services.msp.fallenbreath.me/publickeys").await {
        set_use_mirror(true);
        tracing::info!("Mojang services unreachable, using Fallen proxy");
    }
}

async fn probe_service(network: &NetworkManager, url: &str) -> bool {
    let request = network.get(url);
    match network.send_once(request).await {
        Ok(response) => response.status().is_success(),
        Err(_) => false,
    }
}

/// 启动游戏时注入的代理 JVM 参数。
pub fn java_args() -> Vec<String> {
    if !use_mirror() {
        return Vec::new();
    }
    let mut args: Vec<String> = SERVICES
        .iter()
        .map(|(service, host)| format!("-Dminecraft.api.{service}.host={host}"))
        .collect();
    args.push(
        "-Dminecraft.api.discovery.host=https://discovery.msp.fallenbreath.me/minecraft/client"
            .to_string(),
    );
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_mojang_hosts() {
        assert_eq!(
            proxy_url("https://api.minecraftservices.com/minecraft/profile").as_deref(),
            Some("https://services.msp.fallenbreath.me/minecraft/profile")
        );
        assert_eq!(
            proxy_url("https://sessionserver.mojang.com/session/minecraft/join").as_deref(),
            Some("https://session.msp.fallenbreath.me/session/minecraft/join")
        );
        assert_eq!(proxy_url("https://api.modrinth.com/v2/project"), None);
    }

    #[test]
    fn java_args_empty_without_mirror() {
        set_use_mirror(false);
        assert!(java_args().is_empty());
        set_use_mirror(true);
        assert_eq!(java_args().len(), 6);
        set_use_mirror(false);
    }
}
