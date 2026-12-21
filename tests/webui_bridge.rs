//! Integration tests for the Lich WebUI bridge client.
//!
//! Stands up a mock WebUI WebSocket server that enforces the same upgrade
//! requirements as lich-5's `lib/webui/server.rb` (auth cookie + loopback
//! Origin allowlist), then drives `vellum_fe::webui::start` against it:
//! hello -> subscribe -> render -> event round-trip, plus reconnect replay.

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;

use vellum_fe::data::webui::WebUiClientMessage;
use vellum_fe::webui::{self, WebUiEvent};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Accepts one WebSocket connection, validating the upgrade like Lich does:
/// auth cookie plus an Origin matching the dialed host:port (the server's
/// allowed-hosts check).
async fn accept_validated_from(
    listener: &tokio::net::TcpListener,
    host: &str,
    port: u16,
) -> tokio_tungstenite::WebSocketStream<tokio::net::TcpStream> {
    let (stream, _) = listener.accept().await.expect("accept");
    let expected_origin = format!("http://{}:{}", host, port);
    tokio_tungstenite::accept_hdr_async(stream, move |req: &Request, resp: Response| {
        let headers = req.headers();
        let cookie = headers
            .get("cookie")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(
            cookie.contains(&format!("lich_webui={}", TOKEN)),
            "upgrade must carry the auth cookie, got: {}",
            cookie
        );
        let origin = headers
            .get("origin")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert_eq!(
            origin, expected_origin,
            "upgrade Origin must match the dialed host:port"
        );
        Ok(resp)
    })
    .await
    .expect("websocket upgrade")
}

async fn accept_validated(
    listener: &tokio::net::TcpListener,
    port: u16,
) -> tokio_tungstenite::WebSocketStream<tokio::net::TcpStream> {
    accept_validated_from(listener, "127.0.0.1", port).await
}

fn hello_json() -> String {
    r#"{"type":"hello","schema_version":1,
        "session":{"name":"Testchar","game":"GSIV"},
        "pages":[{"id":"demo/demo","title":"Demo","script":"demo",
                  "kind":"panel","bare":true,"size":[320,90]}],
        "siblings":[]}"#
        .to_string()
}

fn render_json(seq: u64) -> String {
    format!(
        r#"{{"type":"render","page":"demo/demo","seq":{},
            "tree":{{"t":"page","title":"Demo","children":[
              {{"t":"text","cid":"text:0","text":"hello"}},
              {{"t":"button","cid":"button:1","label":"Go"}}]}}}}"#,
        seq
    )
}

async fn recv_event(rx: &mut mpsc::UnboundedReceiver<WebUiEvent>) -> WebUiEvent {
    tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for bridge event")
        .expect("bridge event channel closed")
}

#[tokio::test]
async fn bridge_full_round_trip() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let handle = webui::start(
        &tokio::runtime::Handle::current(),
        "127.0.0.1".into(),
        port,
        TOKEN.into(),
        event_tx,
    );

    let mut socket = accept_validated(&listener, port).await;
    socket.send(Message::text(hello_json())).await.unwrap();

    // Client surfaces the hello with session + page descriptors.
    let WebUiEvent::Hello { pages } = recv_event(&mut event_rx).await else {
        panic!("expected Hello first");
    };
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].id, "demo/demo");
    assert_eq!(pages[0].size, Some([320.0, 90.0]));

    // Subscribe goes out as JSON.
    handle.subscribe("demo/demo");
    let raw = socket.next().await.unwrap().unwrap();
    assert_eq!(
        raw.to_text().unwrap(),
        r#"{"type":"subscribe","page":"demo/demo"}"#
    );

    // Render push comes back parsed.
    socket.send(Message::text(render_json(1))).await.unwrap();
    let WebUiEvent::Render { page, seq, tree } = recv_event(&mut event_rx).await else {
        panic!("expected Render");
    };
    assert_eq!(page, "demo/demo");
    assert_eq!(seq, 1);
    assert_eq!(tree.children().len(), 2);
    assert_eq!(tree.children()[1].label.as_deref(), Some("Go"));

    // Interaction events flow out.
    handle.send(WebUiClientMessage::Event {
        page: "demo/demo".into(),
        cid: "button:1".into(),
        value: serde_json::Value::Null,
    });
    let raw = socket.next().await.unwrap().unwrap();
    assert_eq!(
        raw.to_text().unwrap(),
        r#"{"type":"event","page":"demo/demo","cid":"button:1","value":null}"#
    );

    // Page close notice.
    socket
        .send(Message::text(r#"{"type":"close","page":"demo/demo"}"#))
        .await
        .unwrap();
    let WebUiEvent::PageClosed { page } = recv_event(&mut event_rx).await else {
        panic!("expected PageClosed");
    };
    assert_eq!(page, "demo/demo");
}

#[tokio::test]
async fn bridge_dials_the_handshake_host_not_loopback() {
    // A containerized Lich advertises a LAN address in the handshake url;
    // the bridge must dial that host and present it in the Origin. Dialing
    // "localhost" (resolves to the same listener, but a different Origin
    // string than 127.0.0.1) proves nothing is hardcoded to loopback.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let _handle = webui::start(
        &tokio::runtime::Handle::current(),
        "localhost".into(),
        port,
        TOKEN.into(),
        event_tx,
    );

    let mut socket = accept_validated_from(&listener, "localhost", port).await;
    socket.send(Message::text(hello_json())).await.unwrap();
    assert!(matches!(
        recv_event(&mut event_rx).await,
        WebUiEvent::Hello { .. }
    ));
}

#[tokio::test]
async fn bridge_reconnects_and_replays_subscriptions() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let handle = webui::start(
        &tokio::runtime::Handle::current(),
        "127.0.0.1".into(),
        port,
        TOKEN.into(),
        event_tx,
    );

    // First connection: hello, subscribe, then drop the socket.
    {
        let mut socket = accept_validated(&listener, port).await;
        socket.send(Message::text(hello_json())).await.unwrap();
        assert!(matches!(
            recv_event(&mut event_rx).await,
            WebUiEvent::Hello { .. }
        ));
        handle.subscribe("demo/demo");
        let raw = socket.next().await.unwrap().unwrap();
        assert!(raw.to_text().unwrap().contains("subscribe"));
        // server goes away (Lich script reload etc.)
        socket.close(None).await.unwrap();
    }

    assert!(matches!(
        recv_event(&mut event_rx).await,
        WebUiEvent::Disconnected { .. }
    ));

    // Second connection: the bridge reconnects on its own and replays the
    // subscription before anything else.
    let mut socket = accept_validated(&listener, port).await;
    let raw = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
        .await
        .expect("timed out waiting for replayed subscribe")
        .unwrap()
        .unwrap();
    assert_eq!(
        raw.to_text().unwrap(),
        r#"{"type":"subscribe","page":"demo/demo"}"#
    );
    socket.send(Message::text(hello_json())).await.unwrap();
    assert!(matches!(
        recv_event(&mut event_rx).await,
        WebUiEvent::Hello { .. }
    ));
    // Fresh render resumes the page.
    socket.send(Message::text(render_json(7))).await.unwrap();
    let WebUiEvent::Render { seq, .. } = recv_event(&mut event_rx).await else {
        panic!("expected Render after reconnect");
    };
    assert_eq!(seq, 7);
}
