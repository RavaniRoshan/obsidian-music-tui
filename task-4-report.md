# Task 4 Report — Event loop and `obsidian-music-tui` binary (`obsidian-cli`)

Status: complete

## Summary
Task 4 of the Obsidian Music TUI M0 plan is complete. `obsidian_tui::run_tui` drives an
mpv-backed event loop with a ratatui UI, and the `obsidian-cli` package now builds the
`obsidian-music-tui` binary with a clap CLI (`[PATH]` optional, `--mpv-path <PATH>`).

## Files
- Created: `crates/obsidian-tui/src/run.rs` — `TerminalGuard`, `run_tui`, private `run_loop`.
- Modified: `crates/obsidian-tui/src/lib.rs` — `pub mod run` and re-export of `run_tui`.
- Modified: `crates/obsidian-cli/src/main.rs` — clap `Cli`, `#[tokio::main] async fn main`.
- Created: `crates/obsidian-cli/tests/cli.rs` — the three brief tests (help, missing file exit 2, missing mpv exit 1).
- Created: `README.md` — prerequisites, build/run, M0 key list, M1+ note.

## Interfaces produced
`obsidian_tui::run_tui(handle: MpvHandle, app: App) -> anyhow::Result<()>`.
Binary `obsidian-music-tui` (via `[[bin]]` in `crates/obsidian-cli/Cargo.toml`) with
optional `[PATH]` and `--mpv-path <PATH>`.

## Implementation notes
- `TerminalGuard` (RAII) disables raw mode, leaves the alternate screen and shows the cursor
  on every exit path, including errors. `run_tui` enables raw mode/alt screen/hides the cursor,
  loads `app.track` via `handle.load(Path::new(&t.source_id))` when present, syncs
  `handle.set_volume(app.volume)`, then loops: draw, `tokio::select!` on
  `crossterm::event::EventStream::next()` and `handle.events.recv()` only. Key presses are
  filtered to `KeyEventKind::Press`, mapped through `app.handle_key`, and dispatched
  (`Quit` breaks, `TogglePause`/`SeekBy`/`SetVolume` forward to mpv, `None` redraws).
  Audio events go through `app.apply_audio_event`. `None` from either receiver breaks
  (mpv gone). After the loop the terminal is restored and `handle.quit()` is called.
- `main` uses `#[command(name = "obsidian-music-tui", version)]` with `value_name = "PATH"`
  on the positional and `--mpv-path`. A missing path prints `File not found: <path>` and
  exits 2; a `spawn_mpv` error is printed and exits 1 (its display starts `mpv not found at`);
  a `run_tui` error prints and exits 1; success exits 0.
- `README.md` covers mpv prerequisite, `cargo build --release`, running with a path (and
  `--mpv-path`), the M0 keys, and a one-line M1+ note.

## Verification
- `cargo test -p obsidian-cli`: 3/3 pass (help usage, missing file exit 2, missing mpv exit 1).
- `cargo test` (whole workspace): all pass — audio 5 unit + 5 smoke (audio smoke skip locally
  without mpv), core 4, app 8, render 6, CLI 3.
- `cargo build --release`: OK.
- `cargo fmt --check`: clean. `cargo clippy --all-targets -- -D warnings`: clean.
- Runtime smoke under a pty with a fake mpv IPC server: track loaded, pause/seek reached mpv,
  `q` exited 0, alternate screen/cursor restored; no-argument start also exits 0.
  (Smoke harness was ad hoc under `/tmp/kilo`, not committed.)
- Commit: `819d3e7` "feat: event loop and obsidian-music-tui binary" (5 files, 237 insertions).

## Next
M0 complete. M1 (library/queue) follows per the plan.