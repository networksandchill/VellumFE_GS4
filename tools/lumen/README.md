# Lumen test sandbox

Lumen is the browser-first frontend (`src/frontend/web/assets/lumen/`), served
at `/lumen/` by the web server inside every `vellum-fe`. It speaks the same
WebSocket protocol as the phone client; no terminal is involved.

    ~/gemstone/gs-lumen irim              # log in and open the browser
    ~/gemstone/gs-lumen irim --no-open    # print the address instead
    ~/gemstone/gs-lumen irim --dev        # serve the page from this checkout

`--dev` sets `VELLUM_LUMEN_DEV`, so edits to the HTML, CSS and JS show up on a
browser reload. Without it the page embedded in the binary is used.

Everything is separate from daily play:

| | Lumen sandbox | Daily |
|---|---|---|
| Binary | `~/gemstone/vellum-fe-lumen` | `~/gemstone/vellum-fe` |
| Settings, layouts, tokens | `~/.vellum-fe-lumen` | `~/.vellum-fe` |
| Lich | `~/gemstone/lich-5-webui` | `~/gemstone/lich-5` |
| Web port | 8060 | OS-picked |

A Lich already running for the character is reused. When the game drops an idle
session, click the character on the page's login card: it runs the profile's
`custom_launch` (`gs-lumen <name> --lich-only`) and attaches. Each character
has a fixed Lich port, because Vellum only lets a session reconnect to the
address it started with. "Exit and log out" closes Lich too, but the page
stays up on the login card until the script is stopped (Ctrl-C).

The game still allows one login per character, so don't start one that is
playing elsewhere.

To see the phone screen on a desktop, open `/lumen/?device=mobile`, or use the
preview under Settings > Phone. Shared settings are in
`~/.vellum-fe-lumen/global/lumen.json` and `profiles/<name>/lumen.json`; delete
one to go back to the defaults (a browser that still remembers its old windows
puts those back).

Injury dolls: `tools/lumen/get-dolls` downloads pictures from
Nisugi/studio_assets into the sandbox (`--list` shows them all). Any PNG in
`~/.vellum-fe-lumen/global/images/dolls` shows up under Settings > Injury doll;
wound positions come from inside the PNG or a `.toml` beside it. The packs state
no licence, so don't commit them.

The "Visceral" wound markers (`wounds/*.png`, Settings > Injury doll) are our own
art: 192 px, cropped to the drawing on a transparent square.

Action icons live in `glyphs.js`, made from the Nerd Font by
`tools/lumen/make-glyphs.py`; add names to its list to offer more.

Install a new build (remove first: macOS kills a binary overwritten in place):

    cargo build --release
    /bin/rm -f ~/gemstone/vellum-fe-lumen
    cp target/release/vellum-fe ~/gemstone/vellum-fe-lumen

Tests: `node --test src/frontend/web/assets/lumen/*.test.mjs` and
`cargo test lumen`.
