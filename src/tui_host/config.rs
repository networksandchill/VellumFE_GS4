//! `tui-host.toml`: where the host listens and which sessions it offers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_BIND: &str = "127.0.0.1:8070";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HostConfig {
    /// `IP:PORT` to listen on. Loopback by default; front it with
    /// `tailscale serve` for HTTPS from other devices.
    pub bind: String,
    /// Sessions offered on the start page, in order.
    #[serde(rename = "session")]
    pub sessions: Vec<SessionSpec>,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            bind: DEFAULT_BIND.to_string(),
            sessions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionSpec {
    /// Shown on the start page and used in URLs (`/t/<name>`).
    pub name: String,
    /// Program and arguments, e.g. `["/Users/me/gemstone/gs", "asoma"]`.
    /// Empty means the user's login shell.
    #[serde(default)]
    pub command: Vec<String>,
    /// Working directory; defaults to the home directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// Extra environment variables for the session.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Character whose Vellum web server carries this session's Lich
    /// WebUI pages. Unset = found automatically: the Vellum process
    /// running inside this session's terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
}

impl SessionSpec {
    /// The program and arguments to run, resolving an empty command to the
    /// login shell.
    pub fn argv(&self) -> (String, Vec<String>) {
        match self.command.split_first() {
            Some((program, args)) => (program.clone(), args.to_vec()),
            None => {
                let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
                (shell, vec!["-l".to_string()])
            }
        }
    }
}

impl HostConfig {
    pub fn session(&self, name: &str) -> Option<&SessionSpec> {
        self.sessions
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// Session names must be unique, non-empty and URL-safe.
    pub fn validate(&self) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for s in &self.sessions {
            anyhow::ensure!(!s.name.trim().is_empty(), "a [[session]] has an empty name");
            anyhow::ensure!(
                s.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')),
                "session name '{}' may only use letters, digits, '-', '_' and '.'",
                s.name
            );
            anyhow::ensure!(
                seen.insert(s.name.to_ascii_lowercase()),
                "session name '{}' is used twice",
                s.name
            );
        }
        Ok(())
    }
}

pub fn default_path() -> Result<PathBuf> {
    Ok(crate::config::Config::base_dir()?.join("tui-host.toml"))
}

const TEMPLATE: &str = r#"# VellumFE browser TUI host (`vellum-fe tui-host`).
#
# Open http://<bind>/#token=<web-token> once in a browser to pair it; the
# token is the same one the phone client uses (`.webinfo` shows it).
# For HTTPS from other devices, front it with tailscale:
#   tailscale serve --bg --https=443 http://127.0.0.1:8070

bind = "127.0.0.1:8070"

# A login shell, so you can run `gs <character>` (or `gs <character> --steal`
# to take over a session that is open in another terminal).
[[session]]
name = "shell"

# One entry per character starts the TUI directly:
# [[session]]
# name = "Asoma"
# command = ["/Users/you/gemstone/gs", "asoma"]
#
# Sessions end when the host stops (they are its terminals). To keep one
# alive across host restarts, and attachable from a local terminal too,
# run it inside tmux (leave tmux's own `mouse` option off so clicks reach
# the TUI):
# command = ["tmux", "new-session", "-A", "-s", "asoma", "/Users/you/gemstone/gs asoma"]
"#;

/// Load the config, writing the commented template on first run.
pub fn load_or_create(path: &Path) -> Result<HostConfig> {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::config::write_atomic(path, TEMPLATE)
            .with_context(|| format!("failed to write {}", path.display()))?;
        tracing::info!("Wrote default tui-host config to {}", path.display());
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let cfg: HostConfig =
        toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))?;
    cfg.validate()?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_to_one_shell_session() {
        let cfg: HostConfig = toml::from_str(TEMPLATE).unwrap();
        cfg.validate().unwrap();
        assert_eq!(cfg.bind, DEFAULT_BIND);
        assert_eq!(cfg.sessions.len(), 1);
        assert_eq!(cfg.sessions[0].name, "shell");
        assert!(cfg.sessions[0].command.is_empty());
        let (program, args) = cfg.sessions[0].argv();
        assert!(!program.is_empty());
        assert_eq!(args, vec!["-l"]);
    }

    #[test]
    fn character_sessions_parse() {
        let cfg: HostConfig = toml::from_str(
            r#"
            [[session]]
            name = "Asoma"
            command = ["/x/gs", "asoma"]
            character = "Asoma"
            "#,
        )
        .unwrap();
        cfg.validate().unwrap();
        assert_eq!(cfg.bind, DEFAULT_BIND);
        let s = cfg.session("asoma").unwrap();
        assert_eq!(s.argv(), ("/x/gs".to_string(), vec!["asoma".to_string()]));
        assert_eq!(s.character.as_deref(), Some("Asoma"));
    }

    #[test]
    fn duplicate_and_unsafe_names_are_rejected() {
        let dup: HostConfig =
            toml::from_str("[[session]]\nname = \"a\"\n[[session]]\nname = \"A\"\n").unwrap();
        assert!(dup.validate().is_err());
        let bad: HostConfig = toml::from_str("[[session]]\nname = \"a b\"\n").unwrap();
        assert!(bad.validate().is_err());
    }
}
