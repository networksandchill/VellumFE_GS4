//! The phone home screen: `/phone`.
//!
//! The phone client's "characters at a glance" wall, served by the host as
//! the landing page of an installable app of its own (`phone.webmanifest`,
//! start URL `/phone`). Its `/sessions` list is the session registry plus
//! the host's configured characters that aren't logged in, which the wall
//! shows as cards that start them.

use std::sync::OnceLock;

use serde::Serialize;

use super::config::HostConfig;
use crate::core::session_registry::{self, SessionEntry};

/// The wall page, with the app-install tags the phone client's own copy
/// (served at `/characters` by each character) doesn't carry.
pub fn page() -> &'static str {
    static PAGE: OnceLock<String> = OnceLock::new();
    PAGE.get_or_init(|| {
        include_str!("../frontend/web/assets/characters.html").replacen(
            "</head>",
            concat!(
                "  <link rel=\"manifest\" href=\"phone.webmanifest\">\n",
                "  <link rel=\"apple-touch-icon\" href=\"icon.svg\">\n",
                "  <meta name=\"apple-mobile-web-app-capable\" content=\"yes\">\n",
                "  <meta name=\"apple-mobile-web-app-title\" content=\"Vellum\">\n",
                "</head>",
            ),
            1,
        )
    })
}

pub const MANIFEST: &str = r##"{
  "name": "VellumFE characters",
  "short_name": "Vellum",
  "description": "Your GemStone IV characters at a glance; tap one to play.",
  "start_url": "phone",
  "scope": "./",
  "display": "standalone",
  "orientation": "portrait",
  "background_color": "#111318",
  "theme_color": "#111318",
  "icons": [
    { "src": "icon.svg", "sizes": "any", "type": "image/svg+xml", "purpose": "any" }
  ]
}
"##;

/// One `/sessions` row: a registry entry as the phone client's own server
/// lists it, or a configured character that isn't running.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Row {
    Live {
        #[serde(flatten)]
        entry: SessionEntry,
        /// The host session it runs in, when configured.
        #[serde(skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    Offline {
        character: String,
        session: String,
        offline: bool,
    },
}

pub fn sessions(cfg: &HostConfig) -> Vec<Row> {
    rows(cfg, session_registry::list_and_gc())
}

fn rows(cfg: &HostConfig, entries: Vec<SessionEntry>) -> Vec<Row> {
    let session_of = |character: &str| {
        cfg.sessions
            .iter()
            .find(|s| {
                s.character
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(character))
            })
            .map(|s| s.name.clone())
    };
    let offline: Vec<Row> = cfg
        .sessions
        .iter()
        .filter_map(|s| {
            let character = s.character.as_deref()?;
            let live = entries
                .iter()
                .any(|e| e.character.eq_ignore_ascii_case(character));
            (!live).then(|| Row::Offline {
                character: character.to_string(),
                session: s.name.clone(),
                offline: true,
            })
        })
        .collect();
    entries
        .into_iter()
        .map(|entry| Row::Live {
            session: session_of(&entry.character),
            entry,
        })
        .chain(offline)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(toml: &str) -> HostConfig {
        toml::from_str(toml).unwrap()
    }

    fn entry(character: &str, port: u16) -> SessionEntry {
        serde_json::from_value(serde_json::json!({
            "character": character, "port": port, "pid": 1,
            "started_at": "2026-12-21T00:00:00Z",
        }))
        .unwrap()
    }

    #[test]
    fn configured_characters_not_running_are_listed_offline() {
        let cfg = cfg(r#"
            [[session]]
            name = "Irim"
            command = ["play", "irim"]
            character = "Irim"
            [[session]]
            name = "Asoma"
            command = ["play", "asoma"]
            character = "Asoma"
            [[session]]
            name = "shell"
            command = ["/bin/bash"]
        "#);
        let rows = serde_json::to_value(rows(&cfg, vec![entry("asoma", 8041)])).unwrap();
        assert_eq!(rows[0]["character"], "asoma");
        assert_eq!(rows[0]["port"], 8041);
        assert_eq!(rows[0]["session"], "Asoma");
        assert_eq!(
            rows[1],
            serde_json::json!({"character": "Irim", "session": "Irim", "offline": true})
        );
        assert_eq!(rows.as_array().unwrap().len(), 2);
    }

    #[test]
    fn the_page_is_installable() {
        assert!(page().contains(r#"<link rel="manifest" href="phone.webmanifest">"#));
        let m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
        assert_eq!(m["start_url"], "phone");
    }
}
