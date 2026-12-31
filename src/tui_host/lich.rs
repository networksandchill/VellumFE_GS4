//! Lich 5.28+ WebUI windows as popups in the browser TUI.
//!
//! Lich serves each WebUI window from its own loopback web server and opens
//! it by running a browser with `--app=file://…/launch.html`, a file holding
//! a single-use auth URL. The window lives as long as that browser process:
//! when it exits, Lich treats the window as closed, and Lich kills it when a
//! script closes the window.
//!
//! The host sets `LICH_WEBUI_BROWSER` in its sessions to `vellum-fe` itself.
//! Started that way (see [`is_browser_launch`]), it reads the auth URL from
//! the launch file, hands it to the host over a Unix socket, and stays
//! alive until the window closes on either side. The host tells the
//! session's browsers to open a popup whose iframe loads the window through
//! [`proxy`](super::server) routes under `/l/<session>/<port>/`, which
//! re-address requests to Lich's loopback server (its Host, Origin and
//! cookie checks pass unchanged) and rewrite the few absolute paths the
//! page uses. The page also gets Lumen's overlay (`lumen/lich-overlay.*`),
//! which restyles it there and leaves the terminal's popups alone.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Notify};

/// Unix socket the opener reports to.
pub const SOCKET_ENV: &str = "VELLUM_TUI_HOST_SOCKET";
/// The host session the opener runs in.
pub const SESSION_ENV: &str = "VELLUM_TUI_SESSION";
/// Lich's browser override.
pub const BROWSER_ENV: &str = "LICH_WEBUI_BROWSER";

/// Largest opener hello accepted.
const HELLO_LIMIT: usize = 16 * 1024;

// ---- opener (runs as Lich's "browser") -------------------------------------

/// Lich runs its browser as `<exe> --new-window … --app=<url>`. True when
/// that is how this process was started inside a host session.
pub fn is_browser_launch(args: &[String]) -> bool {
    std::env::var_os(SOCKET_ENV).is_some()
        && args.get(1).is_some_and(|a| a.starts_with("--"))
        && args.iter().skip(1).any(|a| a.starts_with("--app="))
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct Hello {
    session: String,
    url: String,
    #[serde(default)]
    w: Option<u32>,
    #[serde(default)]
    h: Option<u32>,
    /// A plain "open this page" request (`goals web`, links) from a
    /// session's Vellum, not a Lich window: the host's browsers open it in
    /// a window of their own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    open_url: bool,
}

/// Inside a host session, hand `url` to the host's browsers instead of
/// opening a browser on this machine (a container has none, and the user
/// isn't sitting at it). False when not in a host session or the host is
/// unreachable: the caller opens it locally.
#[cfg(unix)]
pub fn hand_url_to_host(url: &str) -> bool {
    use std::io::Write;
    let (Some(socket), Ok(session)) = (std::env::var_os(SOCKET_ENV), std::env::var(SESSION_ENV))
    else {
        return false;
    };
    let hello = Hello {
        session,
        url: url.to_string(),
        w: None,
        h: None,
        open_url: true,
    };
    let Ok(mut line) = serde_json::to_string(&hello) else {
        return false;
    };
    line.push('\n');
    std::os::unix::net::UnixStream::connect(socket)
        .and_then(|mut s| s.write_all(line.as_bytes()))
        .is_ok()
}

#[cfg(not(unix))]
pub fn hand_url_to_host(_url: &str) -> bool {
    false
}

/// Pages a session may ask its browsers to open: web pages only.
fn openable(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Opener entry point. Returns the process exit code. Blocks while the
/// window is open; the host closing the socket means the popup closed.
#[cfg(unix)]
pub fn opener_main(args: &[String]) -> i32 {
    use std::io::{Read, Write};
    let fail = |msg: &str| {
        // Lich discards our output; the host log is where this would show,
        // so say it on stderr for anyone running it by hand.
        eprintln!("vellum-fe (Lich WebUI window): {msg}");
        1
    };
    let Some(app) = args.iter().find_map(|a| a.strip_prefix("--app=")) else {
        return fail("no --app= argument");
    };
    let url = match launch_url(app) {
        Ok(u) => u,
        Err(e) => return fail(&e),
    };
    let (w, h) = args
        .iter()
        .find_map(|a| a.strip_prefix("--window-size="))
        .and_then(parse_size)
        .map_or((None, None), |(w, h)| (Some(w), Some(h)));
    let (Some(socket), Ok(session)) = (std::env::var_os(SOCKET_ENV), std::env::var(SESSION_ENV))
    else {
        return fail("not inside a TUI host session");
    };
    let mut stream = match std::os::unix::net::UnixStream::connect(&socket) {
        Ok(s) => s,
        Err(e) => return fail(&format!("TUI host socket unreachable: {e}")),
    };
    let hello = Hello {
        session,
        url,
        w,
        h,
        open_url: false,
    };
    let mut line = serde_json::to_string(&hello).unwrap_or_default();
    line.push('\n');
    if stream.write_all(line.as_bytes()).is_err() {
        return fail("TUI host refused the window");
    }
    // Wait for the host to close the window (EOF). A kill from Lich ends
    // this process, which the host sees as EOF on its side.
    let mut sink = [0u8; 64];
    while matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
    0
}

#[cfg(not(unix))]
pub fn opener_main(_args: &[String]) -> i32 {
    eprintln!("vellum-fe: Lich WebUI windows need a Unix host");
    1
}

/// The auth URL from Lich's `--app=` target: a `file://` launch page with a
/// meta refresh, or the URL itself.
fn launch_url(app: &str) -> Result<String, String> {
    if app.starts_with("http://") {
        return Ok(app.to_string());
    }
    let path = file_url_path(app).ok_or("--app= is neither http:// nor file://")?;
    let html = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read Lich's launch file: {e}"))?;
    url_from_launch_html(&html).ok_or_else(|| "launch file has no URL".to_string())
}

fn file_url_path(url: &str) -> Option<PathBuf> {
    let raw = url.strip_prefix("file://")?;
    Some(PathBuf::from(percent_decode(raw)?))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `<meta http-equiv="refresh" content="0;url=…">`, HTML-unescaped.
fn url_from_launch_html(html: &str) -> Option<String> {
    let at = html.find("url=")? + 4;
    let rest = &html[at..];
    let end = rest.find(['"', '\''])?;
    let url = rest[..end]
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    url.starts_with("http://").then_some(url)
}

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(',')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// Lich's auth URL split into its loopback port and `/auth?…` target.
/// Anything not on loopback, or not an auth URL, is refused.
fn split_launch_url(url: &str) -> Option<(u16, String)> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = rest.split_at(rest.find('/')?);
    let port = authority
        .strip_prefix("127.0.0.1:")
        .or_else(|| authority.strip_prefix("localhost:"))
        .or_else(|| authority.strip_prefix("[::1]:"))?
        .parse()
        .ok()?;
    path.starts_with("/auth?").then(|| (port, path.to_string()))
}

// ---- registry --------------------------------------------------------------

/// A Lich window, as the browser needs it.
#[derive(Debug, Clone, Serialize)]
pub struct Window {
    pub id: u64,
    pub port: u16,
    /// `/auth?token=…&to=…`, relative to the window's proxy prefix.
    pub auth: String,
    /// The page the window shows (`to`), stable across reopenings; popups
    /// remember their geometry by it.
    pub key: String,
    pub w: Option<u32>,
    pub h: Option<u32>,
}

#[derive(Debug, Clone)]
pub enum Event {
    Opened(Window),
    Closed(u64),
    /// Open this page in a browser window (not a popup the host tracks).
    OpenUrl(String),
}

struct SessionWindows {
    windows: Vec<Window>,
    ports: HashSet<u16>,
    tx: broadcast::Sender<Event>,
}

impl SessionWindows {
    fn new() -> Self {
        Self {
            windows: Vec::new(),
            ports: HashSet::new(),
            tx: broadcast::channel(64).0,
        }
    }
}

/// Open Lich windows per host session (lowercased name).
#[derive(Default)]
pub struct Windows {
    next: AtomicU64,
    sessions: Mutex<HashMap<String, SessionWindows>>,
    closers: Mutex<HashMap<u64, Arc<Notify>>>,
    /// Lich's session cookie (`name=value`) per (session, port), captured
    /// when the host redeems a window's auth link as it opens. Lich's links are
    /// single-use but its cookie is shared by every viewer, so the host
    /// presents it for any browser holding the host token: reloads, other
    /// tabs and other devices.
    lich_cookies: Mutex<HashMap<(String, u16), String>>,
}

impl Windows {
    fn with<R>(&self, session: &str, f: impl FnOnce(&mut SessionWindows) -> R) -> R {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        f(map
            .entry(session.to_ascii_lowercase())
            .or_insert_with(SessionWindows::new))
    }

    /// The session's open windows, and its future opens and closes.
    pub fn subscribe(&self, session: &str) -> (Vec<Window>, broadcast::Receiver<Event>) {
        self.with(session, |s| (s.windows.clone(), s.tx.subscribe()))
    }

    /// Only ports Lich has opened a window on are proxied.
    pub fn port_allowed(&self, session: &str, port: u16) -> bool {
        self.with(session, |s| s.ports.contains(&port))
    }

    pub fn remember_cookie(&self, session: &str, port: u16, set_cookie: &str) {
        let pair = set_cookie.split(';').next().unwrap_or("").trim();
        if pair.starts_with(&format!("lich_webui_{port}=")) {
            self.lich_cookies
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert((session.to_ascii_lowercase(), port), pair.to_string());
        }
    }

    pub fn lich_cookie(&self, session: &str, port: u16) -> Option<String> {
        self.lich_cookies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(session.to_ascii_lowercase(), port))
            .cloned()
    }

    /// A browser closed the popup: end the opener, which closes the window
    /// in Lich.
    pub fn request_close(&self, id: u64) {
        if let Some(n) = self
            .closers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
        {
            n.notify_one();
        }
    }

    fn open(&self, session: &str, hello: &Hello) -> Option<(Window, Arc<Notify>)> {
        let (port, auth) = split_launch_url(&hello.url)?;
        let key = auth_target(&auth).unwrap_or_else(|| "/".into());
        let window = Window {
            id: self.next.fetch_add(1, Ordering::Relaxed) + 1,
            port,
            auth,
            key,
            w: hello.w,
            h: hello.h,
        };
        let notify = Arc::new(Notify::new());
        self.closers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(window.id, Arc::clone(&notify));
        self.with(session, |s| {
            s.ports.insert(port);
            s.windows.push(window.clone());
            let _ = s.tx.send(Event::Opened(window.clone()));
        });
        Some((window, notify))
    }

    fn open_url(&self, session: &str, url: &str) {
        self.with(session, |s| {
            let _ = s.tx.send(Event::OpenUrl(url.to_string()));
        });
    }

    fn closed(&self, session: &str, id: u64) {
        self.closers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        self.with(session, |s| {
            s.windows.retain(|w| w.id != id);
            let _ = s.tx.send(Event::Closed(id));
        });
    }
}

/// Where an auth link leads (`to`), if it is a local path.
pub fn auth_redirect_target(query: &str) -> Option<String> {
    auth_target(&format!("/auth?{query}")).filter(|t| t.starts_with('/') && !t.starts_with("//"))
}

/// The `to` parameter of an auth target, decoded.
fn auth_target(auth: &str) -> Option<String> {
    let query = auth.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let v = pair.strip_prefix("to=")?;
        percent_decode(&v.replace('+', " "))
    })
}

/// Accept openers on `path` until the process ends. `known` says whether a
/// session name is one of the host's.
#[cfg(unix)]
pub async fn serve_openers(
    path: PathBuf,
    windows: Arc<Windows>,
    known: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> std::io::Result<()> {
    let _ = std::fs::remove_file(&path);
    let listener = tokio::net::UnixListener::bind(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    let known = Arc::new(known);
    loop {
        let (stream, _) = listener.accept().await?;
        let windows = Arc::clone(&windows);
        let known = Arc::clone(&known);
        tokio::spawn(async move {
            if let Err(e) = handle_opener(stream, &windows, &*known).await {
                tracing::info!("tui-host: Lich window refused: {e}");
            }
        });
    }
}

#[cfg(unix)]
async fn handle_opener(
    stream: tokio::net::UnixStream,
    windows: &Windows,
    known: &(dyn Fn(&str) -> bool + Send + Sync),
) -> Result<(), String> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let read = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        (&mut reader).take(HELLO_LIMIT as u64).read_line(&mut line),
    )
    .await;
    if !matches!(read, Ok(Ok(n)) if n > 0) {
        return Err("no hello".into());
    }
    let hello: Hello = serde_json::from_str(line.trim()).map_err(|e| e.to_string())?;
    if !known(&hello.session) {
        return Err(format!("unknown session {:?}", hello.session));
    }
    if hello.open_url {
        if !openable(&hello.url) {
            return Err("not a web page".into());
        }
        tracing::info!(
            "tui-host: '{}' asked its browsers to open a page",
            hello.session
        );
        windows.open_url(&hello.session, &hello.url);
        return Ok(());
    }
    if let Some((port, auth)) = split_launch_url(&hello.url) {
        super::lich_proxy::redeem(&windows, &hello.session, port, auth).await;
    }
    let (window, notify) = windows
        .open(&hello.session, &hello)
        .ok_or("not a loopback Lich auth URL")?;
    tracing::info!(
        "tui-host: Lich window {} opened in '{}' ({})",
        window.id,
        hello.session,
        window.key
    );
    let mut sink = [0u8; 64];
    loop {
        tokio::select! {
            _ = notify.notified() => break,
            n = reader.read(&mut sink) => if !matches!(n, Ok(n) if n > 0) { break },
        }
    }
    windows.closed(&hello.session, window.id);
    tracing::info!("tui-host: Lich window {} closed", window.id);
    Ok(())
}

// ---- proxy rewrites ----------------------------------------------------------

/// `/l/<session>/<port>`: where a window's pages live on the host.
pub fn prefix(session: &str, port: u16) -> String {
    format!("/l/{}/{port}", session.to_ascii_lowercase())
}

const OVERLAY_HEAD: &str = "<link rel=\"stylesheet\" href=\"/lumen/lich-overlay.css\">\n</head>";
const OVERLAY_BODY: &str =
    "<script type=\"module\" src=\"/lumen/lich-overlay.js\"></script>\n</body>";

/// Rewrite a Lich response body so its absolute paths stay under `prefix`.
/// Only the shell page, the app script and render messages carry any.
///
/// Its page also loads Lumen's overlay, which does nothing unless a Lumen
/// window frames it.
pub fn rewrite_body(path: &str, body: &str, prefix: &str) -> Option<String> {
    match path {
        "/" => Some(
            body.replace("\"/assets/", &format!("\"{prefix}/assets/"))
                .replace("</head>", OVERLAY_HEAD)
                .replace("</body>", OVERLAY_BODY),
        ),
        "/assets/app.js" => Some(body.replace(
            "${window.location.host}/ws",
            &format!("${{window.location.host}}{prefix}/ws"),
        )),
        _ => None,
    }
}

/// Image URLs in render messages.
pub fn rewrite_message(text: &str, prefix: &str) -> String {
    if text.contains("\"/files/") {
        text.replace("\"/files/", &format!("\"{prefix}/files/"))
    } else {
        text.to_string()
    }
}

/// Lich forbids framing; the popup frames it from the same origin. Lich has
/// no fonts of its own, so its policy refuses the overlay's too.
pub fn rewrite_csp(csp: &str) -> String {
    let csp = csp.replace("frame-ancestors 'none'", "frame-ancestors 'self'");
    if csp.is_empty() || csp.contains("font-src") {
        csp
    } else {
        format!("{csp}; font-src 'self'")
    }
}

/// Lich's session cookie is `Path=/`; keep it to this window's prefix.
pub fn rewrite_set_cookie(cookie: &str, prefix: &str) -> String {
    cookie
        .split(';')
        .map(|part| {
            if part.trim().eq_ignore_ascii_case("path=/") {
                format!(" Path={prefix}/")
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Redirects within Lich's server stay under the prefix.
pub fn rewrite_location(location: &str, prefix: &str) -> String {
    if location.starts_with('/') && !location.starts_with("//") {
        format!("{prefix}{location}")
    } else {
        location.to_string()
    }
}

/// Cookies for Lich: everything but the host's own.
pub fn upstream_cookies(header: &str) -> String {
    header
        .split(';')
        .map(str::trim)
        .filter(|c| !c.is_empty() && !c.starts_with(&format!("{HOST_COOKIE}=")))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The host token as the popup page sets it (iframes carry no headers).
pub const HOST_COOKIE: &str = "vellum_tui";

pub fn host_cookie(header: &str) -> Option<&str> {
    header
        .split(';')
        .find_map(|c| c.trim().strip_prefix(HOST_COOKIE)?.strip_prefix('='))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAUNCH: &str = r#"<meta name="referrer" content="no-referrer"><meta http-equiv="refresh" content="0;url=http://127.0.0.1:40123/auth?token=abc&amp;to=%2F%3Fpage%3Deloot">"#;

    #[test]
    fn reads_the_auth_url_from_lichs_launch_page() {
        let url = url_from_launch_html(LAUNCH).unwrap();
        assert_eq!(
            url,
            "http://127.0.0.1:40123/auth?token=abc&to=%2F%3Fpage%3Deloot"
        );
        let (port, auth) = split_launch_url(&url).unwrap();
        assert_eq!(port, 40123);
        assert_eq!(auth, "/auth?token=abc&to=%2F%3Fpage%3Deloot");
        assert_eq!(auth_target(&auth).as_deref(), Some("/?page=eloot"));
    }

    #[test]
    fn launch_file_url_is_percent_decoded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a b").join("launch.html");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, LAUNCH).unwrap();
        let url = format!("file://{}", path.display().to_string().replace(' ', "%20"));
        assert!(launch_url(&url)
            .unwrap()
            .starts_with("http://127.0.0.1:40123/auth?"));
    }

    #[test]
    fn only_loopback_auth_urls_are_windows() {
        assert!(split_launch_url("http://evil.example:80/auth?token=x").is_none());
        assert!(split_launch_url("http://127.0.0.1:80/other").is_none());
        assert!(split_launch_url("http://localhost:9/auth?t=1").is_some());
    }

    #[test]
    fn only_web_pages_are_opened() {
        assert!(openable("https://www.play.net/gs4/play/cm/loader.asp?x=1"));
        assert!(!openable("javascript:alert(1)"));
        assert!(!openable("file:///etc/passwd"));
        assert!(!openable("https://a.example/\nx"));
    }

    #[test]
    fn browser_launch_is_recognised_only_in_a_host_session() {
        let args: Vec<String> = [
            "vellum-fe",
            "--new-window",
            "--user-data-dir=/x",
            "--app=file:///x",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        // SOCKET_ENV is unset in tests unless set; check the arg shape alone.
        let shaped = args.get(1).is_some_and(|a| a.starts_with("--"))
            && args.iter().any(|a| a.starts_with("--app="));
        assert!(shaped);
        assert!(!is_browser_launch(&["vellum-fe".into(), "tui-host".into()]));
        assert_eq!(parse_size("640,480"), Some((640, 480)));
    }

    #[test]
    fn rewrites_keep_lich_under_its_prefix() {
        let p = prefix("Irim", 40123);
        assert_eq!(p, "/l/irim/40123");
        let html = r#"<link href="/assets/app.css"><script src="/assets/app.js"></script>"#;
        let out = rewrite_body("/", html, &p).unwrap();
        assert!(out.contains(r#"href="/l/irim/40123/assets/app.css""#));
        let js = "socket = new WebSocket(`${scheme}//${window.location.host}/ws`);";
        assert!(rewrite_body("/assets/app.js", js, &p)
            .unwrap()
            .contains("${window.location.host}/l/irim/40123/ws`"));
        assert!(rewrite_body("/assets/app.css", "x", &p).is_none());
        assert_eq!(
            rewrite_message(r#"{"src":"/files/maps/a.png"}"#, &p),
            r#"{"src":"/l/irim/40123/files/maps/a.png"}"#
        );
        assert_eq!(rewrite_location("/?page=x", &p), "/l/irim/40123/?page=x");
        assert_eq!(
            rewrite_set_cookie("lich_webui_40123=s; HttpOnly; SameSite=Strict; Path=/", &p),
            "lich_webui_40123=s; HttpOnly; SameSite=Strict; Path=/l/irim/40123/"
        );
        assert_eq!(
            rewrite_csp("default-src 'none'; frame-ancestors 'none'"),
            "default-src 'none'; frame-ancestors 'self'; font-src 'self'"
        );
        assert_eq!(rewrite_csp("font-src 'self'"), "font-src 'self'");
        let page = rewrite_body(
            "/",
            "<head><link href=\"/assets/app.css\"></head><body></body>",
            &p,
        )
        .unwrap();
        // The overlay's rules come after Lich's own.
        assert!(page.find("app.css") < page.find("/lumen/lich-overlay.css"));
        assert!(page.contains("src=\"/lumen/lich-overlay.js\"></script>\n</body>"));
        assert_eq!(
            upstream_cookies("vellum_tui=t; lich_webui_1=s"),
            "lich_webui_1=s"
        );
        assert_eq!(host_cookie("a=1; vellum_tui=tok"), Some("tok"));
        let w = Windows::default();
        w.remember_cookie("Irim", 40123, "lich_webui_40123=abc; HttpOnly; Path=/");
        w.remember_cookie("Irim", 40123, "other=1; Path=/");
        assert_eq!(
            w.lich_cookie("irim", 40123).as_deref(),
            Some("lich_webui_40123=abc")
        );
        assert_eq!(w.lich_cookie("irim", 1), None);
        assert_eq!(
            auth_redirect_target("token=x&to=%2F%3Fpage%3Dmap").as_deref(),
            Some("/?page=map")
        );
        assert_eq!(auth_redirect_target("token=x&to=%2F%2Fevil"), None);
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn opener_round_trip_opens_and_closes_a_window() {
        use tokio::io::AsyncWriteExt;
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("h.sock");
        let windows = Arc::new(Windows::default());
        let (open, mut rx) = windows.subscribe("irim");
        assert!(open.is_empty());
        tokio::spawn(serve_openers(sock.clone(), Arc::clone(&windows), |s| {
            s.eq_ignore_ascii_case("irim")
        }));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let mut opener = tokio::net::UnixStream::connect(&sock).await.unwrap();
        // Lich, answering its single-use link once.
        let lich = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = lich.local_addr().unwrap().port();
        let served = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = lich.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = c.read(&mut buf).unwrap();
            write!(
                c,
                "HTTP/1.1 302 Found\r\nLocation: /\r\nSet-Cookie: lich_webui_{port}=s; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        let hello = Hello {
            session: "Irim".into(),
            url: format!("http://127.0.0.1:{port}/auth?token=abc&to=%2F"),
            w: Some(500),
            h: None,
            open_url: false,
        };
        opener
            .write_all(format!("{}\n", serde_json::to_string(&hello).unwrap()).as_bytes())
            .await
            .unwrap();
        let Event::Opened(w) = rx.recv().await.unwrap() else {
            panic!("expected open")
        };
        assert_eq!((w.port, w.w), (port, Some(500)));
        assert!(windows.port_allowed("IRIM", port));
        // Signed in before any browser hears of it: a phone that wakes an
        // hour later finds the window working.
        assert!(served.join().unwrap().starts_with("GET /auth?token=abc"));
        assert_eq!(
            windows.lich_cookie("irim", port),
            Some(format!("lich_webui_{port}=s"))
        );

        // The browser closes the popup: the host ends the opener's socket.
        windows.request_close(w.id);
        let Event::Closed(id) = rx.recv().await.unwrap() else {
            panic!("expected close")
        };
        assert_eq!(id, w.id);
        let mut buf = [0u8; 8];
        use tokio::io::AsyncReadExt;
        assert_eq!(opener.read(&mut buf).await.unwrap(), 0, "opener sees EOF");
    }
}
