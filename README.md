# obsidian-music-tui

A keyboard-driven terminal music player for Linux and WSL, powered by [mpv](https://mpv.io).

[![CI](https://github.com/RavaniRoshan/obsidian-music-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/RavaniRoshan/obsidian-music-tui/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
![Rust stable](https://img.shields.io/badge/rust-stable-orange.svg)

---

## Demo

```
┌─ obsidian-music-tui ──────────────────────────────────────────────────────────┐
│                                                                                │
│                                                                                │
│                                                                                │
│                                                                                │
│                                                                                │
│                                                                                │
├────────────────────────────────────────────────────────────────────────────────┤
│ ▶ Dreaming of Noise — Loscil  ━━━━━━●━━━━━━━━━━━━━  1:23 / 4:56  🔊 70%     │
└────────────────────────────────────────────────────────────────────────────────┘
```

**Help overlay** (`?`):

```
┌─────────────────────────┐
│          Help           │
│  Space  Play / pause    │
│  ← / →  Seek 5 s        │
│  Shift+←/→  Seek 30 s   │
│  ↑ / ↓  Volume          │
│  ?  Help                │
│  Esc  Close             │
│  q  Quit                │
└─────────────────────────┘
```

**Small-terminal guard** — below 80×24 the app shows a message rather than crashing:

```
Terminal too small (need at least 80×24)
```

---

## Prerequisites

**mpv** must be installed and on your `PATH`.

```bash
# Ubuntu / Debian / WSL
sudo apt install mpv

# Arch
sudo pacman -S mpv

# macOS (Homebrew — audio only, no display needed)
brew install mpv
```

Verify: `mpv --version`

---

## Installation

### From source

```bash
git clone https://github.com/RavaniRoshan/obsidian-music-tui
cd obsidian-music-tui
cargo build --release
./target/release/obsidian-music-tui /path/to/song.mp3
```

### Via `cargo install` (once published to crates.io)

```bash
cargo install obsidian-music-tui
```

---

## Usage

```
obsidian-music-tui [PATH] [--mpv-path <PATH>]
```

| Argument | Description |
|---|---|
| `PATH` | Optional path to a local audio file to play on startup |
| `--mpv-path` | Override the mpv binary (default: `mpv` on `$PATH`) |

**Examples:**

```bash
# Start with a file
obsidian-music-tui ~/Music/song.flac

# Use a custom mpv build
obsidian-music-tui ~/Music/song.mp3 --mpv-path /opt/mpv/bin/mpv

# Start idle (no file) and use the player shell
obsidian-music-tui
```

**Supported formats:** any file mpv can play — MP3, FLAC, AAC/M4A, OGG, Opus, WAV, WebM, and more.

---

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Space` | Play / pause |
| `←` / `→` | Seek −5 s / +5 s |
| `Shift+←` / `Shift+→` | Seek −30 s / +30 s |
| `↑` / `↓` | Volume +5% / −5% |
| `?` | Open / close help overlay |
| `Esc` | Close overlay |
| `q` | Quit |

---

## Architecture

The workspace is split into four focused crates:

```
obsidian-music-tui/
├── crates/
│   ├── obsidian-core/    # Domain types: Track, TrackId, SourceKind, format_duration
│   ├── obsidian-audio/   # mpv IPC controller — spawn, load, seek, volume, events
│   ├── obsidian-tui/     # App state, keyboard handling, ratatui renderer
│   └── obsidian-cli/     # Binary entry point (clap CLI)
```

**Audio engine:** mpv is spawned as an external process (`mpv --idle --input-ipc-server=<socket>`). The `obsidian-audio` crate communicates with it over a Unix socket using mpv's JSON IPC protocol, observing `time-pos`, `duration`, `pause`, and `cache-buffering-state` properties. All decoding, seeking, format detection, and volume control are handled by mpv.

**TUI:** `obsidian-tui` uses [ratatui](https://github.com/ratatui-org/ratatui) with a crossterm backend. The event loop (`run_tui`) drives a `tokio::select!` over terminal key events and mpv audio events simultaneously, updating `App` state and re-rendering on every change.

**Tech stack:** Rust 2021 (stable), ratatui 0.29, crossterm 0.28, tokio 1, clap 4, serde_json, thiserror 2.

---

## Roadmap

This is **M0** — the bootstrap milestone. Each subsequent milestone ships independently:

| Milestone | Scope |
|---|---|
| **M0** ✅ | Workspace scaffold, CI, mpv IPC, local file playback, now-playing bar, help overlay |
| **M1** | SQLite library, local scanner, metadata, queue engine, shuffle/repeat |
| **M2** | `yt-dlp` integration, YouTube Music search, stream resolution, Now Playing screen |
| **M3** | Playlists, Liked Songs, history, JSON backup import/export, Spotify/YouTube import |
| **M4** | Lyrics — 16 providers, LRC/TTML/KRC parsers, word-level highlight, translation |
| **M5** | Download manager, ffmpeg tagging, offline-first playback |
| **M6** | 15-band EQ via mpv audio filters, presets, 8D, reverb, spatial, bit-perfect bypass |
| **M7** | Addon/OpenSubsonic/Jellyfin sources, JioSaavn, Monochrome lossless |
| **M8** | MPRIS D-Bus, desktop notifications, single-instance lock, WSL path detection |
| **M9** | Parity audit, `.deb`/`.rpm`/static binary packaging, release notes |

The design and full feature specification are in [`docs/superpowers/specs/2026-12-27-obsidian-music-tui.md`](docs/superpowers/specs/2026-12-27-obsidian-music-tui.md).

---

## Development

```bash
# Run all tests (requires mpv installed)
cargo test

# Check formatting
cargo fmt --check

# Lint
cargo clippy --all-targets -- -D warnings

# Build release binary
cargo build --release
```

CI runs on `ubuntu-latest` with mpv installed, so all smoke tests (including real mpv playback with `--ao=null`) run on every push.

### Error handling

| Situation | Behaviour |
|---|---|
| `mpv` not on `PATH` | Prints `mpv not found at …` and exits with code 1 |
| File argument does not exist | Prints `File not found: …` and exits with code 2 |
| Non-audio file loaded | mpv error appears in the status line; playback stops cleanly |
| Terminal smaller than 80×24 | Shows "Terminal too small" message; never panics |
| mpv crashes while playing | Status line shows "mpv disconnected" |

---

## License

[GNU General Public License v3.0](LICENSE)

This project is a terminal port of [Obsidian Music for Windows](https://github.com/RavaniRoshan/obsidian-music-windows), which is itself a derivative of [Varun7009/Obsidian-Music](https://github.com/Varun7009/Obsidian-Music) (Android). Both are GPL-3.0. Attribution is preserved in [NOTICE.md](NOTICE.md) where present.
