//! Reaching a session's own Vellum web server.
//!
//! Each character's Vellum process runs a small web server (the one the
//! phone client uses) and records it in the session registry. The host
//! finds the server that belongs to a terminal session — by configured
//! character name, or by finding the registered Vellum process that runs
//! inside the session's process tree — and relays the browser to it under
//! `/s/<session>/…`. The browser authenticates to that server itself; the
//! relay only moves bytes.

use std::time::Duration;

use axum::extract::ws::{Message as AxMessage, WebSocket};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message as TgMessage;

use crate::core::session_registry::{self, SessionEntry};

/// Where a session's web server listens, and the token it expects.
#[derive(Debug, Clone, PartialEq)]
pub struct WebEndpoint {
    pub host: String,
    pub port: u16,
    pub character: String,
    /// The server's pairing token when it runs from its own data root;
    /// `None` = the shared one (the host's own).
    pub token: Option<String>,
}

/// Find the web server for a terminal session.
pub fn find_endpoint(character: Option<&str>, session_pid: Option<u32>) -> Option<WebEndpoint> {
    let entries = session_registry::list_and_gc();
    let entry = match character {
        Some(name) => entries
            .into_iter()
            .find(|e| e.character.eq_ignore_ascii_case(name)),
        None => {
            let root = session_pid?;
            let mut system = sysinfo::System::new();
            system.refresh_processes();
            entries
                .into_iter()
                .find(|e| descends_from(&system, e.pid, root))
        }
    }?;
    Some(endpoint_of(&entry))
}

/// The registered Vellum web server listening on `port`, if any. Only
/// registry entries qualify, so `/s/<port>` can't reach arbitrary local
/// services (Lich's own ports, say).
pub fn endpoint_on_port(port: u16) -> Option<WebEndpoint> {
    session_registry::list_and_gc()
        .into_iter()
        .find(|e| e.port == port)
        .map(|e| endpoint_of(&e))
}

/// Paths a Vellum web server serves without a token: the phone client's
/// shell (pages, scripts, styles, icon) and `/health`. The relay lets these
/// through token-less because the page loads them by plain `<script src>`.
pub fn is_public_path(path: &str) -> bool {
    let path = path.trim_start_matches('/');
    // Lumen's page and the Despana modules it shares are static files; the
    // one private Despana path is its saved workspace.
    if path.contains("..") {
        return false;
    }
    if path.starts_with("lumen/") || (path.starts_with("despana/") && path.ends_with(".js")) {
        return true;
    }
    matches!(
        path,
        "" | "play"
            | "characters"
            | "creatures"
            | "app.js"
            | "wheel-core.js"
            | "char-core.js"
            | "webui-core.js"
            | "webui-render.js"
            | "pairing-core.js"
            | "app.css"
            | "webui.css"
            | "icon.svg"
            | "manifest.webmanifest"
            | "health"
    )
}

fn endpoint_of(entry: &SessionEntry) -> WebEndpoint {
    let host = entry
        .control_host
        .clone()
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let token = entry
        .data_root
        .as_ref()
        .and_then(|root| std::fs::read_to_string(root.join("web-token")).ok())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    WebEndpoint {
        host,
        port: entry.port,
        character: entry.character.clone(),
        token,
    }
}

/// Whether `pid` is `ancestor` or one of its descendants.
fn descends_from(system: &sysinfo::System, pid: u32, ancestor: u32) -> bool {
    let mut current = sysinfo::Pid::from_u32(pid);
    for _ in 0..64 {
        if current.as_u32() == ancestor {
            return true;
        }
        match system.process(current).and_then(|p| p.parent()) {
            Some(parent) if parent != current => current = parent,
            _ => return false,
        }
    }
    false
}

fn host_for_url(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// Check a browser's `auth` frame against the host token and re-address it
/// to the upstream server. `None` = refuse.
pub fn rewrite_auth(frame: &str, host_token: &str, upstream_token: &str) -> Option<String> {
    let mut msg: serde_json::Value = serde_json::from_str(frame).ok()?;
    if msg.get("t")?.as_str()? != "auth" {
        return None;
    }
    let presented = msg.get("d")?.get("token")?.as_str()?;
    if !super::server::token_matches(presented, host_token) {
        return None;
    }
    msg["d"]["token"] = serde_json::Value::String(upstream_token.to_string());
    Some(msg.to_string())
}

/// Swap a `token=` query value: the host token in, the upstream one out.
/// `None` = the host token was missing or wrong.
pub fn rewrite_query_token(query: &str, host_token: &str, upstream_token: &str) -> Option<String> {
    let mut ok = false;
    let parts: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some(("token", v)) => {
                ok = super::server::token_matches(v, host_token);
                format!("token={upstream_token}")
            }
            _ => pair.to_string(),
        })
        .collect();
    ok.then(|| parts.join("&"))
}

/// Pipe a browser websocket to the session's web server `/ws`, both ways,
/// until either side closes. The browser's first frame must be an `auth`
/// carrying the host token; it goes upstream carrying the server's own.
pub async fn pipe_websocket(mut browser: WebSocket, endpoint: WebEndpoint, host_token: String) {
    let upstream_token = endpoint.token.clone().unwrap_or_else(|| host_token.clone());
    let auth = match tokio::time::timeout(Duration::from_secs(10), browser.recv()).await {
        Ok(Some(Ok(AxMessage::Text(t)))) => rewrite_auth(t.as_str(), &host_token, &upstream_token),
        _ => None,
    };
    let Some(auth) = auth else {
        let _ = browser
            .send(AxMessage::Text(
                r#"{"t":"auth_failed","seq":0,"d":{}}"#.into(),
            ))
            .await;
        return;
    };
    let url = format!("ws://{}:{}/ws", host_for_url(&endpoint.host), endpoint.port);
    let upstream = match tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url.as_str()),
    )
    .await
    {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(e)) => {
            tracing::info!("tui-host relay: {url} refused: {e}");
            return;
        }
        Err(_) => {
            tracing::info!("tui-host relay: {url} timed out");
            return;
        }
    };
    let (mut up_tx, mut up_rx) = upstream.split();
    if up_tx.send(TgMessage::text(auth)).await.is_err() {
        return;
    }
    let (mut down_tx, mut down_rx) = browser.split();

    let to_upstream = async {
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
                TgMessage::Text(t) => AxMessage::Text(t.as_str().into()),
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
        _ = to_upstream => {}
        _ = to_browser => {}
    }
}

/// What a session's web server answered.
pub struct Fetched {
    pub status: u16,
    pub content_type: String,
    /// How long the browser may keep it, as that server put it.
    pub cache_control: Option<String>,
    pub body: Vec<u8>,
}

/// Fetch `path?query` from the session's web server (GET only).
pub async fn fetch(
    endpoint: &WebEndpoint,
    path_and_query: String,
) -> Result<Fetched, String> {
    let url = format!(
        "http://{}:{}/{}",
        host_for_url(&endpoint.host),
        endpoint.port,
        path_and_query.trim_start_matches('/')
    );
    tokio::task::spawn_blocking(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(15))
            .build();
        let response = match agent.get(&url).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(e.to_string()),
        };
        let status = response.status();
        let content_type = response.content_type().to_string();
        let cache_control = response.header("cache-control").map(str::to_owned);
        let mut body = Vec::new();
        use std::io::Read;
        response
            .into_reader()
            .take(32 * 1024 * 1024)
            .read_to_end(&mut body)
            .map_err(|e| e.to_string())?;
        Ok(Fetched {
            status,
            content_type,
            cache_control,
            body,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_process_descends_from_itself_and_its_parent() {
        let mut system = sysinfo::System::new();
        system.refresh_processes();
        let me = std::process::id();
        assert!(descends_from(&system, me, me));
        let parent = system
            .process(sysinfo::Pid::from_u32(me))
            .and_then(|p| p.parent())
            .map(|p| p.as_u32())
            .expect("test process has a parent");
        assert!(descends_from(&system, me, parent));
        assert!(!descends_from(&system, parent, me));
    }

    /// Without it a browser fetches every injury doll again on each visit.
    #[tokio::test]
    async fn the_servers_cache_rule_survives_the_relay() {
        use axum::{http::header::CACHE_CONTROL, routing::get, Router};
        let app = Router::new()
            .route("/kept", get(|| async { ([(CACHE_CONTROL, "max-age=9")], "x") }))
            .route("/plain", get(|| async { "y" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = WebEndpoint {
            host: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
            character: "Irim".into(),
            token: None,
        };
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let kept = fetch(&endpoint, "kept?v=1".into()).await.unwrap();
        assert_eq!((kept.status, kept.body.as_slice()), (200, &b"x"[..]));
        assert_eq!(kept.cache_control.as_deref(), Some("max-age=9"));
        let plain = fetch(&endpoint, "plain".into()).await.unwrap();
        assert_eq!(plain.cache_control, None);
    }

    #[test]
    fn auth_frames_are_checked_and_readdressed() {
        let ok = rewrite_auth(r#"{"t":"auth","d":{"token":"host"}}"#, "host", "up").unwrap();
        let v: serde_json::Value = serde_json::from_str(&ok).unwrap();
        assert_eq!(v["d"]["token"], "up");
        assert!(rewrite_auth(r#"{"t":"auth","d":{"token":"nope"}}"#, "host", "up").is_none());
        assert!(rewrite_auth(r#"{"t":"cmd","d":{"text":"look"}}"#, "host", "up").is_none());
        assert!(rewrite_auth("garbage", "host", "up").is_none());
    }

    #[test]
    fn query_tokens_are_checked_and_readdressed() {
        assert_eq!(
            rewrite_query_token("a=1&token=host", "host", "up").as_deref(),
            Some("a=1&token=up")
        );
        assert!(rewrite_query_token("token=bad", "host", "up").is_none());
        assert!(rewrite_query_token("a=1", "host", "up").is_none());
    }

    #[test]
    fn only_the_phone_shell_is_public() {
        for p in [
            "",
            "play",
            "app.js",
            "pairing-core.js",
            "health",
            "characters",
            "lumen/",
            "lumen/app.js",
            "lumen/fonts/alegreya-var.woff2",
            "despana/session.js",
        ] {
            assert!(is_public_path(p), "{p}");
        }
        for p in [
            "sessions",
            "status",
            "doll.json",
            "dolls.json",
            "dolls/stealth_male.png",
            "ws",
            "play/../sessions",
            "x/app.js",
            "lumen/../sessions",
            "despana/../doll.js",
            "despana/workspace",
        ] {
            assert!(!is_public_path(p), "{p}");
        }
    }

    #[test]
    fn ipv6_hosts_are_bracketed() {
        assert_eq!(host_for_url("::1"), "[::1]");
        assert_eq!(host_for_url("127.0.0.1"), "127.0.0.1");
    }
}
