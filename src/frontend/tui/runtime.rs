use anyhow::Result;
use std::time::Instant;

use super::TuiFrontend;
use crate::frontend::Frontend;

fn send_game_command(
    app_core: &mut crate::core::AppCore,
    command_tx: &tokio::sync::mpsc::UnboundedSender<String>,
    command: String,
) -> bool {
    let is_goals = command.trim().eq_ignore_ascii_case("goals");
    let sent = command_tx.send(command).is_ok();
    if is_goals {
        app_core.finish_game_command_send("goals", sent);
    }
    sent
}

/// Run the TUI frontend with the given configuration.
/// This is the main entry point for TUI mode.
///
/// `console_size_profile` is set only for launcher-spawned sessions, which
/// own their console window: the size is restored on start and saved on
/// exit, keyed by settings profile. Manual runs pass None - resizing a
/// terminal the user already owns (a tmux pane, a Windows Terminal tab)
/// would be rude.
pub fn run(
    config: crate::config::Config,
    character: Option<String>,
    direct: Option<crate::network::DirectConnectConfig>,
    setup_palette: bool,
    login_key: Option<String>,
    console_size_profile: Option<String>,
) -> Result<()> {
    // Lich on Windows runs under rubyw (no console) and starts the frontend
    // with a plain spawn, so we get a brand-new console window while our
    // inherited standard handles point somewhere else entirely. crossterm
    // then draws into the void: the console sits blank while the session
    // runs fine underneath. Rebind stdio to the real console first.
    #[cfg(windows)]
    reattach_console_stdio();
    if let Some(profile) = console_size_profile.as_deref() {
        restore_console_size(profile);
    }
    // Closing the console with the X button never reaches the end-of-loop
    // save; catch it and save geometry there.
    #[cfg(windows)]
    console_close::install(character.clone(), console_size_profile.clone());
    // Use tokio runtime for async network I/O.
    // Box::pin: async_run's state machine is enormous in debug builds and
    // block_on would otherwise pin it on the main thread's stack — which on
    // Windows is only 1 MiB and was overflowing under the deeper keyboard
    // input-handler call chains (menu Enter). Heap-allocate it instead.
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(Box::pin(async_run(
        config,
        character,
        direct,
        setup_palette,
        login_key,
        console_size_profile,
    )))
}

/// If this process owns a console window but a standard handle doesn't
/// actually point at it (a GUI-subsystem parent like Lich's rubyw spawned us
/// with dead or redirected handles), reopen CONIN$/CONOUT$ and reinstall
/// them. Both Rust's std stdio and crossterm resolve handles through
/// GetStdHandle at use time, so rebinding here fixes everything downstream.
/// No-op when the handles are already console handles (a normal manual run).
#[cfg(windows)]
fn reattach_console_stdio() {
    use windows::core::w;
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Console::{
        GetConsoleMode, GetConsoleWindow, GetStdHandle, SetStdHandle, CONSOLE_MODE,
        STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    let is_console = |slot: STD_HANDLE| unsafe {
        let mut mode = CONSOLE_MODE::default();
        GetStdHandle(slot)
            .is_ok_and(|handle| !handle.is_invalid() && GetConsoleMode(handle, &mut mode).is_ok())
    };
    let open_console = |name: windows::core::PCWSTR| unsafe {
        CreateFileW(
            name,
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    };

    unsafe {
        // No console at all (e.g. piped headless run): nothing to attach to.
        if GetConsoleWindow().is_invalid() {
            return;
        }
        if !is_console(STD_INPUT_HANDLE) {
            if let Ok(conin) = open_console(w!("CONIN$")) {
                let _ = SetStdHandle(STD_INPUT_HANDLE, conin);
            }
        }
        if !is_console(STD_OUTPUT_HANDLE) || !is_console(STD_ERROR_HANDLE) {
            if let Ok(conout) = open_console(w!("CONOUT$")) {
                if !is_console(STD_OUTPUT_HANDLE) {
                    let _ = SetStdHandle(STD_OUTPUT_HANDLE, conout);
                }
                if !is_console(STD_ERROR_HANDLE) {
                    let _ = SetStdHandle(STD_ERROR_HANDLE, conout);
                }
            }
        }
    }
}

/// Saved console geometry for launcher-spawned sessions, in character cells
/// (`~/.vellum-fe/profiles/<profile>/console-size.toml`).
#[derive(serde::Serialize, serde::Deserialize)]
struct ConsoleSize {
    cols: u16,
    rows: u16,
}

fn console_size_path(profile: &str) -> Option<std::path::PathBuf> {
    crate::config::Config::profile_dir(Some(profile))
        .ok()
        .map(|dir| dir.join("console-size.toml"))
}

/// Best-effort: a freshly `start`-ed console opens at the host's default
/// size, not where the player left it. crossterm's SetSize resizes via the
/// console API or CSI 8 depending on host; hosts that support neither just
/// keep their default size.
fn restore_console_size(profile: &str) {
    let Some(path) = console_size_path(profile) else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(size) = toml::from_str::<ConsoleSize>(&text) else {
        return;
    };
    if size.cols == 0 || size.rows == 0 {
        return;
    }
    if crossterm::terminal::size().ok() == Some((size.cols, size.rows)) {
        return;
    }
    let _ = crossterm::execute!(
        std::io::stdout(),
        crossterm::terminal::SetSize(size.cols, size.rows)
    );
}

/// Save window geometry when the console window is closed with the X
/// button. Windows delivers CTRL_CLOSE_EVENT on its own thread and kills
/// the process as soon as the handler returns (or after ~5s), so the normal
/// end-of-loop save in async_run never runs on that path.
#[cfg(windows)]
mod console_close {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::System::Console::{SetConsoleCtrlHandler, CTRL_CLOSE_EVENT};

    struct SaveContext {
        character: Option<String>,
        size_profile: Option<String>,
    }

    static CONTEXT: OnceLock<SaveContext> = OnceLock::new();

    pub fn install(character: Option<String>, size_profile: Option<String>) {
        if CONTEXT
            .set(SaveContext {
                character,
                size_profile,
            })
            .is_err()
        {
            return;
        }
        unsafe {
            let _ = SetConsoleCtrlHandler(Some(on_console_event), true);
        }
    }

    unsafe extern "system" fn on_console_event(ctrl_type: u32) -> BOOL {
        if ctrl_type != CTRL_CLOSE_EVENT {
            return BOOL::from(false);
        }
        if let Some(context) = CONTEXT.get() {
            if let Some(positioner) = crate::window_position::create_positioner() {
                if let (Ok(rect), Ok(screens)) =
                    (positioner.get_position(), positioner.get_screen_bounds())
                {
                    let _ = crate::window_position::save(
                        context.character.as_deref(),
                        &crate::window_position::WindowPositionConfig {
                            window: rect,
                            monitors: screens,
                        },
                    );
                }
            }
            if let Some(profile) = context.size_profile.as_deref() {
                super::save_console_size(profile);
            }
        }
        BOOL::from(true)
    }
}

fn save_console_size(profile: &str) {
    let Ok((cols, rows)) = crossterm::terminal::size() else {
        return;
    };
    let Some(path) = console_size_path(profile) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = toml::to_string(&ConsoleSize { cols, rows }) {
        let _ = std::fs::write(path, text);
    }
}

/// Feedback lines flow through the normal parser path so they show in the
/// main window (tracing alone is invisible mid-session).
async fn say(tx: &tokio::sync::mpsc::Sender<crate::network::ServerMessage>, msg: &str) {
    let _ = tx
        .send(crate::network::ServerMessage::Text(format!("{msg}\n")))
        .await;
}

/// The port to attach to on a reconnect, or `None` when there is nothing to
/// attach to (the reason is already in the game window).
///
/// The port this session started on belongs to one Lich instance: Lich picks
/// its detachable-client port at run time, so the number dies with that Lich
/// and its replacement binds somewhere else. Ask where Lich is now — the
/// session file it writes per character — instead of re-dialing a number that
/// can already be dead. When Lich is gone entirely, `relaunch` restarts it and
/// we wait for it to come back, again on whatever port it chooses.
async fn reconnect_port(
    host: &str,
    port: u16,
    character: Option<&str>,
    relaunch: Option<String>,
    server_tx: &tokio::sync::mpsc::Sender<crate::network::ServerMessage>,
) -> Option<u16> {
    if let Some(found) = crate::network::probe_lich_port(host, port, character).await {
        if found != port {
            say(
                server_tx,
                &format!("Lich moved to port {found}; attaching there."),
            )
            .await;
        }
        return Some(found);
    }

    // Nothing listening anywhere: Lich is gone. Restart it if we know how.
    let Some(cmd) = relaunch else {
        say(
            server_tx,
            "Lich is not running and no [connection] relaunch_command is configured in config.toml.",
        )
        .await;
        return None;
    };
    say(server_tx, &format!("Lich is not running; launching: {cmd}")).await;
    // The command must not write to our terminal: its output would land on
    // top of the TUI. Its error output goes to the game window instead.
    let mut child = match tokio::process::Command::new("sh")
        .arg("-c")
        .arg(&cmd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            say(server_tx, &format!("Failed to run relaunch command: {e}")).await;
            return None;
        }
    };
    if let Some(stderr) = child.stderr.take() {
        let tx = server_tx.clone();
        tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                say(&tx, &format!("relaunch: {line}")).await;
            }
        });
    }
    // Reap it whenever it ends (it usually backgrounds Lich and exits).
    tokio::spawn(async move {
        let _ = child.wait().await;
    });

    let mut found = None;
    for _ in 0..120 {
        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
        found = crate::network::probe_lich_port(host, port, character).await;
        if found.is_some() {
            break;
        }
    }
    let Some(found) = found else {
        say(
            server_tx,
            "Lich did not come up within 2 minutes; giving up. Try .reconnect again.",
        )
        .await;
        return None;
    };
    // The port probe briefly occupied Lich's single frontend slot; give it a
    // moment to free it.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    say(
        server_tx,
        &format!("Lich is up on port {found}; attaching..."),
    )
    .await;
    Some(found)
}

/// Async TUI main loop with network support
async fn async_run(
    config: crate::config::Config,
    character: Option<String>,
    direct: Option<crate::network::DirectConnectConfig>,
    setup_palette: bool,
    login_key: Option<String>,
    console_size_profile: Option<String>,
) -> Result<()> {
    use crate::core::AppCore;
    use crate::network::{DirectConnection, LichConnection, ServerMessage};
    use tokio::sync::mpsc;

    // Create channels for network communication.
    // Server channel is bounded: if the UI stalls, the network read task
    // blocks on send() and TCP flow control takes over, instead of the
    // queue growing without bound.
    let (server_tx, mut server_rx) =
        mpsc::channel::<ServerMessage>(crate::network::SERVER_CHANNEL_CAPACITY);
    // Command channel stays unbounded: sends happen in the synchronous UI
    // event loop (can't await) and volume is user-typed commands only.
    let (mut command_tx, command_rx) = mpsc::unbounded_channel::<String>();

    // Store connection info
    let host = config.connection.host.clone();
    let port = config.connection.effective_port();

    // Set global color mode BEFORE creating frontend or any widgets
    // This ensures ALL color parsing respects the mode from config
    let raw_logger = match crate::network::RawLogger::new(&config) {
        Ok(logger) => logger,
        Err(e) => {
            tracing::error!("Failed to initialize raw logger: {}", e);
            None
        }
    };

    // Create core application state
    let mut app_core = AppCore::new(config)?;
    // The TUI has no fallback input bar (the GUI does), so the command
    // input window renders even when the layout marks it hidden.
    app_core.force_show_command_input = true;
    // This runtime drains disconnect_requested, so keep-open `.quit` works.
    app_core.detach_quit_supported = true;

    // Start the web frontend sidecar if enabled (off by default). The
    // server runs as a tokio task; core feeds it via the attached sink,
    // and remote client commands arrive on remote_rx.
    let mut remote_rx = if app_core.config.web.should_serve() {
        let session_label = character
            .clone()
            .or_else(|| app_core.config.connection.character.clone())
            .unwrap_or_else(|| "default".to_string());
        let (sink, event_rx) = crate::frontend::web::start_with_classic_maps(
            &app_core.config.web,
            session_label,
            app_core.map.classic_maps(),
        );
        app_core.enable_remote(sink);
        Some(event_rx)
    } else {
        None
    };

    super::colors::set_global_color_mode(app_core.config.ui.color_mode);

    // Initialize palette lookup for Slot mode
    // This builds the hex→slot mapping from color_palette entries
    if app_core.config.ui.color_mode == crate::config::ColorMode::Slot {
        super::colors::init_palette_lookup(&app_core.config.colors.color_palette);
    }

    // Create TUI frontend
    let mut frontend = TuiFrontend::new()?;

    // Restore window position for this character (if saved)
    // One positioner for the whole session: restore now, then the main loop
    // saves geometry periodically. Exit-time saving alone is not enough -
    // closing the window with the X (or a crash) tears the host window down
    // before any handler can read its position.
    let mut positioner = crate::window_position::create_positioner();
    if let Some(positioner) = positioner.as_deref() {
        // Guard against files written by older builds that captured the
        // ConPTY pseudo-window (zero-size rects would collapse the window).
        if let Ok(Some(saved)) = crate::window_position::load(character.as_deref())
            .map(|config| config.filter(|c| c.window.is_sane()))
        {
            use crate::window_position::WindowPositionerExt;
            let rect = if positioner.is_visible(&saved.window) {
                saved.window
            } else {
                // Clamp to visible area if monitors changed
                match positioner.clamp_to_screen(&saved.window) {
                    Ok(clamped) => clamped,
                    Err(_) => saved.window,
                }
            };
            if let Err(e) = positioner.set_position(&rect) {
                tracing::debug!("Failed to restore window position: {}", e);
            }
        }
    }
    let mut last_geometry_check = Instant::now();
    let mut last_saved_window: Option<crate::window_position::WindowRect> = None;
    let mut last_saved_cells: Option<(u16, u16)> = None;
    // Cell size at the last geometry tick, so expensive positioners can
    // skip the query when the terminal hasn't been resized.
    let mut last_polled_cells: Option<(u16, u16)> = crossterm::terminal::size().ok();
    // Set after a render panic: when the next draw may be attempted.
    let mut render_retry_at: Option<std::time::Instant> = None;

    // Ensure frontend theme cache matches whatever layout/theme AppCore activated
    let initial_theme_id = app_core.config.active_theme.clone();
    let initial_theme = app_core.config.get_theme();
    frontend.update_theme_cache(initial_theme_id, initial_theme);

    // Initialize command input widget BEFORE any rendering
    // This ensures it exists when we start routing keys to it
    frontend.ensure_command_input_exists("command_input");

    // Setup palette if requested via --setup-palette flag
    if setup_palette {
        if let Err(e) = frontend.execute_setpalette(&app_core) {
            tracing::warn!("Failed to setup palette: {}", e);
        } else {
            tracing::info!("Terminal palette loaded from color_palette");
        }
    }

    // Get terminal size and initialize windows
    let (width, height) = frontend.size();
    app_core.init_windows(width, height);

    // Connection mode for anything that sends `;` commands (travel's `;go2`
    // fallback). A direct eAccess session has no Lich to hand off to.
    app_core.set_lich_connected(direct.is_none());

    // Fit the stored layout to the actual terminal size (RESIZE.md).
    app_core.resolve_display(width, height);

    // Initial render to create widgets (needed before loading history)
    frontend.render(&mut app_core)?;

    // Load command history (must be after widgets are created)
    if let Err(e) = frontend.command_input_load_history("command_input", character.as_deref()) {
        tracing::warn!("Failed to load command history: {}", e);
    }

    // Login music plays when the game connection is established (first
    // server data), not when the client opens. The main loop arms the
    // deadline on first receive and fires it later — the player is !Send,
    // so no timer thread (an old thread::sleep here froze startup).
    let mut startup_music_pending =
        app_core.config.sound.startup_music && app_core.sound_player.is_some();
    let mut startup_music_at: Option<Instant> = None;

    if direct.is_none() {
        app_core.seed_default_quickbars_if_empty();
        if app_core
            .ui_state
            .get_window_by_type(crate::data::window::WidgetType::Spells, None)
            .is_some()
        {
            let command = "_spell _spell_update_links\n".to_string();
            app_core.message_processor.skip_next_spells_clear();
            app_core
                .perf_stats
                .record_bytes_sent((command.len() + 1) as u64);
            send_game_command(&mut app_core, &command_tx, command);
        }
    }

    // Spawn network connection task. `direct`/`host`/`login_key` are kept
    // around so `.reconnect` can re-dial after a disconnect; `server_tx` is
    // cloned so a fresh task feeds the same `server_rx` the loop reads.
    // `raw_logger` owns a thread and can't be cloned, so each spawn takes
    // its own (a reconnect rebuilds it from `app_core.config`). A reconnect
    // in Lich mode resolves the port first (see `reconnect_port`), which is
    // what `character` is for.
    //
    // The name Lich files this session under: the CLI character, falling back
    // to the configured one.
    let session_character = character
        .clone()
        .or_else(|| app_core.config.connection.character.clone());
    let spawn_network = |direct: Option<crate::network::DirectConnectConfig>,
                         host: String,
                         login_key: Option<String>,
                         character: Option<String>,
                         server_tx: mpsc::Sender<ServerMessage>,
                         command_rx: mpsc::UnboundedReceiver<String>,
                         raw_logger,
                         relaunch: Option<String>,
                         reconnect: bool| {
        match direct {
            Some(cfg) => tokio::spawn(async move {
                if let Err(e) =
                    DirectConnection::start(cfg, server_tx.clone(), command_rx, raw_logger).await
                {
                    tracing::error!(error = ?e, "Network connection error");
                    say(&server_tx, &format!("Connection error: {e:#}")).await;
                    let _ = server_tx.send(ServerMessage::Disconnected).await;
                }
            }),
            None => tokio::spawn(async move {
                let port = if reconnect {
                    match reconnect_port(&host, port, character.as_deref(), relaunch, &server_tx)
                        .await
                    {
                        Some(port) => port,
                        // Already reported to the user; nothing to attach to.
                        None => {
                            let _ = server_tx.send(ServerMessage::Disconnected).await;
                            return;
                        }
                    }
                } else {
                    port
                };
                if let Err(e) = LichConnection::start(
                    &host,
                    port,
                    login_key,
                    server_tx.clone(),
                    command_rx,
                    raw_logger,
                )
                .await
                {
                    tracing::error!(error = ?e, "Network connection error");
                    say(&server_tx, &format!("Connection error: {e:#}")).await;
                    let _ = server_tx.send(ServerMessage::Disconnected).await;
                }
            }),
        }
    };
    let mut network_handle = spawn_network(
        direct.clone(),
        host.clone(),
        login_key.clone(),
        session_character.clone(),
        server_tx.clone(),
        command_rx,
        raw_logger,
        None,
        false,
    );

    // Track time for periodic countdown updates
    let mut last_countdown_update = std::time::Instant::now();

    // Create terminal title manager (if template is configured)
    let mut title_manager =
        super::terminal_title::TerminalTitleManager::new(app_core.config.ui.terminal_title.clone());

    // Main event loop
    while app_core.running {
        // Fire delayed startup music once its deadline passes
        if startup_music_at.is_some_and(|t| Instant::now() >= t) {
            startup_music_at = None;
            if let Some(ref player) = app_core.sound_player {
                if let Err(e) = player.play_from_sounds_dir("wizard_music", None) {
                    tracing::debug!("Startup music not available: {}", e);
                }
            }
        }

        // Persist window geometry when it changes (checked at a slow tick).
        // This is the primary save path: it survives every way a session
        // can end, including the console X button and crashes.
        if last_geometry_check.elapsed().as_secs() >= 3 {
            last_geometry_check = Instant::now();
            let cells_now = crossterm::terminal::size().ok();
            let cells_changed = cells_now.is_some() && cells_now != last_polled_cells;
            last_polled_cells = cells_now;
            // Expensive positioners (macOS spawns osascript per query) are
            // only asked after a resize; moves are picked up at exit.
            let poll_geometry = positioner
                .as_deref()
                .is_some_and(|p| p.cheap_to_poll() || cells_changed);
            let mut give_up_on_geometry = false;
            if let Some(positioner) = positioner.as_deref().filter(|_| poll_geometry) {
                match positioner.get_position() {
                    Ok(rect) => {
                        if rect.is_sane() && last_saved_window.as_ref() != Some(&rect) {
                            if let Ok(screens) = positioner.get_screen_bounds() {
                                let config = crate::window_position::WindowPositionConfig {
                                    window: rect.clone(),
                                    monitors: screens,
                                };
                                if crate::window_position::save(character.as_deref(), &config)
                                    .is_ok()
                                {
                                    last_saved_window = Some(rect);
                                }
                            }
                        }
                    }
                    // An expensive query that fails (e.g. Ghostty can't report
                    // bounds via AppleScript) won't start working mid-session;
                    // stop spawning it, including the exit save.
                    Err(e) if !positioner.cheap_to_poll() => {
                        tracing::info!("Window geometry unavailable, disabling saves: {e}");
                        give_up_on_geometry = true;
                    }
                    Err(_) => {}
                }
            }
            if give_up_on_geometry {
                positioner = None;
            }
            if let Some(profile) = console_size_profile.as_deref() {
                if let Ok(cells) = crossterm::terminal::size() {
                    if last_saved_cells != Some(cells) {
                        save_console_size(profile);
                        last_saved_cells = Some(cells);
                    }
                }
            }
        }

        // Debounced layout autosave: window moves/resizes/edits write the
        // profile auto-save slot once the layout has been stable for a few
        // seconds, so they survive the console X button and crashes instead
        // of only a clean quit.
        app_core.tick_layout_autosave();

        // Prime the item classifier while &mut is available; the render
        // sync (hotbar/hand conditions) reads the immutable cache.
        let _ = app_core.gameobj_data();

        // Drain the map worker + mapdb updater and tick the walk executor
        // (time-based waits like roundtime need a clock even when the game
        // is quiet), then send whatever travel queued through the same path
        // as typed commands. Without the map poll, the mapdb load event is
        // never received and .room/.go2/.mapdb are dead on the TUI.
        app_core.poll_map();
        for command in app_core.take_outbound() {
            match app_core.send_command(command) {
                Ok(crate::data::CommandOutcome::Game(out)) => {
                    app_core
                        .perf_stats
                        .record_bytes_sent((out.len() + 1) as u64);
                    send_game_command(&mut app_core, &command_tx, out);
                }
                // Travel never produces UI actions; drop defensively.
                Ok(_) => {}
                Err(e) => tracing::warn!("travel command failed: {e}"),
            }
        }

        // Feed-injected dot-commands (<vellumCmd> from Lich scripts) run
        // through the same dispatch as typed dot-commands; UI outcomes
        // route into the action handler like menu picks do. (Game
        // outcomes are deliberately not forwarded — vellumCmd is a
        // dot-command channel, not a command injector.)
        for command in app_core.take_pending_client_commands() {
            match app_core.send_command(command) {
                Ok(crate::data::CommandOutcome::Ui(action)) => {
                    if let Err(e) = crate::frontend::tui::menu_actions::handle_ui_action(
                        &mut app_core,
                        &mut frontend,
                        action,
                    ) {
                        tracing::warn!("vellumCmd action failed: {e}");
                    }
                    app_core.needs_render = true;
                }
                Ok(crate::data::CommandOutcome::Game(outbound)) => {
                    app_core.finish_game_command_send(&outbound, false);
                    app_core.needs_render = true;
                }
                Ok(crate::data::CommandOutcome::Handled) => app_core.needs_render = true,
                Err(e) => tracing::warn!("vellumCmd failed: {e}"),
            }
        }

        // Lich WebUI: relay bridge events to web clients (the browser TUI's
        // popups, the phone), send a queued `;ui handshake` to Lich, and
        // start the bridge once its reply has been parsed off the feed.
        if app_core.pump_webui() {
            app_core.needs_render = true;
        }
        for raw in app_core.take_webui_pending_raw() {
            let _ = command_tx.send(raw);
        }
        if let Some(handshake) = app_core.take_webui_handshake() {
            app_core.start_webui(&tokio::runtime::Handle::current(), &handshake);
        }

        // `.reconnect` (via UiAction::Reconnect) sets a flag core can't act on
        // itself — the network channels live here. Rebuild the session with a
        // fresh command channel and a task pointed at the existing server_rx.
        if app_core.take_reconnect_request() {
            if app_core.game_state.connected {
                app_core.add_system_message("Already connected — nothing to reconnect.");
            } else {
                network_handle.abort();

                let (new_command_tx, new_command_rx) = mpsc::unbounded_channel::<String>();
                command_tx = new_command_tx;

                // Fresh raw logger (owns a writer thread); the old one flushes
                // and drops with the aborted task.
                let raw_logger = match crate::network::RawLogger::new(&app_core.config) {
                    Ok(logger) => logger,
                    Err(e) => {
                        tracing::error!("Reconnect: failed to init raw logger: {e}");
                        None
                    }
                };

                network_handle = spawn_network(
                    direct.clone(),
                    host.clone(),
                    login_key.clone(),
                    session_character.clone(),
                    server_tx.clone(),
                    new_command_rx,
                    raw_logger,
                    app_core.config.connection.relaunch_command.clone(),
                    true,
                );
                app_core.add_system_message("Reconnecting…");
            }
            app_core.needs_render = true;
        }

        // Keep-open `.quit`: core asked us to drop the connection but keep
        // the app (and scrollback) alive. Aborting the task closes the socket
        // — that IS the Lich detach — and no ServerMessage::Disconnected will
        // arrive from a killed task, so flip the flag ourselves.
        if app_core.take_disconnect_request() {
            network_handle.abort();
            app_core.game_state.connected = false;
            app_core.clear_pending_goals_launches();
            app_core.needs_render = true;
        }

        // Poll for frontend events (keyboard, mouse, resize)
        let events = frontend.poll_events()?;
        app_core
            .perf_stats
            .record_event_queue_depth(events.len() as u64);

        // Poll TTS callback events for auto-play
        app_core.poll_tts_events();

        // Process frontend events
        for event in events {
            let event_start = Instant::now();
            // Handle events that need frontend access directly
            match &event {
                crate::frontend::FrontendEvent::Mouse(mouse_event) => {
                    // Phase 4.1: Delegate to TuiFrontend::handle_mouse_event
                    let (handled, command) = frontend.handle_mouse_event(
                        mouse_event,
                        &mut app_core,
                        crate::frontend::tui::menu_actions::handle_menu_action,
                    )?;

                    if let Some(cmd) = command {
                        if cmd.trim_start().starts_with('.') {
                            // Synthetic client links (bestiary tables, etc.)
                            // carry dot-commands; those re-enter dot dispatch
                            // instead of going to the game.
                            app_core
                                .message_processor
                                .pending_client_commands
                                .push(cmd.trim().to_string());
                        } else {
                            app_core
                                .perf_stats
                                .record_bytes_sent((cmd.len() + 1) as u64);
                            send_game_command(&mut app_core, &command_tx, cmd);
                        }
                    }

                    if handled {
                        continue;
                    }
                }
                crate::frontend::FrontendEvent::Key {
                    code: _code,
                    modifiers: _modifiers,
                } => {
                    // Key events are handled in handle_event()
                    // No early intercepts - let the 3-layer routing handle everything
                }
                _ => {}
            }

            if let Some(command) = handle_event(&mut app_core, &mut frontend, event)? {
                app_core
                    .perf_stats
                    .record_bytes_sent((command.len() + 1) as u64);
                send_game_command(&mut app_core, &command_tx, command);
            }

            let duration = event_start.elapsed();
            app_core.perf_stats.record_event_process_time(duration);

            // Process pending window additions after event handling (for .testline)
            let (term_width, term_height) = frontend.size();
            app_core.process_pending_window_additions(term_width, term_height);
        }

        // Drain commands typed on remote web clients (non-blocking). Each
        // runs the exact same path as a locally submitted command (echo,
        // dot-commands, quit interception) and enters shared history so
        // desk up-arrow reaches phone-typed commands.
        if let Some(rx) = remote_rx.as_mut() {
            while let Ok(event) = rx.try_recv() {
                match event {
                    crate::core::remote::RemoteEvent::Command { client_id, text } => {
                        tracing::debug!("remote command: '{}'", text);
                        frontend.command_input_record_external("command_input", &text);
                        if let Some(cmd) =
                            frontend.handle_remote_command_submission(client_id, text, &mut app_core)?
                        {
                            app_core
                                .perf_stats
                                .record_bytes_sent((cmd.len() + 1) as u64);
                            send_game_command(&mut app_core, &command_tx, cmd);
                        }
                    }
                    crate::core::remote::RemoteEvent::LinkTap {
                        client_id,
                        request_id,
                        exist_id,
                        noun,
                        text,
                        coord,
                    } => {
                        // Resolved exactly like a local click: <d>/coord
                        // links become direct commands, plain links a
                        // _menu request tagged to route back this client.
                        let link = crate::data::LinkData {
                            exist_id,
                            noun,
                            text,
                            coord,
                        };
                        if let Some(cmd) = app_core.resolve_link_activation(
                            &link,
                            crate::core::remote::MenuOrigin::Remote {
                                client_id,
                                request_id,
                            },
                        ) {
                            app_core
                                .perf_stats
                                .record_bytes_sent((cmd.len() + 1) as u64);
                            send_game_command(&mut app_core, &command_tx, cmd);
                        }
                    }
                    crate::core::remote::RemoteEvent::MacroSave {
                        group,
                        label,
                        hotkey,
                        command,
                        color,
                        confirm,
                        insert,
                        client,
                        options,
                        original,
                    } => {
                        let button = crate::config::MacroButton {
                            label,
                            hotkey,
                            // A client-action button carries no game command.
                            command: Some(command)
                                .filter(|c| !c.is_empty())
                                .filter(|_| client.is_none()),
                            client,
                            color,
                            confirm,
                            insert,
                            options,
                            ..Default::default()
                        };
                        app_core.apply_macro_save(group, button, original);
                    }
                    crate::core::remote::RemoteEvent::MacroDelete { group, label } => {
                        app_core.apply_macro_delete(group, label);
                    }
                    crate::core::remote::RemoteEvent::Notice(message) => {
                        app_core.add_system_message(&message);
                    }
                    crate::core::remote::RemoteEvent::LauncherSshGet {
                        client_id,
                        request_id,
                    } => {
                        app_core.handle_remote_launcher_ssh_get(client_id, request_id);
                    }
                    crate::core::remote::RemoteEvent::LauncherSshPut {
                        client_id,
                        request_id,
                        user,
                        host,
                        port,
                        remote_os,
                        generate_key,
                    } => {
                        app_core.handle_remote_launcher_ssh_put(
                            client_id,
                            request_id,
                            user,
                            host,
                            port,
                            remote_os,
                            generate_key,
                        );
                    }
                    crate::core::remote::RemoteEvent::ConfigGet {
                        client_id,
                        request_id,
                        file,
                    } => {
                        app_core.handle_remote_config_get(client_id, request_id, file);
                    }
                    crate::core::remote::RemoteEvent::ConfigPut {
                        client_id,
                        request_id,
                        file,
                        content,
                    } => {
                        app_core.handle_remote_config_put(client_id, request_id, file, content);
                    }
                    crate::core::remote::RemoteEvent::HighlightsGet {
                        client_id,
                        request_id,
                        scope,
                    } => {
                        app_core.handle_remote_highlights_get(client_id, request_id, scope);
                    }
                    crate::core::remote::RemoteEvent::HighlightPut {
                        client_id,
                        request_id,
                        scope,
                        name,
                        rule,
                    } => {
                        app_core
                            .handle_remote_highlight_put(client_id, request_id, scope, name, rule);
                    }
                    crate::core::remote::RemoteEvent::SettingsGet {
                        client_id,
                        request_id,
                    } => {
                        app_core.handle_remote_settings_get(client_id, request_id);
                    }
                    crate::core::remote::RemoteEvent::SettingsPut {
                        client_id,
                        request_id,
                        key,
                        value,
                        scope,
                        clear,
                    } => {
                        app_core.handle_remote_settings_put(
                            client_id, request_id, key, value, scope, clear,
                        );
                    }
                    crate::core::remote::RemoteEvent::StreamsGet {
                        client_id,
                        request_id,
                    } => {
                        app_core.handle_remote_streams_get(client_id, request_id);
                    }
                    crate::core::remote::RemoteEvent::StreamsPut {
                        client_id,
                        request_id,
                        stream,
                        target,
                    } => {
                        app_core.handle_remote_streams_put(client_id, request_id, stream, target);
                    }
                    crate::core::remote::RemoteEvent::ColorsGet {
                        client_id,
                        request_id,
                        scope,
                    } => {
                        app_core.handle_remote_colors_get(client_id, request_id, scope);
                    }
                    crate::core::remote::RemoteEvent::ColorsPut {
                        client_id,
                        request_id,
                        scope,
                        colors,
                    } => {
                        app_core.handle_remote_colors_put(client_id, request_id, scope, colors);
                    }
                    crate::core::remote::RemoteEvent::TouchWheelGet {
                        client_id,
                        request_id,
                        scope,
                    } => {
                        app_core.handle_remote_touch_wheel_get(client_id, request_id, scope);
                    }
                    crate::core::remote::RemoteEvent::TouchWheelPut {
                        client_id,
                        request_id,
                        scope,
                        slices,
                    } => {
                        app_core
                            .handle_remote_touch_wheel_put(client_id, request_id, scope, slices);
                    }
                    crate::core::remote::RemoteEvent::WebUiSubscribe { client_id, page } => {
                        app_core.webui_subscribe(
                            crate::core::remote::WebUiConsumer::Remote(client_id),
                            &page,
                        );
                    }
                    crate::core::remote::RemoteEvent::WebUiUnsubscribe { client_id, page } => {
                        app_core.webui_unsubscribe(
                            crate::core::remote::WebUiConsumer::Remote(client_id),
                            &page,
                        );
                    }
                    crate::core::remote::RemoteEvent::WebUiClientGone { client_id } => {
                        app_core.webui_client_gone(client_id);
                    }
                    crate::core::remote::RemoteEvent::WebUiConnect => {
                        app_core.webui_connect();
                    }
                    crate::core::remote::RemoteEvent::WebUiEvent { page, cid, value } => {
                        app_core.webui_send_event(page, cid, value);
                    }
                    crate::core::remote::RemoteEvent::MapLocations {
                        client_id,
                        request_id,
                    } => {
                        app_core.handle_remote_map_locations(client_id, request_id);
                    }
                    crate::core::remote::RemoteEvent::MapView {
                        client_id,
                        request_id,
                        location,
                    } => {
                        app_core.handle_remote_map_view(client_id, request_id, location);
                    }
                    crate::core::remote::RemoteEvent::HighlightDelete {
                        client_id,
                        request_id,
                        scope,
                        name,
                    } => {
                        app_core.handle_remote_highlight_delete(client_id, request_id, scope, name);
                    }
                    crate::core::remote::RemoteEvent::SessionConnect { .. }
                    | crate::core::remote::RemoteEvent::SessionDisconnect
                    | crate::core::remote::RemoteEvent::SessionStop
                    | crate::core::remote::RemoteEvent::SessionExitLogout => {
                        // Sidecar sessions are owned by this local UI; the
                        // web client shouldn't offer these (session_control
                        // is false), but answer stray requests politely.
                        app_core.add_system_message(
                            "Session control is only available in headless mode.",
                        );
                    }
                    crate::core::remote::RemoteEvent::Macro { id } => {
                        // Resolve the id against config; the resulting
                        // command runs the same path as typed input (echo,
                        // dot-commands) but skips history — button spam
                        // shouldn't bury real typed commands.
                        let Some(command) = app_core.config.macros.resolve(&id).map(String::from)
                        else {
                            tracing::warn!(
                                "remote macro id '{}' did not resolve (stale client?)",
                                id
                            );
                            continue;
                        };
                        tracing::debug!("remote macro '{}': '{}'", id, command);
                        if let Some(cmd) =
                            frontend.handle_command_submission(command, &mut app_core)?
                        {
                            app_core
                                .perf_stats
                                .record_bytes_sent((cmd.len() + 1) as u64);
                            send_game_command(&mut app_core, &command_tx, cmd);
                        }
                    }
                    crate::core::remote::RemoteEvent::WheelPick { key, path } => {
                        // Resolved against config like macros; same dispatch
                        // as typed input, skipping history.
                        let Some(command) = app_core.wheel_pick_command(&key, &path) else {
                            tracing::warn!(
                                "remote wheel pick '{}' {:?} did not resolve (stale client?)",
                                key,
                                path
                            );
                            continue;
                        };
                        tracing::debug!("remote wheel pick '{}' {:?}: '{}'", key, path, command);
                        if let Some(cmd) =
                            frontend.handle_command_submission(command, &mut app_core)?
                        {
                            app_core
                                .perf_stats
                                .record_bytes_sent((cmd.len() + 1) as u64);
                            send_game_command(&mut app_core, &command_tx, cmd);
                        }
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerOpen => {
                        if app_core.ui_state.skill_trainer.data.is_some() {
                            app_core.ui_state.skill_trainer.open = true;
                        } else {
                            let cmd = app_core.skill_trainer_reload_command();
                            send_game_command(&mut app_core, &command_tx, cmd);
                        }
                        app_core.push_skill_trainer_remote();
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerReload => {
                        let cmd = app_core.skill_trainer_reload_command();
                        send_game_command(&mut app_core, &command_tx, cmd);
                        app_core.push_skill_trainer_remote();
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerStep { id, n, raise } => {
                        app_core.skill_trainer_step(id, n, raise);
                        app_core.push_skill_trainer_remote();
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerApply => {
                        app_core.skill_trainer_apply();
                        app_core.push_skill_trainer_remote();
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerProfileSave { name } => {
                        app_core.skill_trainer_save_profile(&name);
                        app_core.invalidate_skill_trainer_remote();
                        app_core.push_skill_trainer_remote();
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerProfileLoad { name } => {
                        app_core.skill_trainer_load_profile(&name);
                        app_core.push_skill_trainer_remote();
                    }
                    crate::core::remote::RemoteEvent::SkillTrainerProfileDelete { name } => {
                        app_core.skill_trainer_delete_profile(&name);
                        app_core.invalidate_skill_trainer_remote();
                        app_core.push_skill_trainer_remote();
                    }
                }
            }
        }

        // Poll for server messages (non-blocking)
        while let Ok(msg) = server_rx.try_recv() {
            match msg {
                ServerMessage::Text(line) => {
                    // First data from the game = connection established:
                    // time the login music from here.
                    if startup_music_pending {
                        startup_music_pending = false;
                        startup_music_at = Some(
                            Instant::now()
                                + std::time::Duration::from_millis(
                                    app_core.config.sound.startup_music_delay_ms,
                                ),
                        );
                    }
                    app_core
                        .perf_stats
                        .record_bytes_received((line.len() + 1) as u64);
                    // Process incoming server data through parser (parse
                    // timing is recorded inside process_server_data).
                    if let Err(e) = app_core.process_server_data(&line) {
                        tracing::error!("Error processing server data: {}", e);
                    }

                    // Adjust content-driven window sizes (e.g., Betrayer auto-resize)
                    app_core.adjust_content_driven_windows();

                    // Play queued sounds from highlight processing
                    for sound in app_core.game_state.drain_sound_queue() {
                        if let Some(ref player) = app_core.sound_player {
                            if let Err(e) = player.play_from_sounds_dir(&sound.file, sound.volume) {
                                tracing::warn!("Failed to play sound '{}': {}", sound.file, e);
                            }
                        }
                    }

                    // Realize game-offered windows (containers whose offer
                    // the user has Shown, openDialog-templated widgets).
                    let (term_width, term_height) = frontend.size();
                    app_core.realize_offered_windows(term_width, term_height);
                }
                ServerMessage::Connected => {
                    tracing::info!("Connected to game server");
                    app_core.game_state.connected = true;
                    // Lich WebUI exists only behind Lich, never on a direct
                    // eAccess session.
                    app_core.set_webui_available(direct.is_none());
                    app_core.needs_render = true;
                }
                ServerMessage::Disconnected => {
                    tracing::info!("Disconnected from game server");
                    app_core.game_state.connected = false;
                    // The bridge belonged to that Lich session.
                    app_core.set_webui_available(false);
                    app_core.stop_webui();
                    drop(app_core.take_webui_handshake());
                    app_core.clear_pending_goals_launches();
                    app_core.needs_render = true;
                }
            }
        }

        // Flush coalesced state deltas to web clients once per batch
        // (no-op unless [web] is enabled)
        app_core.flush_remote_state();

        // Update terminal title if configured and state changed
        if let Some(ref mut manager) = title_manager {
            if let Err(e) = manager.update(&app_core, &mut std::io::stdout()) {
                tracing::debug!("Failed to update terminal title: {}", e);
            }
        }

        // Force render every second for countdown widgets
        if last_countdown_update.elapsed().as_secs() >= 1 {
            app_core.needs_render = true;
            last_countdown_update = std::time::Instant::now();
        }

        // Sample system/process metrics (rate-limited internally)
        app_core.perf_stats.sample_sysinfo();

        // Reset widget caches if layout was reloaded
        if app_core.ui_state.needs_widget_reset {
            frontend.widget_manager.clear();
            app_core.ui_state.needs_widget_reset = false;
            tracing::debug!("Widget caches cleared after layout reload");
        }

        // Reset specific widgets (e.g., when widget type changes)
        if !app_core.ui_state.widgets_to_reset.is_empty() {
            for name in app_core.ui_state.widgets_to_reset.drain(..) {
                frontend.widget_manager.remove_widget_from_all_caches(&name);
                tracing::debug!("Reset widget cache for '{}' (type change)", name);
            }
        }

        // Render if needed
        if app_core.needs_render
            && render_retry_at.is_none_or(|at| std::time::Instant::now() >= at)
        {
            // Window positions are derived from the stored layout for the
            // current terminal size on every frame (cached; see resolve.rs).
            let (term_width, term_height) = frontend.size();
            app_core.resolve_display(term_width, term_height);
            // A drawing bug must not end the game session: a panic inside the
            // render pass costs this frame, not the client. The panic hook
            // has already logged it with a backtrace.
            let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                frontend.render(&mut app_core)
            }));
            match drawn {
                Ok(result) => {
                    result?;
                    app_core.needs_render = false;
                    render_retry_at = None;
                }
                Err(_) => {
                    tracing::error!(
                        "Render pass panicked at {}x{}; frame skipped, retrying shortly",
                        term_width,
                        term_height
                    );
                    // The hook wrote to the screen; repaint from scratch.
                    let _ = frontend.terminal.clear();
                    render_retry_at =
                        Some(std::time::Instant::now() + std::time::Duration::from_millis(500));
                }
            }
        }

        // No sleep needed - event::poll() timeout already limits frame rate to ~60 FPS
    }

    // Save command history
    if let Err(e) = frontend.command_input_save_history("command_input", character.as_deref()) {
        tracing::warn!("Failed to save command history: {}", e);
    }

    // Final geometry save on clean exit (the loop's periodic save may be up
    // to one tick stale). Reuses the session positioner - its handle is
    // still valid here, unlike in close-event handlers.
    if let Some(positioner) = positioner.as_deref() {
        if let Ok(rect) = positioner.get_position() {
            if let Ok(screens) = positioner.get_screen_bounds() {
                let config = crate::window_position::WindowPositionConfig {
                    window: rect,
                    monitors: screens,
                };
                if let Err(e) = crate::window_position::save(character.as_deref(), &config) {
                    tracing::warn!("Failed to save window position: {}", e);
                }
            }
        }
    }

    // Remember the console size the player settled on (launcher-spawned
    // sessions only) before teardown.
    if let Some(profile) = console_size_profile.as_deref() {
        save_console_size(profile);
    }

    // Cleanup
    frontend.cleanup()?;

    // Wait for network task to finish (or abort it)
    network_handle.abort();
    let _ = network_handle.await;

    Ok(())
}

/// Handle a frontend event
/// Returns Some(command) if a command should be sent to the server
fn handle_event(
    app_core: &mut crate::core::AppCore,
    frontend: &mut TuiFrontend,
    event: crate::frontend::FrontendEvent,
) -> Result<Option<String>> {
    use crate::frontend::FrontendEvent;

    match event {
        FrontendEvent::Key { code, modifiers } => {
            // Phase 4.2: Delegate all keyboard handling to TuiFrontend::handle_key_event()
            return frontend.handle_key_event(
                code,
                modifiers,
                app_core,
                crate::frontend::tui::menu_actions::handle_menu_action,
            );
        }
        FrontendEvent::Resize { width, height } => {
            // Re-fit every window to the new size. The stored layout is not
            // touched; the render pass resolves it for this size.
            tracing::info!("Terminal resized to {}x{}", width, height);
            app_core.resolve_display(width, height);
            app_core.needs_render = true;
        }
        _ => {}
    }

    Ok(None)
}
