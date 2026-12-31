//! `/l/<session>/<port>/…`: a Lich WebUI window's loopback server, through
//! the host. See [`super::lich`] for how windows are announced.
//!
//! Lich checks the Host and Origin it sees against its own loopback
//! address, so requests are re-addressed to it; Fetch Metadata from the
//! (same-origin) popup passes through. The host's own token rides in a
//! cookie the popup page sets (iframes send no headers), and only ports
//! Lich has opened a window on in that session are reachable.

use std::io::Read;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ws::{Message as AxMessage, WebSocket, WebSocketUpgrade};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as TgMessage;

use super::lich::{self, Windows};
use super::server::token_matches;

/// Request headers worth passing to Lich (Host and Origin are rewritten).
const FORWARDED: &[&str] = &[
    "accept",
    "sec-fetch-site",
    "sec-fetch-mode",
    "sec-fetch-dest",
    "sec-fetch-user",
    "user-agent",
];
/// Response headers worth passing back.
const RETURNED: &[&str] = &[
    "content-type",
    "cache-control",
    "x-content-type-options",
    "referrer-policy",
];
const BODY_LIMIT: u64 = 32 * 1024 * 1024;

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The request may reach this window: host token cookie, and a port Lich
/// announced in this session.
fn admitted(windows: &Windows, token: &str, name: &str, port: u16, headers: &HeaderMap) -> bool {
    let cookie = header_str(headers, "cookie").unwrap_or("");
    lich::host_cookie(cookie).is_some_and(|t| token_matches(t, token))
        && windows.port_allowed(name, port)
}

/// Redeem a new window's auth link for the host itself. The link works once
/// and for a minute, which two devices opening it together, or a phone that
/// was asleep, would miss; Lich's cookie serves them all for as long as Lich
/// runs. On failure the first browser still tries the link.
pub async fn redeem(windows: &Windows, session: &str, port: u16, auth: String) {
    let cookies = tokio::task::spawn_blocking(move || {
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(3))
            .build();
        let response = agent.get(&format!("http://127.0.0.1:{port}{auth}")).call();
        response.map(|r| r.all("set-cookie").iter().map(|c| c.to_string()).collect())
    })
    .await;
    let cookies: Vec<String> = match cookies {
        Ok(Ok(cookies)) => cookies,
        Ok(Err(e)) => {
            // Without its URL, which holds the token.
            tracing::warn!(
                "tui-host: Lich {port} refused its window link ({:?})",
                e.kind()
            );
            return;
        }
        Err(_) => return,
    };
    for cookie in &cookies {
        windows.remember_cookie(session, port, cookie);
    }
}

struct Upstream {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

pub async fn get(
    windows: &Windows,
    token: &str,
    name: &str,
    port: u16,
    path: String,
    query: Option<String>,
    headers: &HeaderMap,
) -> Response {
    if !admitted(windows, token, name, port, headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let prefix = lich::prefix(name, port);
    // Lich's auth links are single-use. Once one is redeemed the host holds
    // Lich's session cookie, so later loads (reload, another tab or
    // device) go straight to the page instead of to a refusal.
    let stored = windows.lich_cookie(name, port);
    if path == "/auth" && stored.is_some() {
        if let Some(to) = query.as_deref().and_then(lich::auth_redirect_target) {
            return Response::builder()
                .status(StatusCode::FOUND)
                .header(header::LOCATION, format!("{prefix}{to}"))
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
        }
    }
    let target = match &query {
        Some(q) => format!("{path}?{q}"),
        None => path.clone(),
    };
    let mut forward: Vec<(String, String)> = FORWARDED
        .iter()
        .filter_map(|h| Some((h.to_string(), header_str(headers, h)?.to_string())))
        .collect();
    let cookies = match &stored {
        Some(c) => c.clone(),
        None => lich::upstream_cookies(header_str(headers, "cookie").unwrap_or("")),
    };
    if !cookies.is_empty() {
        forward.push(("cookie".into(), cookies));
    }
    if headers.contains_key("origin") {
        forward.push(("origin".into(), format!("http://127.0.0.1:{port}")));
    }
    let url = format!("http://127.0.0.1:{port}{target}");
    let fetched = tokio::task::spawn_blocking(move || -> Result<Upstream, String> {
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(15))
            .build();
        let mut request = agent.get(&url);
        for (k, v) in &forward {
            request = request.set(k, v);
        }
        let response = match request.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(e.to_string()),
        };
        let status = response.status();
        let mut headers = Vec::new();
        for name in response.headers_names() {
            for value in response.all(&name) {
                headers.push((name.to_ascii_lowercase(), value.to_string()));
            }
        }
        let mut body = Vec::new();
        response
            .into_reader()
            .take(BODY_LIMIT)
            .read_to_end(&mut body)
            .map_err(|e| e.to_string())?;
        Ok(Upstream {
            status,
            headers,
            body,
        })
    })
    .await;
    let upstream = match fetched {
        Ok(Ok(u)) => u,
        Ok(Err(e)) => return (StatusCode::BAD_GATEWAY, e).into_response(),
        Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
    };

    tracing::debug!(
        "tui-host: Lich {port} {path} -> {} (headers: {:?})",
        upstream.status,
        upstream
            .headers
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>()
    );
    let mut builder = Response::builder()
        .status(StatusCode::from_u16(upstream.status).unwrap_or(StatusCode::BAD_GATEWAY));
    for (header_name, value) in &upstream.headers {
        let value = match header_name.as_str() {
            "location" => lich::rewrite_location(value, &prefix),
            "set-cookie" => {
                windows.remember_cookie(name, port, value);
                lich::rewrite_set_cookie(value, &prefix)
            }
            "content-security-policy" => lich::rewrite_csp(value),
            n if RETURNED.contains(&n) => value.clone(),
            _ => continue,
        };
        if let Ok(v) = HeaderValue::from_str(&value) {
            builder = builder.header(header_name.as_str(), v);
        }
    }
    let body = match std::str::from_utf8(&upstream.body)
        .ok()
        .and_then(|text| lich::rewrite_body(&path, text, &prefix))
    {
        Some(rewritten) => rewritten.into_bytes(),
        None => upstream.body,
    };
    builder
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

pub fn websocket(
    ws: WebSocketUpgrade,
    windows: &Windows,
    token: &str,
    name: &str,
    port: u16,
    headers: &HeaderMap,
) -> Response {
    if !admitted(windows, token, name, port, headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let cookies = windows
        .lich_cookie(name, port)
        .unwrap_or_else(|| lich::upstream_cookies(header_str(headers, "cookie").unwrap_or("")));
    let prefix = lich::prefix(name, port);
    ws.on_upgrade(move |browser| pipe(browser, port, cookies, prefix))
}

async fn pipe(browser: WebSocket, port: u16, cookies: String, prefix: String) {
    let Ok(mut request) = format!("ws://127.0.0.1:{port}/ws").into_client_request() else {
        return;
    };
    let h = request.headers_mut();
    if let Ok(v) = format!("http://127.0.0.1:{port}").parse() {
        h.insert(header::ORIGIN, v);
    }
    if let Ok(v) = cookies.parse() {
        h.insert(header::COOKIE, v);
    }
    let upstream = match tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(request),
    )
    .await
    {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(e)) => {
            tracing::info!("tui-host: Lich window socket on {port} refused: {e}");
            return;
        }
        Err(_) => return,
    };
    let (mut up_tx, mut up_rx) = upstream.split();
    let (mut down_tx, mut down_rx) = browser.split();
    let to_lich = async {
        while let Some(Ok(msg)) = down_rx.next().await {
            let msg = match msg {
                AxMessage::Text(t) => TgMessage::text(t.as_str()),
                AxMessage::Binary(b) => TgMessage::binary(b.to_vec()),
                AxMessage::Ping(p) => TgMessage::Ping(p.to_vec().into()),
                AxMessage::Pong(p) => TgMessage::Pong(p.to_vec().into()),
                AxMessage::Close(_) => break,
            };
            if up_tx.send(msg).await.is_err() {
                break;
            }
        }
        let _ = up_tx.close().await;
    };
    let to_browser = async {
        while let Some(Ok(msg)) = up_rx.next().await {
            let msg = match msg {
                TgMessage::Text(t) => {
                    AxMessage::Text(lich::rewrite_message(t.as_str(), &prefix).into())
                }
                TgMessage::Binary(b) => AxMessage::Binary(b.to_vec().into()),
                TgMessage::Ping(p) => AxMessage::Ping(p.to_vec().into()),
                TgMessage::Pong(p) => AxMessage::Pong(p.to_vec().into()),
                TgMessage::Close(_) => break,
                TgMessage::Frame(_) => continue,
            };
            if down_tx.send(msg).await.is_err() {
                break;
            }
        }
        let _ = down_tx.close().await;
    };
    tokio::select! {
        _ = to_lich => {}
        _ = to_browser => {}
    }
}
