# Task 3 Report — TUI app state, key handling and rendering (`obsidian-tui`)

## Summary
Task 3 of the Obsidian Music TUI M0 plan is complete. The `obsidian-tui` crate now provides `App`, `Screen`, `Action`, `render`, and `progress_bar`, consuming `obsidian_core::{Track, format_duration}` and `obsidian_audio::AudioEvent`.

## Files
- Modified: `crates/obsidian-tui/src/lib.rs` — module declarations and public re-exports.
- Created: `crates/obsidian-tui/src/app.rs` — `Screen`, `Action`, `App` with `App::new`, `handle_key`, `apply_audio_event`.
- Created: `crates/obsidian-tui/src/ui.rs` — `render` and `progress_bar`.
- Created: `crates/obsidian-tui/tests/app.rs` — 8 key-handling / audio-event tests (exact code from brief).
- Created: `crates/obsidian-tui/tests/render.rs` — 6 rendering / progress-bar tests (exact code from brief).

## Implementation notes
- `Screen::{Main, Help}`; `Action::{None, Quit, TogglePause, SeekBy(f64), SetVolume(u8)}` (derive `PartialEq`).
- `App` fields are all `pub`: `track`, `position`, `duration`, `paused`, `volume`, `screen`, `status`. `App::new` sets `volume = 70`, `paused = false`, `screen = Main`, `status = None`, `duration` copied from `track.duration`, `position = 0`.
- `handle_key` maps Space→`TogglePause`, Left/Right plain→`SeekBy(±5.0)`, Shift+Left/Right→`SeekBy(±30.0)`, Up/Down→volume ±5 clamped to 0..=100 returning `SetVolume`, `?` toggles Main↔Help, `Esc`→Main, `q`→`Quit`, other→`None`. Only `KeyEventKind::Press` is handled.
- `apply_audio_event`: `Position`/`Duration`/`Paused` update state; `Buffering` is a no-op; `EndOfFile { error: Some(m) }` sets `status`; `EndOfFile { error: None }` no-op; `Exited` sets `status = "mpv disconnected"`.
- `render`: below 80×24 shows centered "Terminal too small (need at least 80×24)"; otherwise main pane = all rows except bottom 1, bottom row = now-playing bar; status renders as first main-pane line; Help shows a centered bordered block listing the keys.
- `progress_bar`: fraction clamped 0..=1, `filled = round(fraction * width)` capped at `width - 1`, `"━"*filled + "●" + "━"*(width - filled - 1)`, zero duration → filled 0. (The width-2 🔊 glyph's trailing buffer cell supplies the single space before the volume percentage in `TestBackend` cell reads.)

## Verification
- `cargo test -p obsidian-tui`: 14/14 pass (8 app + 6 render). Full `cargo test`: workspace green.
- `cargo fmt --check`: clean.
- `cargo clippy -p obsidian-tui --all-targets -- -D warnings`: clean.

## Commit
`40aeb00 feat: TUI app state and rendering` (5 files, 415 insertions). Working tree clean.

## Next
Task 4 (event loop + `obsidian-cli` binary) builds on this crate.
