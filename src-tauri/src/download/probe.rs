use crate::network::NetworkManager;

const PROBE_BYTES: u64 = 256 * 1024;

pub async fn probe_speed(client: &NetworkManager, url: &str) -> Option<f64> {
    let started = std::time::Instant::now();
    let request = client
        .get(url)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", PROBE_BYTES - 1))
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    let response = match tokio::time::timeout(
        std::time::Duration::from_secs(10),
        client.send_download_once(request),
    )
    .await
    {
        Ok(Ok(response)) => response,
        _ => return None,
    };
    if !response.status().is_success()
        && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
    {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if bytes.len() as u64 > PROBE_BYTES {
        return None;
    }
    let elapsed = started.elapsed().as_secs_f64();
    if elapsed <= 0.0 {
        return None;
    }
    Some(bytes.len() as f64 / elapsed)
}
