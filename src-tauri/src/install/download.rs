//! 下载与校验

use std::time::Instant;

use ring::digest;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Deserialize)]
pub struct DownloadTask {
    pub urls: Vec<String>,
    pub path: PathBuf,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

fn sha1_hex(bytes: &[u8]) -> String {
    let digest = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, bytes);
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn already_valid(path: &Path, task: &DownloadTask) -> bool {
    let Ok(bytes) = fs_read(path) else {
        return false;
    };
    if let Some(hash) = &task.sha1 {
        if !hash.is_empty() {
            return sha1_eq(&sha1_hex(&bytes), hash);
        }
    }
    task.size.is_some_and(|size| size == bytes.len() as u64)
}

fn fs_read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("无法读取已下载文件：{e}"))
}

fn sha1_eq(actual: &str, expected: &str) -> bool {
    actual.eq_ignore_ascii_case(expected.trim())
}

async fn fetch_range(url: &str, start: u64, end: u64) -> Result<Vec<u8>, String> {
    let client = crate::auth::http_client()?;
    let response = client
        .get(url)
        .header("Range", format!("bytes={start}-{end}"))
        .send()
        .await
        .map_err(|e| crate::auth::network_error("分段下载", e))?;
    if response.status().as_u16() != 206 {
        return Err("服务端不支持分段下载".to_string());
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("分段内容读取失败：{e}"))?;
    if bytes.len() as u64 != end - start + 1 {
        return Err("分段长度不符".to_string());
    }
    Ok(bytes.to_vec())
}

async fn download_segments(url: &str, size: u64, concurrency: usize) -> Option<Vec<u8>> {
    const CHUNK: u64 = 4 * 1024 * 1024;
    let count = size.div_ceil(CHUNK);
    if count < 2 || count > 64 {
        return None;
    }
    let mut running: tokio::task::JoinSet<Result<(u64, Vec<u8>), String>> = tokio::task::JoinSet::new();
    for index in 0..count {
        let start = index * CHUNK;
        let end = (start + CHUNK - 1).min(size - 1);
        if running.len() >= concurrency {
            let finished = running.join_next().await?;
            if finished.ok()?.is_err() {
                return None;
            }
        }
        let target = url.to_string();
        running.spawn(async move {
            let data = fetch_range(&target, start, end).await?;
            Ok::<_, String>((index, data))
        });
    }
    let mut parts: Vec<(u64, Vec<u8>)> = Vec::with_capacity(count as usize);
    while let Some(result) = running.join_next().await {
        parts.push(result.ok()?.ok()?);
    }
    parts.sort_by_key(|(index, _)| *index);
    let mut output = Vec::with_capacity(size as usize);
    for (_, part) in parts {
        output.extend_from_slice(&part);
    }
    if output.len() as u64 != size {
        return None;
    }
    Some(output)
}

pub async fn download_file(task: DownloadTask) -> Result<(), String> {
    if already_valid(&task.path, &task) {
        return Ok(());
    }

    let mut bytes = None;
    let mut last_error = String::new();
    for url in &task.urls {
        if crate::transfer::cooled(url) {
            continue;
        }
        let started = Instant::now();
        if let Some(size) = task.size {
            if size >= 8 * 1024 * 1024 {
                if let Some(data) = download_segments(url, size, 4).await {
                    let elapsed = started.elapsed();
                    crate::transfer::success(url, elapsed, size, elapsed);
                    bytes = Some(data);
                    break;
                }
            }
        }
        let client = crate::auth::http_client()?;
        let response = client.get(url).send().await;
        match response {
            Ok(value) if value.status().is_success() => {
                let ttfb = started.elapsed();
                match value.bytes().await {
                    Ok(data) => {
                        let elapsed = started.elapsed();
                        crate::transfer::success(url, ttfb, data.len() as u64, elapsed);
                        bytes = Some(data.to_vec());
                        break;
                    }
                    Err(error) => {
                        last_error = format!("下载内容读取失败：{error}");
                        crate::transfer::failure(url, None);
                    }
                }
            }
            Ok(value) => {
                let code = value.status().as_u16();
                last_error = format!("下载失败 HTTP {code}：{}", task.path.display());
                crate::transfer::failure(url, Some(code));
            }
            Err(error) => {
                last_error = crate::auth::network_error("下载文件", error);
                crate::transfer::failure(url, None);
            }
        }
    }
    let bytes = bytes.ok_or(last_error)?;

    if let Some(hash) = &task.sha1 {
        if !hash.is_empty() && !sha1_eq(&sha1_hex(&bytes), hash) {
            return Err(format!("文件校验失败：{}", task.path.display()));
        }
    } else if let Some(size) = task.size {
        if size != bytes.len() as u64 {
            return Err(format!("文件大小不符：{}", task.path.display()));
        }
    }

    if let Some(parent) = task.path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建下载目录：{e}"))?;
    }
    let temp = task.path.with_extension("part");
    std::fs::write(&temp, &bytes).map_err(|e| format!("无法写入下载文件：{e}"))?;
    std::fs::rename(&temp, &task.path).map_err(|e| format!("无法保存下载文件：{e}"))?;
    Ok(())
}

/// 有界并发下载
pub async fn download_many<F>(
    tasks: Vec<DownloadTask>,
    concurrency: usize,
    on_done: F,
) -> Result<(), String>
where
    F: Fn(),
{
    let total = tasks.len();
    if total == 0 {
        return Ok(());
    }

    let mut pending = tasks.into_iter();
    let mut running: tokio::task::JoinSet<Result<(), String>> = tokio::task::JoinSet::new();
    for _ in 0..concurrency.min(total) {
        if let Some(task) = pending.next() {
            running.spawn(async move { download_file(task).await });
        }
    }

    let mut first_error = None;
    while let Some(result) = running.join_next().await {
        match result {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                if first_error.is_none() {
                    first_error = Some(message);
                }
            }
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(format!("下载任务中断：{error}"));
                }
            }
        }
        on_done();
        if let Some(task) = pending.next() {
            running.spawn(async move { download_file(task).await });
        }
    }

    match first_error {
        Some(message) => Err(message),
        None => Ok(()),
    }
}
