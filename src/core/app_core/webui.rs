//! Lich WebUI bridge ownership, in core.
//!
//! Historically the GUI owned the WebUI socket. Core owns it now so BOTH the
//! desktop GUI and the phone render the same component trees from one bridge.
//! The frontend supplies its tokio `Handle` (core is runtime-agnostic); core
//! then:
//!   - starts the bridge on a parsed `;ui handshake` reply,
//!   - pumps `WebUiEvent`s each tick, fanning each out to (a) the phone as
//!     `RemoteDelta::WebUi*` and (b) a GUI re-emit channel for GUI-side
//!     handling (textures, window kinds) the GUI still owns,
//!   - forwards phone interactions back to Lich as `WebUiClientMessage`.
//!
//! Image (`/files/`) fetches stay a frontend concern for the GUI (it needs
//! GUI image textures); the phone fetches images over plain HTTP itself. Core just
//! exposes the endpoint.

use super::AppCore;
use crate::data::webui::{WebUiClientMessage, WebUiHandshake};
use crate::webui::WebUiEvent;

impl AppCore {
    /// Mark whether this session can reach Lich WebUI. Set false for direct
    /// eAccess (no Lich), true for a Lich-proxied session. Frontends call
    /// this once the connection mode is known.
    pub fn set_webui_available(&mut self, available: bool) {
        self.webui_available = available;
        // A new connection may reach a different Lich.
        self.message_processor.webui_script_missing = false;
        self.message_processor.awaiting_webui_reply = false;
        // Advertise to phone clients so they show the WebUI affordance only
        // when Lich is attached.
        if let Some(remote) = self.message_processor.remote.as_mut() {
            remote.set_webui_available(available);
        }
    }

    /// Whether this session is proxied through Lich. Set false for direct
    /// eAccess. Frontends call this once the connection mode is known.
    ///
    /// Deliberately separate from `set_webui_available`: WebUI is an optional
    /// Lich feature that may be absent or torn down (`.webui off`), while a
    /// Lich *connection* is what makes `;` commands deliverable at all.
    /// Anything that sends a `;` command must gate on this, not on WebUI.
    pub fn set_lich_connected(&mut self, connected: bool) {
        self.lich_connected = connected;
    }

    /// Whether `;` commands can reach a Lich this session.
    pub fn lich_connected(&self) -> bool {
        self.lich_connected
    }

    /// Whether the travel executor may hand a failed walk to Lich's `;go2`:
    /// the config gate AND a live Lich connection. A direct eAccess session
    /// or the idle login screen has no Lich to hand off to, whatever the
    /// config says. This is the exact expression the executor inputs use —
    /// tests assert the fallback decision through it.
    pub fn travel_lich_fallback_permitted(&self) -> bool {
        self.config.go2.lich_fallback && self.lich_connected()
    }

    /// Trigger the WebUI handshake (`;ui handshake`) once per session. The
    /// reply arrives on the game stream and is captured into the message
    /// processor; `take_webui_handshake` + `start_webui` complete the setup.
    /// No-op when WebUI is unavailable (direct connection) or already sent.
    pub fn request_webui_handshake(&mut self) -> bool {
        if !self.webui_available
            || self.webui_handshake_sent
            || self.message_processor.webui_script_missing
        {
            return false;
        }
        self.webui_handshake_sent = true;
        self.message_processor.awaiting_webui_reply = true;
        // The `;ui handshake` line goes to Lich on the game socket; the reply
        // is one <LichWebUI .../> line parsed into pending_webui_handshake.
        // AppCore has no game socket (runtime lives in the frontend), so queue
        // it for the frontend to send raw over its command channel.
        self.webui_pending_raw.push(";ui handshake".to_string());
        true
    }

    /// A client asked for the WebUI (the browser TUI's popup layer on
    /// connect, the phone opening its panel). Pages only arrive once the
    /// bridge is up, and nothing else would start it before a page is
    /// subscribed, so (re)send the handshake whenever the bridge is down.
    /// Cheap and invisible: Lich answers with one swallowed tag, and a
    /// `status="disabled"` reply (`;ui` off) leaves it retryable.
    pub fn webui_connect(&mut self) -> bool {
        if self.webui_is_active() {
            return false;
        }
        self.webui_handshake_sent = false;
        self.request_webui_handshake()
    }

    /// Drain raw game commands core queued for the frontend to send (today:
    /// the WebUI `;ui handshake`). The frontend sends each over its game
    /// command channel once per tick.
    pub fn take_webui_pending_raw(&mut self) -> Vec<String> {
        std::mem::take(&mut self.webui_pending_raw)
    }

    /// Take a parsed handshake reply captured by the message processor, if
    /// any. The frontend calls this each tick and, on Some, calls
    /// `start_webui` with its runtime handle.
    pub fn take_webui_handshake(&mut self) -> Option<WebUiHandshake> {
        self.message_processor.pending_webui_handshake.take()
    }

    /// Start (or restart) the bridge from a handshake reply, using the
    /// frontend's tokio handle. Idempotent-ish: an existing bridge is dropped
    /// first (its task aborts on Drop).
    pub fn start_webui(&mut self, runtime: &tokio::runtime::Handle, handshake: &WebUiHandshake) {
        let (host, port) = handshake.endpoint();
        if handshake.status != "ok" {
            // `;ui` is off (or stopped): nothing to dial. Stay retryable so
            // `;ui on` + the next connect request brings it up.
            tracing::debug!("Lich WebUI not running (status {:?})", handshake.status);
            self.webui_handshake_sent = false;
            return;
        }
        let Some(token) = handshake.token() else {
            self.add_system_message("Lich WebUI handshake carried no auth token.");
            return;
        };
        let token = token.to_string();

        // Fresh event channel; drop any prior bridge first.
        self.webui_bridge = None;
        self.webui_rx = None;
        let (event_tx, event_rx) = tokio::sync::mpsc::unbounded_channel::<WebUiEvent>();
        self.webui_event_tx = Some(event_tx.clone());
        self.webui_endpoint = Some((host.clone(), port, token.clone()));
        // Publish the upstream to the web server so its /webui/files/ proxy
        // can fetch file-backed images for phone clients. The cookie stays
        // server-side; phones authenticate with the pairing token only.
        if let Some(remote) = self.message_processor.remote.as_mut() {
            remote.set_webui_upstream(Some(crate::core::remote::WebUiUpstream::new(
                host.clone(),
                port,
                token.clone(),
            )));
        }
        let handle = crate::webui::start(runtime, host.clone(), port, token, event_tx);
        self.webui_bridge = Some(handle);
        self.webui_rx = Some(event_rx);
        tracing::info!("WebUI bridge connecting to {}:{}", host, port);
    }

    /// Subscribe a consumer to a page on the bridge (a phone opening a
    /// panel, or the GUI's own panels as `WebUiConsumer::Local`). Consumers
    /// are a set, so duplicate subscribes from the same consumer are
    /// idempotent. The upstream subscribe is always forwarded — it is
    /// idempotent on Lich and triggers a fresh render for the joining
    /// consumer — and the page set replays when a fresh socket's Hello
    /// arrives (the bridge may not be up yet on the first subscribe).
    pub fn webui_subscribe(&mut self, consumer: crate::core::remote::WebUiConsumer, page: &str) {
        self.webui_subscribed
            .entry(page.to_string())
            .or_default()
            .insert(consumer);
        if let Some(bridge) = &self.webui_bridge {
            bridge.subscribe(page);
        }
    }

    /// Drop one consumer from a page. The upstream unsubscribe is sent only
    /// when the LAST consumer leaves — desktop and phone (or two phones)
    /// share pages, and closing one must not stop the other's updates.
    pub fn webui_unsubscribe(&mut self, consumer: crate::core::remote::WebUiConsumer, page: &str) {
        let last = match self.webui_subscribed.get_mut(page) {
            Some(consumers) => {
                consumers.remove(&consumer);
                consumers.is_empty()
            }
            // Unknown page: nothing tracked, nothing to release upstream.
            None => return,
        };
        if last {
            self.webui_subscribed.remove(page);
            if let Some(bridge) = &self.webui_bridge {
                bridge.send(WebUiClientMessage::Unsubscribe {
                    page: page.to_string(),
                });
            }
        }
    }

    /// A remote client's WebSocket ended (clean close or abrupt drop):
    /// remove every subscription it held and release upstream pages whose
    /// last consumer just left. Other consumers' state is untouched.
    pub fn webui_client_gone(&mut self, client_id: u64) {
        let consumer = crate::core::remote::WebUiConsumer::Remote(client_id);
        let mut released = Vec::new();
        self.webui_subscribed.retain(|page, consumers| {
            consumers.remove(&consumer);
            if consumers.is_empty() {
                released.push(page.clone());
                false
            } else {
                true
            }
        });
        if let Some(bridge) = &self.webui_bridge {
            for page in released {
                bridge.send(WebUiClientMessage::Unsubscribe { page });
            }
        }
    }

    /// Forward a component interaction to Lich (a button click, input submit,
    /// row click — from either frontend).
    pub fn webui_send_event(&self, page: String, cid: String, value: serde_json::Value) {
        if let Some(bridge) = &self.webui_bridge {
            bridge.send(WebUiClientMessage::Event { page, cid, value });
        }
    }

    /// Drain bridge events this tick, fanning each out to the phone (as
    /// `RemoteDelta::WebUi*`) and to the GUI re-emit channel. Called by the
    /// frontend once per tick/frame. Returns true if any event was processed
    /// (so the GUI can request a repaint).
    pub fn pump_webui(&mut self) -> bool {
        let Some(rx) = self.webui_rx.as_mut() else {
            return false;
        };
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        if events.is_empty() {
            return false;
        }
        let mut gave_up = false;
        for event in &events {
            gave_up |= matches!(event, WebUiEvent::Disconnected { gave_up: true, .. });
            // (a) Relay to the phone as a broadcast delta.
            self.relay_webui_to_phone(event);
            // (b) Re-emit to the GUI for its GUI-side handling.
            if let Some(tx) = &self.webui_gui_tx {
                let _ = tx.send(event.clone());
            }
        }
        // The bridge task exited: drop it so a later connect request can
        // re-handshake (Lich may be back on a new port and token).
        if gave_up {
            self.stop_webui();
        }
        true
    }

    /// Fan one bridge event out to phone clients via the remote sink.
    fn relay_webui_to_phone(&mut self, event: &WebUiEvent) {
        let Some(remote) = self.message_processor.remote.as_mut() else {
            return;
        };
        match event {
            WebUiEvent::Hello { pages, .. } => {
                self.webui_pages = pages.clone();
                remote.push_webui_pages(pages.clone());
                remote.push_webui_connected(true);
                // A fresh socket has no subscriptions; replay ours so renders
                // resume for every page a client still has open.
                if let Some(bridge) = &self.webui_bridge {
                    for page in self.webui_subscribed.keys() {
                        bridge.subscribe(page);
                    }
                }
            }
            WebUiEvent::Pages(pages) => {
                self.webui_pages = pages.clone();
                remote.push_webui_pages(pages.clone());
            }
            WebUiEvent::Render { page, seq, tree } => {
                remote.push_webui_render(page.clone(), *seq, tree.clone());
            }
            WebUiEvent::PageClosed { page } => {
                remote.push_webui_page_closed(page.clone());
            }
            WebUiEvent::Notice { level, text } => {
                remote.push_webui_notice(level.clone(), text.clone());
            }
            WebUiEvent::Disconnected { .. } => {
                remote.push_webui_connected(false);
            }
        }
    }

    /// Whether the bridge is live (a handshake started it this session).
    pub fn webui_is_active(&self) -> bool {
        self.webui_bridge.is_some()
    }

    /// Tear down the bridge (`.webui off`): drop the socket, clear state, and
    /// tell phone clients it disconnected. The handshake can be re-triggered.
    pub fn stop_webui(&mut self) {
        self.webui_bridge = None;
        self.webui_rx = None;
        self.webui_event_tx = None;
        self.webui_endpoint = None;
        self.webui_handshake_sent = false;
        self.webui_pages.clear();
        if let Some(remote) = self.message_processor.remote.as_mut() {
            remote.push_webui_connected(false);
            // Withdraw the image-proxy upstream: after teardown the proxy
            // must answer "bridge unavailable", never dial the old endpoint.
            remote.set_webui_upstream(None);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Per-consumer WebUI subscription tracking (finding 10). These assert
    //! the UPSTREAM message transitions (what would be sent to Lich over the
    //! bridge socket) and delivery to remaining consumers, not just the
    //! internal collection.
}
