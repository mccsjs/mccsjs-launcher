//! 共享 H2 连接的批量小文件下载。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use futures::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use super::{health, mirror, Error, Result, DownloadSpec};
use crate::{files::FileManager, network::NetworkManager};

const BATCH_CONCURRENCY: usize = 64;
const BATCH_PASSES: usize = 3;
const FIRST_BYTE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const STREAM_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// 批量下载资源文件，返回最终失败项交回上层批级逻辑
pub(crate) async fn download_assets<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    cancel: Option<CancellationToken>,
    on_progress: &F,
) -> Result<Vec<(PathBuf, Error)>>
where
    F: Fn(u64, u64, u64) + Send + Sync,
{
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    let total = specs.len() as u64;
    let completed = AtomicU64::new(0);
    let bytes = AtomicU64::new(0);
    let mut pending = specs;
    let mut failed = Vec::new();

    for pass in 0..BATCH_PASSES {
        if pending.is_empty() {
            break;
        }
        if let Some(token) = &cancel {
            if token.is_cancelled() {
                return Err(Error::Cancelled);
            }
        }
        let batch = std::mem::take(&mut pending);
        let batch_size = batch.len();
        let started = std::time::Instant::now();
        tracing::info!(pass, batch_size, total, "asset batch started");
        let results = fetch_batch(
            client,
            files,
            batch,
            &cancel,
            &completed,
            &bytes,
            total,
            on_progress,
        )
        .await?;
        tracing::info!(
            pass,
            batch_size,
            failed = results.len(),
            elapsed_ms = started.elapsed().as_millis(),
            "asset batch finished"
        );
        for (spec, error) in results {
            if matches!(error, Error::Cancelled) {
                return Err(Error::Cancelled);
            }
            let (retry, terminal) = partition_retry(spec, error, pass + 1 < BATCH_PASSES);
            pending.extend(retry);
            failed.extend(terminal);
        }
    }
    Ok(failed)
}

fn partition_retry(
    spec: DownloadSpec,
    error: Error,
    allow_retry: bool,
) -> (Vec<DownloadSpec>, Vec<(PathBuf, Error)>) {
    if allow_retry && super::is_retryable(&error) {
        (vec![spec], Vec::new())
    } else {
        (Vec::new(), vec![(spec.dest, error)])
    }
}

#[allow(clippy::too_many_arguments)]
async fn fetch_batch<F>(
    client: &NetworkManager,
    files: &FileManager,
    specs: Vec<DownloadSpec>,
    cancel: &Option<CancellationToken>,
    completed: &AtomicU64,
    bytes: &AtomicU64,
    total: u64,
    on_progress: &F,
) -> Result<Vec<(DownloadSpec, Error)>>
where
    F: Fn(u64, u64, u64) + Send + Sync,
{
    let failed = std::sync::Mutex::new(Vec::new());
    let sink = &failed;
    let stream = futures::stream::iter(specs).map(|spec| async move {
        if let Some(token) = cancel {
            if token.is_cancelled() {
                return;
            }
        }
        match fetch_one(client, files, &spec, cancel).await {
            Ok(len) => {
                completed.fetch_add(1, Ordering::Relaxed);
                bytes.fetch_add(len, Ordering::Relaxed);
                on_progress(
                    completed.load(Ordering::Relaxed),
                    total,
                    bytes.load(Ordering::Relaxed),
                );
            }
            Err(error) => {
                sink.lock().unwrap().push((spec, error));
            }
        }
    });
    stream
        .buffer_unordered(BATCH_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;
    Ok(failed.into_inner().unwrap())
}

fn pick_route(client: &NetworkManager, url: &str) -> String {
    let class = mirror::resource_class(url);
    let mut routes = mirror::resolve_routes(url, client.source_mode());
    health::sort_routes(&mut routes, class, client.source_mode());
    routes
        .iter()
        .find(|route| !health::breaker_open(route, class))
        .map(|route| route.url.clone())
        .unwrap_or_else(|| url.to_string())
}

async fn fetch_one(
    client: &NetworkManager,
    files: &FileManager,
    spec: &DownloadSpec,
    cancel: &Option<CancellationToken>,
) -> Result<u64> {
    let partial = super::partial_path(&spec.dest);
    let url = pick_route(client, &spec.url);
    let request = client
        .download_h2_get(&url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(super::FILE_TOTAL_BUDGET_MAX);
    let response = tokio::time::timeout(FIRST_BYTE_TIMEOUT, client.send_download_h2_once(request))
        .await
        .map_err(|_| Error::other("connect timed out"))??
        .error_for_status()?;

    let mut live = super::LiveHash::new(spec);
    let mut writer = files.open_download_part(&partial, false).await?;
    let mut stream = response.bytes_stream();
    loop {
        let next = if let Some(token) = cancel {
            tokio::select! {
                _ = token.cancelled() => return Err(Error::Cancelled),
                chunk = tokio::time::timeout(STREAM_IDLE_TIMEOUT, stream.next()) => {
                    chunk.map_err(|_| Error::other("download stalled with no data"))?
                }
            }
        } else {
            tokio::time::timeout(STREAM_IDLE_TIMEOUT, stream.next())
                .await
                .map_err(|_| Error::other("download stalled with no data"))?
        };
        match next {
            Some(Ok(chunk)) => {
                live.update(&chunk);
                writer.write_all(&chunk).await?;
            }
            Some(Err(error)) => return Err(Error::Http(error)),
            None => break,
        }
    }
    let len = live.verify(spec, &partial)?;
    writer.flush().await?;
    drop(writer);
    files.remove_file_if_exists(&spec.dest)?;
    files.commit_download_part(&partial, &spec.dest).await?;
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> DownloadSpec {
        DownloadSpec {
            url: format!("https://example.invalid/objects/{name}"),
            dest: PathBuf::from(name),
            sha1: None,
            sha256: None,
            size: None,
        }
    }

    #[test]
    fn batch_passes_are_bounded() {
        assert!(BATCH_PASSES >= 2);
        assert!(BATCH_CONCURRENCY > 0);
    }

    #[test]
    fn asset_url_has_mirror_routes() {
        let url = "https://resources.download.minecraft.net/ab/abcdef";
        assert_eq!(mirror::resource_class(url), mirror::ResourceClass::MinecraftAsset);
        let routes = mirror::resolve_routes(url, crate::config::DownloadSourceMode::Auto);
        assert!(routes.len() > 1, "asset URL must have mirror candidates");
        assert!(routes.iter().any(|route| route.source == mirror::RouteSource::Bmclapi));
    }

    #[test]
    fn retry_only_keeps_transient_failures() {
        let transient = spec("retry.jar");
        let (retry, terminal) = partition_retry(
            transient,
            Error::other("download stalled with no data"),
            true,
        );
        assert_eq!(retry.len(), 1);
        assert!(terminal.is_empty());

        let fatal = spec("fatal.jar");
        let (retry, terminal) =
            partition_retry(fatal, Error::HttpStatus(reqwest::StatusCode::FORBIDDEN), true);
        assert!(retry.is_empty());
        assert_eq!(terminal.len(), 1);

        let last = spec("last.jar");
        let (retry, terminal) =
            partition_retry(last, Error::other("download stalled with no data"), false);
        assert!(retry.is_empty());
        assert_eq!(terminal.len(), 1);
    }
}
