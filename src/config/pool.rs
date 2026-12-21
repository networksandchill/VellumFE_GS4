//! Shared image pool scanning and metadata sidecars.
//!
//! The pool (`~/.vellum-fe/global/images/<category>/`) is where `.jinx`
//! installs per-file art and where users can drop their own. This module
//! makes it *discoverable*: list a category's images, group them into sets
//! by filename prefix, and read the optional `<name>.toml` sidecar that
//! carries metadata belonging to the artwork itself — doll calibration
//! anchors, frame nine-slice insets — so art works with no skin active and
//! ships pre-configured through Jinx.
//!
//! Pure config layer: no UI-toolkit imports, shared with the web frontend.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::skins::DollDotSpec;
use super::Config;

/// Image extensions the pool recognizes (matches what the sheet registrar
/// accepts).
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

/// One image in a pool category.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolImage {
    /// File name inside the category folder ("dwarf_ranger.png").
    pub file_name: String,
    /// Pool-relative path ("dolls/dwarf_ranger.png") — the form skins and
    /// overrides reference, resolvable through `skins::resolve_image_path`.
    pub pool_path: String,
    /// Absolute path on disk.
    pub abs_path: PathBuf,
    /// Whether a `<stem>.toml` sidecar existed at scan time. Cached here so
    /// per-frame consumers (the frame picker) don't stat every pool image
    /// every frame.
    pub has_sidecar: bool,
    /// Set folder this image sits in (`Some("stormfront")` for
    /// `compass/stormfront/ne.png`), or `None` for a file at the category
    /// root. Legacy `<set>_<role>` files are at the root and so carry
    /// `None` here — [`PoolImage::set_role`] resolves both forms.
    pub set: Option<String>,
}

impl PoolImage {
    /// File stem ("dwarf_ranger"), the display name in pickers.
    pub fn stem(&self) -> &str {
        self.file_name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(&self.file_name)
    }

    /// The set this image belongs to, and its role within that set.
    ///
    /// Two layouts are recognized, because a pool can be half-migrated (and
    /// because users drop files in by hand):
    ///
    /// - foldered — `compass/stormfront/ne.png` → `("stormfront", "ne")`
    /// - legacy prefix — `compass/stormfront_ne.png` → `("stormfront", "ne")`
    ///
    /// A file that is neither (no folder, no underscore) belongs to no set.
    /// Roles are lowercased; set names are compared case-insensitively by
    /// [`set_members`], so authors' casing never decides whether art loads.
    pub fn set_role(&self) -> Option<(&str, String)> {
        if let Some(set) = &self.set {
            return Some((set.as_str(), self.stem().to_ascii_lowercase()));
        }
        let (set, role) = self.stem().split_once('_')?;
        if set.is_empty() || role.is_empty() {
            return None;
        }
        Some((set, role.to_ascii_lowercase()))
    }
}

/// Category listings live briefly in a cache: pickers in the window
/// context menu re-list their category every frame while open, and a
/// directory read plus per-file stats at 60fps is real I/O for a folder
/// that almost never changes. New files dropped in externally appear
/// within the TTL; in-app pool writes call [`invalidate_cache`] so their
/// results show immediately.
const LIST_CACHE_TTL: Duration = Duration::from_secs(2);

fn list_cache() -> &'static Mutex<HashMap<String, (Instant, Vec<PoolImage>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Vec<PoolImage>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Flush the category-listing cache. Call after writing into the pool
/// (jinx installs, sidecar saves) so the new file is listed on the next
/// frame instead of after the TTL.
pub fn invalidate_cache() {
    if let Ok(mut cache) = list_cache().lock() {
        cache.clear();
    }
}

/// Images in one pool category, sorted by file name. A missing category
/// folder is just an empty list.
pub fn list_category(category: &str) -> Vec<PoolImage> {
    if let Ok(cache) = list_cache().lock() {
        if let Some((at, images)) = cache.get(category) {
            if at.elapsed() < LIST_CACHE_TTL {
                return images.clone();
            }
        }
    }
    let images = scan_category(category);
    if let Ok(mut cache) = list_cache().lock() {
        cache.insert(category.to_owned(), (Instant::now(), images.clone()));
    }
    images
}

fn scan_category(category: &str) -> Vec<PoolImage> {
    let Ok(dir) = Config::global_image_category_dir(category) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    // Root files first, then one level of set folders. Deeper nesting is
    // ignored on purpose: a set is a flat bag of roles, and unbounded
    // recursion would let a stray directory tree stall the 60fps pickers.
    let mut images: Vec<PoolImage> = Vec::new();
    let mut set_dirs: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                set_dirs.push((name.to_owned(), path));
            }
            continue;
        }
        if let Some(image) = pool_image(category, None, &path) {
            images.push(image);
        }
    }
    set_dirs.sort_by(|a, b| a.0.cmp(&b.0));
    for (set, path) in set_dirs {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(image) = pool_image(category, Some(&set), &path) {
                    images.push(image);
                }
            }
        }
    }
    // Sort by pool_path, not file_name: with folders in play, file names
    // collide across sets ("stormfront/n.png" and "stealthblue/n.png" are
    // both "n.png") and a file-name sort would interleave them.
    images.sort_by(|a, b| a.pool_path.cmp(&b.pool_path));
    images
}

/// Build a [`PoolImage`] for one path, or `None` when it isn't image art.
fn pool_image(category: &str, set: Option<&str>, path: &Path) -> Option<PoolImage> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !IMAGE_EXTS.contains(&ext.as_str()) {
        return None;
    }
    let file_name = path.file_name()?.to_str()?.to_owned();
    let has_sidecar = path.with_extension("toml").is_file();
    let pool_path = match set {
        Some(set) => format!("{category}/{set}/{file_name}"),
        None => format!("{category}/{file_name}"),
    };
    Some(PoolImage {
        pool_path,
        abs_path: path.to_path_buf(),
        file_name,
        has_sidecar,
        set: set.map(str::to_owned),
    })
}

/// Pool categories whose art groups into sets, and so gets foldered.
///
/// `hands` is a set category even though its pieces are chosen
/// independently: a hand set ships `lefthand`/`righthand`/`spellhand` under
/// one name, and every set now has a bare `lefthand.png`, so the folder is
/// what keeps them apart. Mixing pieces across sets stays a picker choice.
///
/// `frames`/`backgrounds` hold single self-contained images, `icons` holds
/// sprite sheets, and `dolls` need a manifest no filename convention can
/// express — none are sets, and foldering them would only break the paths
/// skins already reference.
pub const SET_CATEGORIES: &[&str] = &["compass", "statusicons", "hands", "edges"];

/// Suffix of the one-time pre-migration backup folder.
const MIGRATION_BACKUP_SUFFIX: &str = ".pre-sets.bak";

/// One legacy path rewritten by [`migrate_sets`], as pool-relative strings:
/// `("statusicons/runic_stunned.png", "statusicons/runic/stunned.png")`.
pub type PathRewrite = (String, String);

/// Fold legacy `<set>_<role>` files into set folders, once.
///
/// `compass/stormfront_ne.png` becomes `compass/stormfront/ne.png`, with
/// the image's `.toml` sidecar carried along. Files with no underscore stay
/// at the category root — a bare `rose.png` is not a set member and keeps
/// its path.
///
/// Returns every pool-path rewrite performed so callers can fix up saved
/// references (per-indicator icon overrides name a `pool_path` directly and
/// would otherwise silently go blank).
///
/// Safety: before touching a category, the whole folder is copied to
/// `<category>.pre-sets.bak/`. The backup is never auto-deleted — if art
/// goes missing the originals are one folder away. A category that already
/// has a backup is treated as already migrated and skipped, which is what
/// makes this idempotent across restarts.
///
/// Failures are collected, not propagated: a locked file must not stop the
/// client from starting, and the scanner reads both layouts, so a partial
/// migration still renders.
pub fn migrate_sets() -> Vec<PathRewrite> {
    let mut rewrites = Vec::new();
    for category in SET_CATEGORIES {
        match migrate_category(category) {
            Ok(mut moved) => rewrites.append(&mut moved),
            Err(err) => {
                tracing::warn!("pool: set migration skipped for '{category}': {err}");
            }
        }
    }
    if !rewrites.is_empty() {
        invalidate_cache();
        tracing::info!("pool: foldered {} set file(s)", rewrites.len());
    }
    rewrites
}

fn migrate_category(category: &str) -> Result<Vec<PathRewrite>, String> {
    let dir = Config::global_image_category_dir(category)
        .map_err(|e| format!("cannot resolve pool dir: {e}"))?;
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let backup = dir.with_file_name(format!(
        "{}{MIGRATION_BACKUP_SUFFIX}",
        dir.file_name().and_then(|n| n.to_str()).unwrap_or(category)
    ));
    // Already migrated on an earlier run.
    if backup.exists() {
        return Ok(Vec::new());
    }

    // Legacy members to fold: root files whose stem splits on '_'. Anything
    // already in a folder, and anything without an underscore, is left alone.
    let mut pending: Vec<(PathBuf, String, String)> = Vec::new();
    for entry in std::fs::read_dir(&dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(image) = pool_image(category, None, &path) else {
            continue;
        };
        let Some((set, _)) = image.stem().split_once('_') else {
            continue;
        };
        let role_ext = image.file_name[set.len() + 1..].to_owned();
        if set.is_empty() || role_ext.is_empty() {
            continue;
        }
        pending.push((path, set.to_ascii_lowercase(), role_ext));
    }
    if pending.is_empty() {
        return Ok(Vec::new());
    }

    copy_dir_shallow(&dir, &backup)
        .map_err(|e| format!("backup to {} failed: {e}", backup.display()))?;

    let mut rewrites = Vec::new();
    for (src, set, role_ext) in pending {
        let set_dir = dir.join(&set);
        if let Err(err) = std::fs::create_dir_all(&set_dir) {
            tracing::warn!("pool: cannot create {}: {err}", set_dir.display());
            continue;
        }
        let dest = set_dir.join(&role_ext);
        if dest.exists() {
            // A foldered file already claims this role; the folder is the
            // newer truth, so drop the legacy copy rather than clobber it.
            continue;
        }
        if let Err(err) = std::fs::rename(&src, &dest) {
            tracing::warn!("pool: cannot move {}: {err}", src.display());
            continue;
        }
        // Carry the sidecar with its image; a doll's calibration or a
        // frame's slice must not be orphaned by the move.
        let sidecar_src = src.with_extension("toml");
        if sidecar_src.is_file() {
            let _ = std::fs::rename(&sidecar_src, dest.with_extension("toml"));
        }
        let Some(old_name) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        rewrites.push((
            format!("{category}/{old_name}"),
            format!("{category}/{set}/{role_ext}"),
        ));
    }
    Ok(rewrites)
}

/// Copy a directory's files (not its subdirectories) into `dest`. The
/// backup only needs the legacy flat layer — set folders, if any already
/// exist, are not what the migration touches.
fn copy_dir_shallow(src: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)?.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                std::fs::copy(&path, dest.join(name))?;
            }
        }
    }
    Ok(())
}

/// A sidecar schema's `kind` discriminator. All sidecar types share the
/// `<image>.toml` slot; the discriminator keeps a doll's metadata from
/// silently parsing as a frame's. Legacy sidecars without a `kind` field
/// still load (every writer stamps it going forward).
pub trait SidecarKind {
    const KIND: &'static str;
    /// The `kind` the file declared, if any.
    fn declared_kind(&self) -> Option<&str>;
}

/// Doll sidecar: calibration anchors and dot styling that travel with the
/// artwork (a Jinx doll can ship pre-calibrated). Same shapes as the
/// `[injury_doll]` skin section.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DollSidecar {
    /// Schema discriminator; see [`SidecarKind`].
    #[serde(default)]
    pub kind: Option<String>,
    /// Body part (protocol name, lowercase) -> anchor as fractions of the
    /// image.
    #[serde(default)]
    pub anchors: HashMap<String, [f32; 2]>,
    #[serde(default)]
    pub dots: DollDotSpec,
}

impl SidecarKind for DollSidecar {
    const KIND: &'static str = "doll";
    fn declared_kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }
}

/// Creature-sprite sidecar: pose anchoring metadata that travels with one
/// creature image (`<image>.toml` next to `<image>.png`). Every pose
/// variant image carries its own sidecar, so swapping a standing base for
/// prone art re-hangs the sprite off the correct ground contact with no
/// code-side offsets. Anchors are fractions of the full image canvas;
/// names share the creature-card vocabulary (feet/head/mouth/saddle) plus
/// doll part names for wound placement.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CreatureSidecar {
    /// Schema discriminator; see [`SidecarKind`].
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub anchors: HashMap<String, [f32; 2]>,
    /// World-unit height of THIS image's creature, overriding the
    /// per-family size the field otherwise uses — art from different
    /// sources stays in scale with each other. Absent = family default.
    #[serde(default)]
    pub size: Option<f32>,
    /// Scenery-only: exclusion edges as [left, right] fractions of the
    /// image width. Present = a placed prop blocks creature placement
    /// BEHIND that lateral span (never in front or beside). Written by the
    /// scenery calibrator.
    #[serde(default)]
    pub exclude: Option<[f32; 2]>,
    /// Scenery-only: image aspect (width/height), recorded at calibration
    /// so core can size the exclusion span without decoding the image.
    #[serde(default)]
    pub aspect: Option<f32>,
}

impl SidecarKind for CreatureSidecar {
    const KIND: &'static str = "creature";
    fn declared_kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }
}

/// Frame sidecar: the nine-slice geometry for a pool frame image. Mirrors
/// the manifest `vellum` block: `slice` may be one number (uniform insets)
/// or four ([top, right, bottom, left]).
#[derive(Debug, Clone, Deserialize)]
pub struct FrameSidecar {
    /// Schema discriminator; see [`SidecarKind`].
    #[serde(default)]
    pub kind: Option<String>,
}

impl SidecarKind for FrameSidecar {
    const KIND: &'static str = "frame";
    fn declared_kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }
}

/// Edge-strip sidecar: paint parameters for one pool edge image
/// (`edges/<set>/<side>.png`). Mirrors the manifest `[edges.*]` fields
/// that describe the strip rather than name images.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EdgeSidecar {
    /// Schema discriminator; see [`SidecarKind`].
    #[serde(default)]
    pub kind: Option<String>,
}

impl SidecarKind for EdgeSidecar {
    const KIND: &'static str = "edge";
    fn declared_kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }
}

/// Background sidecar: how one pool background image wants to be painted
/// into a window (`<image>.toml` next to `backgrounds/<image>.png`). Fit
/// is a property of the artwork — a seamless mesh tiles, a vista covers —
/// so it travels with the image instead of living in any layout.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BackgroundSidecar {
    /// Schema discriminator; see [`SidecarKind`].
    #[serde(default)]
    pub kind: Option<String>,
}

impl SidecarKind for BackgroundSidecar {
    const KIND: &'static str = "background";
    fn declared_kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged)]
pub enum SliceSpec {
    Uniform(f32),
    PerSide([f32; 4]),
}

/// Read an image's sidecar toml into `T`. `None` when no metadata exists
/// or it doesn't parse (a broken sidecar is logged, not fatal — the image
/// still lists, just without its metadata).
///
/// Resolution order: the `.toml` sidecar file (the working copy) wins;
/// with no sidecar file, metadata embedded in the PNG itself (the travel
/// format — see `config::png_meta`) is read and extracted to a fresh
/// sidecar file, so a shared image self-hydrates on first use. A `kind`
/// mismatch (a doll sidecar read as a frame) is rejected with a warning;
/// legacy metadata without a `kind` still loads.
pub fn read_sidecar<T: serde::de::DeserializeOwned + SidecarKind>(
    image_abs_path: &Path,
) -> Option<T> {
    let path = image_abs_path.with_extension("toml");
    if let Ok(contents) = std::fs::read_to_string(&path) {
        return parse_sidecar::<T>(&contents, &path.display().to_string());
    }
    // No sidecar file: hydrate from metadata embedded in the image.
    let embedded = crate::config::png_meta::read_embedded(image_abs_path)?;
    let value = parse_sidecar::<T>(&embedded, &image_abs_path.display().to_string())?;
    match crate::config::write_atomic(&path, embedded) {
        Ok(()) => invalidate_cache(), // has_sidecar flags must show the new file
        Err(err) => tracing::warn!(
            "cannot extract embedded metadata to {}: {}",
            path.display(),
            err
        ),
    }
    Some(value)
}

fn parse_sidecar<T: serde::de::DeserializeOwned + SidecarKind>(
    contents: &str,
    source: &str,
) -> Option<T> {
    let value: T = match toml::from_str(contents) {
        Ok(value) => value,
        Err(err) => {
            tracing::warn!("ignoring invalid sidecar {}: {}", source, err);
            return None;
        }
    };
    match value.declared_kind() {
        Some(kind) if !kind.eq_ignore_ascii_case(T::KIND) => {
            tracing::warn!(
                "sidecar {} declares kind '{}', wanted '{}' — ignoring",
                source,
                kind,
                T::KIND
            );
            None
        }
        _ => Some(value),
    }
}

/// Round for TOML output in f64: the raw f32 -> f64 cast would smear 0.09
/// into 0.09000000357... in the written file. Four decimals is sub-pixel
/// on any realistic art. Shared by every calibration writer.
pub fn toml_rounded(v: f32, places: f64) -> f64 {
    (v as f64 * places).round() / places
}

/// Build the `anchors` TOML table every calibration writer emits: sorted
/// keys, `[x, y]` pairs rounded to four decimals.
pub fn anchors_toml_table(anchors: &HashMap<String, [f32; 2]>) -> toml_edit::Table {
    use toml_edit::{value, Array, Table};
    let mut table = Table::new();
    let mut keys: Vec<&String> = anchors.keys().collect();
    keys.sort();
    for key in keys {
        let [x, y] = anchors[key];
        let mut pair = Array::new();
        pair.push(toml_rounded(x, 10_000.0));
        pair.push(toml_rounded(y, 10_000.0));
        table.insert(key, value(pair));
    }
    table
}

/// Build the `dots` TOML table (doll dot styling), shared by every
/// calibration writer.
pub fn dots_toml_table(dots: &DollDotSpec) -> toml_edit::Table {
    use toml_edit::{value, Table};
    let mut table = Table::new();
    table.insert("wound_color", value(dots.wound_color.as_str()));
    table.insert("scar_color", value(dots.scar_color.as_str()));
    table.insert("opacity", value(toml_rounded(dots.opacity, 100.0)));
    table.insert("diameter", value(toml_rounded(dots.diameter, 1_000.0)));
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_kind_mismatch_is_rejected_legacy_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("art.png");
        std::fs::write(&image, b"png").unwrap();

        // Legacy sidecar without a kind: accepted by any schema (that is
        // how every pre-discriminator sidecar in the wild reads).
        std::fs::write(
            dir.path().join("art.toml"),
            "[anchors]\nhead = [0.5, 0.1]\n",
        )
        .unwrap();
        assert!(read_sidecar::<DollSidecar>(&image).is_some());
        assert!(read_sidecar::<CreatureSidecar>(&image).is_some());

        // A declared kind gates cross-schema reads, case-insensitively.
        std::fs::write(
            dir.path().join("art.toml"),
            "kind = \"doll\"\n[anchors]\nhead = [0.5, 0.1]\n",
        )
        .unwrap();
        assert!(read_sidecar::<DollSidecar>(&image).is_some());
        assert!(read_sidecar::<CreatureSidecar>(&image).is_none());
        assert!(read_sidecar::<FrameSidecar>(&image).is_none());
    }

    #[test]
    fn read_sidecar_missing_or_broken_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("lonely.png");
        std::fs::write(&image, b"png").unwrap();
        assert!(read_sidecar::<DollSidecar>(&image).is_none());

        std::fs::write(dir.path().join("lonely.toml"), "not = = toml").unwrap();
        assert!(read_sidecar::<DollSidecar>(&image).is_none());
    }
}
