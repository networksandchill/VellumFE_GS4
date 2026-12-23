//! Injury-doll pictures for Lumen: every one in the image pool, so the page
//! can choose (`/doll/*` only knows the terminal's single configured doll).

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::config::pool;
use crate::config::skins::InjuryDollSkin;
use crate::frontend::web::doll::{payload_from_doll, DollSkinPayload};

use super::{token_matches, WebState};

#[derive(Serialize)]
struct Doll {
    file: String,
    /// Changes with the picture, so a browser can keep each one for good.
    version: String,
    #[serde(flatten)]
    facts: DollSkinPayload,
}

pub(super) fn router() -> Router<Arc<WebState>> {
    Router::new()
        .route("/dolls.json", get(list))
        .route("/dolls/{file}", get(picture))
}

fn allowed(params: &HashMap<String, String>, state: &WebState) -> bool {
    params
        .get("token")
        .is_some_and(|token| token_matches(token, &state.auth_token))
}

fn version(picture: &std::path::Path) -> String {
    let Ok(facts) = std::fs::metadata(picture) else {
        return String::new();
    };
    let changed = facts
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_secs());
    format!("{changed:x}-{:x}", facts.len())
}

/// CORS-open like `/doll.json`: the characters page asks sessions on other
/// ports, and the token gates it either way.
async fn list(
    Query(params): Query<HashMap<String, String>>,
    State(state): State<Arc<WebState>>,
) -> Response {
    let open = [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")];
    if !allowed(&params, &state) {
        return (StatusCode::FORBIDDEN, open).into_response();
    }
    let dolls: Vec<Doll> = pool::list_category("dolls")
        .into_iter()
        .filter(|image| image.set.is_none())
        .map(|image| {
            let sidecar: pool::DollSidecar =
                pool::read_sidecar(&image.abs_path).unwrap_or_default();
            let skin = InjuryDollSkin {
                base: Some(image.pool_path),
                anchors: sidecar.anchors,
                dots: sidecar.dots,
                variants: Default::default(),
                parts: Default::default(),
            };
            Doll {
                version: version(&image.abs_path),
                file: image.file_name,
                facts: payload_from_doll(&skin, None),
            }
        })
        .collect();
    (open, Json(dolls)).into_response()
}

/// Only names the pool lists are served, so a request never picks a path.
async fn picture(
    Path(file): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    State(state): State<Arc<WebState>>,
) -> Response {
    if !allowed(&params, &state) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(image) = pool::list_category("dolls")
        .into_iter()
        .find(|image| image.set.is_none() && image.file_name == file)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = match image.abs_path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("png") => "image/png",
        Some(ext) if ext.eq_ignore_ascii_case("webp") => "image/webp",
        Some(ext) if ext.eq_ignore_ascii_case("bmp") => "image/bmp",
        _ => "image/jpeg",
    };
    // The list gives each picture an address of its own that changes with it.
    let keep = if params.get("v").is_some_and(|v| !v.is_empty()) {
        "private, max-age=31536000, immutable"
    } else {
        "private, max-age=86400"
    };
    match tokio::fs::read(&image.abs_path).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, keep),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
