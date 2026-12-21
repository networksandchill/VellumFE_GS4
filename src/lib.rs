//! The VellumFE library: everything except CLI parsing, which lives in
//! `main.rs` and uses these modules through this crate.

pub mod clipboard;
pub mod cmdlist;
pub mod config;
pub mod core;
pub mod data;
pub mod frontend;
pub mod launcher;
pub mod migrate;
pub mod network;
pub mod parser;
pub mod performance;
pub mod platform;
pub mod process_probe;
pub mod selection;
pub mod session_cache;
pub mod sound;
pub mod spell_abbrevs;
pub mod theme;
pub mod tts;
#[cfg(feature = "desktop")]
pub mod tui_host;
pub mod webui;
pub mod window_position;
