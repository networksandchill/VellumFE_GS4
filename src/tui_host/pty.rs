//! One pseudo-terminal session with a vt100 mirror of its screen.
//!
//! The reader thread feeds every output chunk to the vt100 parser and to a
//! broadcast channel while holding the parser lock, and `attach` snapshots
//! the screen and subscribes under that same lock. A browser that attaches
//! mid-stream therefore gets a snapshot followed by exactly the bytes that
//! came after it: no gap, no duplicate.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use anyhow::{Context, Result};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tokio::sync::{broadcast, watch};

/// Output chunks buffered per subscriber before it counts as lagging. A
/// lagging browser is resynced with a fresh snapshot, so this only bounds
/// memory.
const OUTPUT_BUFFER: usize = 4096;

/// What to run and how.
#[derive(Debug, Clone)]
pub struct SpawnSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExitInfo {
    pub code: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
}

pub struct PtySession {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    screen: Arc<Mutex<vt100::Parser>>,
    output: broadcast::Sender<Arc<[u8]>>,
    exit: watch::Receiver<Option<ExitInfo>>,
    pid: Option<u32>,
    started_at: SystemTime,
    /// The viewer whose window sets the terminal size (0 = none). One PTY
    /// has one size, so with several browsers attached the one that last
    /// typed or clicked wins, as in tmux; the others see its grid.
    size_owner: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl PtySession {
    pub fn spawn(spec: &SpawnSpec, cols: u16, rows: u16) -> Result<Arc<Self>> {
        let (cols, rows) = (cols.max(2), rows.max(2));
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to open a pseudo-terminal")?;

        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        match &spec.cwd {
            Some(cwd) => cmd.cwd(cwd),
            None => {
                if let Some(home) = dirs::home_dir() {
                    cmd.cwd(home);
                }
            }
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        // Lets the TUI know its terminal is a browser (clipboard goes out
        // over OSC 52 instead of to this machine's pasteboard).
        cmd.env("VELLUM_TUI_HOST", "1");
        if std::env::var_os("LANG").is_none() {
            cmd.env("LANG", "en_US.UTF-8");
        }
        for (key, value) in &spec.env {
            cmd.env(key, value);
        }

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .with_context(|| format!("failed to start {}", spec.program))?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let killer = child.clone_killer();
        let pid = child.process_id();

        let screen = Arc::new(Mutex::new(vt100::Parser::new(rows, cols, 0)));
        let (output, _) = broadcast::channel(OUTPUT_BUFFER);
        let (exit_tx, exit) = watch::channel(None);

        {
            let screen = Arc::clone(&screen);
            let output = output.clone();
            std::thread::Builder::new()
                .name("tui-host-pty-read".into())
                .spawn(move || read_loop(reader, screen, output))
                .context("failed to start the PTY reader")?;
        }
        std::thread::Builder::new()
            .name("tui-host-pty-wait".into())
            .spawn(move || {
                let info = match child.wait() {
                    Ok(status) => ExitInfo {
                        code: status.exit_code(),
                        signal: status.signal().map(str::to_string),
                    },
                    Err(e) => {
                        tracing::warn!("tui-host: waiting on child failed: {e}");
                        ExitInfo {
                            code: u32::MAX,
                            signal: None,
                        }
                    }
                };
                let _ = exit_tx.send(Some(info));
            })
            .context("failed to start the PTY waiter")?;

        Ok(Arc::new(Self {
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            killer: Mutex::new(killer),
            screen,
            output,
            exit,
            pid,
            started_at: SystemTime::now(),
            size_owner: AtomicU64::new(0),
        }))
    }

    /// A repaint of the current screen plus a subscription to everything
    /// after it.
    pub fn attach(&self) -> (Vec<u8>, broadcast::Receiver<Arc<[u8]>>) {
        let parser = lock(&self.screen);
        let snapshot = snapshot_bytes(parser.screen());
        let rx = self.output.subscribe();
        (snapshot, rx)
    }

    pub fn write_input(&self, data: &[u8]) -> std::io::Result<()> {
        let mut writer = lock(&self.writer);
        writer.write_all(data)?;
        writer.flush()
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let (cols, rows) = (cols.clamp(2, 1000), rows.clamp(2, 500));
        let current = lock(&self.screen).screen().size();
        if current == (rows, cols) {
            return;
        }
        if let Err(e) = lock(&self.master).resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        }) {
            tracing::warn!("tui-host: resize failed: {e}");
            return;
        }
        lock(&self.screen).set_size(rows, cols);
    }

    /// Make `viewer` the size owner and apply its size. Returns true when
    /// ownership changed hands.
    pub fn claim_size(&self, viewer: u64, cols: u16, rows: u16) -> bool {
        let previous = self.size_owner.swap(viewer, Ordering::SeqCst);
        self.resize(cols, rows);
        previous != viewer
    }

    /// Claim the size only if nobody holds it.
    pub fn claim_size_if_free(&self, viewer: u64, cols: u16, rows: u16) -> bool {
        let won = self
            .size_owner
            .compare_exchange(0, viewer, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if won || self.owns_size(viewer) {
            self.resize(cols, rows);
            return true;
        }
        false
    }

    pub fn owns_size(&self, viewer: u64) -> bool {
        self.size_owner.load(Ordering::SeqCst) == viewer
    }

    /// A departing owner frees the size for whoever acts next.
    pub fn release_size(&self, viewer: u64) {
        let _ = self
            .size_owner
            .compare_exchange(viewer, 0, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Hang up the session, as closing a terminal window would: SIGHUP to
    /// the session's first process and to the terminal's foreground process
    /// group. The first alone is not enough: a script running a program in
    /// the foreground (`play` running VellumFE) defers its own handler until
    /// that program exits, and the program never hears of the hang-up.
    pub fn hang_up(&self) {
        #[cfg(unix)]
        if let Some(group) = lock(&self.master).process_group_leader() {
            if group > 0 && unsafe { libc::killpg(group, libc::SIGHUP) } != 0 {
                tracing::debug!(
                    "tui-host: hang-up of group {group} failed: {}",
                    std::io::Error::last_os_error()
                );
            }
        }
        if let Err(e) = lock(&self.killer).kill() {
            tracing::debug!("tui-host: hang-up failed: {e}");
        }
    }

    pub fn exit_info(&self) -> Option<ExitInfo> {
        self.exit.borrow().clone()
    }

    pub fn exit_watch(&self) -> watch::Receiver<Option<ExitInfo>> {
        self.exit.clone()
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn started_at(&self) -> SystemTime {
        self.started_at
    }

    pub fn size(&self) -> (u16, u16) {
        let (rows, cols) = lock(&self.screen).screen().size();
        (cols, rows)
    }

    pub fn title(&self) -> String {
        lock(&self.screen).screen().title().to_string()
    }

    pub fn viewers(&self) -> usize {
        self.output.receiver_count()
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        if self.exit_info().is_none() {
            self.hang_up();
        }
    }
}

fn read_loop(
    mut reader: Box<dyn Read + Send>,
    screen: Arc<Mutex<vt100::Parser>>,
    output: broadcast::Sender<Arc<[u8]>>,
) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let chunk: Arc<[u8]> = Arc::from(&buf[..n]);
                // Process and publish under one lock; see the module docs.
                let mut parser = lock(&screen);
                parser.process(&chunk);
                let _ = output.send(chunk);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            // EIO is how a PTY reports that the child side closed.
            Err(_) => break,
        }
    }
}

/// Bytes that bring a fresh terminal to `screen`'s state: full reset, the
/// alternate screen if active, contents, input modes (mouse, bracketed
/// paste, keypad), title and cursor.
pub fn snapshot_bytes(screen: &vt100::Screen) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 * 1024);
    out.extend_from_slice(b"\x1bc");
    if screen.alternate_screen() {
        out.extend_from_slice(b"\x1b[?1049h");
    }
    out.extend_from_slice(&screen.state_formatted());
    out.extend_from_slice(&screen.cursor_state_formatted());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_reproduces_screen_on_a_fresh_parser() {
        let mut src = vt100::Parser::new(5, 20, 0);
        src.process(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h\x1b[2;3H\x1b[31mhello\x1b[0m");
        let bytes = snapshot_bytes(src.screen());
        let mut dst = vt100::Parser::new(5, 20, 0);
        dst.process(&bytes);
        assert_eq!(dst.screen().contents(), src.screen().contents());
        assert!(dst.screen().alternate_screen());
        assert_eq!(
            dst.screen().cursor_position(),
            src.screen().cursor_position()
        );
        assert_eq!(
            dst.screen().mouse_protocol_mode(),
            src.screen().mouse_protocol_mode()
        );
        assert_eq!(
            dst.screen().cell(1, 2).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
    }

    #[test]
    fn session_runs_a_command_and_reports_exit() {
        let spec = SpawnSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "printf 'ready\\n'; exit 3".into()],
            cwd: None,
            env: Vec::new(),
        };
        let session = PtySession::spawn(&spec, 40, 10).unwrap();
        let mut exit = session.exit_watch();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let info = rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    if let Some(info) = exit.borrow().clone() {
                        return info;
                    }
                    exit.changed().await.unwrap();
                }
            })
            .await
            .expect("child exits")
        });
        assert_eq!(info.code, 3);
        // The reader may trail the waiter briefly.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let (snapshot, _) = session.attach();
            if String::from_utf8_lossy(&snapshot).contains("ready") {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "output never arrived");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn input_reaches_the_child_and_resize_applies() {
        let spec = SpawnSpec {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                "read line; echo \"got:$line\"; stty size".into(),
            ],
            cwd: None,
            env: Vec::new(),
        };
        let session = PtySession::spawn(&spec, 40, 10).unwrap();
        session.resize(50, 12);
        assert_eq!(session.size(), (50, 12));
        session.write_input(b"abc\r").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let (snapshot, _) = session.attach();
            let text = String::from_utf8_lossy(&snapshot).to_string();
            if text.contains("got:abc") && text.contains("12 50") {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "got: {text:?}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
