# obsidian-music-tui v1.0.0 — M0–M9

First complete release of the terminal port of Obsidian Music, covering milestones **M0 through
M9** from the design specification
([`docs/superpowers/specs/2026-12-27-obsidian-music-tui.md`](superpowers/specs/2026-12-27-obsidian-music-tui.md)).

## Highlights

- **Local library** — recursive local scan with tag + embedded cover extraction (`lofty`, `ffprobe`
  fallback), incremental rescans, Android/Windows-compatible SQLite schema (13 tables).
- **Playback via mpv IPC** — local files, HTTP streams, with correct `eof`/`error`/`stop` event
  distinction, queue checkpointing and deterministic no-repeat shuffle cycles.
- **YouTube Music** — search and stream resolution through `yt-dlp`, with `RD` radio continuation.
- **Ranked lossless sources** — Addon (REST / OpenSubsonic / Jellyfin), Monochrome / Native
  Lossless, JioSaavn (pure-Rust DES), YouTube; quality tiers, matcher, higher-rank grace window and
  per-source budget, mock-tested adapters.
- **Lyrics** — 16 providers, LRC / enhanced LRC / TTML / KRC-YRC / provider JSON parsers, word-level
  highlighting, translation batching, cache and `.lrc` sidecars.
- **Downloads** — 3 concurrent workers, staging → ffmpeg tagging + cover art → atomic publish,
  WebM→Ogg remux, download folder playlists, offline-first playback, progress modal.
- **Imports/exports** — Android/Windows backup JSON v1, YouTube links, Spotify links, local folders.
- **DSP / EQ** — 15-band equalizer, 8 presets, pre/post gain + limiter, Analog Bass/Pultec, DBFB,
  Hi-Res shelf, 16-band PEQ, device profiles, 8D, reverb, spatial audio, crossfeed, surround,
  exciter, tube warmth, HDR dynamics, loudness, SBC conditioning, skip silence and bit-perfect bypass
  mapped to mpv audio filters.
- **Linux integration** — MPRIS D-Bus service, `notify-send` notifications, single-instance Unix
  socket, WSL detection, terminal artwork modes (`chafa`, Kitty, sixel, ASCII fallback), XDG paths,
  `0600` settings file.
- **TUI and CLI** — multi-screen ratatui interface and headless commands (`play`, `search`, `import`,
  `scan`, `export`, `sources`, `lyrics`, `monochrome-login`).

## Install

```bash
# Debian / Ubuntu / WSL
sudo dpkg -i obsidian-music-tui_1.0.0_amd64.deb

# Fedora / RHEL / openSUSE
sudo rpm -U obsidian-music-tui-1.0.0-1.x86_64.rpm

# Static binary (no glibc dependency)
chmod +x obsidian-music-tui-1.0.0-linux-x86_64-musl
./obsidian-music-tui-1.0.0-linux-x86_64-musl
```

Runtime requirements: `mpv`; recommended `yt-dlp`, `ffmpeg`, `chafa`, `notify-send`, D-Bus session
bus for MPRIS.

## Usage

```bash
obsidian-music-tui /path/to/song.mp3
obsidian-music-tui search "blinding lights" --limit 10
obsidian-music-tui import "https://www.youtube.com/playlist?list=..."
obsidian-music-tui export backup.json
```

Key bindings: `Space` play/pause, `←/→` ±5 s, `Shift+←/→` ±30 s, `↑/↓` volume, `n/p` next/previous,
`f` Now Playing, `y` lyrics, `l` like, `r` repeat, `s` shuffle, `Tab`/`1-9` screens,
`j/k` + `Enter` lists, `a/A/P` queue/playlist/play-next, `d/D` download, `w` downloads modal,
`/` search, `i` import, `S` scan, `E` export, `z/Z` sleep timer, `?` help, `q` quit.

## Docs

- [`docs/FEATURE_PARITY.md`](FEATURE_PARITY.md) — M9 parity audit vs the Windows app
- [`docs/LIMITATIONS.md`](LIMITATIONS.md) — known limitations, DSP approximations, WSL notes
- [`README.md`](../README.md) — full usage, configuration and architecture

## License

GNU General Public License v3.0 — see [`LICENSE`](../LICENSE) and [`NOTICE.md`](../NOTICE.md).
