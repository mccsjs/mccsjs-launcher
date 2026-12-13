use futures::StreamExt;

use crate::network::NetworkManager;

const PROBE_BYTES: u64 = 256 * 1024;
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

pub async fn probe_speed(client: &reqwest::Client, url: &str) -> Option<f64> {
    let started = std::time::Instant::now();
    let request = client
        .get(url)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", PROBE_BYTES - 1))
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    let bytes = tokio::time::timeout(PROBE_TIMEOUT, async {
        let response = request.send().await.ok()?;
        if !response.status().is_success()
            && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
        {
            return None;
        }
        response.bytes().await.ok()
    })
    .await
    .ok()??;
    if bytes.len() as u64 > PROBE_BYTES {
        return None;
    }
    let elapsed = started.elapsed().as_secs_f64();
    if elapsed <= 0.0 {
        return None;
    }
    Some(bytes.len() as f64 / elapsed)
}

/// 拉一小段测速，最多读 256KB
pub async fn probe_route_speed(client: &NetworkManager, url: &str) -> Option<f64> {
    let started = std::time::Instant::now();
    let request = client
        .download_get(url)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", PROBE_BYTES - 1))
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(PROBE_TIMEOUT);
    let bytes = tokio::time::timeout(PROBE_TIMEOUT, async {
        let response = client.send_download_once(request).await.ok()?;
        if !response.status().is_success()
            && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
        {
            return None;
        }
        let mut stream = response.bytes_stream();
        let mut total = 0usize;
        while let Some(chunk) = stream.next().await {
            total += chunk.ok()?.len();
            if total as u64 > PROBE_BYTES {
                break;
            }
        }
        Some(total)
    })
    .await
    .ok()??;
    if bytes == 0 {
        return None;
    }
    let elapsed = started.elapsed().as_secs_f64();
    if elapsed <= 0.0 {
        return None;
    }
    Some(bytes as f64 / elapsed)
}
