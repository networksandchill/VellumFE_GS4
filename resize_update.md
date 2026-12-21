# resize_update.md — follow-ups to the TUI auto-resize build

Feedback from live testing of the `tui-auto-resize` test build (2026-11-10).
Design and current behavior are in `RESIZE.md`. All five items below were built
2026-11-10 and are in the test build; see "As built" at the end.

Sizes are the terminal's own columns x rows — the same numbers the terminal
flashes on screen while you drag its edge (e.g. `154 x 49`).

## To do

- [x] **1. Vitals pills compact together.**
  Health / stamina / mana / spirit show their full text while it fits. When
  any one of them would spill, **all four** switch to numbers only. When even
  the numbers do not fit, all four go blank (bar only).
  - The switch is all-or-nothing across the four so they always match.

- [x] **2. Hands shrink to nouns.**
  Left and right hand windows show the full item name while it fits, and just
  the noun when the full name would spill.

- [x] **3. Story-only below 30 rows.**
  When the terminal is shorter than 30 rows, drop to the story window and
  command line (today's essentials mode).
  - Today the switch happens when the windows' minimum sizes stop fitting,
    which for the Asoma layout is around 25 rows. This makes it a fixed
    threshold instead.

- [x] **4. Narrow mode below 75 columns.**
  When the terminal is narrower than 75 columns, hide the windows on the
  left-hand side and keep: story, command line, room, hands, vitals pills.
  - This is a new middle step between the full layout and story-only.
  - The kept windows spread across the full width.

- [x] **5. A click must not count as an edit.** (found in the debug log)
  Releasing the mouse on a window without moving it is logged as a
  move/resize ("Synced mouse resize/move for 'active_spells'" five times with
  identical geometry) and schedules an autosave. At a non-design terminal size
  that would also rebase the layout's design size. Only treat the release as
  an edit when the window's rect actually changed.
  - Same for the window editor: opening it at a non-design size rebases the
    design size immediately, even if the editor is then cancelled (seen on
    Thrumming: 154x49 -> 133x47 on opening the editor). Rebase only when a
    change is applied.

## Decisions (2026-11-10)

- **Item 1:** numbers only = the current value (`87`), not `87/120`.
- **Items 3 + 4 together:** under 30 rows and under 75 columns, story-only wins.
- **Item 4, what is hidden:** everything except the keep-list (story, command
  line, room, hands, vitals pills, plus roundtime riding the command line).
  The compass and injury doll are hidden too.
- **Casttime:** the red roundtime and blue cast time both show in the
  `roundtime` bar on the command line and that stays. The layouts also carry
  a separate 6-column `casttime` window in the left panel (a leftover); it is
  simply hidden in narrow mode with the rest of the panel.
- **Thresholds:** settings in `config.toml`, defaulting to 30 rows and 75
  columns.

## As built (2026-11-10)

- **1. Pills:** the four vitals bars (identified by their feed id: health,
  mana, stamina, spirit) pick one text form together each frame — full text,
  current value only, or blank. Other progress bars are unaffected.
- **2. Hands:** the full item name shows whenever the window is wide enough;
  otherwise the noun. This removes the old fixed 24-character cut, so a wide
  hand window now shows longer names than before. If even the noun does not
  fit it is clipped by the window.
- **3 + 4. Thresholds:** `[ui] resize_story_only_rows = 30` and
  `resize_narrow_cols = 75` in `config.toml` (also in the settings editor
  under UI; `0` turns a step off). Order: under the row threshold → story
  only; else under the column threshold → narrow; if a mode's windows still
  cannot fit, it falls through to the next smaller one.
- **4. Narrow keep-list** is built in, not configurable: `main`, the command
  line, room, hand windows, the four vitals bars, and anything riding on a
  kept window (roundtime). Empty space left by hidden windows is closed up.
- **5. Edits:** a mouse release only counts when the window's rect changed.
  The window editor now opens showing the on-screen geometry, and the design
  size only moves if the saved geometry differs from it. Layout edits are not
  saved in narrow or story-only mode.

Checked in a sandbox terminal with injected vitals and hand items: full
names at 220 wide, nouns at 128, narrow mode at 74, values-only pills at 44,
story-only at 128x29, and the layout file unchanged afterwards. Mouse drags
and the editor were covered by unit tests only.

## Crash fix (2026-11-10, evening)

- [x] **6. Panic when the terminal was shrunk with a menu open.**
  A popup menu wider than the terminal (60 columns at the time) was drawn past
  the edge of the screen and the client exited. This was an existing bug in
  the menu drawing code that auto-resize makes easy to hit. The menu is now
  clipped to the screen (`tui/popup_menu.rs`, with a regression test).
- [x] **7. A drawing error no longer ends the session.**
  If anything in the render pass panics, that frame is skipped, the error is
  logged with a backtrace, and drawing is retried half a second later
  (`tui/runtime.rs`). Other popups and editors use the same drawing calls as
  the menu did, so this is the safety net for any that still overflow.
