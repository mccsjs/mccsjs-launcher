//! 回环回调

use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TIMEOUT: Duration = Duration::from_secs(300);

pub async fn wait_for_code(
    listeners: Vec<std::net::TcpListener>,
    expected_state: &str,
) -> Result<String, String> {
    // v4 v6 都监听
    let mut handles = Vec::new();
    for listener in listeners {
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("无法准备回调端口：{e}"))?;
        handles.push(
            tokio::net::TcpListener::from_std(listener)
                .map_err(|e| format!("无法监听回调端口：{e}"))?,
        );
    }
    if handles.is_empty() {
        return Err("没有可用的回调端口".to_string());
    }
    let expected = expected_state.to_string();

    let work = async move {
        loop {
            let accepted = if handles.len() > 1 {
                tokio::select! {
                    result = handles[0].accept() => result,
                    result = handles[1].accept() => result,
                }
            } else {
                handles[0].accept().await
            };
            let (mut stream, _) =
                accepted.map_err(|e| format!("接收回调失败：{e}"))?;

            let mut buffer = Vec::new();
            let mut chunk = [0u8; 2048];
            let header_end = loop {
                let read = match stream.read(&mut chunk).await {
                    Ok(value) => value,
                    Err(_) => break None,
                };
                if read == 0 {
                    break None;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if let Some(position) = find(&buffer, b"\r\n\r\n") {
                    break Some(position + 4);
                }
                if buffer.len() > 16384 {
                    break None;
                }
            };

            let Some(header_end) = header_end else {
                continue;
            };

            let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
            let mut params = parse_request_line(&head);

            if head.starts_with("POST") {
                let length = content_length(&head);
                let mut body = buffer[header_end..].to_vec();
                while body.len() < length {
                    let read = match stream.read(&mut chunk).await {
                        Ok(value) => value,
                        Err(_) => break,
                    };
                    if read == 0 {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read]);
                }
                params.extend(parse_pairs(&String::from_utf8_lossy(&body)));
            }

            // 图标请求先到，继续等
            let Some(code) = value_of(&params, "code").cloned() else {
                if let Some(error) = value_of(&params, "error").cloned() {
                    let detail = value_of(&params, "error_description")
                        .map(|text| first_line(text))
                        .unwrap_or_default();
                    let message = if error == "access_denied" {
                        "授权被取消".to_string()
                    } else if detail.is_empty() {
                        format!("授权失败：{error}")
                    } else {
                        format!("授权失败：{detail}")
                    };
                    respond(&mut stream, &page("登录未完成", &message)).await;
                    return Err(message);
                }
                respond(&mut stream, &page("等待授权", "请完成浏览器里的登录")).await;
                continue;
            };

            if value_of(&params, "state") != Some(&expected) {
                respond(&mut stream, &page("登录未完成", "授权状态不匹配，请重新登录")).await;
                return Err("授权状态不匹配，请重新登录".to_string());
            }

            respond(&mut stream, &page("登录完成", "可以回到启动器了")).await;
            return Ok(code);
        }
    };

    tokio::time::timeout(TIMEOUT, work)
        .await
        .map_err(|_| "等待浏览器授权超时，请重试".to_string())?
}

fn value_of<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a String> {
    params.iter().find(|(name, _)| name == key).map(|(_, value)| value)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn content_length(head: &str) -> usize {
    for line in head.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("content-length:") {
            return rest.trim().parse().unwrap_or(0);
        }
    }
    0
}

fn parse_request_line(head: &str) -> Vec<(String, String)> {
    let Some(line) = head.lines().next() else {
        return Vec::new();
    };
    let Some(target) = line.split_whitespace().nth(1) else {
        return Vec::new();
    };
    let query = target.split_once('?').map(|(_, rest)| rest).unwrap_or("");
    parse_pairs(query)
}

fn parse_pairs(raw: &str) -> Vec<(String, String)> {
    raw.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            other => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    line.chars().take(180).collect()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn page(title: &str, message: &str) -> String {
    let title = escape(title);
    let message = escape(message);
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{title}</title>\
<style>body{{margin:0;height:100vh;display:grid;place-items:center;background:#f5f7f4;color:#2f3f36;\
font-family:'Segoe UI','Microsoft YaHei UI',sans-serif}}div{{text-align:center}}h1{{margin:0 0 10px;\
font-size:20px;font-weight:650}}p{{margin:0;color:#8b9a91;font-size:13px}}</style></head>\
<body><div><h1>{title}</h1><p>{message}</p></div></body></html>"
    )
}

async fn respond(stream: &mut tokio::net::TcpStream, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.flush().await;
}
