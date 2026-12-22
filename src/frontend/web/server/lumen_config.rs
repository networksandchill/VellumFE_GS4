//! Lumen's settings, kept on the host so every browser shares them.
//!
//! Two JSON documents: one for everybody (`global/lumen.json`) and one per
//! character (`profiles/<name>/lumen.json`). The page owns their shape; this
//! module stores them, merges changes and tells the other open pages.
//!
//! Saves are JSON merge patches (RFC 7386), so a phone changing its text size
//! and a desktop moving a window never overwrite each other. The character is
//! always the session's own: a client cannot name another one, or a path.

use std::fs::OpenOptions;
use std::path::Path;

use serde_json::{Map, Value};

use super::{protocol, WebState};

const MAX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Global,
    Character,
}

/// RFC 7386: objects merge key by key, null deletes, anything else replaces.
fn merge(target: &mut Value, patch: Value) {
    let Value::Object(patch) = patch else {
        *target = patch;
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let object = target.as_object_mut().expect("just made an object");
    for (key, value) in patch {
        if value.is_null() {
            object.remove(&key);
        } else {
            merge(object.entry(key).or_insert(Value::Null), value);
        }
    }
}

/// A missing file is an empty document; so is a damaged one, which the next
/// save replaces.
fn read(path: &Path) -> Value {
    let empty = || Value::Object(Map::new());
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value @ Value::Object(_)) => value,
            _ => {
                tracing::warn!("ignoring damaged Lumen settings in {}", path.display());
                empty()
            }
        },
        Err(_) => empty(),
    }
}

/// Merge a change into a file. The lock file covers other characters'
/// processes, which share the global document.
fn save(path: &Path, patch: Value) -> Result<(), String> {
    if !patch.is_object() {
        return Err("settings must be an object".into());
    }
    let parent = path.parent().ok_or("settings path has no parent")?;
    let io = |error: std::io::Error| format!("could not save settings: {error}");
    std::fs::create_dir_all(parent).map_err(io)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(parent.join("lumen.json.lock"))
        .map_err(io)?;
    lock.lock().map_err(io)?;
    let mut document = read(path);
    merge(&mut document, patch);
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| error.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err("settings are too large".into());
    }
    crate::config::write_atomic(path, bytes).map_err(io)
}

fn document(character: Option<&str>) -> Value {
    crate::config::Config::lumen_path(character)
        .map(|path| read(&path))
        .unwrap_or_else(|_| Value::Object(Map::new()))
}

/// The current settings as a wire message. `request_id` is absent when it
/// announces a change made by another page.
pub(super) fn message(state: &WebState, request_id: Option<u64>, error: Option<String>) -> String {
    let character = super::despana::active_character(state);
    let own = character.as_deref().map(|name| document(Some(name)));
    protocol::lumen_config(request_id, document(None), character, own, error)
}

/// Save a change, then announce the result to every page that uses Lumen.
pub(super) fn put(state: &WebState, scope: Scope, patch: Value) -> Result<(), String> {
    let path = match scope {
        Scope::Global => crate::config::Config::lumen_path(None),
        Scope::Character => {
            let name = super::despana::active_character(state).ok_or("no active character")?;
            crate::config::Config::lumen_path(Some(&name))
        }
    }
    .map_err(|error| error.to_string())?;
    save(&path, patch)?;
    let _ = state.lumen_tx.send(message(state, None, None));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn changes_merge_and_null_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/lumen.json");
        save(&path, json!({"mobile": {"size": 19}, "tabs": ["a", "b"]})).unwrap();
        save(&path, json!({"desktop": {"size": 17}, "tabs": ["c"]})).unwrap();
        assert_eq!(
            read(&path),
            json!({"mobile": {"size": 19}, "desktop": {"size": 17}, "tabs": ["c"]})
        );
        save(&path, json!({"mobile": null})).unwrap();
        assert_eq!(read(&path), json!({"desktop": {"size": 17}, "tabs": ["c"]}));
    }

    #[test]
    fn bad_input_leaves_the_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumen.json");
        save(&path, json!({"ok": 1})).unwrap();
        assert!(save(&path, json!("text")).is_err());
        assert!(save(&path, json!({"big": "x".repeat(MAX_BYTES)})).is_err());
        assert_eq!(read(&path), json!({"ok": 1}));
        std::fs::write(&path, b"{ damaged").unwrap();
        assert_eq!(read(&path), json!({}));
        save(&path, json!({"ok": 2})).unwrap();
        assert_eq!(read(&path), json!({"ok": 2}));
    }
}
