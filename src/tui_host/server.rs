//! HTTP + WebSocket front of the TUI host.
//!
//! Terminal protocol on `/ws/<session>`:
//! - browser → host, first frame (text): `{"t":"auth","token":…,"cols":…,"rows":…}`
//! - host → browser: `{"t":"hello",…}`, then a binary repaint of the current
//!   screen, then binary PTY output as it happens.
//! - browser → host: binary = keyboard/mouse bytes for the PTY; text
//!   `{"t":"resize","cols","rows"}`, `{"t":"start"}` (after an exit),
//!   `{"t":"stop"}`.
//! - host → browser: `{"t":"exit","code",…}` when the program ends,
//!   `{"t":"error","error"}` on refusals.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, RawQuery, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use super::config::{HostConfig, SessionSpec};
use super::pty::{PtySession, SpawnSpec};
use super::{lich, lich_proxy, phone, relay};

/// How long a browser gets to send its auth frame.
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// Output that trails the exit notification (the reader drains after the
/// waiter fires) gets this long to reach the browser.
const EXIT_DRAIN: Duration = Duration::from_millis(150);

struct HostState {
    cfg: HostConfig,
    config_path: PathBuf,
    token: String,
    /// Live or exited sessions by lowercased name.
    sessions: Mutex<HashMap<String, Arc<PtySession>>>,
    /// Lich 5.28+ WebUI windows open in each session.
    lich: Arc<lich::Windows>,
    /// Where Lich's "browser" (vellum-fe as opener) reports windows.
    opener_socket: Option<PathBuf>,
}

type Shared = Arc<HostState>;

impl HostState {
    fn current(&self, name: &str) -> Option<Arc<PtySession>> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&name.to_ascii_lowercase())
            .cloned()
    }

    fn running(&self, name: &str) -> Option<Arc<PtySession>> {
        self.current(name).filter(|s| s.exit_info().is_none())
    }

    /// The running session, or a freshly started one.
    fn ensure_started(&self, spec: &SessionSpec, cols: u16, rows: u16) -> Result<Arc<PtySession>> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let key = spec.name.to_ascii_lowercase();
        if let Some(existing) = sessions.get(&key) {
            if existing.exit_info().is_none() {
                return Ok(Arc::clone(existing));
            }
        }
        let (program, args) = spec.argv();
        let mut env: Vec<(String, String)> = spec
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if let Some(socket) = &self.opener_socket {
            env.push((lich::SOCKET_ENV.into(), socket.display().to_string()));
            env.push((lich::SESSION_ENV.into(), spec.name.clone()));
            // Lich opens its WebUI windows with us, unless told otherwise.
            let overridden = spec.env.contains_key(lich::BROWSER_ENV)
                || std::env::var_os(lich::BROWSER_ENV).is_some();
            if !overridden {
                if let Ok(exe) = std::env::current_exe() {
                    env.push((lich::BROWSER_ENV.into(), exe.display().to_string()));
                }
            }
        }
        let spawn = SpawnSpec {
            program,
            args,
            cwd: spec.cwd.clone(),
            env,
        };
        let session = PtySession::spawn(&spawn, cols, rows)?;
        tracing::info!(
            "tui-host: started session '{}' (pid {:?})",
            spec.name,
            session.pid()
        );
        sessions.insert(key, Arc::clone(&session));
        Ok(session)
    }

    fn token_ok(&self, presented: &str) -> bool {
        token_matches(presented, &self.token)
    }

    /// The Vellum web server behind `/s/<name>/`: a configured session's,
    /// or — for a numeric name — the registered one on that port (the phone
    /// client addresses sibling characters as `/s/<port>`).
    fn endpoint_for(&self, name: &str) -> Option<relay::WebEndpoint> {
        if let Some(spec) = self.cfg.session(name) {
            let pid = self.running(name).and_then(|s| s.pid());
            return relay::find_endpoint(spec.character.as_deref(), pid);
        }
        relay::endpoint_on_port(name.parse().ok()?)
    }

    /// The configured session behind `/s/<name>/`, where `name` may also be
    /// the port of its Vellum web server.
    fn session_behind(&self, name: &str) -> Option<String> {
        if let Some(spec) = self.cfg.session(name) {
            return Some(spec.name.clone());
        }
        let port: u16 = name.parse().ok()?;
        self.cfg
            .sessions
            .iter()
            .find(|spec| self.endpoint_for(&spec.name).is_some_and(|e| e.port == port))
            .map(|spec| spec.name.clone())
    }
}

/// Constant-time comparison (length still leaks; tokens are fixed length).
pub(super) fn token_matches(presented: &str, expected: &str) -> bool {
    let (a, b) = (presented.as_bytes(), expected.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub async fn serve(cfg: HostConfig, config_path: PathBuf, token: String) -> Result<()> {
    let bind = cfg.bind.clone();
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .with_context(|| format!("tui-host could not listen on {bind}"))?;
    let addr = listener.local_addr()?;
    // One socket per listening port, beside the config.
    let opener_socket = cfg!(unix).then(|| {
        config_path
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .join(format!("tui-host-{}.sock", addr.port()))
    });
    let lich_windows = Arc::new(lich::Windows::default());
    let state: Shared = Arc::new(HostState {
        cfg,
        config_path,
        token: token.clone(),
        sessions: Mutex::new(HashMap::new()),
        lich: Arc::clone(&lich_windows),
        opener_socket: opener_socket.clone(),
    });
    #[cfg(unix)]
    if let Some(path) = opener_socket.clone() {
        let known = Arc::clone(&state);
        tokio::spawn(async move {
            let shown = path.display().to_string();
            if let Err(e) = lich::serve_openers(path, lich_windows, move |name| {
                known.cfg.session(name).is_some()
            })
            .await
            {
                tracing::warn!("tui-host: Lich window socket {shown} failed: {e}");
            }
        });
    }
    let router = router(Arc::clone(&state));
    println!("VellumFE browser TUI listening on http://{addr}/");
    println!("Pair a browser once: http://{addr}/#token={token}");
    println!("Config: {}", state.config_path.display());
    tracing::info!("tui-host listening on {addr}");

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("tui-host server failed")?;

    // Hang up every session, as closing their terminal windows would.
    let sessions: Vec<_> = state
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain()
        .map(|(_, s)| s)
        .collect();
    for s in sessions {
        s.hang_up();
    }
    if let Some(path) = &state.opener_socket {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

/// Ctrl-C, or SIGTERM (`podman stop`, systemd).
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(index_html))
        .route("/t/{name}", get(term_html))
        .route("/assets/{file}", get(asset))
        .route("/manifest.webmanifest", get(manifest))
        .route("/sw.js", get(service_worker))
        .route("/icon.svg", get(icon))
        .route("/phone", get(to_characters))
        .route("/lumen", get(to_characters))
        .route("/lumen/", get(to_characters))
        .route(
            "/lumen/characters",
            get(|| crate::frontend::web::server::lumen::serve("characters.html")),
        )
        .route("/lumen/{*name}", get(lumen_asset))
        // The game pages again, inside the installed app's own address space:
        // a phone opens anything outside it as a web page, browser bars and all.
        .route("/lumen/s/{name}/ws", get(relay_ws))
        .route("/lumen/s/{name}/{*rest}", get(relay_get))
        .route("/pairing-core.js", get(pairing_core))
        .route("/despana/macros.js", get(macros_js))
        .route("/sessions", get(phone_sessions))
        .route("/health", get(|| async { "ok" }))
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/{name}/start", post(start_session))
        .route("/api/sessions/{name}/stop", post(stop_session))
        .route("/ws/{name}", get(term_ws))
        .route("/ws/{name}/windows", get(windows_ws))
        .route("/s/{name}/ws", get(relay_ws))
        .route("/s/{name}", get(relay_bare))
        .route("/s/{name}/", get(relay_root))
        .route("/s/{name}/{*rest}", get(relay_get))
        .route("/l/{name}/{port}/ws", get(lich_ws))
        .route("/l/{name}/{port}/", get(lich_root))
        .route("/l/{name}/{port}/{*rest}", get(lich_get))
        .with_state(state)
}

// ---- static assets ---------------------------------------------------------

const NO_CACHE: (header::HeaderName, &str) = (header::CACHE_CONTROL, "no-cache");

fn static_response(content_type: &'static str, body: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, content_type), NO_CACHE], body).into_response()
}

async fn index_html() -> Html<&'static str> {
    Html(include_str!("assets/index.html"))
}

async fn term_html() -> Html<&'static str> {
    Html(include_str!("assets/term.html"))
}

async fn manifest() -> Response {
    static_response(
        "application/manifest+json",
        include_bytes!("assets/manifest.webmanifest"),
    )
}

async fn service_worker() -> Response {
    static_response(
        "text/javascript; charset=utf-8",
        include_bytes!("assets/sw.js"),
    )
}

async fn icon() -> Response {
    static_response(
        "image/svg+xml",
        include_bytes!("../frontend/web/assets/icon.svg"),
    )
}

/// The browser carries the `#token` fragment across the redirect.
async fn to_characters() -> Response {
    axum::response::Redirect::temporary("/lumen/characters").into_response()
}

async fn lumen_asset(Path(name): Path<String>) -> Response {
    crate::frontend::web::server::lumen::serve(&name).await
}

/// The characters page reads the shared settings, whose keybinds need this.
async fn macros_js() -> Response {
    static_response(JS, include_bytes!("../frontend/web/assets/despana/macros.js"))
}

async fn pairing_core() -> Response {
    static_response(JS, include_bytes!("../frontend/web/assets/pairing-core.js"))
}

const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

async fn asset(Path(file): Path<String>) -> Response {
    let (content_type, body): (&'static str, &'static [u8]) = match file.as_str() {
        "term.js" => (JS, include_bytes!("assets/term.js")),
        "term.css" => (CSS, include_bytes!("assets/term.css")),
        "start.js" => (JS, include_bytes!("assets/start.js")),
        "common.js" => (JS, include_bytes!("assets/common.js")),
        "keys.js" => (JS, include_bytes!("assets/keys.js")),
        "popups.js" => (JS, include_bytes!("assets/popups.js")),
        "webui-core.js" => (JS, include_bytes!("../frontend/web/assets/webui-core.js")),
        "webui-render.js" => (JS, include_bytes!("../frontend/web/assets/webui-render.js")),
        "webui.css" => (CSS, include_bytes!("../frontend/web/assets/webui.css")),
        "xterm.mjs" => (JS, include_bytes!("assets/vendor/xterm.mjs")),
        "xterm.css" => (CSS, include_bytes!("assets/vendor/xterm.css")),
        "addon-fit.mjs" => (JS, include_bytes!("assets/vendor/addon-fit.mjs")),
        "addon-web-links.mjs" => (JS, include_bytes!("assets/vendor/addon-web-links.mjs")),
        "addon-clipboard.mjs" => (JS, include_bytes!("assets/vendor/addon-clipboard.mjs")),
        "addon-unicode11.mjs" => (JS, include_bytes!("assets/vendor/addon-unicode11.mjs")),
        "addon-webgl.mjs" => (JS, include_bytes!("assets/vendor/addon-webgl.mjs")),
        "0xproto-nerd.woff2" => (
            "font/woff2",
            include_bytes!("assets/vendor/0xproto-nerd.woff2"),
        ),
        "ghostty-web.js" => (JS, include_bytes!("assets/vendor/ghostty-web.js")),
        // ghostty-web tries this Node `fs` shim before its embedded wasm.
        "__vite-browser-external-2447137e.js" => (
            JS,
            include_bytes!("assets/vendor/__vite-browser-external-2447137e.js"),
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    static_response(content_type, body)
}

// ---- session API -----------------------------------------------------------

fn presented_token(headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(v) = headers.get("x-vellum-token").and_then(|v| v.to_str().ok()) {
        return Some(v.to_string());
    }
    query?.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == "token").then(|| v.to_string())
    })
}

fn authorized(state: &HostState, headers: &HeaderMap, query: Option<&str>) -> bool {
    presented_token(headers, query).is_some_and(|t| state.token_ok(&t))
}

async fn list_sessions(
    State(state): State<Shared>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if !authorized(&state, &headers, query.as_deref()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let state2 = Arc::clone(&state);
    // Process-table scans for the WebUI lookup are blocking work.
    let list = tokio::task::spawn_blocking(move || {
        state2
            .cfg
            .sessions
            .iter()
            .map(|spec| {
                let current = state2.current(&spec.name);
                let running = current.as_ref().is_some_and(|s| s.exit_info().is_none());
                let web = if running {
                    state2.endpoint_for(&spec.name).map(|e| e.character)
                } else {
                    None
                };
                serde_json::json!({
                    "name": spec.name,
                    "command": spec.command.join(" "),
                    "running": running,
                    "pid": current.as_ref().and_then(|s| s.pid()),
                    "started_at": current.as_ref().and_then(|s| {
                        s.started_at().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
                    }),
                    "exit": current.as_ref().and_then(|s| s.exit_info()),
                    "size": current.as_ref().map(|s| s.size()),
                    "viewers": current.as_ref().map(|s| s.viewers()).unwrap_or(0),
                    "title": current.as_ref().map(|s| s.title()),
                    "character": spec.character,
                    "web_character": web,
                })
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    axum::Json(serde_json::json!({ "sessions": list })).into_response()
}

/// Size a session started without a viewer (from the phone) gets until a
/// terminal attaches and resizes it.
const HEADLESS_SIZE: (u16, u16) = (120, 40);

/// Start a session without opening its terminal, so the phone client can
/// log a character in. Already running = no-op.
async fn start_session(
    State(state): State<Shared>,
    Path(name): Path<String>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if !authorized(&state, &headers, query.as_deref()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(spec) = state.cfg.session(&name).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match state.ensure_started(&spec, HEADLESS_SIZE.0, HEADLESS_SIZE.1) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// The characters page's list. Answers like a character's
/// own `/sessions`: 403 `{"error":"forbidden"}` on a bad token.
async fn phone_sessions(State(state): State<Shared>, RawQuery(query): RawQuery) -> Response {
    if !authorized(&state, &HeaderMap::new(), query.as_deref()) {
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"error":"forbidden"}"#,
        )
            .into_response();
    }
    let state2 = Arc::clone(&state);
    let rows = tokio::task::spawn_blocking(move || phone::sessions(&state2.cfg))
        .await
        .unwrap_or_default();
    ([NO_CACHE], axum::Json(rows)).into_response()
}

async fn stop_session(
    State(state): State<Shared>,
    Path(name): Path<String>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if !authorized(&state, &headers, query.as_deref()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match state.running(&name) {
        Some(session) => {
            session.hang_up();
            StatusCode::NO_CONTENT.into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- terminal websocket ----------------------------------------------------

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum ClientFrame {
    Auth {
        token: String,
        #[serde(default)]
        cols: Option<u16>,
        #[serde(default)]
        rows: Option<u16>,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    Start {
        #[serde(default)]
        cols: Option<u16>,
        #[serde(default)]
        rows: Option<u16>,
    },
    Stop,
    Ping,
    /// The user closed a Lich window's popup.
    LichClose {
        id: u64,
    },
}

fn frame(value: serde_json::Value) -> Message {
    Message::Text(value.to_string().into())
}

async fn term_ws(
    State(state): State<Shared>,
    Path(name): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| term_socket(socket, state, name))
}

async fn term_socket(mut socket: WebSocket, state: Shared, name: String) {
    // 1. Auth, with the browser's terminal size.
    let first = tokio::time::timeout(AUTH_TIMEOUT, socket.recv()).await;
    let (cols, rows) = match first {
        Ok(Some(Ok(Message::Text(text)))) => match serde_json::from_str::<ClientFrame>(&text) {
            Ok(ClientFrame::Auth { token, cols, rows }) if state.token_ok(&token) => {
                (cols.unwrap_or(80), rows.unwrap_or(24))
            }
            _ => {
                let _ = socket
                    .send(frame(
                        serde_json::json!({"t":"error","error":"unauthorized"}),
                    ))
                    .await;
                return;
            }
        },
        _ => return,
    };
    let Some(spec) = state.cfg.session(&name).cloned() else {
        let _ = socket
            .send(frame(
                serde_json::json!({"t":"error","error":"no such session"}),
            ))
            .await;
        return;
    };
    if socket
        .send(frame(serde_json::json!({"t":"hello","name":spec.name})))
        .await
        .is_err()
    {
        return;
    }

    // 2. Attach (starting the session if it is not running), then pump.
    let mut size = (cols, rows);
    let mut session = match state.ensure_started(&spec, size.0, size.1) {
        Ok(s) => s,
        Err(e) => {
            let _ = socket
                .send(frame(
                    serde_json::json!({"t":"error","error":format!("{e:#}")}),
                ))
                .await;
            return;
        }
    };
    loop {
        match pump(&mut socket, &state, &spec.name, &session, &mut size).await {
            PumpEnd::Closed => return,
            PumpEnd::Exited => {}
        }
        // Exited: wait for the browser to ask for a restart (or leave).
        loop {
            match socket.recv().await {
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<ClientFrame>(&text) {
                    Ok(ClientFrame::Start { cols, rows }) => {
                        size = (cols.unwrap_or(size.0), rows.unwrap_or(size.1));
                        match state.ensure_started(&spec, size.0, size.1) {
                            Ok(s) => {
                                session = s;
                                break;
                            }
                            Err(e) => {
                                let _ = socket
                                    .send(frame(
                                        serde_json::json!({"t":"error","error":format!("{e:#}")}),
                                    ))
                                    .await;
                            }
                        }
                    }
                    Ok(ClientFrame::Resize { cols, rows }) => size = (cols, rows),
                    Ok(ClientFrame::Ping) => {
                        let _ = socket.send(frame(serde_json::json!({"t":"pong"}))).await;
                    }
                    _ => {}
                },
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            }
        }
    }
}

enum PumpEnd {
    Closed,
    Exited,
}

/// Stream one session to the browser until the browser leaves or the
/// program exits.
/// Distinguishes browsers attached to the same session (size ownership).
static NEXT_VIEWER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

async fn pump(
    socket: &mut WebSocket,
    state: &Shared,
    name: &str,
    session: &Arc<PtySession>,
    size: &mut (u16, u16),
) -> PumpEnd {
    let viewer = NEXT_VIEWER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let end = pump_as(viewer, socket, state, name, session, size).await;
    session.release_size(viewer);
    end
}

fn sizing(owner: bool) -> Message {
    frame(serde_json::json!({"t":"sizing","owner":owner}))
}

fn lich_frame(name: &str, event: &lich::Event) -> Message {
    match event {
        lich::Event::Opened(w) => frame(serde_json::json!({
            "t": "lich_window",
            "id": w.id,
            "key": w.key,
            // Relative to the host root.
            "src": format!("{}{}", lich::prefix(name, w.port), w.auth).trim_start_matches('/'),
            "w": w.w,
            "h": w.h,
        })),
        lich::Event::Closed(id) => frame(serde_json::json!({"t":"lich_window_closed","id":id})),
        lich::Event::OpenUrl(url) => frame(serde_json::json!({"t":"open_url","url":url})),
    }
}

/// Only a session's Lich windows, for pages that draw the game themselves
/// (Lumen) and so never attach to the terminal. The browser authenticates as
/// for the terminal and may send `lich_close`.
async fn windows_ws(
    State(state): State<Shared>,
    Path(name): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| windows_socket(socket, state, name))
}

async fn windows_socket(mut socket: WebSocket, state: Shared, name: String) {
    let first = tokio::time::timeout(AUTH_TIMEOUT, socket.recv()).await;
    let Ok(Some(Ok(Message::Text(text)))) = first else {
        return;
    };
    let authorized = matches!(
        serde_json::from_str::<ClientFrame>(&text),
        Ok(ClientFrame::Auth { token, .. }) if state.token_ok(&token)
    );
    let found = if authorized {
        let state = Arc::clone(&state);
        tokio::task::spawn_blocking(move || state.session_behind(&name))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let Some(name) = found else {
        let error = if authorized {
            "no such session"
        } else {
            "unauthorized"
        };
        let _ = socket
            .send(frame(serde_json::json!({"t":"error","error":error})))
            .await;
        return;
    };
    let (open, mut events) = state.lich.subscribe(&name);
    // The whole list first, so a returning page drops what closed meanwhile.
    let ids: Vec<u64> = open.iter().map(|w| w.id).collect();
    let mut greeting = vec![frame(serde_json::json!({"t":"lich_windows","open":ids}))];
    greeting.extend(
        open.into_iter()
            .map(|w| lich_frame(&name, &lich::Event::Opened(w))),
    );
    for message in greeting {
        if socket.send(message).await.is_err() {
            return;
        }
    }
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    if let Ok(ClientFrame::LichClose { id }) = serde_json::from_str(&text) {
                        state.lich.request_close(id);
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
            event = events.recv() => match event {
                // The game connection carries links to open by itself.
                Ok(lich::Event::OpenUrl(_)) => {}
                Ok(event) => {
                    if socket.send(lich_frame(&name, &event)).await.is_err() {
                        return;
                    }
                }
                // Missed some: the page reconnects and gets the list again.
                Err(_) => return,
            },
        }
    }
}

async fn pump_as(
    viewer: u64,
    socket: &mut WebSocket,
    state: &Shared,
    name: &str,
    session: &Arc<PtySession>,
    size: &mut (u16, u16),
) -> PumpEnd {
    let (open_windows, mut lich_rx) = state.lich.subscribe(name);
    // Joining a session someone else is watching must not reflow their
    // screen: take the size only if it is free.
    let owner = session.claim_size_if_free(viewer, size.0, size.1);
    let (snapshot, mut rx) = session.attach();
    let started = serde_json::json!({"t":"attached","pid":session.pid()});
    if socket.send(frame(started)).await.is_err()
        || socket.send(sizing(owner)).await.is_err()
        || socket.send(Message::Binary(snapshot.into())).await.is_err()
    {
        return PumpEnd::Closed;
    }
    for w in open_windows {
        if socket
            .send(lich_frame(name, &lich::Event::Opened(w)))
            .await
            .is_err()
        {
            return PumpEnd::Closed;
        }
    }
    let mut exit = session.exit_watch();
    if exit.borrow().is_some() {
        return finish_exit(socket, session, &mut rx).await;
    }
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Binary(bytes))) => {
                    // Typing (or clicking) here takes the size.
                    if !session.owns_size(viewer)
                        && session.claim_size(viewer, size.0, size.1)
                        && socket.send(sizing(true)).await.is_err()
                    {
                        return PumpEnd::Closed;
                    }
                    if let Err(e) = session.write_input(&bytes) {
                        tracing::debug!("tui-host: PTY write failed: {e}");
                    }
                }
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<ClientFrame>(&text) {
                    Ok(ClientFrame::Resize { cols, rows }) => {
                        *size = (cols, rows);
                        if session.owns_size(viewer) || session.claim_size_if_free(viewer, cols, rows) {
                            session.resize(cols, rows);
                        }
                    }
                    Ok(ClientFrame::Stop) => session.hang_up(),
                    Ok(ClientFrame::LichClose { id }) => state.lich.request_close(id),
                    Ok(ClientFrame::Ping) => {
                        if socket.send(frame(serde_json::json!({"t":"pong"}))).await.is_err() {
                            return PumpEnd::Closed;
                        }
                    }
                    _ => {}
                },
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return PumpEnd::Closed,
                Some(Ok(_)) => {}
            },
            event = lich_rx.recv() => match event {
                Ok(event) => {
                    if socket.send(lich_frame(name, &event)).await.is_err() {
                        return PumpEnd::Closed;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => {}
            },
            out = rx.recv() => match out {
                Ok(chunk) => {
                    if socket.send(Message::Binary(chunk.to_vec().into())).await.is_err() {
                        return PumpEnd::Closed;
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    // Too far behind to patch up byte by byte: repaint.
                    let (snapshot, fresh) = session.attach();
                    rx = fresh;
                    if socket.send(Message::Binary(snapshot.into())).await.is_err() {
                        return PumpEnd::Closed;
                    }
                }
                Err(RecvError::Closed) => return finish_exit(socket, session, &mut rx).await,
            },
            changed = exit.changed() => {
                if changed.is_err() || exit.borrow().is_some() {
                    return finish_exit(socket, session, &mut rx).await;
                }
            }
        }
    }
}

async fn finish_exit(
    socket: &mut WebSocket,
    session: &Arc<PtySession>,
    rx: &mut tokio::sync::broadcast::Receiver<Arc<[u8]>>,
) -> PumpEnd {
    let deadline = tokio::time::Instant::now() + EXIT_DRAIN;
    while let Ok(Ok(chunk)) = tokio::time::timeout_at(deadline, rx.recv()).await {
        if socket
            .send(Message::Binary(chunk.to_vec().into()))
            .await
            .is_err()
        {
            return PumpEnd::Closed;
        }
    }
    let info = session.exit_info();
    let msg = serde_json::json!({
        "t": "exit",
        "code": info.as_ref().map(|i| i.code),
        "signal": info.as_ref().and_then(|i| i.signal.clone()),
    });
    if socket.send(frame(msg)).await.is_err() {
        return PumpEnd::Closed;
    }
    PumpEnd::Exited
}

// ---- relay to the session's own Vellum web server ---------------------------

async fn relay_ws(
    State(state): State<Shared>,
    Path(name): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    let state2 = Arc::clone(&state);
    let name2 = name.clone();
    let endpoint = tokio::task::spawn_blocking(move || state2.endpoint_for(&name2))
        .await
        .ok()
        .flatten();
    match endpoint {
        Some(endpoint) => {
            let token = state.token.clone();
            ws.on_upgrade(move |socket| relay::pipe_websocket(socket, endpoint, token))
        }
        // Not (yet) running a Vellum web server, e.g. a plain shell or a
        // client still logging in. Say so over the socket rather than with
        // a failed handshake, which browsers log as an error every retry.
        None => ws.on_upgrade(|mut socket| async move {
            let _ = socket
                .send(Message::Text(
                    r#"{"t":"relay_unavailable","seq":0,"d":{}}"#.into(),
                ))
                .await;
            let _ = socket.send(Message::Close(None)).await;
        }),
    }
}

// ---- Lich 5.28+ WebUI windows ---------------------------------------------

async fn lich_root(
    State(state): State<Shared>,
    Path((name, port)): Path<(String, u16)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    lich_proxy::get(
        &state.lich,
        &state.token,
        &name,
        port,
        "/".into(),
        query,
        &headers,
    )
    .await
}

async fn lich_get(
    State(state): State<Shared>,
    Path((name, port, rest)): Path<(String, u16, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let path = format!("/{rest}");
    lich_proxy::get(
        &state.lich,
        &state.token,
        &name,
        port,
        path,
        query,
        &headers,
    )
    .await
}

async fn lich_ws(
    State(state): State<Shared>,
    Path((name, port)): Path<(String, u16)>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    lich_proxy::websocket(ws, &state.lich, &state.token, &name, port, &headers)
}

/// `/s/<name>` → `/s/<name>/`, so the page's relative URLs resolve under it.
async fn relay_bare(Path(name): Path<String>) -> Response {
    axum::response::Redirect::permanent(&format!("/s/{name}/")).into_response()
}

async fn relay_root(state: State<Shared>, Path(name): Path<String>, query: RawQuery) -> Response {
    relay_get(state, Path((name, String::new())), query).await
}

async fn relay_get(
    State(state): State<Shared>,
    Path((name, rest)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    // A character's own session list and wall give way to the host's, which
    // also offers the characters that aren't logged in.
    if matches!(rest.as_str(), "" | "characters" | "lumen/characters") {
        return to_characters().await;
    }
    // A relayed GET carries the host token, swapped for the upstream one;
    // only the phone client's public shell (which its server serves to
    // anyone) may come without.
    let has_token = query
        .as_deref()
        .is_some_and(|q| q.split('&').any(|p| p.starts_with("token=")));
    if !has_token && !relay::is_public_path(&rest) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let state2 = Arc::clone(&state);
    let name2 = name.clone();
    let Some(endpoint) = tokio::task::spawn_blocking(move || state2.endpoint_for(&name2))
        .await
        .ok()
        .flatten()
    else {
        // A game page kept open or bookmarked past its login: the characters
        // page is where to log in again.
        if rest == "lumen/" {
            return to_characters().await;
        }
        return (
            StatusCode::NOT_FOUND,
            "no Vellum web server for this session",
        )
            .into_response();
    };
    let upstream_token = endpoint
        .token
        .clone()
        .unwrap_or_else(|| state.token.clone());
    let path = match query {
        Some(q) if has_token => {
            let Some(q) = relay::rewrite_query_token(&q, &state.token, &upstream_token) else {
                return StatusCode::UNAUTHORIZED.into_response();
            };
            format!("{rest}?{q}")
        }
        Some(q) => format!("{rest}?{q}"),
        None => rest,
    };
    match relay::fetch(&endpoint, path).await {
        Ok(reply) => Response::builder()
            .status(StatusCode::from_u16(reply.status).unwrap_or(StatusCode::BAD_GATEWAY))
            .header(header::CONTENT_TYPE, reply.content_type)
            .header(
                header::CACHE_CONTROL,
                reply.cache_control.as_deref().unwrap_or("no-cache"),
            )
            .body(Body::from(reply.body))
            .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response()),
        Err(e) => (StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lumen's game pages come from each character's own web server, but the
    /// characters page comes from here: all it loads must be here too.
    #[test]
    fn everything_the_characters_page_loads_is_served() {
        let routes = include_str!("server.rs");
        let mut waiting = vec!["characters.html".to_string()];
        let mut seen = std::collections::HashSet::new();
        while let Some(name) = waiting.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let text = crate::frontend::web::server::lumen::asset_text(&name)
                .unwrap_or_else(|| panic!("lumen/{name} is not served"));
            for marker in ["from \"", "import(\"", "src=\""] {
                for (at, _) in text.match_indices(marker) {
                    let rest = &text[at + marker.len()..];
                    let target = &rest[..rest.find('"').expect("closing quote")];
                    if !target.ends_with(".js") {
                        continue;
                    }
                    if let Some(local) = target.strip_prefix("./") {
                        waiting.push(local.to_string());
                    } else if let Some(shared) = target.strip_prefix("../") {
                        assert!(
                            routes.contains(&format!(".route(\"/{shared}\"")),
                            "lumen/{name} loads /{shared}, which the host does not serve"
                        );
                    }
                }
            }
        }
        assert!(seen.contains("keys.js"), "followed the imports");
    }

    #[test]
    fn token_comparison() {
        assert!(token_matches("abcd", "abcd"));
        assert!(!token_matches("abce", "abcd"));
        assert!(!token_matches("abc", "abcd"));
    }

    #[test]
    fn token_from_header_or_query() {
        let mut headers = HeaderMap::new();
        assert_eq!(
            presented_token(&headers, Some("a=1&token=xyz")),
            Some("xyz".into())
        );
        headers.insert("x-vellum-token", "hdr".parse().unwrap());
        assert_eq!(
            presented_token(&headers, Some("token=xyz")),
            Some("hdr".into())
        );
        assert_eq!(presented_token(&HeaderMap::new(), None), None);
    }

    #[test]
    fn client_frames_parse() {
        let f: ClientFrame =
            serde_json::from_str(r#"{"t":"auth","token":"x","cols":100,"rows":30}"#).unwrap();
        assert!(matches!(
            f,
            ClientFrame::Auth {
                cols: Some(100),
                rows: Some(30),
                ..
            }
        ));
        let f: ClientFrame = serde_json::from_str(r#"{"t":"resize","cols":1,"rows":2}"#).unwrap();
        assert!(matches!(f, ClientFrame::Resize { cols: 1, rows: 2 }));
        let f: ClientFrame = serde_json::from_str(r#"{"t":"start"}"#).unwrap();
        assert!(matches!(
            f,
            ClientFrame::Start {
                cols: None,
                rows: None
            }
        ));
    }
}

#[cfg(test)]
mod integration {
    //! The host's router on a real socket: assets the pages reference,
    //! auth, and the terminal protocol end to end against /bin/sh.

    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message as Tg;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    async fn start() -> std::net::SocketAddr {
        let cfg: HostConfig = toml::from_str(
            r#"
            [[session]]
            name = "sh"
            command = ["/bin/sh"]
            env = { PS1 = "$ " }
            "#,
        )
        .unwrap();
        let state: Shared = Arc::new(HostState {
            cfg,
            config_path: PathBuf::from("/dev/null"),
            token: TOKEN.into(),
            sessions: Mutex::new(HashMap::new()),
            lich: Arc::new(lich::Windows::default()),
            opener_socket: None,
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router(state)).await });
        addr
    }

    async fn get(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
        let url = format!("http://{addr}{path}");
        tokio::task::spawn_blocking(move || match ureq::get(&url).call() {
            Ok(r) => (r.status(), r.into_string().unwrap_or_default()),
            Err(ureq::Error::Status(code, r)) => (code, r.into_string().unwrap_or_default()),
            Err(e) => panic!("{e}"),
        })
        .await
        .unwrap()
    }

    /// Local references in an HTML page (src/href) or JS module (imports),
    /// resolved against the page's own path.
    fn references(base: &str, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let re = regex::Regex::new(
            r##"(?:src|href)="([^"#:]+)"|(?:import\(|from )\s*"(\./[^"]+)"|"(assets/[^"]+|manifest\.webmanifest|icon\.svg)""##,
        )
        .unwrap();
        for cap in re.captures_iter(text) {
            let rel = cap.get(1).or(cap.get(2)).or(cap.get(3)).unwrap().as_str();
            let dir = &base[..=base.rfind('/').unwrap()];
            let mut parts: Vec<&str> = dir
                .trim_matches('/')
                .split('/')
                .filter(|p| !p.is_empty())
                .collect();
            for seg in rel.split('/') {
                match seg {
                    "." | "" => {}
                    ".." => {
                        parts.pop();
                    }
                    s => parts.push(s),
                }
            }
            out.push(format!("/{}", parts.join("/")));
        }
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_game_page_without_its_game_leads_to_the_characters() {
        let addr = start().await;
        for page in ["/lumen", "/lumen/", "/s/sh/lumen/", "/lumen/s/sh/lumen/"] {
            let url = format!("http://{addr}{page}");
            let (status, to) = tokio::task::spawn_blocking(move || {
                let agent = ureq::AgentBuilder::new().redirects(0).build();
                let reply = agent.get(&url).call().unwrap();
                (reply.status(), reply.header("location").map(str::to_owned))
            })
            .await
            .unwrap();
            assert_eq!((status, to.as_deref()), (307, Some("/lumen/characters")), "{page}");
        }
        assert_eq!(get(addr, "/lumen/s/sh/sessions").await.0, 401);
        // What a page loads still fails plainly.
        assert_eq!(get(addr, "/s/sh/lumen/app.js").await.0, 404);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_referenced_asset_is_served() {
        let addr = start().await;
        let mut queue = vec!["/".to_string(), "/t/sh".to_string(), "/sw.js".to_string()];
        let mut seen = std::collections::HashSet::new();
        while let Some(path) = queue.pop() {
            if !seen.insert(path.clone()) {
                continue;
            }
            let (status, body) = get(addr, &path).await;
            assert_eq!(status, 200, "{path} is referenced but not served");
            // sw.js lists its shell relative to the root.
            let base = if path == "/sw.js" { "/" } else { path.as_str() };
            // Pages and our own scripts; vendored .mjs bundles import nothing.
            let page = !path.rsplit('/').next().unwrap_or("").contains('.');
            if page || path.ends_with(".js") {
                for r in references(base, &body) {
                    if r != "/" {
                        queue.push(r);
                    }
                }
            }
        }
        for must in [
            "/assets/xterm.mjs",
            "/assets/popups.js",
            "/assets/webui-render.js",
            "/assets/webui.css",
            "/manifest.webmanifest",
        ] {
            assert!(seen.contains(must), "{must} never referenced; saw {seen:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn api_and_relay_require_the_token() {
        let addr = start().await;
        assert_eq!(get(addr, "/api/sessions").await.0, 401);
        assert_eq!(get(addr, "/api/sessions?token=wrong").await.0, 401);
        let (status, body) = get(addr, &format!("/api/sessions?token={TOKEN}")).await;
        assert_eq!(status, 200);
        assert!(body.contains(r#""name":"sh""#), "{body}");
        // Private relayed paths need the token; the phone shell doesn't
        // (404 here: a shell session runs no Vellum web server).
        assert_eq!(get(addr, "/s/sh/sessions").await.0, 401);
        assert_eq!(get(addr, "/s/sh/status?x=1").await.0, 401);
        assert_eq!(get(addr, "/s/sh/play").await.0, 404);
        // A port no registered Vellum server listens on reaches nothing.
        assert_eq!(
            get(addr, &format!("/s/1/sessions?token={TOKEN}")).await.0,
            404
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn windows_socket_checks_the_token_and_lists_windows() {
        let addr = start().await;
        let mut first = Vec::new();
        for (name, token) in [("sh", "wrong"), ("nope", TOKEN), ("sh", TOKEN)] {
            let (mut ws, _) =
                tokio_tungstenite::connect_async(format!("ws://{addr}/ws/{name}/windows"))
                    .await
                    .unwrap();
            ws.send(Tg::text(format!(r#"{{"t":"auth","token":"{token}"}}"#)))
                .await
                .unwrap();
            let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let v: serde_json::Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
            first.push(v);
        }
        assert_eq!(first[0]["error"], "unauthorized");
        assert_eq!(first[1]["error"], "no such session");
        assert_eq!(first[2]["t"], "lich_windows");
        assert_eq!(first[2]["open"], serde_json::json!([]));
        // Listening for windows must not start the character.
        let (_, body) = get(addr, &format!("/api/sessions?token={TOKEN}")).await;
        assert!(body.contains(r#""running":false"#), "{body}");
    }

    async fn recv_until(
        ws: &mut (impl StreamExt<Item = Result<Tg, tokio_tungstenite::tungstenite::Error>> + Unpin),
        screen: &mut String,
        want: &str,
    ) -> Vec<serde_json::Value> {
        let mut control = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while !screen.contains(want) {
            let msg = tokio::time::timeout_at(deadline, ws.next())
                .await
                .unwrap_or_else(|_| {
                    panic!("never saw {want:?}; screen {screen:?}, control {control:?}")
                })
                .expect("socket open")
                .unwrap();
            match msg {
                Tg::Binary(b) => screen.push_str(&String::from_utf8_lossy(&b)),
                Tg::Text(t) => control.push(serde_json::from_str(t.as_str()).unwrap()),
                _ => {}
            }
        }
        control
    }

    async fn attach(
        addr: std::net::SocketAddr,
        cols: u16,
        rows: u16,
    ) -> (
        impl SinkExt<Tg, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
        impl StreamExt<Item = Result<Tg, tokio_tungstenite::tungstenite::Error>> + Unpin,
        bool,
    ) {
        let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/sh"))
            .await
            .unwrap();
        let (mut tx, mut rx) = ws.split();
        tx.send(Tg::text(format!(
            r#"{{"t":"auth","token":"{TOKEN}","cols":{cols},"rows":{rows}}}"#
        )))
        .await
        .unwrap();
        let owner = loop {
            let msg = tokio::time::timeout(Duration::from_secs(10), rx.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            if let Tg::Text(t) = msg {
                let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap();
                if v["t"] == "sizing" {
                    break v["owner"].as_bool().unwrap();
                }
            }
        };
        (tx, rx, owner)
    }

    /// A second browser must not reflow the first one's screen; typing
    /// takes the size, and the other gets told.
    #[tokio::test(flavor = "multi_thread")]
    async fn second_viewer_takes_size_only_by_typing() {
        let addr = start().await;
        let (mut a_tx, mut a_rx, a_owner) = attach(addr, 60, 20).await;
        assert!(a_owner, "first viewer sizes the terminal");
        let (mut b_tx, mut b_rx, b_owner) = attach(addr, 100, 30).await;
        assert!(!b_owner, "joining viewer leaves the size alone");

        let mut screen = String::new();
        a_tx.send(Tg::binary(b"stty size\r".to_vec()))
            .await
            .unwrap();
        recv_until(&mut a_rx, &mut screen, "20 60").await;

        // B types: B now owns the size.
        b_tx.send(Tg::binary(b"stty size\r".to_vec()))
            .await
            .unwrap();
        let mut screen = String::new();
        let control = recv_until(&mut b_rx, &mut screen, "30 100").await;
        assert!(control
            .iter()
            .any(|c| c["t"] == "sizing" && c["owner"] == true));
        drop((a_tx, a_rx));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn terminal_round_trip_reattach_and_exit() {
        let addr = start().await;
        let url = format!("ws://{addr}/ws/sh");

        // Wrong token is refused.
        let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        ws.send(Tg::text(r#"{"t":"auth","token":"nope"}"#))
            .await
            .unwrap();
        let reply = ws.next().await.unwrap().unwrap();
        assert!(reply.to_text().unwrap().contains("unauthorized"));

        // Attach, type, see output.
        let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        ws.send(Tg::text(format!(
            r#"{{"t":"auth","token":"{TOKEN}","cols":60,"rows":20}}"#
        )))
        .await
        .unwrap();
        let mut screen = String::new();
        let control = recv_until(&mut ws, &mut screen, "$ ").await;
        assert!(control.iter().any(|c| c["t"] == "hello"));
        assert!(control.iter().any(|c| c["t"] == "attached"));
        ws.send(Tg::binary(b"echo mark-$((40+2))\r".to_vec()))
            .await
            .unwrap();
        recv_until(&mut ws, &mut screen, "mark-42").await;
        ws.send(Tg::text(r#"{"t":"resize","cols":70,"rows":21}"#))
            .await
            .unwrap();
        drop(ws);

        // Reattach: the snapshot repaints what was on screen, and the
        // resize from the last browser stuck.
        let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        ws.send(Tg::text(format!(
            r#"{{"t":"auth","token":"{TOKEN}","cols":70,"rows":21}}"#
        )))
        .await
        .unwrap();
        let mut screen = String::new();
        recv_until(&mut ws, &mut screen, "mark-42").await;
        ws.send(Tg::binary(b"stty size\r".to_vec())).await.unwrap();
        recv_until(&mut ws, &mut screen, "21 70").await;

        // Exit is reported; start brings it back.
        ws.send(Tg::binary(b"exit 7\r".to_vec())).await.unwrap();
        let mut sink = String::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let exit = loop {
            let msg = tokio::time::timeout_at(deadline, ws.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            match msg {
                Tg::Text(t) if t.as_str().contains(r#""t":"exit""#) => {
                    break serde_json::from_str::<serde_json::Value>(t.as_str()).unwrap();
                }
                Tg::Binary(b) => sink.push_str(&String::from_utf8_lossy(&b)),
                _ => {}
            }
        };
        assert_eq!(exit["code"], 7);
        ws.send(Tg::text(r#"{"t":"start"}"#)).await.unwrap();
        let mut screen = String::new();
        let control = recv_until(&mut ws, &mut screen, "$ ").await;
        assert!(control.iter().any(|c| c["t"] == "attached"));
    }
}
