use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::{error::Error, network::NetworkManager};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Metadata {
    pub server_name: String,
}

#[derive(Debug, Clone)]
pub struct Authenticated {
    pub access_token: String,
    pub client_token: String,
    pub profiles: Vec<Profile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetadataDocument {
    #[serde(default)]
    meta: MetadataMeta,
}

#[derive(Deserialize, Default)]
struct MetadataMeta {
    #[serde(default)]
    server_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthResponse {
    access_token: String,
    client_token: String,
    #[serde(default)]
    available_profiles: Vec<Profile>,
    selected_profile: Option<Profile>,
}

#[derive(Deserialize)]
struct ErrorResponse {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_message: Option<String>,
}

pub fn normalize_api_root(input: &str) -> crate::error::Result<String> {
    let mut url = Url::parse(input.trim())
        .map_err(|e| Error::other(format!("invalid skin server URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(Error::other("skin server URL must be HTTP or HTTPS"));
    }
    if url.username() != "" || url.password().is_some() {
        return Err(Error::other("skin server URL cannot contain credentials"));
    }
    url.set_query(None);
    url.set_fragment(None);
    let path = url.path().trim_end_matches('/').to_string();
    url.set_path(&path);
    Ok(url.to_string().trim_end_matches('/').to_string())
}

pub async fn fetch_metadata(
    network: &NetworkManager,
    api_root: &str,
) -> crate::error::Result<Metadata> {
    let response = network.send_once(network.get(api_root)).await?;
    if !response.status().is_success() {
        return Err(Error::other(format!(
            "skin server returned {}",
            response.status()
        )));
    }
    let body = response.bytes().await?;
    let document: MetadataDocument = serde_json::from_slice(&body)
        .map_err(|e| Error::other(format!("invalid skin server metadata: {e}")))?;
    let fallback = Url::parse(api_root)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| "Yggdrasil".to_string());
    let _ = api_root;
    Ok(Metadata {
        server_name: document
            .meta
            .server_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(fallback),
    })
}

pub async fn authenticate(
    network: &NetworkManager,
    api_root: &str,
    username: &str,
    password: &str,
    client_token: &str,
) -> crate::error::Result<Authenticated> {
    let url = format!("{api_root}/authserver/authenticate");
    let request = network.post(&url).json(&serde_json::json!({
        "agent": { "name": "Minecraft", "version": 1 },
        "username": username,
        "password": password,
        "clientToken": client_token,
        "requestUser": true,
    }));
    let response = network.send_once(request).await?;
    if !response.status().is_success() {
        return Err(parse_error(response).await);
    }
    let body = response.bytes().await?;
    let result: AuthResponse = serde_json::from_slice(&body)
        .map_err(|e| Error::other(format!("invalid authentication response: {e}")))?;
    let mut profiles = result.available_profiles;
    if let Some(selected) = result.selected_profile {
        if !profiles.iter().any(|profile| profile.id == selected.id) {
            profiles.push(selected);
        }
    }
    if profiles.is_empty() {
        return Err(Error::other("skin server returned no characters"));
    }
    Ok(Authenticated {
        access_token: result.access_token,
        client_token: result.client_token,
        profiles,
    })
}

#[allow(dead_code)]
pub async fn refresh(
    network: &NetworkManager,
    api_root: &str,
    access_token: &str,
    client_token: &str,
) -> crate::error::Result<Authenticated> {
    let url = format!("{api_root}/authserver/refresh");
    let request = network.post(&url).json(&serde_json::json!({
        "accessToken": access_token,
        "clientToken": client_token,
        "requestUser": true,
    }));
    let response = network.send_once(request).await?;
    if !response.status().is_success() {
        return Err(parse_error(response).await);
    }
    let body = response.bytes().await?;
    let result: AuthResponse = serde_json::from_slice(&body)
        .map_err(|e| Error::other(format!("invalid refresh response: {e}")))?;
    let profiles = result.available_profiles;
    if profiles.is_empty() {
        return Err(Error::other("skin server returned no characters"));
    }
    Ok(Authenticated {
        access_token: result.access_token,
        client_token: result.client_token,
        profiles,
    })
}

async fn parse_error(response: crate::network::ManagedResponse) -> Error {
    let status = response.status();
    let bytes = response.bytes().await.unwrap_or_default();
    let body: ErrorResponse = serde_json::from_slice(&bytes).unwrap_or(ErrorResponse {
        error: None,
        error_message: None,
    });
    let message = body
        .error_message
        .or(body.error)
        .unwrap_or_else(|| format!("skin server returned {status}"));
    Error::other(message)
}
