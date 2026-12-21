//! Clipboard integration for copy/paste/cut operations
//!
//! Uses arboard for cross-platform clipboard access on desktop builds.
//! Under the browser TUI host (`VELLUM_TUI_HOST` set), the user's clipboard
//! is the browser's, not this machine's: copies go out as an OSC 52 escape
//! the browser terminal hands to the page clipboard, and pasting is done by
//! the browser itself (it types the text into the terminal).
//! Without the `desktop` feature (Android headless builds) these are
//! error-returning stubs: the web frontend copies via the browser/WebView
//! clipboard instead, so nothing routes through here.

use anyhow::Result;
#[cfg(feature = "desktop")]
use arboard::Clipboard;

/// True when this process runs inside `vellum-fe tui-host`'s terminal.
fn under_tui_host() -> bool {
    std::env::var_os("VELLUM_TUI_HOST").is_some_and(|v| !v.is_empty())
}

/// OSC 52 "set clipboard" for `text`: `ESC ] 52 ; c ; <base64> BEL`.
fn osc52(text: &str) -> String {
    use base64::Engine as _;
    format!(
        "\x1b]52;c;{}\x07",
        base64::engine::general_purpose::STANDARD.encode(text)
    )
}

fn copy_via_terminal(text: &str) -> Result<()> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    out.write_all(osc52(text).as_bytes())?;
    out.flush()?;
    tracing::debug!(
        "Copied {} bytes to the terminal clipboard (OSC 52)",
        text.len()
    );
    Ok(())
}

/// Copy text to system clipboard
#[cfg(feature = "desktop")]
pub fn copy(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(()); // Nothing to copy
    }
    if under_tui_host() {
        return copy_via_terminal(text);
    }

    let mut clipboard = Clipboard::new()?;
    clipboard.set_text(text.to_string())?;
    tracing::debug!("Copied {} bytes to clipboard", text.len());
    Ok(())
}

/// Paste text from system clipboard
#[cfg(feature = "desktop")]
pub fn paste() -> Result<String> {
    if under_tui_host() {
        anyhow::bail!("In the browser terminal, paste with the browser (Cmd/Ctrl+V)");
    }
    let mut clipboard = Clipboard::new()?;
    let text = clipboard.get_text()?;
    tracing::debug!("Pasted {} bytes from clipboard", text.len());
    Ok(text)
}

#[cfg(not(feature = "desktop"))]
pub fn copy(text: &str) -> Result<()> {
    if under_tui_host() && !text.is_empty() {
        return copy_via_terminal(text);
    }
    anyhow::bail!("Clipboard unavailable without the `desktop` feature")
}

#[cfg(not(feature = "desktop"))]
pub fn paste() -> Result<String> {
    anyhow::bail!("Clipboard unavailable without the `desktop` feature")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore] // Requires clipboard access, may fail in CI
    fn test_copy_paste() {
        let test_text = "Hello, clipboard!";

        // Copy
        copy(test_text).expect("Copy failed");

        // Paste
        let result = paste().expect("Paste failed");
        assert_eq!(result, test_text);
    }

    #[test]
    fn osc52_encodes_base64_with_bel() {
        assert_eq!(osc52("hi"), "\x1b]52;c;aGk=\x07");
        assert_eq!(osc52(""), "\x1b]52;c;\x07");
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn test_empty_copy() {
        // Should not fail on empty string
        assert!(copy("").is_ok());
    }
}
