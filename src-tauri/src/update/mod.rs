use std::path::{Path, PathBuf};

use base64::Engine as _;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

use crate::{error::{Error, Result}, network::NetworkManager};

pub const REPO_URL: &str = "https://github.com/mccsjs/mccsjs-launcher";

pub const UPDATE_SERVER_BASE: &str = "https://up.mccsjs.cn/";
const UPDATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);
/// 更新签名公钥（mcl-updater.key.pub 的密钥行）
const DEFAULT_UPDATE_PUBKEY: &str =
    "RWQIXrA8Kjx8GPmvGmabNk2EbljR2hYW+QYAPmYf6m1SgrPEzSn6CpiQ";

fn update_pubkey() -> &'static str {
    let value = option_env!("MCL_UPDATER_PUBKEY").unwrap_or("").trim();
    if value.is_empty() {
        DEFAULT_UPDATE_PUBKEY
    } else {
        value
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub platforms: Option<Platforms>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Platforms {
    #[serde(default, rename = "windows-x86_64", alias = "windows_x86_64")]
    pub windows_x86_64: Option<PlatformEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlatformEntry {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub download_url: String,
    #[serde(default)]
    pub signature: Option<String>,
    pub sha256: Option<String>,
    pub size: Option<u64>,
}

fn manifest_file(channel: &str) -> Result<&'static str> {
    match channel {
        "release" => Ok("latest.json"),
        "beta" | "dev" => Ok("latest-beta.json"),
        other => Err(Error::other(format!("未知更新渠道：{other}"))),
    }
}

pub fn channel_manifest_url(channel: &str) -> Result<String> {
    Ok(format!("{UPDATE_SERVER_BASE}{}", manifest_file(channel)?))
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
    let entry = manifest
        .platforms
        .as_ref()
        .and_then(|p| p.windows_x86_64.as_ref());
    let download_url = entry
        .and_then(|e| e.url.clone())
        .filter(|url| !url.is_empty())
        .or_else(|| manifest.download_url.clone())
        .ok_or_else(|| Error::other("更新清单缺少下载地址"))?;
    Ok(Some(UpdateInfo {
        version: manifest.version,
        notes: manifest.notes,
        published_at: manifest.published_at.or(manifest.pub_date),
        download_url,
        signature: entry.and_then(|e| e.signature.clone()),
        sha256: entry
            .and_then(|e| e.sha256.clone())
            .or(manifest.sha256),
        size: entry.and_then(|e| e.size).or(manifest.size),
    }))
}

pub async fn download_update(
    client: &NetworkManager,
    app: &AppHandle,
    download_url: &str,
    sha256: Option<&str>,
    size: Option<u64>,
    signature: Option<&str>,
) -> Result<PathBuf> {
    let temp = std::env::temp_dir().join(format!("mccsjs-update-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp);
    let dest = temp.join("update.exe");

    let response = tokio::time::timeout(
        UPDATE_TIMEOUT,
        client
            .download_get(download_url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send(),
    )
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
            serde_json::json!({ "downloaded": written, "total": size.unwrap_or(0) }),
        );
    }
    file.sync_all().await?;
    drop(file);

    let actual = hex::encode(hasher.finalize());
    if let Some(expected) = sha256 {
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&dest);
            return Err(Error::other("更新文件校验失败（SHA-256 不匹配）"));
        }
    }
    if let Some(expected) = size {
        if written != expected {
            let _ = std::fs::remove_file(&dest);
            return Err(Error::other(format!(
                "更新文件大小不符：期望 {expected}，实际 {written}"
            )));
        }
    }
    let bytes = tokio::fs::read(&dest)
        .await
        .map_err(|error| Error::other(format!("读取更新文件失败：{error}")))?;
    if let Err(error) = verify_signature(&bytes, signature) {
        let _ = std::fs::remove_file(&dest);
        return Err(error);
    }
    Ok(dest)
}

fn parse_public_key(value: &str) -> Result<minisign_verify::PublicKey> {
    let value = value.trim();
    if let Ok(key) = minisign_verify::PublicKey::from_base64(value) {
        return Ok(key);
    }
    // 兼容整份公钥文件被 base64 包裹的情况
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(value)
        .map_err(|error| Error::other(format!("更新公钥无效：{error}")))?;
    let text = String::from_utf8_lossy(&decoded);
    let key_line = text
        .lines()
        .nth(1)
        .ok_or_else(|| Error::other("更新公钥格式无效"))?;
    minisign_verify::PublicKey::from_base64(key_line.trim())
        .map_err(|error| Error::other(format!("更新公钥无效：{error}")))
}

fn decode_signature(value: &str) -> Result<minisign_verify::Signature> {
    let value = value.trim();
    if value.contains("trusted comment:") {
        return minisign_verify::Signature::decode(value)
            .map_err(|error| Error::other(format!("更新签名无效：{error}")));
    }
    // 兼容整份签名被 base64 包裹的单行格式
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(value)
        .map_err(|_| Error::other("更新签名格式不正确：请粘贴 .sig 文件全部内容"))?;
    let text = String::from_utf8_lossy(&decoded);
    if !text.contains("trusted comment:") {
        return Err(Error::other(
            "更新签名格式不正确：请粘贴 .sig 文件全部内容",
        ));
    }
    minisign_verify::Signature::decode(&text)
        .map_err(|error| Error::other(format!("更新签名无效：{error}")))
}

fn verify_signature(bytes: &[u8], signature: Option<&str>) -> Result<()> {
    let key = update_pubkey();
    if key.is_empty() {
        tracing::warn!("未配置更新公钥，跳过签名校验");
        return Ok(());
    }
    let Some(signature) = signature.map(str::trim).filter(|value| !value.is_empty()) else {
        return Err(Error::other("更新清单缺少签名，已拒绝安装"));
    };
    let public_key = parse_public_key(key)?;
    let signature = decode_signature(signature)?;
    public_key
        .verify(bytes, &signature, true)
        .map_err(|error| Error::other(format!("更新签名校验失败：{error}")))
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

#[cfg(test)]
mod tests {
    use super::*;

    // 真实产物的单行 base64 包裹签名（1.0.8）
    const WRAPPED_SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRSVhyQThLang4R05OL3cvQkNOdVpCMG8vMy9PanpyeU9nTmNlbWpISDZtdEtMRkdKTVZQUS9weGNIcFI5S1dPMkJXM3BTK25ESFFEWkJpVk9NdDhaenlTR2xrTWJjY0EwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3MTM5MzAyCWZpbGU6bWNjc2pzIExhdW5jaGVyXzEuMC44X3g2NC1zZXR1cC5leGUKeHpsVVcxZkM5eEZZem5Rd01OUHhhMFFXcFNxR01uT2Z2ZGEwUytFR3loN0lwK3d5ZlBXUWlKWElaQ0pueEowMU1aOVdMTk15MjdVcE5yN0JnbVV4QUE9PQo=";

    #[test]
    fn decodes_a_wrapped_single_line_signature() {
        decode_signature(WRAPPED_SIG).unwrap();
    }

    #[test]
    fn rejects_a_signature_without_trusted_comment() {
        assert!(decode_signature("not-a-signature").is_err());
    }

    #[test]
    fn parses_the_embedded_public_key() {
        assert!(parse_public_key(update_pubkey()).is_ok());
    }

    // 需要本地已构建并签名的安装包
    #[test]
    #[ignore]
    fn verifies_the_real_signed_installer() {
        let dir = "E:/LAUNCHER/src-tauri/target/release/bundle/nsis";
        let entry = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.extension().is_some_and(|ext| ext == "sig")
                    && path.with_extension("").is_file()
            })
            .expect("no signed installer found");
        let exe_path = entry.with_extension("");
        let exe = std::fs::read(&exe_path).unwrap();
        let sig = std::fs::read_to_string(&entry).unwrap();
        verify_signature(&exe, Some(sig.trim())).unwrap();
        println!("verified {}", exe_path.display());
    }
}
