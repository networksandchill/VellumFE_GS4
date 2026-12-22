# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

VellumFE is a modern client for GemStone IV (text-based MUD) built in Rust, GPL-3.0-or-later. A shared core drives three frontends: TUI (ratatui), web (Despana + the `/play` PWA, browser JS served by the Rust binary), and headless. Fork direction (2026-12-20): the desktop GUI, sound/TTS/gamepad and the native Android/iOS apps were removed. Mobile is the PWA only, and the desktop experience is the TUI, also streamed to a browser.

### Cargo features

`default = ["tui", "desktop"]`. The `vellum-fe` binary requires `tui,desktop`. The feature split keeps the library building without them (core + parser + network + web + headless) — when changing `core/`, `data/`, `parser/`, or `network.rs`, check `cargo test --no-default-features` still passes (CI gates this).

## Build Commands

```bash
# Standard build
cargo build

# Release build (optimized with LTO)
cargo build --release

# Check for errors without building
cargo check

# Run with debug logging
RUST_LOG=debug cargo run -- --port 8000

# Run all tests
cargo test

# Run a single test by name
cargo test test_name

# Run tests in a specific module
cargo test parser::

# Run tests with output shown
cargo test -- --nocapture

# Run with single thread (for tests with shared state)
cargo test -- --test-threads=1

# Feature-independent suite — gates the core/web build (CI runs this)
cargo test --no-default-features

```

### Despana (web frontend) tests

Browser modules are plain ESM tested with Node 22's built-in runner — no npm
install, no package.json step:

```bash
node --test src/frontend/web/assets/despana/*.test.mjs
# Phone client (sw, webui-core, …) and browser TUI host modules
node --test src/frontend/web/assets/*.test.mjs src/tui_host/assets/*.test.mjs

# End-to-end smoke test; needs Firefox + geckodriver on PATH
# (override with FIREFOX=/abs/path GECKODRIVER=/abs/path)
MOZ_HEADLESS=1 node --test src/frontend/web/assets/despana/browser-smoke.test.mjs
```

### Ignored / opt-in tests

`tests/chokepoints.rs` needs a real Lich map database and is `#[ignore]`d:

```bash
VELLUM_LICH_GAME_DIR=C:/Gemstone/Lich5/data/GSIV \
  cargo test --test chokepoints -- --ignored --nocapture
```

## Architecture

```
src/
├── main.rs           # CLI entry point (clap)
├── config.rs         # Configuration loading (TOML files)
├── parser.rs         # Wrayth XML protocol parser (facade; ≤1100 lines, enforced)
├── parser/           # Parser internals: text.rs (entities/tags/streams glue),
│                     # handlers.rs (tag handlers), dialogs.rs, links.rs,
│                     # builders.rs (in-flight multi-line captures), tests.rs
├── network.rs        # TCP/TLS connections (Lich proxy or direct eAccess)
│
├── core/             # Business logic layer (NO frontend imports)
│   ├── app_core/     # Main application state
│   │   ├── state.rs  # AppCore - central state manager
│   │   ├── layout.rs # Window layout management
│   │   └── commands.rs # Dot-command processing (.menu, .addwindow, etc.)
│   ├── messages.rs   # Message processing pipeline
│   └── input_router.rs # Input routing logic
│
├── data/             # Pure data structures (NO frontend imports)
│   ├── widget.rs     # Widget data types (TextSpan, ActiveEffect, etc.)
│   ├── ui_state.rs   # UI state (InputMode, PopupMenu, etc.)
│   ├── input.rs      # Input event types (KeyCode, KeyEvent, MouseEvent)
│   └── window.rs     # Window state
│
├── tui_host/         # `vellum-fe tui-host`: TUI in a PTY streamed to xterm.js (desktop feature)
│                     # server.rs (axum: pages, /ws/<session>, /s/<session>/ relay),
│                     # pty.rs (portable-pty + vt100 mirror), relay.rs, assets/ (+ vendor/)
│
└── frontend/
    ├── mod.rs        # Frontend trait definition
    ├── common/       # Shared frontend types (Color, Rect, TextInput)
    ├── web/          # Despana: Rust server + assets/despana/*.mjs browser code
    ├── headless/     # No-render runtime (core + web server, browser is the UI)
    └── tui/          # Ratatui terminal UI
        ├── mod.rs    # TuiFrontend struct
        ├── input.rs  # Keyboard/mouse event handling
        ├── input_handlers.rs # Extracted input handler methods
        ├── widget_manager.rs # Widget cache synchronization
        └── [widgets] # progress_bar.rs, countdown.rs, compass.rs, etc.
```

### Browser TUI host (`vellum-fe tui-host`)

The desktop experience in a browser is the real TUI, not a re-implementation:
`src/tui_host/` runs each session from `~/.vellum-fe/tui-host.toml` (a shell,
or `gs <character>`) in a pseudo-terminal and streams raw bytes to xterm.js
(vendored in `assets/vendor/`, MIT; `?engine=ghostty` swaps in ghostty-web).

- Sessions outlive the browser; (re)attach sends a vt100 repaint of the
  current screen, then live bytes. Lagging viewers get a fresh repaint.
- Auth is the shared web pairing token (`<data dir>/web-token`); default
  bind is loopback — expose with `tailscale serve`, not by binding 0.0.0.0.
- Lich WebUI pages render as floating popups. The page reaches the
  character's own web server through `/s/<session>/…` (found via the session
  registry: configured `character`, else the Vellum process inside the
  session's process tree), subscribing with `subscribe {mode:"webui"}`.
  The relay checks the host token and re-addresses it to the upstream one.
- Lich 5.28+ (EO's WebUI, own loopback server per Lich) opens windows by
  running a browser; sessions get `LICH_WEBUI_BROWSER=<vellum-fe>`, which
  then acts as an opener (`tui_host/lich.rs`): reads the auth URL from
  Lich's launch file, reports it on `tui-host-<port>.sock`, and lives as
  long as the window. Browsers show it as an iframe popup through
  `/l/<session>/<port>/…` (`lich_proxy.rs`: re-addresses Host/Origin,
  rewrites `/assets`, `/ws`, `/files`, CSP frame-ancestors, cookie path).
- The WebUI node renderer (`frontend/web/assets/webui-render.js`) and its
  styles (`webui.css`) are shared with the phone client — change them once.
- `VELLUM_TUI_HOST=1` is set in sessions; `clipboard::copy` then emits OSC 52
  (the browser's clipboard), and `paste` defers to the browser.

### Lumen (`/lumen/`, browser-first frontend)

`src/frontend/web/assets/lumen/` is an HTML client on the same WebSocket
protocol as Despana, with dockable panels on desktop and one tab strip on
phones. Plain ESM, no build step. New files must be listed in
`src/frontend/web/server/lumen.rs` (a test checks imports against the list).

- `layout-model.js` is pure; `workspace.js` renders it. Panels are created
  once and re-parented, so never rebuild one to move it.
- `session.js`, `interactions.js`, `macros.js`, `map.js` and
  `inventory-tree.js` are imported from `../despana/`: change them once.
- Settings live on the host, shared by every browser: `global/lumen.json`
  (`appearance`, `desktop`, `mobile`, `wall`) and `profiles/<name>/lumen.json`
  (`layout`, `phone.tabs`, `phone.buttons`). `config.js` sends JSON merge
  patches (`lumen_config_put`); the server announces changes to pages that
  sent `lumen_config_get`. localStorage is only a first-paint copy. A setting
  that differs by device goes in both `desktop` and `mobile` in `prefs.js`.
- `device.js` decides phone or desktop (`?device=mobile` forces it). Phones get
  story, vitals, command line, drawers and floating quick buttons (`quick.js`);
  customization belongs on the desktop's Settings > Phone page.
- `characters.html/js` at `/lumen/characters` is the character wall;
  `tui-host` serves it too, and `/phone` redirects there.
- `VELLUM_LUMEN_DEV=<assets dir>` serves the files from disk.
- Injury dolls: `/dolls.json` and `/dolls/<file>` (`server/lumen_dolls.rs`, token
  required) serve the image pool; `dolls.js` picks one by class unless the
  character's `doll` setting says otherwise; `figure.js` draws it.
- Test with `tools/lumen/gs-lumen` (own binary, data dir, Lich and port).

### Key Architectural Rules

`tests/architecture.rs` enforces these mechanically — run `cargo test --test architecture` after structural changes:

1. **Core layer has NO frontend imports** - `core/` and `data/` must not import from `frontend/`, nor reference `egui` (input event types live in `data/input.rs` for this reason)
2. **`core/` stays portable** - no desktop-only APIs, so the `--no-default-features` build keeps working
3. **Facade line caps** - split parents hold type definitions and dispatchers only; new methods go in the matching submodule. If a cap trips, **move code down, don't raise the cap**:
   `core/app_core/state.rs` 2100 · `tui/window_editor.rs` 1700 · `core/messages.rs` 800 · `parser.rs` 1100 · `config.rs` 700
4. **Catalog access goes through the seams** - template enumeration, gating, and id-mapping are reachable only via `core::local_catalog` and `core::view_resolver` (or inside `config/`). The id-maps `dialog_id_to_template` / `stream_id_to_template` / `id_has_widget_template` are deleted; referencing them fails the test.
5. **Frontend reads from data layer** - Frontends render by reading `AppCore.ui_state` and `AppCore.game_state`
6. **Widget data vs rendering** - `data/widget.rs` defines data, `frontend/tui/*.rs` handles rendering

### Data Flow

```
Network (TCP) → Parser (XML) → Core (AppCore) → Data Layer → Frontend (TUI)
                                    ↑
                              User Input ←────────────────────┘
```

## Widget System

Widgets are defined in layout.toml and rendered based on type:

| Widget Type | File | Purpose |
|-------------|------|---------|
| `text` | text_window.rs | Scrollable text (main, thoughts, combat) |
| `tabbedtext` | tabbed_text_window.rs | Multi-tab text window |
| `progress` | progress_bar.rs | Health/mana/stamina bars |
| `countdown` | countdown.rs | RT/CT timers |
| `compass` | compass.rs | Navigation compass |
| `hand` | hand.rs | Left/right hand items |
| `indicator` | indicator.rs | Status indicators (kneeling, hidden) |
| `dashboard` | dashboard.rs | Character stats grid |
| `spacer` | spacer.rs | Layout spacing (1x1 minimum) |
| `hotkeybar` | hotkey_bar.rs | Command buttons with condition-driven styling + countdowns (hotbars.toml, `.hotbars` editor) |

### TUI window resizing (fork)

`AppCore.layout` holds window cells at the layout's design size
(`terminal_width` x `terminal_height`) and is only written by user edits.
`core/app_core/resolve.rs` derives on-screen positions from it for the current
terminal size on every TUI frame and writes them to `ui_state` only — never
copy `ui_state` positions back into the layout except through
`rebase_store_to_display()`. Design, rules and rollback: `RESIZE.md`.

### Adding New Widget Types

1. Create `frontend/tui/new_widget.rs` with render function
2. Add to `frontend/tui/mod.rs` exports
3. Register in `config.rs` widget templates (`list_window_templates`, `get_window_template`)
4. Add to `widget_min_size()` in `layout.rs` if special constraints needed

## Configuration System

Config files stored in `~/.vellum-fe/` (or `VELLUM_FE_DIR` env var):

- `config.toml` - Main settings (connection, UI options)
- `layout.toml` - Window positions and sizes
- `keybinds.toml` - Key bindings
- `controller.toml` - Wheel/controller config used by the web PWA (gamepad support in the native GUI was removed)
- `hotbars.toml` - Hotkey bar definitions (bars of command buttons)
- `highlights.toml` - Text highlighting rules
- `colors.toml` - Color palette

Defaults embedded from `defaults/` directory via `include_dir` crate.

## Key Code Locations

| Task | Files |
|------|-------|
| Window definitions | `config.rs` (`get_window_template`, `list_window_templates`) |
| Layout positioning | `core/app_core/layout.rs` |
| Min/max window sizes | `widget_min_size()` in `layout.rs` |
| Menu building | `frontend/tui/menu_builders.rs`, `core/app_core/state/menus.rs` (`build_*_menu`) |
| Menu actions | `frontend/tui/menu_actions.rs`, `core/menu_actions.rs` |
| Keyboard input | `frontend/tui/input.rs`, `input_handlers.rs` |
| Dot-commands | `core/app_core/commands.rs` |
| Color parsing | `frontend/tui/colors.rs` (`parse_color_to_ratatui`) |

## Parser Invariants

The Wrayth XML parser (`src/parser.rs` + `src/parser/`) has behavior contracts
pinned by a golden snapshot; know them before touching it:

- **Golden snapshot workflow**: `tests/parser_characterization.rs` runs every
  fixture through the parser and compares against
  `tests/data/parser_golden.snap`. ANY behavior change must show up as a
  reviewed diff: regenerate with `UPDATE_PARSER_GOLDEN=1 cargo test --test
  parser_characterization`, review, commit the diff with the change.
  (Window templates have the same workflow: `UPDATE_GOLDEN=1 cargo test
  --test template_characterization`.)
- **Nothing is silently dropped**: unknown tag names render as literal text
  with a `warn!`; known-but-unhandled tags (sorted `KNOWN_WIRE_TAGS` set in
  `parser/text.rs`) swallow with a debug log. New wire tags must be added to
  the set.
- **Streams are a stack**: `pushStream` nests; a pop restores the enclosing
  stream via `ParsedElement::StreamResume` (re-route WITHOUT arrival side
  effects). `<prompt>` force-closes any stream still open (warn = eaten
  popStream upstream) and resets all style/bold/mono state.
- **Multi-line captures**: dialogData/openDialog/component/compDef/
  worldEvent/compass may close on a later line (`PairedCapture` in
  `parser/builders.rs`); prompt mid-capture discards with a warn; 256KiB cap.
  prompt/left/right/spell/inv are same-line-only by policy.
- **Mangled markup**: a `<` preceded by `$` is broken server escaping —
  rendered as literal text, never interpreted.
- **Entities**: 5 named + numeric (`&#nnn;`/`&#xhh;`), decoded exactly once
  (`decode_entities_stable` is for double-encoded display titles ONLY).
- **Facade limit**: `parser.rs` must stay ≤1100 lines (architecture test);
  new code goes in the `parser/` submodules.
- **Live instrumentation**: `grep -a "\[parser\]" ~/.vellum-fe/vellum-fe.log`
  after a session shows unknown tags, eaten popStreams, and torn captures.

## Direct eAccess Authentication

Direct mode connects to GemStone IV without Lich proxy. Implementation in `src/network.rs`:

1. **TLS Handshake**: `eaccess.play.net:7910` via `native-tls` (OS-native stack) with SNI disabled. The server only speaks TLS 1.2 with static-RSA key exchange (`AES128-GCM-SHA256`), so rustls cannot be used — it refuses to implement non-forward-secret suites.
2. **Challenge-Response**: Send "K", receive 32-byte hash key, obfuscate password: `((password[i] - 32) ^ hashkey[i]) + 32`
3. **Session**: Login payload `A\t{account}\t{encoded_password}\n`

**Critical**: The `send_line` function must send message + newline in a single TLS write (not two separate writes). This is essential for the protocol to work.

```bash
# Direct connection
vellum-fe --direct --account ACCOUNT --password PASS --game prime --character NAME

# Via Lich proxy
vellum-fe --port 8000 --character NAME
```

## Dependencies

TLS uses the OS-native stack via `native-tls` (SChannel on Windows, Security.framework on macOS) — no OpenSSL, Perl, or vcpkg needed there. Linux statically links a vendored OpenSSL (needs Perl, universal on Linux) so release binaries have no libssl runtime dependency.

## Troubleshooting

- **Authentication fails**: Check `~/.vellum-fe/vellum-fe.log`, delete `~/.vellum-fe/simu.pem` to re-download cert
- **Layout issues**: Check `widget_min_size()` in layout.rs for constraint conflicts
- **Menu items missing**: Check `get_visible_templates_by_category()` in config.rs for filtering logic
