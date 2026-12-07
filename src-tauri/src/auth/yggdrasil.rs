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

/// 皮肤站角色的纹理（皮肤 URL + 模型 + 披风 URL）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Textures {
    pub skin_url: Option<String>,
    pub variant: Option<String>,
    pub cape_url: Option<String>,
}

#[derive(serde::Deserialize)]
struct SessionProfile {
    #[serde(default)]
    properties: Vec<SessionProperty>,
}

#[derive(serde::Deserialize)]
struct SessionProperty {
    name: String,
    value: String,
}

#[derive(serde::Deserialize)]
struct TexturePayload {
    #[serde(default)]
    textures: TextureMap,
}

#[derive(serde::Deserialize, Default)]
struct TextureMap {
    #[serde(rename = "SKIN")]
    skin: Option<TextureEntry>,
    #[serde(rename = "CAPE")]
    cape: Option<TextureEntry>,
}

#[derive(serde::Deserialize)]
struct TextureEntry {
    url: String,
    #[serde(default)]
    metadata: TextureMetadata,
}

#[derive(serde::Deserialize, Default)]
struct TextureMetadata {
    model: Option<String>,
}

/// 从皮肤站拉取角色纹理。
pub async fn fetch_textures(
    network: &NetworkManager,
    api_root: &str,
    profile_id: &str,
) -> crate::error::Result<Textures> {
    use base64::Engine;
    let url = format!("{api_root}/sessionserver/session/minecraft/profile/{profile_id}");
    let response = network.send_once(network.get(&url)).await?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(Textures {
            skin_url: None,
            variant: None,
            cape_url: None,
        });
    }
    if !response.status().is_success() {
        return Err(Error::other(format!(
            "skin server profile returned {}",
            response.status()
        )));
    }
    let bytes = response.bytes().await?;
    let profile: SessionProfile = serde_json::from_slice(&bytes)
        .map_err(|e| Error::other(format!("invalid session profile: {e}")))?;
    let encoded = profile
        .properties
        .iter()
        .find(|property| property.name == "textures")
        .map(|property| property.value.as_str())
        .ok_or_else(|| Error::other("session profile has no textures property"))?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(encoded))
        .map_err(|e| Error::other(format!("invalid textures Base64: {e}")))?;
    let payload: TexturePayload = serde_json::from_slice(&decoded)
        .map_err(|e| Error::other(format!("invalid textures JSON: {e}")))?;
    let skin = payload.textures.skin;
    let cape = payload.textures.cape;
    Ok(Textures {
        skin_url: skin.as_ref().map(|skin| skin.url.clone()),
        variant: skin.as_ref().map(|skin| {
            if skin.metadata.model.as_deref() == Some("slim") {
                "slim".to_string()
            } else {
                "classic".to_string()
            }
        }),
        cape_url: cape.map(|cape| cape.url),
    })
}
