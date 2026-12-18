use std::time::{Duration, Instant};

use futures::StreamExt;

use crate::network::NetworkManager;

const PROBE_BYTES: u64 = 256 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_MIN_BYTES: u64 = 8 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct ProbeSample {
    pub bytes_per_second: f64,
    pub bytes: u64,
    pub elapsed: Duration,
}

pub async fn probe_speed(client: &reqwest::Client, url: &str) -> Option<f64> {
    let started = Instant::now();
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

/// 拉一小段测速，最多读 256KB；到时间也按已收字节给出速率
pub async fn probe_route_speed(client: &NetworkManager, url: &str) -> Option<ProbeSample> {
    let started = Instant::now();
    let deadline = started + PROBE_TIMEOUT;
    let request = client
        .download_get(url)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", PROBE_BYTES - 1))
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(PROBE_TIMEOUT);
    let response = tokio::time::timeout(PROBE_TIMEOUT, client.send_download_once(request))
        .await
        .ok()?
        .ok()?;
    if !response.status().is_success()
        && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
    {
        return None;
    }
    let mut stream = response.bytes_stream();
    let mut total = 0u64;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                total += chunk.len() as u64;
                if total >= PROBE_BYTES {
                    break;
                }
            }
            _ => break,
        }
    }
    let elapsed = started.elapsed();
    if total < PROBE_MIN_BYTES || elapsed.is_zero() {
        return None;
    }
    Some(ProbeSample {
        bytes_per_second: total as f64 / elapsed.as_secs_f64(),
        bytes: total,
        elapsed,
    })
}
