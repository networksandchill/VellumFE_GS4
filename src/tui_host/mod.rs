//! Browser TUI host (`vellum-fe tui-host`).
//!
//! Runs the real TUI — normally `gs <character>`, or a login shell — inside
//! a pseudo-terminal on this machine and streams it to a browser running
//! xterm.js (or ghostty-web). The browser gets exactly what a local terminal
//! would: the same binary, keys, mouse and colors. Sessions outlive the
//! browser tab; reconnecting repaints the current screen from a vt100
//! mirror kept server-side.
//!
//! Lich WebUI pages (the beta Lich's replacement for GTK windows) appear as
//! floating HTML popups over the terminal. The page reaches each
//! character's own Vellum web server through this host (`/s/<session>/…`),
//! subscribing in `webui` mode, so everything stays on one origin.
//!
//! Auth reuses the web pairing token (`<data dir>/web-token`): a browser
//! already paired with the phone client is paired here too. Put
//! `tailscale serve` in front for HTTPS; the default bind is loopback.

pub mod config;
pub mod lich;
mod lich_proxy;
mod phone;
pub mod pty;
mod relay;
mod server;

use anyhow::{Context, Result};

pub use config::{HostConfig, SessionSpec};

/// Options from the command line; anything unset comes from the config file.
#[derive(Debug, Default, Clone)]
pub struct HostOptions {
    pub bind: Option<String>,
    pub config_path: Option<std::path::PathBuf>,
}

/// Run the host until interrupted. Blocks the calling thread.
pub fn run(options: HostOptions) -> Result<()> {
    let config_path = match options.config_path.clone() {
        Some(path) => path,
        None => config::default_path()?,
    };
    let mut cfg = config::load_or_create(&config_path)?;
    if let Some(bind) = options.bind {
        cfg.bind = bind;
    }
    let token = crate::config::Config::load_or_create_web_token()
        .context("tui-host needs the web pairing token")?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("tui-host")
        .build()
        .context("failed to start the tui-host runtime")?;
    runtime.block_on(server::serve(cfg, config_path, token))
}
