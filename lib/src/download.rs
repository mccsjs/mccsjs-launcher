use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use sha1::{Digest, Sha1};
use tokio::io::AsyncWriteExt;

use crate::{AppError, AppResult};

const CHUNK_THRESHOLD: u64 = 8 * 1024 * 1024;
const CHUNKS: u64 = 4;

#[derive(Debug, Clone)]
pub struct DownloadTask {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub label: String,
}

#[derive(Debug, Clone, Default)]
pub struct DownloadProgress {
    pub done: usize,
    pub total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
}

fn io_err(err: std::io::Error) -> AppError {
    AppError::new("download", err.to_string())
}

fn net(err: reqwest::Error) -> AppError {
    AppError::new("download", err.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn download_all<F>(
    client: &reqwest::Client,
    tasks: Vec<DownloadTask>,
    concurrency: usize,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> AppResult<()>
where
    F: FnMut(DownloadProgress) + Send + 'static,
{
    let total = tasks.len();
    let bytes_total: u64 = tasks.iter().filter_map(|t| t.size).sum();
    let done = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let current = Arc::new(Mutex::new(String::new()));
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);

    let ticker = {
        let done = done.clone();
        let bytes = bytes.clone();
        let current = current.clone();
        let mut on_progress = on_progress;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(300)) => {
                        on_progress(DownloadProgress {
                            done: done.load(Ordering::Relaxed) as usize,
                            total,
                            bytes_done: bytes.load(Ordering::Relaxed),
                            bytes_total,
                            current: current
                                .lock()
                                .map(|c| c.clone())
                                .unwrap_or_default(),
                        });
                    }
                    _ = stop_rx.changed() => break,
                }
            }
        })
    };

    let semaphore = Arc::new(tokio::sync::Semaphore::new(concurrency.max(1)));
    let mut set = tokio::task::JoinSet::new();
    for task in tasks {
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| AppError::new("download", e.to_string()))?;
        let client = client.clone();
        let cancel = cancel.clone();
        let done = done.clone();
        let bytes = bytes.clone();
        let current = current.clone();
        set.spawn(async move {
            let _permit = permit;
            if cancel.load(Ordering::Relaxed) {
                return Err(AppError::new("cancelled", "已取消"));
            }
            if let Ok(mut c) = current.lock() {
                *c = task.label.clone();
            }
            let result = run_task(&client, &task, &bytes, &cancel).await;
            done.fetch_add(1, Ordering::Relaxed);
            result
        });
    }

    let mut first_error: Option<AppError> = None;
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
            Err(err) => {
                if first_error.is_none() {
                    first_error = Some(AppError::new("download", err.to_string()));
                }
            }
        }
    }

    let _ = stop_tx.send(true);
    let _ = ticker.await;

    if let Some(err) = first_error {
        return Err(err);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::new("cancelled", "已取消"));
    }
    Ok(())
}

async fn run_task(
    client: &reqwest::Client,
    task: &DownloadTask,
    bytes: &Arc<AtomicU64>,
    cancel: &Arc<AtomicBool>,
) -> AppResult<()> {
    if let Some(parent) = task.dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(io_err)?;
    }
    if cached_ok(task).await? {
        if let Some(size) = task.size {
            bytes.fetch_add(size, Ordering::Relaxed);
        }
        return Ok(());
    }

    let candidates = crate::mirror::ordered_candidates(&task.url);
    let mut last_err = AppError::new("download", "下载失败");
    for (index, url) in candidates.iter().enumerate() {
        let mut use_chunks = index == 0 && task.size.is_some_and(|s| s >= CHUNK_THRESHOLD);
        for attempt in 0..2 {
            if cancel.load(Ordering::Relaxed) {
                return Err(AppError::new("cancelled", "已取消"));
            }
            let result = if use_chunks {
                match download_chunked(client, task, url, bytes, cancel).await {
                    Err(err) if err.code == "nosplit" => {
                        use_chunks = false;
                        download_single(client, task, url, bytes, cancel).await
                    }
                    other => other,
                }
            } else {
                download_single(client, task, url, bytes, cancel).await
            };
            match result {
                Ok(()) => return Ok(()),
                Err(err) => {
                    if err.code == "cancelled" {
                        return Err(err);
                    }
                    last_err = err;
                    if attempt == 0 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
            }
        }
    }
    Err(last_err)
}

fn part_path(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    dest.with_file_name(format!("{name}.part"))
}

async fn cached_ok(task: &DownloadTask) -> AppResult<bool> {
    let Ok(meta) = tokio::fs::metadata(&task.dest).await else {
        return Ok(false);
    };
    if let Some(size) = task.size {
        if meta.len() != size {
            let _ = tokio::fs::remove_file(&task.dest).await;
            return Ok(false);
        }
    }
    let Some(expected) = &task.sha1 else {
        return Ok(true);
    };
    let actual = sha1_file(task.dest.clone()).await?;
    if actual.eq_ignore_ascii_case(expected) {
        return Ok(true);
    }
    let _ = tokio::fs::remove_file(&task.dest).await;
    Ok(false)
}

async fn sha1_file(path: PathBuf) -> AppResult<String> {
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&path)?;
        let mut hasher = Sha1::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok::<String, std::io::Error>(hex(&hasher.finalize()))
    })
    .await
    .map_err(|e| AppError::new("download", e.to_string()))?
    .map_err(io_err)
}

async fn verify_and_commit(task: &DownloadTask, part: &Path) -> AppResult<()> {
    if let Some(expected) = &task.sha1 {
        let actual = sha1_file(part.to_path_buf()).await?;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(part).await;
            return Err(AppError::new(
                "checksum",
                format!("校验失败: {}", task.label),
            ));
        }
    }
    tokio::fs::rename(part, &task.dest).await.map_err(io_err)
}

async fn download_single(
    client: &reqwest::Client,
    task: &DownloadTask,
    url: &str,
    bytes: &Arc<AtomicU64>,
    cancel: &Arc<AtomicBool>,
) -> AppResult<()> {
    let part = part_path(&task.dest);
    let _ = tokio::fs::remove_file(&part).await;
    let response = client.get(url).send().await.map_err(net)?;
    if !response.status().is_success() {
        return Err(AppError::new(
            "download",
            format!("HTTP {}", response.status()),
        ));
    }
    let mut file = tokio::fs::File::create(&part).await.map_err(io_err)?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = tokio::fs::remove_file(&part).await;
            return Err(AppError::new("cancelled", "已取消"));
        }
        let chunk = chunk.map_err(net)?;
        file.write_all(&chunk).await.map_err(io_err)?;
        bytes.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    file.flush().await.map_err(io_err)?;
    drop(file);
    verify_and_commit(task, &part).await
}

async fn fetch_range(
    client: reqwest::Client,
    url: String,
    start: u64,
    end: u64,
    dest: PathBuf,
    bytes: Arc<AtomicU64>,
) -> AppResult<()> {
    let response = client
        .get(&url)
        .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
        .send()
        .await
        .map_err(net)?;
    if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(AppError::new("nosplit", "不支持分块"));
    }
    let mut file = tokio::fs::File::create(&dest).await.map_err(io_err)?;
    let mut stream = response.bytes_stream();
    let mut written = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(net)?;
        file.write_all(&chunk).await.map_err(io_err)?;
        written += chunk.len() as u64;
        bytes.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    file.flush().await.map_err(io_err)?;
    if written != end - start + 1 {
        return Err(AppError::new("download", "分块长度不符"));
    }
    Ok(())
}

async fn download_chunked(
    client: &reqwest::Client,
    task: &DownloadTask,
    url: &str,
    bytes: &Arc<AtomicU64>,
    cancel: &Arc<AtomicBool>,
) -> AppResult<()> {
    let size = task.size.unwrap_or(0);
    let part_size = size.div_ceil(CHUNKS);
    let temp = part_path(&task.dest);
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut handles: Vec<tokio::task::JoinHandle<AppResult<()>>> = Vec::new();
    for index in 0..CHUNKS {
        let start = index * part_size;
        if start >= size {
            break;
        }
        let end = ((index + 1) * part_size).min(size) - 1;
        let part_file = temp.with_extension(format!("part{index}"));
        handles.push(tokio::spawn(fetch_range(
            client.clone(),
            url.to_string(),
            start,
            end,
            part_file.clone(),
            bytes.clone(),
        )));
        paths.push(part_file);
    }

    let mut failed: Option<AppError> = None;
    for (index, handle) in handles.into_iter().enumerate() {
        match handle.await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                let _ = tokio::fs::remove_file(&paths[index]).await;
                if failed.is_none() {
                    failed = Some(err);
                }
            }
            Err(err) => {
                let _ = tokio::fs::remove_file(&paths[index]).await;
                if failed.is_none() {
                    failed = Some(AppError::new("download", err.to_string()));
                }
            }
        }
    }
    if let Some(err) = failed {
        return Err(err);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::new("cancelled", "已取消"));
    }

    let mut writer = tokio::fs::File::create(&temp).await.map_err(io_err)?;
    for part_file in &paths {
        let data = tokio::fs::read(part_file).await.map_err(io_err)?;
        writer.write_all(&data).await.map_err(io_err)?;
        let _ = tokio::fs::remove_file(part_file).await;
    }
    writer.flush().await.map_err(io_err)?;
    drop(writer);
    verify_and_commit(task, &temp).await
}
