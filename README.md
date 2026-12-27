# Obsidian Music TUI

A terminal music player for Linux that plays a local audio file with mpv as the
decoder. It is the M0 milestone of the Obsidian Music TUI: bootstrap, key handling,
a now-playing bar, a help overlay and local playback.

## Prerequisites

- Rust (stable toolchain, see `rust-toolchain.toml`)
- `mpv` installed and on `PATH` (or pass `--mpv-path <PATH>`)

## Build and run

```bash
cargo build --release
./target/release/obsidian-music-tui /path/to/audio.mp3
```

Without a path argument the TUI starts with no track loaded. To use a specific
mpv binary:

```bash
./target/release/obsidian-music-tui /path/to/audio.mp3 --mpv-path /usr/bin/mpv
```

## M0 keys

| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `←` / `→` | Seek -5 s / +5 s |
| `Shift+←` / `Shift+→` | Seek -30 s / +30 s |
| `↑` / `↓` | Volume +5 / -5 (clamped 0-100) |
| `?` | Toggle help |
| `Esc` | Close help |
| `q` | Quit |

M1 and later milestones (library, queue, search, playlists, imports, lyrics,
downloads and so on) follow in their own plans.