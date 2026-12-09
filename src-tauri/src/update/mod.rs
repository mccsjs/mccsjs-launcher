use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use futures::StreamExt;

use crate::{error::{Error, Result}, network::NetworkManager};

pub const REPO_URL: &str = "https://github.com/mccsjs/mccsjs-launcher";

pub const UPDATE_SERVER_BASE: &str = "https://up.mccsjs.cn/";
const UPDATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub force_update: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    pub download_url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub force_update: bool,
    pub published_at: Option<String>,
    pub download_url: String,
    pub sha256: String,
    pub size: u64,
}

pub fn channel_manifest_url(channel: &str) -> Result<String> {
    let file = match channel {
        "release" => "latest.json",
        "beta" | "dev" => "beta.json",
        other => {
            return Err(Error::other(format!("未知更新渠道：{other}")));
        }
    };
    Ok(format!("{UPDATE_SERVER_BASE}{file}"))
}

pub fn parse_version(value: &str) -> Vec<u64> {
    value
        .split(['.', '-', '+', ' '])
        .filter_map(|part| part.parse().ok())
        .collect()
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    let now = parse_version(current);
    let remote = parse_version(latest);
    for index in 0..remote.len().max(now.len()) {
        let a = now.get(index).copied().unwrap_or(0);
        let b = remote.get(index).copied().unwrap_or(0);
        if b > a {
            return true;
        }
        if b < a {
            return false;
        }
    }
    false
}

pub async fn check_update(
    client: &NetworkManager,
    channel: &str,
    current: &str,
) -> Result<Option<UpdateInfo>> {
    let url = channel_manifest_url(channel)?;
    let response = tokio::time::timeout(UPDATE_TIMEOUT, client.get(url).send())
        .await
        .map_err(|_| Error::other("更新服务器响应超时"))??;
    if !response.status().is_success() {
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        return Err(Error::other(format!(
            "更新清单获取失败：HTTP {}",
            response.status()
        )));
    }
    let manifest: UpdateManifest = response.json().await?;
    if !is_newer(current, &manifest.version) {
        return Ok(None);
    }
    Ok(Some(UpdateInfo {
        version: manifest.version,
        notes: manifest.notes,
        force_update: manifest.force_update,
        published_at: manifest.published_at,
        download_url: manifest.download_url,
        sha256: manifest.sha256,
        size: manifest.size,
    }))
}

pub async fn download_update(
    client: &NetworkManager,
    app: &AppHandle,
    download_url: &str,
    sha256: &str,
    size: u64,
) -> Result<PathBuf> {
    let temp = std::env::temp_dir().join(format!("mccsjs-update-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp);
    let dest = temp.join("update.exe");

    let response = tokio::time::timeout(UPDATE_TIMEOUT, client.get(download_url).send())
        .await
        .map_err(|_| Error::other("更新下载超时"))??;
    if !response.status().is_success() {
        return Err(Error::other(format!(
            "更新下载失败：HTTP {}",
            response.status()
        )));
    }

    let mut stream = response.bytes_stream();
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut file = tokio::fs::File::create(&dest)
        .await
        .map_err(|error| Error::other(format!("无法创建更新文件：{error}")))?;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        written += chunk.len() as u64;
        let _ = app.emit(
            "update:progress",
            serde_json::json!({ "downloaded": written, "total": size }),
        );
    }
    file.sync_all().await?;
    drop(file);

    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(&dest);
        return Err(Error::other("更新文件校验失败（SHA-256 不匹配）"));
    }
    if written != size {
        let _ = std::fs::remove_file(&dest);
        return Err(Error::other(format!(
            "更新文件大小不符：期望 {size}，实际 {written}"
        )));
    }
    Ok(dest)
}

pub fn install_update(path: &Path) -> Result<()> {
    let status = std::process::Command::new(path)
        .arg("/S")
        .status()
        .map_err(|error| Error::other(format!("无法启动更新安装器：{error}")))?;
    if !status.success() {
        return Err(Error::other("更新安装失败"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePolicy {
    SelfManaged,
    PackageManaged,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallSource {
    pub id: String,
    pub label: String,
    pub policy: UpdatePolicy,
    pub update_hint: String,
}

fn source(id: &str, label: &str, policy: UpdatePolicy, update_hint: &str) -> InstallSource {
    InstallSource {
        id: id.to_string(),
        label: label.to_string(),
        policy,
        update_hint: update_hint.to_string(),
    }
}

pub fn install_source() -> InstallSource {
    source(
        "windows",
        "Windows 安装程序",
        UpdatePolicy::SelfManaged,
        "启动器会自动检查更新，也可以手动下载安装。",
    )
}
