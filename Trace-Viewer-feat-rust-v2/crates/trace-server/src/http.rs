use std::collections::HashMap;
use std::time::{Duration, Instant};

use core_store::tasks::DEFAULT_WINDOW_DAYS;
use serde::Serialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct HttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn json(status: u16, value: &impl Serialize) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            reason: status_reason(status),
            content_type: "application/json; charset=utf-8",
            body,
        }
    }

    pub fn text(status: u16, content_type: &'static str, body: String) -> Self {
        Self {
            status,
            reason: status_reason(status),
            content_type,
            body: body.into_bytes(),
        }
    }

    pub fn err(status: u16, msg: impl Into<String>) -> Self {
        Self::json(status, &json!({ "error": msg.into() }))
    }
}

fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    }
}

pub fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (
                    (bytes[i + 1] as char).to_digit(16),
                    (bytes[i + 2] as char).to_digit(16),
                ) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_query(qs: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in qs.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut it = pair.splitn(2, '=');
        let k = url_decode(it.next().unwrap_or(""));
        let v = url_decode(it.next().unwrap_or(""));
        map.insert(k, v);
    }
    map
}

pub fn parse_window_days(query: &HashMap<String, String>) -> i64 {
    query
        .get("window")
        .or_else(|| query.get("window_days"))
        .and_then(|v| v.parse::<i64>().ok())
        .map(|d| d.clamp(0, 3650))
        .unwrap_or(DEFAULT_WINDOW_DAYS)
}

pub async fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
    }

    let head_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head_str.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (target, HashMap::new()),
    };

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        .min(512 * 1024);

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);

    Some(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    })
}

pub async fn write_sse_headers<W: AsyncWrite + Unpin>(stream: &mut W) -> std::io::Result<()> {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache, no-store\r\nX-Accel-Buffering: no\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n";
    stream.write_all(head.as_bytes()).await?;
    stream.flush().await
}

pub async fn send_sse_event<W: AsyncWrite + Unpin>(
    stream: &mut W,
    event: &str,
    data: &serde_json::Value,
) -> std::io::Result<()> {
    let payload = format!("event: {}\ndata: {}\n\n", event, data);
    stream.write_all(payload.as_bytes()).await?;
    stream.flush().await
}

/// Wait on a real async operation while sending ONLY honest elapsed-time ticks (NO fake rotating text).
pub async fn await_with_real_elapsed<W, F, T>(stream: &mut W, fut: F, started: Instant) -> Option<T>
where
    W: AsyncWrite + Unpin,
    F: std::future::Future<Output = T>,
{
    tokio::pin!(fut);
    let mut ticker = tokio::time::interval(Duration::from_millis(1000));
    ticker.tick().await;
    loop {
        tokio::select! {
            res = &mut fut => return Some(res),
            _ = ticker.tick() => {
                if send_sse_event(
                    stream,
                    "tick",
                    &json!({ "elapsed_ms": started.elapsed().as_millis() as u64 }),
                )
                .await
                .is_err()
                {
                    return None;
                }
            }
        }
    }
}

pub async fn write_http_response(stream: &mut TcpStream, resp: HttpResponse) {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        resp.status,
        resp.reason,
        resp.content_type,
        resp.body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(&resp.body).await;
    let _ = stream.shutdown().await;
}

pub fn check_loopback_headers(req: &HttpRequest, port: u16) -> bool {
    let allowed_hosts = [format!("127.0.0.1:{}", port), format!("localhost:{}", port)];
    if let Some(host) = req.headers.get("host") {
        if !allowed_hosts.iter().any(|h| h == host) {
            return false;
        }
    }
    if req.headers.get("sec-fetch-site").map(|s| s.as_str()) == Some("cross-site") {
        return false;
    }
    if let Some(origin) = req.headers.get("origin") {
        let ok = allowed_hosts
            .iter()
            .any(|h| origin == &format!("http://{}", h));
        if !ok {
            return false;
        }
    }
    true
}
