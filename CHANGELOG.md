# Changelog

All notable changes to `obsidian-music-tui` are documented here.

## [1.0.0] — 2026-12-27

M0–M9 complete release.

### Added

- **Core (`obsidian-core`)**: full domain models (`Playlist`, `PlaylistTrack`, `DownloadRecord`,
  `HistoryRecord`, `SearchHistoryRecord`, `LocalTrack`, `HomeShelf`/`HomeTrack`), 97 Android/Windows
  settings keys + 7 Linux/TUI keys with defaults, validation, normalization and migration-friendly JSON,
  queue engine with deterministic mulberry32 shuffle and session seed parity, repeat modes, bounded/
  continuous source rules, radio continuation helpers and checkpoint serialization, DSP configuration
  and mpv audio-filter chain builder, lyrics models and word/gap/background helpers.
- **Library (`obsidian-library`)**: Android Room v15-compatible SQLite schema (13 tables, version 1),
  repositories for playlists, liked songs, download folders, local tracks/folders, downloads, history,
  search history, home shelves/tracks, lyrics and stream caches, XDG path handling (including WSL
  detection and `/mnt/c/Users/<user>/Music` candidate), atomic `0600` settings store, recursive local
  scanner with lofty metadata/embedded cover extraction + ffprobe fallback, incremental mtime/size
  skipping, and Android/Windows JSON backup v1 export/import.
- **Sources (`obsidian-sources`)**: ranked `MusicSource` trait; quality tiers (Standard/High/Lossless/
  Hi-Res) and `is_better_quality`; TrackNormalizer and TrackMatcher ports; yt-dlp YouTube search,
  stream resolution, URL cache (4 h / 48 entries), expiry checks, range probes, radio up-next; JioSaavn
  search/details with pure-Rust DES-ECB decryption and 320 kbps rewrite; Monochrome quality definitions,
  fallback chains, FLAC STREAMINFO parser, session expiry helpers, challenge token exchange, catalog
  search and stream probing; Addon manifest detection/auto-identification for REST, OpenSubsonic and
  Jellyfin, search/stream clients and stream format inference; `SourceRegistry` and ranked `SourceResolver`
  with 1.5 s higher-rank grace and 10 s per-source budget.
- **Audio (`obsidian-audio`)**: mpv IPC extensions (absolute seek, pause, speed, audio filters, HTTP
  headers, audio device args), DSP application helpers, crossfade planner/equal-power gains/steps, and a
  dual-mpv `DualPlayer` implementation.
- **Lyrics (`obsidian-lyrics`)**: LRC, enhanced LRC, TTML (word timings, background vocals, skipped
  roles), KRC/YRC karaoke and provider JSON envelope parsers; 16 providers; concurrent repository with
  word-sync preference, in-memory LRU + SQLite cache, sidecar `.lrc`, and Google Translate batching
  (≤ 3200 chars, 2 parallel, sentinel markers).
- **Downloads (`obsidian-downloads`)**: 3-worker `DownloadManager`, streaming to `.staging`, artwork
  fetch, ffmpeg tagging/remuxing (MP3/FLAC/M4A/OGG/Opus, WebM→Ogg), atomic publish, `Title - Artist`
  filenames capped at 120 chars, cancelled/failed cleanup, download folder playlist integration,
  progress broadcasts, offline-first lookup.
- **Imports (`obsidian-imports`)**: YouTube link import (playlist/video), Spotify link import
  (embed `__NEXT_DATA__`, token extraction, GraphQL playlist pagination, YouTube matching), local folder
  → playlist import, and backup re-exports.
- **TUI (`obsidian-tui`)**: screens for Home, Search, Library (Playlists/Liked/Local/Downloads/History),
  Playlist, Queue, Now Playing, Lyrics, Equalizer, Sources, Settings and Help; downloads modal; input
  modals; full keybinding set; windowed list rendering; terminal artwork modes (`none`, `chafa`, `kitty`,
  `sixel`); MPRIS D-Bus service; `notify-send` notifications; single-instance Unix socket; backend
  service wiring and complete async event loop with queue playback, auto-advance, radio continuation,
  sleep timer, history recording after 20 s and checkpoint persistence.
- **CLI (`obsidian-cli`)**: interactive TUI entry plus headless `play`, `search`, `import`, `scan`,
  `export`, `sources`, `lyrics` and `monochrome-login` commands; first-run bootstrap; single-instance
  forwarding; `--mpv-path` and `--audio-device`.
- **M9**: parity audit (`docs/FEATURE_PARITY.md`), known limitations (`docs/LIMITATIONS.md`), embedded
  specification copy, `.deb` / `.rpm` packaging files, static musl build support, release notes and
  README update.

### Fixed

- `mpv` socket file is now always removed when the IPC actor exits (including abnormal mpv exits), not
  only after an explicit quit; `spawn_mpv_with_socket_path` is exposed for tests.
- Progress dot no longer jumps to the far right before the duration event arrives.
- `drive.rs` example no longer panics without CLI arguments.
- `end-file reason=stop` (emitted when replacing the current file) is now `AudioEvent::Stopped` instead of
  a natural EOF, preventing an accidental auto-advance when manually switching tracks.
- Live mpv smoke test now actually kills mpv externally to verify abnormal-exit socket cleanup.

## [0.1.0] — 2026-12-27

- M0: workspace scaffold, CI, mpv IPC controller, local file playback, now-playing bar, help overlay,
  GPL-3.0 LICENSE and NOTICE.
