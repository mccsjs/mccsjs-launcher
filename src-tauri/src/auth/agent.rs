use std::path::PathBuf;

use crate::{error::Error, state::AppState};

const LATEST_URL: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";
const MIRROR_URL: &str =
    "https://bmclapi2.bangbang93.com/mirrors/authlib-injector/artifact/latest.json";

#[derive(serde::Deserialize)]
struct ArtifactInfo {
    download_url: String,
    checksums: Checksums,
}

#[derive(serde::Deserialize)]
struct Checksums {
    sha256: String,
}

fn agent_path(state: &AppState) -> PathBuf {
    state.paths.libraries().join("authlib-injector.jar")
}

pub async fn ensure_agent(state: &AppState) -> crate::error::Result<PathBuf> {
    let path = agent_path(state);
    if path.exists() {
        return Ok(path);
    }

    let info = fetch_info(state).await?;
    let url = info.download_url.replace(
        "bmclapi2.bangbang93.com/mirrors/authlib-injector",
        "authlib-injector.yushi.moe",
    );
    let response = match state
        .network
        .send_download_once(
            state
                .network
                .download_get(&url)
                .header(reqwest::header::ACCEPT_ENCODING, "identity"),
        )
        .await
    {
        Ok(response) => response,
        Err(_) => {
            let mirror = url.replace(
                "authlib-injector.yushi.moe",
                "bmclapi2.bangbang93.com/mirrors/authlib-injector",
            );
            state
                .network
                .send_download_once(
                    state
                        .network
                        .download_get(&mirror)
                        .header(reqwest::header::ACCEPT_ENCODING, "identity"),
                )
                .await?
        }
    };
    let bytes = response.bytes().await?;
    use sha2::Digest;
    let digest = hex::encode(sha2::Sha256::digest(&bytes));
    if !digest.eq_ignore_ascii_case(&info.checksums.sha256) {
        return Err(Error::other("authlib-injector 校验和不匹配。"));
    }
    state.files.write_atomic(&path, &bytes)?;
    Ok(path)
}

async fn fetch_info(state: &AppState) -> crate::error::Result<ArtifactInfo> {
    let response = match state.network.send_once(state.network.get(LATEST_URL)).await {
        Ok(response) if response.status().is_success() => response,
        _ => {
            state
                .network
                .send_once(state.network.get(MIRROR_URL))
                .await?
        }
    };
    let bytes = response.bytes().await?;
    serde_json::from_slice(&bytes)
        .map_err(|e| Error::other(format!("authlib-injector 元数据无效：{e}")))
}
