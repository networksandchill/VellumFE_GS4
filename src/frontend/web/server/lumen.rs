//! Lumen: the HTML-first desktop and phone presentation.
//!
//! Like Despana, this module owns only routes and embedded browser assets;
//! session state, authentication and the wire protocol stay in the shared
//! web server. The page lives under `/lumen/` and refers to everything
//! relatively, so it also works behind a path prefix.
//!
//! For UI work, set `VELLUM_LUMEN_DEV` to an assets directory
//! (`src/frontend/web/assets/lumen`) and the same files are read from disk on
//! every request: edit, reload the browser, keep the game session. Only the
//! names in [`ASSETS`] are ever served, so a request never picks a path.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::Path;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;

use super::WebState;

const DEV_ENV: &str = "VELLUM_LUMEN_DEV";

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const SVG: &str = "image/svg+xml";
const PNG: &str = "image/png";
const WOFF2: &str = "font/woff2";

struct Asset {
    name: &'static str,
    mime: &'static str,
    bytes: &'static [u8],
}

macro_rules! assets {
    ($($name:literal => $mime:expr),+ $(,)?) => {
        &[$(Asset {
            name: $name,
            mime: $mime,
            bytes: include_bytes!(concat!("../assets/lumen/", $name)),
        }),+]
    };
}

static ASSETS: &[Asset] = assets! {
    "index.html" => HTML,
    "app.css" => CSS,
    "app.js" => JS,
    "backup.js" => JS,
    "characters.html" => HTML,
    "characters.css" => CSS,
    "characters.js" => JS,
    "complete.js" => JS,
    "config.js" => JS,
    "device.js" => JS,
    "dialogs.js" => JS,
    "dolls.js" => JS,
    "dom.js" => JS,
    "figure.js" => JS,
    "game-session.js" => JS,
    "glyphs.js" => JS,
    "icons.js" => JS,
    "keys-page.js" => JS,
    "keys.js" => JS,
    "layout-model.js" => JS,
    "lich-frame.js" => JS,
    "lich-overlay.css" => CSS,
    "lich-overlay.js" => JS,
    "lich-rules.js" => JS,
    "map-view.js" => JS,
    "menus.js" => JS,
    "panels.js" => JS,
    "prefs.js" => JS,
    "quick.js" => JS,
    "story.js" => JS,
    "streams.js" => JS,
    "swipe.js" => JS,
    "wall-model.js" => JS,
    "window.html" => HTML,
    "window.js" => JS,
    "workspace.js" => JS,
    "backdrop.svg" => SVG,
    "gem.png" => PNG,
    "icon-180.png" => PNG,
    "icon-192.png" => PNG,
    "icon-512.png" => PNG,
    "icon-maskable-512.png" => PNG,
    "manifest.webmanifest" => "application/manifest+json",
    "wounds/nerve.png" => PNG,
    "wounds/scar.png" => PNG,
    "wounds/wound-1.png" => PNG,
    "wounds/wound-2.png" => PNG,
    "wounds/wound-3.png" => PNG,
    "fonts/0xproto-400.woff2" => WOFF2,
    "fonts/0xproto-700.woff2" => WOFF2,
    "fonts/0xproto-icons.woff2" => WOFF2,
    "fonts/alegreya-sans-400.woff2" => WOFF2,
    "fonts/alegreya-sans-400i.woff2" => WOFF2,
    "fonts/alegreya-sans-500.woff2" => WOFF2,
    "fonts/alegreya-sans-700.woff2" => WOFF2,
    "fonts/alegreya-sans-sc-700.woff2" => WOFF2,
    "fonts/alegreya-var.woff2" => WOFF2,
};

pub(super) fn router() -> Router<Arc<WebState>> {
    Router::new()
        // Relative, so a path-prefixing proxy keeps its prefix. The browser
        // carries the #token fragment across the redirect.
        .route("/lumen", get(|| async { Redirect::temporary("lumen/") }))
        .route("/lumen/", get(|| async { serve("index.html").await }))
        .route(
            "/lumen/characters",
            get(|| async { serve("characters.html").await }),
        )
        .route(
            "/lumen/{*name}",
            get(|Path(name): Path<String>| async move { serve(&name).await }),
        )
}

fn dev_dir() -> Option<PathBuf> {
    std::env::var_os(DEV_ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// The source of one of the page's text files, for tests that follow it.
#[cfg(test)]
pub(crate) fn asset_text(name: &str) -> Option<&'static str> {
    let asset = ASSETS
        .iter()
        .find(|asset| asset.name == name && !matches!(asset.mime, WOFF2 | SVG | PNG))?;
    std::str::from_utf8(asset.bytes).ok()
}

/// One of the page's files. Also used by `tui-host`, which serves the
/// characters page itself so it can offer the ones that aren't logged in.
pub(crate) async fn serve(name: &str) -> Response {
    let Some(asset) = ASSETS.iter().find(|asset| asset.name == name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let body = match dev_dir() {
        Some(dir) => match tokio::fs::read(dir.join(asset.name)).await {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!("lumen dev asset {} unreadable: {error}", asset.name);
                return StatusCode::NOT_FOUND.into_response();
            }
        },
        None => asset.bytes.to_vec(),
    };
    // Scripts change with the binary, so they revalidate; fonts never do.
    let cache = if asset.mime == WOFF2 {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, asset.mime),
            (header::CACHE_CONTROL, cache),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module the browser imports must be in the table, or the page
    /// dies with a 404 that no Rust test would otherwise notice.
    #[test]
    fn every_local_import_is_served() {
        for asset in ASSETS.iter().filter(|a| a.mime == JS || a.mime == HTML) {
            let text = std::str::from_utf8(asset.bytes).expect("text asset");
            for marker in ["from \"./", "import(\"./", "src=\"./", "href=\"./"] {
                for (at, _) in text.match_indices(marker) {
                    let rest = &text[at + marker.len()..];
                    let target = &rest[..rest.find('"').expect("closing quote")];
                    assert!(
                        ASSETS.iter().any(|a| a.name == target),
                        "{} refers to ./{target}, which is not in ASSETS",
                        asset.name
                    );
                }
            }
        }
    }

    #[test]
    fn every_app_icon_is_served() {
        let manifest: serde_json::Value =
            serde_json::from_str(asset_text("manifest.webmanifest").unwrap()).unwrap();
        for icon in manifest["icons"].as_array().unwrap() {
            let name = icon["src"].as_str().unwrap().trim_start_matches("./");
            assert!(ASSETS.iter().any(|a| a.name == name && a.mime == PNG), "{name}");
        }
    }

    #[test]
    fn every_picture_in_the_stylesheet_is_served() {
        let css = asset_text("app.css").unwrap();
        for part in css.split("url(\"").skip(1) {
            let name = part.split('"').next().unwrap();
            if !name.starts_with("data:") {
                assert!(ASSETS.iter().any(|a| a.name == name), "{name}");
            }
        }
    }

    #[tokio::test]
    async fn only_listed_names_are_served() {
        assert_eq!(serve("app.js").await.status(), StatusCode::OK);
        for name in ["../app.js", "layout-model.test.mjs", "", "/etc/passwd"] {
            assert_eq!(serve(name).await.status(), StatusCode::NOT_FOUND);
        }
    }
}
