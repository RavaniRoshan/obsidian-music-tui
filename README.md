# obsidian-music-tui

A keyboard-driven terminal music player for Linux and WSL, powered by [mpv](https://mpv.io).
Port of **Obsidian Music** to the terminal: local library, YouTube Music search and streaming,
ranked lossless sources, synced lyrics, downloads, playlists, imports/exports, 15-band EQ/DSP and
Linux desktop integration.

[![CI](https://github.com/RavaniRoshan/obsidian-music-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/RavaniRoshan/obsidian-music-tui/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
![Rust stable](https://img.shields.io/badge/rust-stable-orange.svg)
![Milestone](https://img.shields.io/badge/milestone-M0--M9%20complete-brightgreen.svg)

---

## Demo

```
obsidian-music-tui [Home] Search Library Queue Now Playing Lyrics Equalizer Sources Settings
Obsidian Music — keyboard-driven terminal player
Local tracks: 128  Playlists: 3  Downloads: 2  History: 17
Queue: 128 track(s)  shuffle: on  repeat: all  liked: yes

Local library
› Dreaming of Noise — Loscil  [4:56]
  Submers — Loscil  [4:56]
  Saudade — Loscil  [6:12]

▶ Dreaming of Noise — Loscil  ━━━━━━●━━━━━━━━━━━━━  1:23 / 4:56  🔊 70%
```

**Now Playing** (`f`):

```
                         Dreaming of Noise
                                Loscil
                               Submers
Source: local

━━━━━━━━━━━━●━━━━━━━━━━━━━━━━  1:23 / 4:56
Playing   Volume: 70%   Speed: 1.00×   Lossless
Up next: Submers — Loscil

f / Esc back   Space play/pause   ←/→ ±5s   Shift+←/→ ±30s   y lyrics
```

**Help overlay** (`?`) lists every keybinding; screens degrade gracefully below 80×24 with
`Terminal too small (need at least 80×24)`.

---

## What is implemented (M0–M9)

| Milestone | Scope |
|---|---|
| **M0** | Workspace scaffold, CI, mpv IPC controller (spawn/play/pause/seek/volume/events), local file playback, now-playing bar, help overlay |
| **M1** | Android/Windows-compatible SQLite schema and repositories, local scanner with tags + embedded artwork, queue engine (deterministic shuffle, repeat off/all/one, bounded/continuous types, checkpoint restore), queue screen, library screen with tabs |
| **M2** | `yt-dlp` search and stream resolution, search screen with filters, local-download priority and ranked source resolution, full Now Playing screen, history after 20 s of playback, radio continuation |
| **M3** | Playlist CRUD and reordering, Liked Songs, History, Android/Windows JSON backup v1 export/import, YouTube and Spotify playlist imports, local folder → playlist import |
| **M4** | LRC / enhanced LRC / TTML / KRC-YRC parsers, 16 lyrics providers, concurrent fetch with word-sync preference, translation (batched), lyrics cache, sidecar `.lrc`, word-level ANSI highlight |
| **M5** | Download manager with 3 concurrent workers, `.staging` → ffmpeg tagging + cover art → atomic publish, WebM→Ogg remux, filename cap, progress modal, download folder playlists, offline-first playback |
| **M6** | 15-band EQ via mpv filters, 8 built-in presets, pre/post gain + limiter, Analog Bass/Pultec, DBFB, Hi-Res shelf, 16-band PEQ, device profiles, 8D, reverb, spatial audio, crossfeed, surround, exciter, tube warmth, HDR dynamics, loudness, SBC conditioning, skip silence, bit-perfect bypass; Equalizer screen |
| **M7** | Addon protocols (REST / OpenSubsonic / Jellyfin) with auto-identification, JioSaavn (DES media URL) , Monochrome/Native Lossless (quality fallback, FLAC STREAMINFO parsing, token exchange), source ranking and health checks; Sources screen |
| **M8** | MPRIS D-Bus service, `notify-send` notifications, single-instance Unix socket, WSL detection and music-folder candidate, terminal artwork modes (`chafa` / Kitty / sixel / ASCII fallback), windowed list rendering |
| **M9** | Feature parity audit (`docs/FEATURE_PARITY.md`), known limitations (`docs/LIMITATIONS.md`), `.deb` / `.rpm` / static musl binary packaging, release notes |

The design specification is embedded at
[`docs/superpowers/specs/2026-12-27-obsidian-music-tui.md`](docs/superpowers/specs/2026-12-27-obsidian-music-tui.md).

---

## Requirements

- **mpv** on `PATH` (required). On Debian/Ubuntu/WSL: `sudo apt install mpv`.
- **yt-dlp** (required for YouTube search and streams; set `ytdlp_path` in settings if not on `PATH`).
- **ffmpeg** (required for download tagging/remuxing; set `ffmpeg_path` if needed).
- Optional: `ffprobe` (fallback when `ffmpeg -i` parsing is not enough), `chafa` (ANSI/sixel artwork),
  `notify-send` (desktop notifications), a D-Bus session bus (MPRIS).
- **Rust stable** to build from source (workspace pinned by `rust-toolchain.toml` to stable with
  rustfmt + clippy).

---

## Installation

### Prebuilt packages (M9)

Release artifacts are built by `scripts/package-linux.sh` into `dist/`:

```bash
# Debian / Ubuntu / WSL
sudo dpkg -i dist/obsidian-music-tui_1.0.0_amd64.deb

# Fedora / RHEL / openSUSE
sudo rpm -U dist/obsidian-music-tui-1.0.0-1.x86_64.rpm

# Portable static binary (no glibc dependency)
chmod +x dist/obsidian-music-tui-1.0.0-linux-x86_64-musl
./dist/obsidian-music-tui-1.0.0-linux-x86_64-musl
```

Expected runtime dependencies in packages: `mpv`; recommended: `yt-dlp`, `ffmpeg`, `chafa`,
`libnotify-bin`, `dbus-user-session`.

### From source

```bash
git clone https://github.com/RavaniRoshan/obsidian-music-tui
cd obsidian-music-tui
cargo build --release
./target/release/obsidian-music-tui /path/to/song.mp3
```

---

## Usage

### Interactive TUI

```
obsidian-music-tui [PATH] [--mpv-path <PATH>] [--audio-device <DEVICE>] [--no-single-instance]
```

| Argument | Description |
|---|---|
| `PATH` | Optional local audio file to play on startup (mp3, m4a, flac, ogg, opus, wav, aac, webm) |
| `--mpv-path` | Override the mpv binary (default: `mpv` on `PATH`) |
| `--audio-device` | Passed to mpv as `--audio-device=<DEVICE>` |
| `--no-single-instance` | Do not use the single-instance Unix socket |

Examples:

```bash
obsidian-music-tui ~/Music/song.flac
obsidian-music-tui --mpv-path /usr/bin/mpv
obsidian-music-tui   # start with restored queue / library
```

### Headless commands

```bash
obsidian-music-tui play ~/Music/song.flac
obsidian-music-tui search "blinding lights" --limit 10
obsidian-music-tui import "https://www.youtube.com/playlist?list=PL..."
obsidian-music-tui import "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"
obsidian-music-tui import ~/Music/Albums
obsidian-music-tui import backup.json
obsidian-music-tui scan
obsidian-music-tui export backup.json
obsidian-music-tui sources
obsidian-music-tui lyrics "Blinding Lights" --artist "The Weeknd"
obsidian-music-tui monochrome-login <SESSION_TOKEN>
```

### Keyboard shortcuts

| Key | Action |
|---|---|
| `Space` | Play / pause |
| `←` / `→` | Seek −5 s / +5 s (on Equalizer: adjust band ±0.5 dB) |
| `Shift+←` / `Shift+→` | Seek −30 s / +30 s |
| `↑` / `↓` | Volume +5% / −5% |
| `n` / `p` | Next / previous track (`n` in Library = new playlist; `p` in Equalizer = cycle preset) |
| `f` | Toggle full Now Playing screen |
| `y` | Toggle Lyrics screen |
| `l` | Like / unlike current track |
| `r` | Cycle repeat (off → all → one) |
| `s` | Toggle shuffle |
| `[` / `]` | Speed −/+ 0.05× (in Library: previous/next library tab) |
| `z` / `Z` | Sleep timer 15→30→60→off / sleep at end of track |
| `Tab` / `Shift+Tab` | Next screen (on Search: cycle filter; on Library: switch tab) / previous |
| `1`–`9` | Jump to Home, Search, Library, Queue, Now Playing, Lyrics, Equalizer, Sources, Settings |
| `j` / `k` | Move selection down / up |
| `Enter` | Play/open/toggle selected item |
| `a` / `A` | Add selected to queue / add selected to playlist (prompt) |
| `P` | Play selected next |
| `d` / `D` | Download selected track / download playlist |
| `x` | Remove selected from queue / playlist |
| `J` / `K` | Move queue / playlist item down / up |
| `e` | Rename playlist (Playlist screen) / edit setting value (Settings screen) |
| `w` | Toggle Downloads progress modal |
| `/` | Search YouTube Music |
| `i` | Import URL / folder / audio file / backup JSON |
| `S` | Scan local folders |
| `E` | Export backup JSON |
| `?` | Help overlay |
| `Esc` | Close modal / go back |
| `q` | Quit |

### Screens

- **Home** — library/queue summaries and the local library.
- **Search** — query input (`/`), filter cycle (`t` or `Tab`), results list.
- **Library** — tabs Playlists, Liked, Local, Downloads, History (`t`, `[` / `]`, or `Tab`).
- **Playlist** — tracks with play, queue, remove, reorder, rename, delete, download all.
- **Queue** — jump, reorder, remove; current track marker.
- **Now Playing** — full player with progress, speed, quality label, up-next, optional terminal artwork.
- **Lyrics** — provider badge, active-line highlight, word-level ANSI progress, background vocals dimmed,
  translation toggle (`t`).
- **Equalizer** — 15 bands, preset cycle, master toggle, bit-perfect toggle, live filter chain.
- **Sources** — ranked sources, health checks (`Enter`), addon toggle (`t`), add addon URL (`a`),
  Monochrome browser-token flow (`m`, opens `https://monochrome.st/challenge`).
- **Settings** — core settings with toggle/cycle (`Enter`), string/number editing (`e`), bit-perfect (`b`).
- **Help** — full keybinding reference.

---

## Data and configuration

XDG paths (overridable with environment variables):

| Data | Location |
|---|---|
| Config | `~/.config/obsidian-music-tui/settings.json` (`OBSIDIAN_CONFIG_DIR`) |
| SQLite | `~/.local/share/obsidian-music-tui/obsidian.db` (`OBSIDIAN_DATA_DIR`) |
| Cache / artwork | `~/.cache/obsidian-music-tui/` (`OBSIDIAN_CACHE_DIR`) |
| Downloads | `~/Music/Obsidian/` by default, or `download_directory` (`OBSIDIAN_DOWNLOADS_DIR`) |
| Queue checkpoint | `<data>/queue_checkpoint.json` |
| Single-instance socket | `<data>/instance.sock` |

`settings.json` uses the Android/Windows setting key names (97 keys, including `audio_quality_wifi`,
`bit_perfect_mode`, `crossfade_enabled`, `band_gains`, `peq_bands`, `lyrics_sources`,
`download_quality`, `addon_sources_json`, `monochrome_session_token`, …) plus Linux-specific keys
(`mpv_path`, `ytdlp_path`, `ffmpeg_path`, `mpris_enabled`, `notifications_enabled`,
`terminal_artwork_mode`, `single_instance`). The file is written atomically with mode `0600`.
Unknown keys set through the API are rejected with `Unknown setting: …`; loading a partial Android
settings file merges missing keys with defaults.

The SQLite database mirrors Android Room v15 (`SCHEMA_VERSION = 1`) with 13 tables:
`playlists`, `playlist_tracks`, `tracks`, `playlist_track_cross_ref`, `downloads`, `history`,
`search_history`, `home_shelves`, `home_tracks`, `local_tracks`, `local_folders`, `lyrics_cache`,
`stream_cache`.

### WSL notes

- WSL is detected from `/proc/version`; `/mnt/c/Users/<user>/Music` is offered as a library folder.
- If audio fails, configure PulseAudio/WSLg:
  ```bash
  export PULSE_SERVER=unix:/mnt/wslg/PulseServer
  mpv --audio-device=help   # list devices
  obsidian-music-tui --audio-device <device>
  ```
- Windows Music folders can be exported with `import` or added through `local_folders`.

---

## Sources

Ranking (Android `SourceKind.rank`): **Addon (0) → Monochrome (1) → JioSaavn (2) → YouTube (3)**.

- **Local / Downloaded** — resolved before any network lookup; local files play directly, completed
  downloads are served from disk.
- **Addon** — auto-identifies `/manifest.json`, base URL, `/info`, `/health`, OpenSubsonic
  `/rest/ping.view`, Jellyfin `/System/Info/Public`, or a `/search?q=test` probe. Configured in
  `addon_sources_json`; supports REST, OpenSubsonic and Jellyfin search/stream requests and custom headers.
- **Monochrome / Native Lossless** — quality tiers and fallback chains
  (`HI_RES_LOSSLESS` → `LOSSLESS` → `HIGH` → `LOW`, Dolby Atmos chain when enabled), FLAC STREAMINFO
  parsing, listen/default URL probing. Verification uses the browser challenge at
  `https://monochrome.st/challenge`; paste the token in the Sources screen (`m`) or with
  `monochrome-login`.
- **JioSaavn** — public web API search/details, pure Rust DES-ECB media URL decryption, 320 kbps
  rendition rewrite, 3-failure / 45 s cooldown.
- **YouTube** — `yt-dlp` search (`ytsearchN:`), stream resolution (`-J`, bestaudio), 4 h / 48-entry
  cached URLs with expiry safety margin, optional range probe; `RD<id>` radio continuation.

## Lyrics

16 providers (priority order): `LRC_RED`, `BINI_LYRICS`, `BETTER_LYRICS`,
`BETTER_LYRICS_PORTATO`, `PAXSENIX`, `PAXSENIX_SPOTIFY`, `PAXSENIX_MUSIXMATCH`, `LYRICS_PLUS`,
`UNISON`, `YOUTUBE_TRANSCRIPT`, `YOUTUBE_MUSIC`, `MEGALOBIZ` (hidden), `KUGOU`, `LRCLIB`,
`MUSIXMATCH`, `GENIUS`.

- Parsers: LRC, enhanced LRC (inline `<mm:ss.xx>` word stamps), TTML (word timings, `x-bg`
  background vocals, skipped translation/romanization roles), KRC/YRC karaoke, provider JSON
  envelope unwrapping, sidecar `.lrc`.
- Model helpers: word runs, instrumental gaps, background vocal extraction, active line binary
  search, revealed character count for word-level progress.
- Fetching all enabled providers concurrently, preferring the first word-synced result when
  `prioritize_syllable_sync` is enabled, falling back to line-synced; in-memory LRU (48) +
  `lyrics_cache`; translation through `translate.googleapis.com` in batches ≤ 3200 chars, 2 parallel
  requests, sentinel markers.

## Downloads

The download manager resolves the stream at `download_quality`, streams into
`<downloads>/.staging/`, fetches cover art from the track thumbnail, embeds metadata + cover with
ffmpeg (`-c copy`; MP3 ID3v2.3, FLAC, M4A/ipod, OGG/Opus; WebM→Ogg/Opus with no-artwork fallback),
then atomically renames into `<downloads>/<folder>/<Title - Artist>.<ext>`. Up to 3 concurrent
downloads; filenames are sanitized and capped at 120 characters; tracks are inserted into the
`downloads` table and the download folder playlist (`Downloads` or the playlist name). A completed
download is always preferred for playback before online source lookup. Progress events are shown in
the Downloads modal (`w`) and in Library → Downloads.

## DSP / Equalizer mapping

| Control | mpv / ffmpeg filter |
|---|---|
| 15-band EQ (25 Hz–16 kHz, Q 1.4) | 15 × `equalizer=f=<hz>:t=q:w=1.4:g=<db>` |
| 16-band PEQ | `equalizer` per enabled non-zero band |
| Pre-gain / post-gain | `volume=<db>dB` |
| Limiter | `alimiter=limit=0.95:level=false` |
| Analog Bass / Pultec boost + cut | `bass` low-shelf + `equalizer` cut at 20/30/60/100 Hz |
| Dynamic Bass (DBFB) | `bass` +3 dB (Normal) / +6 dB (High) at 80 Hz |
| Hi-Res mode | `highshelf=f=12000:g=2.5` |
| 8D audio | `apulsator=hz=<speed>:amount=<depth>` |
| Reverb | `aecho` derived from room/damping/mix |
| Spatial audio | `stereotools=delay=<ms>` |
| Crossfeed | `crossfeed=strength=<strength>:range=0.5` |
| Surround+ | `extrastereo=m=<width>` (1.3/1.5/1.8) |
| Harmonic exciter / Tube warmth | `asoftclip` (`atan` / `tanh`) |
| HDR dynamics | `acompressor` |
| Loudness contour | `bass` + `treble` shelves |
| SBC conditioning | 15-band conditioning curve |
| Skip silence | `silenceremove` |
| Bit-perfect mode | no filters, mpv volume pinned to 100% |

Full filter details live in `crates/obsidian-core/src/dsp.rs`; the mapper is
`build_mpv_audio_filters`.

---

## Architecture

Workspace crates (spec §5):

```
crates/
├── obsidian-core/       # domain models, settings (defaults/validation), queue engine, DSP config, lyrics models
├── obsidian-audio/      # mpv IPC controller, mpv DSP filter application, crossfade planner + dual player
├── obsidian-library/    # XDG paths, settings JSON store, SQLite schema/repositories, local scanner, backup v1
├── obsidian-sources/    # MusicSource trait, quality tiers, TrackMatcher/TrackNormalizer, YouTube/yt-dlp,
│                          # JioSaavn (DES), Monochrome, Addon (REST/OpenSubsonic/Jellyfin), registry + resolver
├── obsidian-lyrics/     # LRC/enhanced LRC/TTML/KRC parsers, 16 providers, repository/cache, translation
├── obsidian-downloads/  # ffmpeg tagger/remuxer, 3-worker DownloadManager, progress events
├── obsidian-imports/    # YouTube/Spotify/folder imports, backup re-exports
├── obsidian-tui/        # App state/key handling, ratatui renderer (all screens), backend wiring, event loop,
│                          # MPRIS, notifications, single-instance, terminal artwork
└── obsidian-cli/        # `obsidian-music-tui` binary (clap CLI + TUI entry)
```

Audio flows through mpv: the TUI connects to `mpv --idle --input-ipc-server=<socket>` over a
Unix socket and sends JSON IPC commands (`loadfile`, `pause`, `seek`, `set_property volume/speed/af`).
The player observes `time-pos`, `duration`, `pause`, `cache-buffering-state`, and `end-file`
(`eof`/`error`/`stop` are distinguished so replacing a track does not trigger auto-advance).

---

## Development and testing

```bash
# Run all tests (unit + integration; uses mock servers and real mpv with --ao=null when available)
CARGO_TARGET_DIR=/tmp/obsidian-tui-build cargo test

# Formatting and lints
cargo fmt --check
cargo clippy --all-targets -- -D warnings

# Release build
cargo build --release

# Build .deb, .rpm and static musl binary into dist/
scripts/package-linux.sh
```

Test suite covers all 9 crates (~320 tests): core domain/queue/settings/DSP/lyrics models,
library schema/scanning/backup, source adapters/resolver with mock HTTP servers and fake yt-dlp,
lyrics parsers/providers/repository/translation, downloads with real ffmpeg tagging, imports,
TUI screens/keybindings/render snapshots, and CLI headless commands. Live third-party tests are
not part of CI because external services are rate-limited.

---

## Documentation

| File | Content |
|---|---|
| [`docs/superpowers/specs/2026-12-27-obsidian-music-tui.md`](docs/superpowers/specs/2026-12-27-obsidian-music-tui.md) | Full architecture and milestone specification |
| [`docs/FEATURE_PARITY.md`](docs/FEATURE_PARITY.md) | M9 parity audit vs the Windows app |
| [`docs/LIMITATIONS.md`](docs/LIMITATIONS.md) | Known limitations and approximations |
| [`docs/RELEASE_NOTES_v1.0.0.md`](docs/RELEASE_NOTES_v1.0.0.md) | v1.0.0 release notes |
| [`CHANGELOG.md`](CHANGELOG.md) | Version history |
| [`NOTICE.md`](NOTICE.md) | Attribution and third-party components |

---

## License

[GNU General Public License v3.0](LICENSE)

This project is a terminal port of [Obsidian Music for Windows](https://github.com/RavaniRoshan/obsidian-music-windows),
which is itself a derivative of [Varun7009/Obsidian-Music](https://github.com/Varun7009/Obsidian-Music) (Android).
Both are GPL-3.0. Attribution is preserved in [`NOTICE.md`](NOTICE.md).
