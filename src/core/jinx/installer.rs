//! The download primitive: fetch one asset over HTTPS, verify its digest, and
//! land it on disk atomically.
//!
//! This is the generalization of the mapdb downloader (`mapdb_update.rs`): the
//! same hardened shape — a shared `ureq` agent on the native-tls stack, a
//! capped streaming read so a hostile repository can't fill the drive, and a
//! `.part` file swapped into place only after the bytes verify. The mapdb
//! specialization (JSON-array sanity, GitHub releases API) stays in its own
//! module; what lives here is the digest-verified single-file fetch every
//! asset kind shares.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config::Config;

use super::metadata::{InstalledAsset, InstalledDb};
use super::protocol::{digest_b64, Asset};
use super::repo::RepoSource;

/// Hard cap on any single asset download. Skins/layouts are small; game-data
/// XML is a few MB. 64 MB is far above anything legitimate and bounds a
/// hostile or misconfigured repository.
const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;

/// A shared HTTPS agent on the same native-tls stack as eAccess login and the
/// mapdb downloader — no second TLS stack, no rustls.
pub fn agent() -> Result<ureq::Agent, String> {
    let connector = native_tls::TlsConnector::new().map_err(|e| format!("TLS init failed: {e}"))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(std::sync::Arc::new(connector))
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .user_agent(concat!("vellum-fe/", env!("CARGO_PKG_VERSION")))
        .build())
}

/// Fetch `url` into memory, capped at [`MAX_ASSET_BYTES`]. Small enough to
/// hold the whole asset — we need every byte to verify the digest before
/// anything touches the destination anyway.
pub fn fetch_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let resp = agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(404, _) => format!("{url} not found (404)"),
        ureq::Error::Status(code, _) => format!("repository returned {code} for {url}"),
        e => format!("download failed: {e}"),
    })?;
    let mut body = Vec::new();
    resp.into_reader()
        .take(MAX_ASSET_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|e| format!("read failed: {e}"))?;
    if body.len() as u64 > MAX_ASSET_BYTES {
        return Err(format!(
            "asset exceeds {} MB cap",
            MAX_ASSET_BYTES / (1024 * 1024)
        ));
    }
    Ok(body)
}

/// Download `asset` from `repo_url`, verify its digest matches the manifest,
/// and return the verified bytes. Never touches disk — the caller decides
/// where and how the bytes land (a plain write, or an unpack for a bundle).
pub fn download_verified(
    agent: &ureq::Agent,
    repo_url: &str,
    asset: &Asset,
) -> Result<Vec<u8>, String> {
    let url = join_url(repo_url, &asset.file);
    let bytes = fetch_bytes(agent, &url)?;
    let got = digest_b64(&bytes);
    if got != asset.md5 {
        return Err(format!(
            "digest mismatch for {}: manifest says {}, downloaded {}",
            asset.basename(),
            asset.md5,
            got
        ));
    }
    Ok(bytes)
}

/// What an install did, for user-facing reporting.
#[derive(Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    /// Freshly installed or updated to `path`.
    Installed { path: PathBuf },
    /// Already present with the same digest; nothing changed.
    AlreadyCurrent,
}

/// Install one resolved asset: download, verify, and land it by kind. Records
/// the install in `db` (the caller persists `db` afterward). `overwrite`
/// governs replacing an existing, differing local copy.
///
/// J1 implements the **plain-file** kinds fully (`data`, `iconmap`, `image`);
/// composed `skin`/`layout` bundle extraction lands next and returns a clear
/// error until then. `script`/`engine` are refused outright — not VellumFE's
/// domain.
pub fn install_asset(
    agent: &ureq::Agent,
    repo: &RepoSource,
    asset: &Asset,
    db: &mut InstalledDb,
    overwrite: bool,
) -> Result<InstallOutcome, String> {
    let name = tracking_key(asset);
    let kind = asset.kind();

    // Refuse code assets up front — no execution path exists or should.
    if matches!(kind, "script" | "engine") {
        return Err(format!(
            "'{name}' is a {kind}; VellumFE installs data and interface assets only \
             (scripts stay in Lich)"
        ));
    }
    // Refuse anything VellumFE has no home for: map tiles (the map subsystem's
    // job) and Lich-only data files (sloot.ui, lockpicks.yaml, …). The same
    // gate list/search use, so what installs is exactly what's listed.
    if !asset.is_installable() {
        if kind == "data" {
            return Err(format!(
                "'{name}' is a data file VellumFE doesn't use; \
                 game data is gameobj-data.xml / effect-list.xml"
            ));
        }
        return Err(format!(
            "'{name}' ({kind}) isn't a VellumFE-installable asset \
             (maps are managed with .mapdb)"
        ));
    }

    let dest = plain_file_dest(asset)?;

    if let Some(dest) = &dest {
        // Idempotence: an on-disk file whose digest already matches is a no-op,
        // regardless of overwrite.
        if dest.is_file() {
            if let Ok(existing) = std::fs::read(dest) {
                if digest_b64(&existing) == asset.md5 {
                    record(db, &name, repo, asset);
                    return Ok(InstallOutcome::AlreadyCurrent);
                }
            }
            if !overwrite {
                return Err(format!(
                    "{} already exists and differs; re-run with --force to overwrite",
                    dest.display()
                ));
            }
        }
    }

    let bytes = download_verified(agent, &repo.url, asset)?;

    match dest {
        Some(dest) => {
            write_atomic(&dest, &bytes)?;
            // Render metadata (frame slice/scale, sheet cell) lands in the
            // image's pool sidecar so the art arrives ready to use.
            // Best-effort: a sidecar failure doesn't undo the install.
            if let Err(e) = write_pool_sidecar(&dest, asset) {
                tracing::warn!("installed {name} but couldn't write its sidecar: {e}");
            }
            record(db, &name, repo, asset);
            // New pool file: flush the category-listing cache so pickers
            // see it this frame, not after the TTL.
            crate::config::pool::invalidate_cache();
            Ok(InstallOutcome::Installed { path: dest })
        }
        // Composed bundles are extracted from the verified zip, not written
        // whole (§3A: a skin/layout is a directory).
        None => {
            let path = install_bundle(kind, &name, &bytes)?;
            record(db, &name, repo, asset);
            crate::config::pool::invalidate_cache();
            Ok(InstallOutcome::Installed { path })
        }
    }
}

/// Extract a verified bundle zip by kind. Skins get a jinx-owned whitelisted
/// extraction into `skins/<name>/`; layouts/UI-packs go through the existing
/// whitelisted, backed-up `uipack::apply`. Returns a representative path.
fn install_bundle(kind: &str, name: &str, zip_bytes: &[u8]) -> Result<PathBuf, String> {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    match kind {
        "skin" => {
            // New-format packs (top-level `format` key in skin.toml): art
            // goes into the shared pool, the manifest becomes an inert
            // preset under skins/<name>/ — applied later by .setskin,
            // never automatically (accessibility-first: no auto-restyle).
            if crate::config::skin_pack::is_pack_format(zip_bytes) {
                let pack = crate::config::skin_pack::read_pack_bytes(zip_bytes)?;
                let report =
                    crate::config::skin_pack::install_files(&pack).map_err(|e| format!("{e:#}"))?;
                for warning in &report.warnings {
                    tracing::warn!("skin pack '{stem}': {warning}");
                }
                let mut manifest = pack.manifest.clone();
                // Collision renames re-pointed the assignments; the preset
                // must apply what actually landed in the pool.
                manifest.assignments = report.assignments;
                crate::config::skin_pack::write_preset(stem, &manifest)
                    .map_err(|e| format!("{e:#}"))?;
                return Config::skins_dir()
                    .map(|d| d.join(stem))
                    .map_err(|e| format!("cannot resolve skins dir: {e}"));
            }
            let skin_name = super::bundle::install_skin(stem, zip_bytes)?;
            Config::skins_dir()
                .map(|d| d.join(skin_name))
                .map_err(|e| format!("cannot resolve skins dir: {e}"))
        }
        "layout" | "uipack" => {
            // uipack::apply reads a file on disk; stage the verified zip in a
            // temp file, apply, then drop it.
            let base = Config::base_dir().map_err(|e| format!("cannot resolve base dir: {e}"))?;
            let tmp = base.join(format!(".jinx-{stem}.vellumpack.part"));
            write_atomic(&tmp, zip_bytes)?;
            let result = crate::core::uipack::apply(&base, &tmp, None, None)
                .map_err(|e| format!("applying '{name}': {e:#}"));
            let _ = std::fs::remove_file(&tmp);
            result?;
            // The pack landed via uipack::apply (which owns its layered
            // destinations); return the config base as a representative path.
            Ok(base.join("layouts"))
        }
        other => Err(format!("no bundle installer for kind '{other}'")),
    }
}

/// The key an asset is tracked under in `jinx-installed.toml`.
///
/// Set pieces are named for their role, so every hand set ships a bare
/// `lefthand.png` and every compass a bare `ne.png`. Keying on the basename
/// alone would collapse every set into one entry — installing one set would
/// report all the others as already-current, and auto-update would chase the
/// wrong file. Set members are keyed `<set>/<file>`; everything else keeps
/// its plain basename, so existing tracking entries stay valid.
pub fn tracking_key(asset: &Asset) -> String {
    match asset.set_name() {
        Some(set) => format!("{set}/{}", asset.basename()),
        None => asset.basename().to_string(),
    }
}

/// Destination path for a plain single-file asset, or `None` for a kind that is
/// a composed bundle needing extraction (`skin`, `layout`, `uipack`).
fn plain_file_dest(asset: &Asset) -> Result<Option<PathBuf>, String> {
    let name = asset.basename();
    let kind = asset.kind();
    // mapdb.json is `data`-typed but belongs in the map dir the map subsystem
    // reads, not the game-data store. The mapdb downloader versions its own
    // filenames; a direct .jinx install lands the plain name there and J3's
    // reload hands it to the map service.
    if name.eq_ignore_ascii_case("mapdb.json") {
        let base = Config::base_dir().map_err(|e| format!("cannot resolve base dir: {e}"))?;
        return Ok(Some(
            crate::core::mapdb_update::download_dir(&base).join(name),
        ));
    }
    // Set members land in a folder named for their set
    // (`compass/stormfront/ne.png`) so a set is one unit on disk: installable
    // and removable together, with no cross-set filename collisions. Only the
    // pooled image categories participate — `set_name` is directory-sanitized,
    // and kinds with their own homes (dolls, icon sheets, sounds) ignore it.
    let set = match kind {
        "frame" | "background" | "compass" | "statusicon" | "hand" => asset.set_name(),
        _ if asset.pool_category().is_some() => asset.set_name(),
        _ => None,
    };
    let dir = match kind {
        // Game data resolves through the data-pack local-store tier.
        "data" => Config::global_data_dir(),
        // Individual icon maps / images drop into the shared icon pool next to
        // the ones already there (config/skins.rs load_global_sheets reads it).
        "iconmap" | "image" | "icon" => Config::global_icons_dir(),
        // Standalone injury-doll base images drop into the doll pool; a skin's
        // [injury_doll] base references one by (absolute) path.
        "doll" => Config::global_dolls_dir(),
        // Established per-file pool categories keep their fixed mapping;
        // skins (and the per-window frame picker's [frames.*] entries)
        // reference them by pool-relative path ("frames/iron.png").
        "frame" => Config::global_image_category_dir("frames"),
        "background" => Config::global_image_category_dir("backgrounds"),
        "compass" => Config::global_image_category_dir("compass"),
        "statusicon" => Config::global_image_category_dir("statusicons"),
        // Hand-widget icons (static picker + status-driven states).
        "hand" => Config::global_image_category_dir("hands"),
        // Creature-card base sprites; the [creature_card] cascade finds
        // them via the shared image pool ("creatures/{noun}.png").
        "creature" => Config::global_image_category_dir("creatures"),
        // Sound packs land in the shared sounds dir (highlight sounds, music).
        "sound" => Config::sounds_dir(),
        // Composed bundles: extracted elsewhere, not a plain write.
        "skin" | "layout" | "uipack" => return Ok(None),
        // Anything else installs into the pool folder the manifest names
        // (sanitized by pool_category), so new categories need no client
        // change. is_installable already gated on the pool being present.
        other => match asset.pool_category() {
            Some(pool) => Config::global_image_category_dir(pool),
            None => return Err(format!("unknown asset kind '{other}' for '{name}'")),
        },
    };
    let dir = dir.map_err(|e| format!("cannot resolve install dir: {e}"))?;
    let dir = match set {
        Some(set) => dir.join(set),
        None => dir,
    };
    Ok(Some(dir.join(name)))
}

/// Merge the asset's render metadata (slice/scale/cell) into the installed
/// image's sidecar toml, preserving everything else — a locally-calibrated
/// doll keeps its anchors when the image updates. No metadata = no write.
fn write_pool_sidecar(dest: &Path, asset: &Asset) -> Result<(), String> {
    use toml_edit::{value, Array, DocumentMut};

    let Some(vellum) = &asset.vellum else {
        return Ok(());
    };
    if vellum.slice.is_none() && vellum.scale.is_none() && vellum.cell.is_none() {
        return Ok(());
    }
    let path = dest.with_extension("toml");
    let contents = std::fs::read_to_string(&path).unwrap_or_default();
    let mut doc: DocumentMut = contents
        .parse()
        .map_err(|e| format!("{} is not valid TOML: {e}", path.display()))?;
    if let Some(slice) = &vellum.slice {
        match slice {
            crate::config::pool::SliceSpec::Uniform(inset) => {
                doc["slice"] = value(*inset as f64);
            }
            crate::config::pool::SliceSpec::PerSide(insets) => {
                let mut array = Array::new();
                for inset in insets {
                    array.push(*inset as f64);
                }
                doc["slice"] = value(array);
            }
        }
    }
    if let Some(scale) = vellum.scale {
        doc["scale"] = value(scale as f64);
    }
    if let Some(cell) = vellum.cell {
        doc["cell"] = value(cell as i64);
    }
    write_atomic(&path, doc.to_string().as_bytes())
}

fn record(db: &mut InstalledDb, name: &str, repo: &RepoSource, asset: &Asset) {
    db.record(
        name,
        InstalledAsset {
            repo: repo.name.clone(),
            digest: asset.md5.clone(),
            version: asset.vellum.as_ref().and_then(|v| v.version.clone()),
            kind: asset.kind().to_string(),
            last_updated: Some(chrono::Utc::now().timestamp()),
        },
    );
}

/// Write verified bytes to `dest` atomically: a sibling `.part` file, flushed,
/// then renamed over the destination. A crash mid-write leaves the old file
/// intact; only a complete file ever appears at `dest`.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create {} failed: {e}", parent.display()))?;
    }
    let part = part_path(dest);
    let write = || -> Result<(), String> {
        let mut file = std::fs::File::create(&part)
            .map_err(|e| format!("create {} failed: {e}", part.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("write {} failed: {e}", part.display()))?;
        file.flush()
            .map_err(|e| format!("flush {} failed: {e}", part.display()))?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    // Windows refuses to rename onto an existing file; clear it first.
    let _ = std::fs::remove_file(dest);
    std::fs::rename(&part, dest).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("install {} failed: {e}", dest.display())
    })
}

/// `<dest>.part`, the staging path for an atomic write.
fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Join a repo URL and an asset path without doubling or dropping the slash.
/// Asset `file` fields conventionally start with `/`, but tolerate either.
fn join_url(repo_url: &str, file: &str) -> String {
    let base = repo_url.trim_end_matches('/');
    if file.starts_with('/') {
        format!("{base}{file}")
    } else {
        format!("{base}/{file}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_join_tolerates_slashes() {
        assert_eq!(join_url("https://x/y/", "/a.xml"), "https://x/y/a.xml");
        assert_eq!(join_url("https://x/y", "/a.xml"), "https://x/y/a.xml");
        assert_eq!(join_url("https://x/y", "a.xml"), "https://x/y/a.xml");
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_part() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("sub").join("file.bin");
        write_atomic(&dest, b"hello").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello");
        // Overwrite works and no .part remains.
        write_atomic(&dest, b"world").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"world");
        assert!(!part_path(&dest).exists());
    }

    // --- install_asset dispatch (env-dependent: serialize VELLUM_FE_DIR) ---
}
