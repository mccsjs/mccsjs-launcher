use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::Deserialize;

use crate::download::{download_all, DownloadProgress, DownloadTask};
use crate::paths;
use crate::{AppError, AppResult};

const RUNTIME_ALL_URL: &str =
    "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const PLATFORM: &str = "windows-x64";

#[derive(Debug, Clone)]
pub struct JavaRuntime {
    pub path: PathBuf,
    pub major: u32,
}

fn parse_major(text: &str) -> Option<u32> {
    let line = text.lines().find(|line| line.contains("version"))?;
    let start = line.find('"')? + 1;
    let rest = &line[start..];
    let end = rest.find('"')?;
    let version = &rest[..end];
    let segment = version.strip_prefix("1.").unwrap_or(version);
    let digits: String = segment.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

pub fn detect_major(java: &Path) -> Option<u32> {
    let output = Command::new(java).arg("-version").output().ok()?;
    parse_major(&String::from_utf8_lossy(&output.stderr))
        .or_else(|| parse_major(&String::from_utf8_lossy(&output.stdout)))
}

pub fn find_installed(required_major: u32) -> Option<JavaRuntime> {
    let root = paths::game_dir().join("runtime");
    let mut exes = Vec::new();
    collect_java(&root, 0, &mut exes);
    exes.into_iter()
        .filter_map(|path| detect_major(&path).map(|major| JavaRuntime { path, major }))
        .filter(|runtime| runtime.major >= required_major)
        .min_by_key(|runtime| runtime.major)
}

pub fn find_system(required_major: u32) -> Option<JavaRuntime> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        candidates.push(PathBuf::from(home).join("bin").join("java.exe"));
    }
    candidates.push(PathBuf::from("java"));
    candidates
        .into_iter()
        .filter_map(|path| detect_major(&path).map(|major| JavaRuntime { path, major }))
        .filter(|runtime| runtime.major >= required_major)
        .min_by_key(|runtime| runtime.major)
}

fn collect_java(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_java(&path, depth + 1, out);
        } else if path.file_name().is_some_and(|name| name == "java.exe") {
            out.push(path);
        }
    }
}

fn component_for(major: u32) -> &'static str {
    if major <= 8 {
        "jre-legacy"
    } else if major <= 16 {
        "java-runtime-beta"
    } else if major <= 20 {
        "java-runtime-gamma"
    } else {
        "java-runtime-delta"
    }
}

pub async fn ensure_java<F>(
    client: &reqwest::Client,
    required_major: u32,
    component: Option<&str>,
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<JavaRuntime>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    if let Some(found) = find_installed(required_major) {
        return Ok(found);
    }
    if let Some(found) = find_system(required_major) {
        return Ok(found);
    }
    let component =
        component.map_or_else(|| component_for(required_major).to_string(), str::to_owned);
    let base = download_runtime(client, &component, concurrency, cancel, on_progress).await?;
    let mut exes = Vec::new();
    collect_java(&base, 0, &mut exes);
    let path = exes
        .into_iter()
        .next()
        .ok_or_else(|| AppError::new("java", "运行时缺少 java.exe"))?;
    let major = detect_major(&path).unwrap_or(required_major);
    Ok(JavaRuntime { path, major })
}

#[derive(Deserialize)]
struct RuntimeIndexEntry {
    manifest: RuntimeManifestRef,
}

#[derive(Deserialize)]
struct RuntimeManifestRef {
    url: String,
}

#[derive(Deserialize)]
struct RuntimeManifest {
    files: HashMap<String, RuntimeFile>,
}

#[derive(Deserialize)]
struct RuntimeFile {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    downloads: Option<RuntimeDownloads>,
    #[serde(default)]
    target: Option<String>,
}

#[derive(Deserialize)]
struct RuntimeDownloads {
    #[serde(default)]
    raw: Option<RuntimeArtifact>,
}

#[derive(Deserialize)]
struct RuntimeArtifact {
    url: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

async fn download_runtime<F>(
    client: &reqwest::Client,
    component: &str,
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<PathBuf>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    let text = crate::mirror::fetch_text(client, RUNTIME_ALL_URL)
        .await
        .map_err(|_| AppError::new("java", "运行时索引获取失败"))?;
    type RuntimeIndex = HashMap<String, HashMap<String, Vec<RuntimeIndexEntry>>>;
    let index: RuntimeIndex =
        serde_json::from_str(&text).map_err(|e| AppError::new("java", e.to_string()))?;
    let entry = index
        .get(PLATFORM)
        .and_then(|components| components.get(component))
        .and_then(|entries| entries.first())
        .ok_or_else(|| AppError::new("java", "无可用运行时组件"))?;

    let text = crate::mirror::fetch_text(client, &entry.manifest.url)
        .await
        .map_err(|_| AppError::new("java", "运行时清单获取失败"))?;
    let manifest: RuntimeManifest =
        serde_json::from_str(&text).map_err(|e| AppError::new("java", e.to_string()))?;

    let base = paths::game_dir()
        .join("runtime")
        .join(component)
        .join(PLATFORM);
    let mut tasks = Vec::new();
    for (relative, file) in &manifest.files {
        if file.kind != "file" || file.target.is_some() {
            continue;
        }
        let Some(raw) = file.downloads.as_ref().and_then(|d| d.raw.as_ref()) else {
            continue;
        };
        tasks.push(DownloadTask {
            url: raw.url.clone(),
            dest: base.join(relative),
            sha1: raw.sha1.clone(),
            size: raw.size,
            label: format!("{component}/{relative}"),
        });
    }
    if tasks.is_empty() {
        return Err(AppError::new("java", "运行时清单为空"));
    }
    download_all(client, tasks, concurrency, cancel, on_progress).await?;
    Ok(base)
}
