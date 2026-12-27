# M9 feature parity audit

This audit compares the terminal implementation (`obsidian-music-tui`, v1.0.0) against the Windows
reference app (`/home/shiva/Music/obsidian-music-windows`) and its feature map
(`docs/FEATURE_MAP_FULL.md`). Status legend:

- **Implemented** — behavior available through the TUI and/or CLI, covered by automated tests.
- **Adapted** — equivalent Linux/terminal mechanism instead of the Windows mechanism.
- **Simplified** — working subset; details in `docs/LIMITATIONS.md`.
- **Not implemented** — documented limitation (no fake stubs).

## Spec §3 feature parity matrix

| Area | Windows behaviour | TUI implementation | Status |
|---|---|---|---|
| Local library | Recursive scan of Music, metadata, artwork cache | `obsidian-library` scanner (lofty tags + embedded cover, ffprobe fallback, incremental mtime/size, XDG cache) | Implemented |
| YouTube Music search | Search, filters, suggestions, top match | `obsidian-sources::YouTubeClient` via `yt-dlp` (`ytsearchN:`), Search screen with All/Songs/Albums/Artists/Playlists filter cycle, mock-tested | Adapted (no suggestions) |
| Playback queue | Shuffle cycle, repeat off/all/one, reorder, remove, play-next | `obsidian-core::QueueState` + `queue.rs` (exact mulberry32/session seed parity), Queue screen with jump/reorder/remove, `P` play-next, checkpoint persistence | Implemented |
| Now playing | Full player overlay, seek, transport, like, download, queue | Full Now Playing screen with progress, transport, speed, bitrate, up-next; now-playing bar on all screens | Implemented |
| Playlists | Create, rename, delete, add/remove tracks, download | Playlist CRUD, add/remove/reorder, download playlist, Liked Songs special playlist, Library tabs | Implemented |
| Liked Songs / History | Dedicated screens; history after 20 s | Liked tab + `l` toggle; History tab recorded after 20 s of playback | Implemented |
| Sources | Ranked Addon → Monochrome → JioSaavn → YouTube | `SourceRegistry` rank order, Addon REST/OpenSubsonic/Jellyfin, Monochrome, JioSaavn, YouTube; Sources screen with health checks and toggles | Implemented |
| Quality ladder | Standard / High / Lossless / Hi-Res | `AudioQualityTier` (1–4), `is_better_quality`, ranked racing, preview/manifest/short/low-bitrate validation | Implemented |
| Lyrics | 16 providers, LRC/TTML/KRC, translation, cache | `obsidian-lyrics`: all 16 provider keys, LRC/enhanced LRC/TTML/KRC/provider JSON parsers, translation batching, SQLite + LRU cache, sidecar `.lrc`, word-level ANSI highlight | Implemented |
| Downloads | Quality select, 3 workers, tags, cover art, offline-first | `obsidian-downloads`: semaphore(3), staging, ffmpeg tagging (MP3/FLAC/M4A/OGG/Opus, WebM→Ogg/Opus), artwork fetch, atomic publish, 120-char filenames, progress modal, offline-first lookup | Implemented |
| EQ / DSP | 15-band EQ, presets, 8D, reverb, spatial, crossfeed, exciter, bit-perfect | `obsidian-core::dsp` + mpv `af` chain: 15-band equalizer, 8 presets, pre/post gain, limiter, analog bass/Pultec, DBFB, Hi-Res shelf, 16-band PEQ, 8D apulsator, aecho reverb, stereotools spatial/crossfeed, extrastereo surround, asoftclip exciter/warmth, compressor, loudness, skip silence, bit-perfect bypass; Equalizer screen | Implemented (approximated filters) |
| Crossfade / sleep timer | Dual-element crossfade; duration or end-of-track timer | `obsidian-audio::DualPlayer` + equal-power planner implemented and live-tested; sleep timer (15/30/60 s with `z`, end-of-track with `Z`) wired in TUI | Crossfade engine implemented; normal playback uses single mpv (see LIMITATIONS) |
| Imports / exports | Android-compatible JSON v1; Spotify/YouTube playlist import | `obsidian-imports`: backup v1 export/import (exact Android schema), YouTube playlist/video via yt-dlp, Spotify embed + GraphQL scrape with YouTube matching, folder → playlist | Implemented |
| YouTube account | Embedded login, cookie-backed library sync | Not implemented; yt-dlp runs anonymously | Not implemented (documented) |
| Radio continuation | Appends YouTube up-next tracks when a queue ends | `yt-dlp` RD mix continuation for SEARCH/HOME_FEED/SINGLE_TRACK/DISCOVER/PLAYLIST/REMOTE_PLAYLIST per `can_continue_with_radio`, tested with fake yt-dlp | Implemented |
| Dolby Atmos | E-AC-3 via ffmpeg → WAV transcode | mpv/ffmpeg plays E-AC-3 natively; downloads fall back from Atmos to standard YouTube audio | Adapted |
| Shell integration | Tray, media keys, taskbar, notifications | MPRIS D-Bus service (`mpris-server`), `notify-send` notifications, single-instance Unix socket, no tray | Adapted |
| Artwork | Cached cover images in UI | `chafa` ANSI/sixel, Kitty graphics protocol, ASCII placeholder; disabled by default | Implemented (optional) |

## Windows feature map areas (A–N)

| Area | Status in TUI | Notes |
|---|---|---|
| A. Catalogue, search & discovery | Simplified | YouTube search via yt-dlp with filter labels; no suggestions, top-match card, home shelves, artist/album pages or Discover feed |
| B. Playback | Implemented / simplified | mpv IPC controller, local + HTTP streams, queue types, deterministic shuffle, repeat modes, queue checkpoint, history after 20 s, sleep timer, speed, bit-perfect; dual-player crossfade not wired into event loop |
| C. Library, playlists, downloads, imports | Implemented | Exact Android/Windows SQLite schema (13 tables), Liked Songs, download folders, history, backup v1, YouTube/Spotify/folder imports; custom covers/sort/favourite artists not implemented |
| D. Lyrics | Implemented | All 16 provider keys, parsers, background vocals, instrumental gaps, word runs, query cleaning, translation batching, cache, sidecar `.lrc`; single terminal style |
| E. DSP / EQ | Implemented (approximations) | All major controls mapped to mpv filters; see README DSP mapping table and LIMITATIONS |
| F. Sources & accounts | Implemented / account missing | Addon, Monochrome, JioSaavn, YouTube ranked resolver; no YouTube sign-in |
| G. Integrations & extras | Simplified | MPRIS, notifications, single instance, WSL detection, terminal artwork; no Spotify Canvas, shows, best-part story card |
| H. UI / Windows shell | Adapted | Ratatui multi-screen TUI with keyboard navigation, help overlay, 80×24 guard, modals; no mouse or tray |
| I. Settings | Implemented | 97 Windows/Android keys + 7 Linux keys, defaults, validation, normalization, migration-friendly JSON, Settings screen and config file |
| J. Performance, reliability & security | Implemented | Settings file mode 0600, IPC validators (M0), list windowing, incremental scan, cancellable downloads; bundled SQLite |
| K. Remaining not-ported items | Documented | Widgets, Android Auto, lock-screen, Instagram share, APK updater, haptics, storage permissions, battery prompt, speech search |
| L. YouTube account | Not implemented | See LIMITATIONS |
| M. Known issues / follow-ups | Addressed / documented | M0 review findings fixed (socket leak, progress dot, drive.rs panic, stop-vs-eof auto-advance); limitations documented |
| N. Self-reliance & lifecycle | Implemented | First-run bootstrap (Liked Songs, Downloads folder, Music folder auto-detect incl. WSL candidate), XDG paths |

## Testing coverage

| Layer | Tests |
|---|---|
| Domain / queue / settings / DSP | `obsidian-core`: 38 unit/integration tests (queue parity vectors, settings round-trip/validation, DSP chain, lyrics models) |
| Library / persistence | `obsidian-library`: 29 tests (schema tables/version, playlist/liked/download/history/cache CRUD, scanner tag+cover extraction, settings file permissions, backup v1 round-trip) |
| Sources | `obsidian-sources`: 88 tests (quality tiers, TrackMatcher/TrackNormalizer ports of the Windows test suite, DES vectors, JioSaavn, Monochrome, Addon manifests/clients with mock HTTP servers, ranked resolver grace/budget, yt-dlp mock script) |
| Lyrics | `obsidian-lyrics`: 44 tests (TTML/enhanced LRC/KRC/provider envelopes, provider scoring/helpers, repository priority/cache/forceSource/sidecar, translation batching + mock HTTP server) |
| Downloads / tagging | `obsidian-downloads`: 15 tests (filename/extension/quality helpers, real ffmpeg tagging of MP3/FLAC/M4A/WebM→Ogg with cover + probe verification, end-to-end mock addon download) |
| Imports | `obsidian-imports`: 19 tests (YouTube/Spotify URL parsing, embed/track parsing, token extraction, mock Spotify import, mock yt-dlp YouTube import, folder import) |
| Audio | `obsidian-audio`: 19 tests (parser/clamp, crossfade plans/gains, DSP filter generation, live mpv `--ao=null` smoke tests including DSP chain acceptance, abnormal-exit socket cleanup, dual-player crossfade) |
| TUI | `obsidian-tui`: 65 tests (15 M0 App/render tests, 16 unit tests for artwork/notifications/single-instance/MPRIS, 34 screen/keybinding/render tests) |
| CLI | `obsidian-cli`: 8 tests (help/usage, missing file/mpv exit codes, headless import/export round-trip, yt-dlp search, folder import + scan, sources listing) |
