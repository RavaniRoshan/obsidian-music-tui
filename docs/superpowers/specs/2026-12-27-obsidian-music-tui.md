# Obsidian Music TUI — Implementation Plan

## 1. Overview

This plan describes a terminal-based music player (`obsidian-music-tui`) that reproduces the functionality of Obsidian Music for Windows in a keyboard-driven TUI. The Windows app is an Electron/React port of the Android app and already defines a clear feature set: local library, YouTube Music catalogue, ranked lossless sources, synced lyrics, downloads, playlists, history, EQ/DSP, and Android-compatible backup formats. The terminal player will keep that behaviour while replacing the GUI surfaces with TUI screens, and replacing Windows shell integration with Linux/WSL-appropriate mechanisms.

The target runtime is Ubuntu, other Linux distributions, and WSL. The player should feel native in a terminal: single binary, fast startup, predictable keys, mouse-optional, and usable over SSH.

---

## 2. Goals and non-goals

### Goals

1. **Feature parity with the Windows player’s core music experience** — library, search, playback, queue, playlists, liked songs, history, downloads, lyrics, sources, EQ/DSP, imports/exports.
2. **Terminal-first UX** — all primary actions reachable by keyboard; optional mouse support; layouts that work at 80×24 and scale to large terminals.
3. **Linux/WSL audio and integration** — play through PipeWire/PulseAudio; optionally expose MPRIS so desktop media controls work; use desktop notifications where available.
4. **Data compatibility** — keep the SQLite schema and JSON backup format compatible with the Android/Windows apps so existing libraries can be imported.
5. **Offline-first** — local files and completed downloads are playable without network; streaming sources are optional.

### Non-goals

- Recreating the Electron/React UI or Windows-specific shell integration (tray, taskbar buttons, media keys) as-is. These are replaced by MPRIS, notifications, and terminal keybindings.
- Android-only surfaces already marked “Not ported” in the Windows app: widgets, Android Auto, lock-screen controls, Instagram story export, haptics, Wi-Fi-only download enforcement.
- True bit-perfect WASAPI/ASIO output. Linux bit-perfect audio depends on the user’s PipeWire/ALSA configuration; the TUI can bypass its own DSP chain but cannot guarantee exclusive hardware access.
- Full visual parity of animated lyrics. Word-level highlighting is supported, but fluid canvas animations are simplified to ANSI styling.

---

## 3. Feature parity matrix

| Area | Windows behaviour | TUI implementation | Priority |
|---|---|---|---|
| Local library | Recursive scan of `Music`, metadata, artwork cache | Same scanner; artwork optional via `chafa`/ANSI fallback | P0 |
| YouTube Music search | Search, filters, suggestions, top match | Search screen with `/` input and filter tabs; results as selectable list | P0 |
| Playback queue | Shuffle cycle, repeat off/all/one, reorder, remove, play-next | Queue modal with `J/K` reorder, `x` remove, `Enter` jump | P0 |
| Now playing | Full player overlay, seek, transport, like, download, queue | Full-screen “Now Playing” view with progress bar and transport keys | P0 |
| Playlists | Create, rename, delete, add/remove tracks, download | Library → Playlists; detail screen with actions menu | P0 |
| Liked Songs / History | Dedicated screens; history after 20 s | Library tabs; history threshold preserved | P0 |
| Sources | Ranked Addon → Monochrome → JioSaavn → YouTube | Sources settings screen; ranked list; health check | P1 |
| Quality ladder | Standard / High / Lossless / Hi-Res | Same quality tiers; source race and fallback logic | P1 |
| Lyrics | 16 providers, LRC/TTML/KRC, translation, cache | Lyrics pane; current-line highlight; word-level ANSI sweep; translation line | P1 |
| Downloads | Quality select, 3 workers, tags, cover art, offline-first | Download manager modal; `ffmpeg` tagging; same staging flow | P1 |
| EQ / DSP | 15-band EQ, presets, 8D, reverb, spatial, crossfeed, exciter, bit-perfect | mpv audio-filter chain; EQ screen with sliders; preset file | P1 |
| Crossfade / sleep timer | Dual-element crossfade; duration or end-of-track timer | Dual mpv instances or mpv crossfade; timer modal | P1 |
| Imports/exports | Android-compatible JSON v1; Spotify/YouTube playlist import | Same JSON schema; import screen with URL/file input | P2 |
| YouTube account | Embedded login, cookie-backed library sync | Browser-based cookie import or device flow; library sync optional | P2 |
| Radio continuation | Appends YouTube up-next tracks when a queue ends | Same logic via catalogue client | P2 |
| Dolby Atmos | E-AC-3 via `ffmpeg` → WAV transcode | Same transcode path; note seeking limitations | P2 |
| Shell integration | Tray, media keys, taskbar, notifications | MPRIS D-Bus service; `notify-send`; no tray | P2 |
| Artwork | Cached cover images in UI | Optional terminal image rendering; text fallback | P3 |

---

## 4. Technology choices

| Layer | Choice | Rationale |
|---|---|---|
| Language | **Rust** | Single static-ish binary, strong async ecosystem, good TUI crates, memory safety for long-running audio/network code. |
| TUI | **ratatui + crossterm** | Mature, immediate-mode rendering, testable with `TestBackend`, works over SSH. |
| Async runtime | **tokio** | Required for concurrent source races, downloads, lyrics fetching, and UI event handling. |
| Audio playback | **libmpv** (or `mpv` IPC) | Handles local files, HTTP streams, ffmpeg demuxing, seeking, and audio filters. Much less work than writing a decoder pipeline. |
| Database | **SQLite via `rusqlite` or `sqlx`** | Matches existing schema; easy migration and backup compatibility. |
| HTTP | **reqwest** | Source APIs, lyrics providers, imports. |
| Serialization | **serde / serde_json** | Settings, backups, provider payloads. |
| YouTube streams | **`yt-dlp` sidecar** | Proven extraction path already used by the Windows app; avoids reimplementing YouTube’s player challenges. |
| YouTube catalogue | Native InnerTube client **or optional `ytmusicapi` sidecar** | Start with `yt-dlp` search; add catalogue browsing in a later phase. |
| Media tagging / transcode | **`ffmpeg` sidecar** | Same approach as Windows TagWriter and Atmos transcode. |
| CLI | **clap** | Headless commands (`play`, `search`, `import`) and TUI entry. |
| Notifications / MPRIS | **notify-rust**, **mpris-server** | Linux desktop integration without a tray. |

The Windows app relies on `yt-dlp.exe`, `ffmpeg-static`, and SQLite. The TUI should use system `yt-dlp` and `ffmpeg` on Linux, with a startup check and clear error if missing.

---

## 5. Architecture

```
┌──────────────────────────────────────────────────────────────┐
│                        TUI process                           │
│  ratatui screens / widgets / key handling / event loop        │
└───────────────┬──────────────────────────────────────────────┘
                │ AppCommand / AppEvent (tokio channels)
┌───────────────▼──────────────────────────────────────────────┐
│                        App core                              │
│  state store · queue engine · playback controller · settings  │
│                                                              │
└───────────────┬──────────────────────────────────────────────┘
                │ service traits
┌───────────────▼──────────────────────────────────────────────┐
│                       Services                               │
│  library · source resolver · lyrics · downloads · imports     │
│  history · playlists · DSP presets · backup                   │
└───────────────┬──────────────────────────────────────────────┘
                │ infrastructure traits
┌───────────────▼──────────────────────────────────────────────┐
│                    Infrastructure                            │
│  SQLite repositories · mpv IPC · HTTP clients · sidecars      │
│  filesystem scanner · MPRIS · notifications                   │
└──────────────────────────────────────────────────────────────┘
```

### Recommended crate layout

```
obsidian-music-tui/
├── Cargo.toml                  # workspace
├── crates/
│   ├── obsidian-core/          # domain types, queue, settings, traits
│   ├── obsidian-audio/         # mpv controller, DSP chain, crossfade
│   ├── obsidian-sources/       # source adapters and resolver
│   ├── obsidian-library/       # scanner, SQLite repos, playlists
│   ├── obsidian-lyrics/        # providers, parsers, cache, translation
│   ├── obsidian-downloads/     # download manager, tagger
│   ├── obsidian-imports/       # backup, Spotify/YouTube import
│   ├── obsidian-tui/           # ratatui app, screens, widgets
│   └── obsidian-cli/           # binary entry point
├── migrations/                 # SQL schema versions
├── tests/                      # integration and TUI snapshot tests
└── docs/
```

This separation keeps the TUI thin and makes the same core reusable for a future headless daemon or web UI.

---

## 6. Core data model

The SQLite schema should mirror the existing Android Room v15 tables and desktop-only additions so that backups and databases remain interoperable.

### Core tables

- `playlists(id, name, cover_path, created_at, updated_at)`
- `playlist_tracks(playlist_id, track_id, position)`
- `tracks(id, title, artist, album, duration_ms, source_kind, source_id, artwork_path, isrc, ...)`
- `local_tracks(id, path, title, artist, album, duration_ms, artwork_path, ...)`
- `local_folders(id, path, added_at)`
- `downloads(id, track_id, file_path, quality, status, progress, created_at)`
- `history(id, track_id, played_at, position_ms)`
- `search_history(query, searched_at)`
- `lyrics_cache(track_key, provider, payload, fetched_at)`
- `stream_cache(track_id, url, headers_json, expires_at)`
- `home_shelves`, `home_tracks` for catalogue cache.

### Domain types

```rust
struct Track {
    id: TrackId,
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<Duration>,
    source: SourceKind,
    source_id: String,
    artwork: Option<PathBuf>,
    isrc: Option<String>,
}

enum SourceKind { Local, Addon, Monochrome, JioSaavn, YouTube, Downloaded }
```

Use `TrackId` as a stable string hash of source + source ID so that the same song from different sources can be matched and deduplicated.

---

## 7. TUI design

### 7.1 Layout

Default layout at ≥100 columns:

```
┌ Obsidian Music ──────────────────────────────────────────────┐
│ Home  Search  Library  Playlists  Liked  History  Settings   │
├───────────────┬──────────────────────────────────────────────┤
│ Sidebar       │ Main pane                                    │
│               │                                              │
│ Home shelves  │ Search results / playlist / lyrics / queue   │
│               │                                              │
├───────────────┴──────────────────────────────────────────────┤
│ ▶ Title — Artist   ━━━━━●━━━━━━  1:23 / 4:56   🔊 70%     │
└──────────────────────────────────────────────────────────────┘
```

At narrow widths, collapse the sidebar into a tab bar. The now-playing bar is always visible except on the full Now Playing screen.

### 7.2 Screens

| Screen | Contents | Key actions |
|---|---|---|
| **Home** | Catalogue shelves, recently played, downloaded playlists, local library shortcut | `Enter` play, `a` add to queue, `/` search |
| **Search** | Query input, filters (All/Songs/Albums/Artists/Playlists), results | `Tab` cycle filters, `Enter` play, `a` queue |
| **Library** | Tabs: Playlists, Liked, Local, Downloads, History | `Tab` switch tabs, `n` new playlist |
| **Playlist detail** | Track list, play/shuffle, rename/delete, download all | `e` rename, `d` delete, `D` download |
| **Now Playing** | Large title, progress, transport, lyrics/queue switch | `Space` play/pause, `←/→` seek |
| **Queue** | Reorderable list, current track marker | `J/K` move, `x` remove, `Enter` jump |
| **Settings** | Appearance, playback, downloads, lyrics, DSP, sources | `Enter` edit, `Esc` back |
| **Sources** | Ranked source list, enable/disable, health | `J/K` reorder, `t` toggle |
| **Equalizer** | 15 band sliders, presets, pre/post gain | `←/→` adjust, `p` preset |
| **Help** | Keybinding reference | `?` open |

### 7.3 Keybindings

The Windows app uses `Space` play/pause, `←/→` seek, `↑/↓` volume, `N/P` next/previous, `L` like, `F` full player. The TUI should preserve these where they do not conflict with terminal conventions.

**Global**

- `Space` play/pause
- `← / →` seek −/+ 5 s; `Shift+←/→` seek −/+ 30 s
- `↑ / ↓` volume
- `n / p` next / previous
- `l` like current track
- `f` toggle full Now Playing
- `q` quit
- `?` help
- `:` command palette (optional)
- `Esc` close modal / go back

**Lists**

- `j / k` move down / up
- `Enter` play selected
- `a` add to queue
- `A` add to playlist
- `d` download
- `/` search within list

**Modal**

- `Tab` next field
- `Ctrl+S` save
- `Esc` cancel

Mouse support is optional: click to select, double-click to play, scroll to move lists.

---

## 8. Playback engine

### 8.1 mpv controller

Use `libmpv` directly or spawn `mpv --idle --input-ipc-server=...` and control it over a Unix socket. The IPC approach is simpler to debug and keeps the TUI process isolated from decoder crashes.

Responsibilities:

- Load local files and HTTP URLs.
- Report position, duration, pause, buffering, and end-of-file events.
- Set volume, speed, and audio filters.
- Provide a “null” audio output mode for tests.

### 8.2 Queue and crossfade

The queue engine should implement:

- Deterministic Fisher–Yates shuffle per cycle, rotated to the selected track.
- Repeat off / all / one.
- Bounded vs continuous source types: a SEARCH or SINGLE_TRACK queue can be extended by radio continuation; a PLAYLIST queue stays bounded unless radio is enabled.
- Queue checkpoint persistence so the app can resume after restart.

For crossfade, use two mpv instances:

1. Active instance plays the current track.
2. Standby instance preloads the next track.
3. On crossfade trigger, ramp the active volume down and standby volume up over the configured duration, then swap.
4. Keep the old instance alive briefly for a clean fade-out.

If dual-instance complexity is too high for the first milestone, start with mpv’s native audio crossfade or a simple fade-out/fade-in, then upgrade.

### 8.3 DSP chain

Map Windows DSP features to mpv audio filters:

| Windows DSP | mpv/ffmpeg filter approach |
|---|---|
| 15-band EQ | Chain of `equalizer` filters or `firequalizer` with 15 bands |
| Pre/post gain, limiter | `volume` and `alimiter` |
| Bass boost | Low-shelf `bass` or `equalizer` |
| 8D audio | `lavfi=[apulsator=hz=...]` or stereo pan LFO |
| Reverb | `aecho` / `afir` with generated impulse response |
| Spatial audio | `stereotools` Haas delay / phase |
| Crossfeed | `stereotools` stereo blend |
| Exciter | `asoftclip` or `compand` waveshaping |
| Bit-perfect | Remove all filters; set volume to unity |
| Skip silence | Analyse audio levels in the TUI or use `silenceremove` |

Not every Windows effect has an exact mpv equivalent. The plan should document approximations and keep filter presets in a human-editable config file so users can tune them.

### 8.4 Sleep timer and playback speed

- Sleep timer: duration or end-of-track. Implement as a tokio timer that pauses playback or quits depending on setting.
- Playback speed: mpv `speed` property; display a “1.25×” indicator in the now-playing bar.

---

## 9. Source resolution and streaming

### 9.1 Source trait

```rust
#[async_trait]
trait MusicSource {
    fn kind(&self) -> SourceKind;
    fn rank(&self) -> u8;
    async fn search(&self, query: &str, opts: SearchOpts) -> Result<Vec<Track>>;
    async fn resolve(&self, track: &Track, quality: Quality) -> Result<ResolvedStream>;
    async fn health(&self) -> SourceHealth;
}
```

### 9.2 Resolver behaviour

Mirror the Windows resolver:

1. Race non-YouTube sources in rank order: Addon → Monochrome → JioSaavn.
2. Use a higher-rank grace window (≈1.5 s) and a per-source budget (≈10 s).
3. Validate candidates: reject previews, manifests, too-short streams, and low-bitrate lossy substitutes when lossless was requested.
4. Fall back to YouTube.
5. Cache resolved stream URLs for a bounded time (e.g. 4 hours) and invalidate near expiry.

### 9.3 Source adapters

- **Local / Downloaded** — highest practical priority; no network.
- **Addon** — REST manifest, OpenSubsonic, Jellyfin. Probe `/manifest.json`, `/rest/ping.view`, etc.
- **Monochrome** — lossless FLAC. Cloudflare Turnstile cannot run inside a terminal; the TUI should open the challenge in the system browser and accept a pasted session token, or use a browser-cookie import. Document this limitation clearly.
- **JioSaavn** — 320 kbps AAC; DES decryption and stream URL rewriting.
- **YouTube Music** — catalogue search via `yt-dlp` initially; stream extraction always via `yt-dlp`. Account sync is optional and uses cookie import from the browser.

### 9.4 Radio continuation

When a queue of type `Search`, `HomeFeed`, or `SingleTrack` ends, fetch “up next” tracks from YouTube Music and append them. Keep this behind a setting so users can disable it.

---

## 10. Library, playlists, and imports

### 10.1 Local scanner

- Recursively scan configured folders (`~/Music`, plus user-added folders).
- Read tags with `lofty` or `symphonia` in Rust; fall back to `ffprobe` for exotic formats.
- Supported extensions: mp3, m4a, flac, ogg, opus, wav, aac, webm.
- Store metadata in `local_tracks`.
- Artwork: read embedded cover or `cover.jpg`; cache under `~/.cache/obsidian-music/artwork/`.

### 10.2 Playlists

- Create, rename, delete.
- Add tracks from search, library, queue, or another playlist.
- Remove tracks, reorder with `J/K`, move up/down.
- Download a playlist into its own subfolder.

### 10.3 Liked Songs and History

- `Liked Songs` is a special playlist, created on first run.
- History records a play after 20 seconds, matching Windows.
- History screen supports play-all and clear.

### 10.4 Imports and exports

- **JSON backup v1** — same schema as Android/Windows; round-trip tested.
- **YouTube playlist/album/track URL** — import as playlist or add single track.
- **Spotify playlist/album/track URL** — anonymous scraper, then match tracks on YouTube Music.
- **Local folder → playlist** — recursive import.

---

## 11. Lyrics

### 11.1 Parsers

Implement parsers for:

- LRC and enhanced LRC
- TTML with word timings
- KRC/YRC karaoke
- Provider JSON envelopes
- Sidecar `.lrc` for local files

### 11.2 Providers

All 16 Windows providers should be implemented behind a common trait:

`LrcRed`, `BiniLyrics`, `BetterLyrics`, `BetterLyrics Portato`, `PaxSenix`, `LyricsPlus`, `Unison`, `YouTube captions`, `YouTube Music`, `Megalobiz`, `KuGou`, `LRCLIB`, `Musixmatch`, `Genius`.

Provider order, enabled set, and syllable-sync preference come from settings. Fetch providers concurrently, prefer word-sync results, and cache in `lyrics_cache`.

### 11.3 TUI lyrics view

- Current line highlighted with reverse video or accent colour.
- Word-level progress rendered by changing style per word as the playback position advances.
- Translation line shown below the original when enabled.
- Provider badge and source picker in the pane header.
- Background vocal lines rendered dimmer, matching the Windows trailing-bracket behaviour.

Terminal rendering must handle ANSI escapes, wide CJK characters, and line wrapping correctly. Avoid re-rendering the entire pane every tick; only update changed lines.

---

## 12. Downloads

### 12.1 Flow

1. Resolve the track at the configured download quality.
2. Stream to a `.staging` file.
3. Fetch cover art.
4. Tag with `ffmpeg`:
   - FLAC, MP3, M4A, OGG: `-c copy` plus metadata and attached picture.
   - WebM: remux to Ogg.
5. Publish atomically to the download folder.
6. Insert into `downloads` and the download folder’s playlist.

### 12.2 Concurrency and naming

- Up to 3 concurrent downloads.
- Filename: `Title - Artist.ext`, capped at 120 characters.
- Progress modal with per-item progress and cancel.
- Offline-first playback: if a completed download exists, play from disk before any source lookup.

### 12.3 Dolby Atmos

If a source returns E-AC-3 JOC, transcode to WAV through the local stream proxy or directly with `ffmpeg`. Seeking is not supported for transcoded streams; the TUI should show a non-seekable indicator and fall back to standard audio for downloads.

---

## 13. Settings and compatibility

Keep the same key names as the Android/Windows settings where practical, so a `settings.json` can be migrated. Important keys include:

- `audio_quality_wifi`, `audio_quality_cellular`
- `dolby_atmos`, `bit_perfect_mode`
- `crossfade_enabled`, `crossfade_duration`
- `skip_silence_enabled`
- `spatial_audio_enabled`, `audio_8d_enabled`, `audio_reverb_enabled`
- `download_quality`, `download_directory`
- `synced_lyrics`, `prioritize_syllable_sync`, `lyrics_sources`, `lyrics_source_order`
- `jiosaavn_enabled`, `addon_sources_json`
- EQ master/band/preset keys

The TUI adds Linux-specific keys:

- `mpv_path`, `ytdlp_path`, `ffmpeg_path`
- `mpris_enabled`, `notifications_enabled`
- `terminal_artwork_mode` (`none`, `chafa`, `kitty`, `sixel`)
- `single_instance`

Settings should be editable from the TUI and also from a config file. Validate ranges and show clear errors.

---

## 14. Linux and WSL integration

### 14.1 Paths

Use XDG conventions on Linux:

- Config: `~/.config/obsidian-music-tui/settings.json`
- Data: `~/.local/share/obsidian-music-tui/obsidian.db`
- Cache: `~/.cache/obsidian-music-tui/`
- Downloads: `~/Music/Obsidian/` by default, configurable

On WSL, detect `/proc/version` containing “Microsoft” and offer the Windows Music folder (`/mnt/c/Users/<user>/Music`) as a scan candidate. Audio playback works through WSLg/PulseAudio; document the required `PULSE_SERVER` setup if audio fails.

### 14.2 MPRIS

Expose an MPRIS D-Bus service with:

- `org.mpris.MediaPlayer2.Player`
- Play/Pause/Next/Previous/Stop
- Metadata: title, artist, album, art URL
- Position and volume

This replaces the Windows tray and media-key integration for Linux desktop users.

### 14.3 Notifications and single instance

- Use `notify-send` on track change when enabled and the terminal is unfocused.
- Enforce a single instance per user with a Unix socket/lock file. A second invocation should focus or send a command to the running instance.

### 14.4 Artwork

Optional terminal artwork:

- `chafa` for ANSI/block art.
- Kitty graphics protocol or sixel where supported.
- Fallback: compact ASCII placeholder and metadata-only Now Playing view.

Artwork is never required for playback and should be disabled by default in low-bandwidth or minimal terminals.

---

## 15. Testing strategy

| Layer | Tests |
|---|---|
| Domain / queue | Unit tests for shuffle, repeat, radio continuation, checkpoint restore |
| Settings | Round-trip, migration from Android/Windows keys, validation |
| Source resolver | Mock HTTP servers; rank race, grace window, fallback, candidate validation |
| Lyrics | Parser fixtures for LRC, enhanced LRC, TTML, KRC; provider envelope unwrapping; translation batching |
| Downloads | Mock stream server; staging → tag → publish; filename cap; cancel |
| Imports | Backup round-trip; Spotify/YouTube fixture imports |
| TUI | `ratatui` `TestBackend` snapshot tests for each screen and modal |
| Audio | `mpv --ao=null` headless smoke test; crossfade timing; DSP filter application |
| Integration | Full play flow with local files and mock remote source |
| Live | Separate, opt-in tests for YouTube, JioSaavn, lyrics providers; never required for CI |

CI should run `cargo fmt --check`, `cargo clippy -D warnings`, and `cargo test` on Ubuntu. Live tests run on a schedule or manual trigger because third-party services are rate-limited and brittle.

---

## 16. Milestones

### M0 — Bootstrap and local playback (1–2 weeks)

- Workspace, CI, ratatui skeleton.
- mpv IPC controller with play/pause/seek/volume.
- Local file playback from a path argument.
- Now-playing bar and help overlay.

### M1 — Library and queue (2–3 weeks)

- SQLite schema and repositories.
- Local scanner with metadata.
- Queue engine, shuffle, repeat, queue modal.
- Library screen with local tracks and playlists.

### M2 — Search and YouTube (2–3 weeks)

- `yt-dlp` sidecar integration.
- Search screen with filters.
- Stream resolution with local-download priority.
- Now Playing full screen and history.

### M3 — Playlists, liked, imports (2 weeks)

- Playlist CRUD and reordering.
- Liked Songs, History.
- JSON backup import/export.
- YouTube/Spotify playlist import.

### M4 — Lyrics (2 weeks)

- LRC/TTML/KRC parsers.
- Provider framework and initial providers.
- Lyrics pane with word-level highlight and translation.
- Lyrics cache.

### M5 — Downloads (2 weeks)

- Download manager with 3 workers.
- `ffmpeg` tagging and cover art.
- Offline-first playback.
- Download progress modal.

### M6 — DSP and EQ (2 weeks)

- 15-band EQ via mpv filters.
- Presets, pre/post gain, limiter.
- 8D, reverb, spatial, crossfeed, exciter approximations.
- Bit-perfect bypass.

### M7 — Additional sources (2–3 weeks)

- Addon protocols (REST/OpenSubsonic/Jellyfin).
- JioSaavn.
- Monochrome token flow with browser fallback.
- Source ranking and health checks.

### M8 — Linux integration and polish (2 weeks)

- MPRIS, notifications, single instance.
- WSL path detection and audio troubleshooting docs.
- Artwork rendering modes.
- Performance tuning for large libraries.

### M9 — Parity audit and release (1 week)

- Run the feature parity matrix against the Windows app.
- Document known limitations.
- Package `.deb`/`.rpm`/static binary and publish release notes.

---

## 17. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| YouTube extraction changes frequently | Playback breaks | Keep `yt-dlp` updated; version-check at startup; allow custom `yt-dlp` path. |
| Terminal cannot render rich artwork or animations | Reduced visual parity | Text fallback; optional `chafa`/kitty/sixel; document as optional. |
| mpv filters do not exactly match Web Audio DSP | DSP parity gaps | Map closest filters; publish preset approximations; allow user-defined mpv filter strings. |
| Cloudflare Turnstile for Monochrome cannot run in a terminal | Lossless source unavailable without browser | Open system browser, paste session token; store token securely; clear error state. |
| 16 lyrics providers are brittle and rate-limited | Missing lyrics | Provider fallback, cache, per-provider enable/disable, clear “no lyrics” state. |
| WSL audio configuration varies | No sound on some setups | Detect WSL, document PulseAudio/WSLg setup, provide `--audio-device` override. |
| SQLite schema drift from Android/Windows | Backups not interoperable | Freeze schema v1, add migration tests, keep JSON backup compatibility tests. |
| Large local libraries slow startup | Poor UX | Incremental scan, background indexing, paginated queries, loading indicators. |

---

## 18. Open questions

1. Should YouTube Music catalogue browsing use a native Rust InnerTube client or an optional `ytmusicapi` sidecar? Native is cleaner but more work.
2. Is MPRIS required for the first release, or can it be a post-1.0 enhancement?
3. How should Monochrome session tokens be stored — plain `settings.json` with `0600` permissions, or the system keyring?
4. Should the TUI support a headless daemon mode so a separate `obsidian-cli` process can control playback over IPC?
5. What is the minimum terminal size and Unicode support level? 80×24 with basic UTF-8 is the safe baseline.

---

## 19. Definition of done

The project is ready for a first stable release when:

- A user can scan a local library, search YouTube Music, play a track, seek, adjust volume, and see lyrics without leaving the TUI.
- Queue, shuffle, repeat, playlists, liked songs, and history behave like the Windows app.
- At least Addon, JioSaavn, and YouTube sources resolve and fall back correctly; Monochrome is supported with the documented browser-token flow.
- Downloads produce correctly tagged files and are preferred for offline playback.
- The 15-band EQ and core DSP effects are usable, with bit-perfect mode bypassing the chain.
- The app runs on Ubuntu and WSL, with MPRIS and desktop notifications working where available.
- The SQLite schema and JSON backup format remain compatible with the Android/Windows apps.
- Known limitations are documented in `docs/LIMITATIONS.md`.

---

## References

- Obsidian Music for Windows feature summary and source stack.
- Windows architecture, stream proxy, audio engine, DSP chain, queue, and source resolution.
- Feature parity details for playback, lyrics, downloads, DSP, and settings.
- Windows keyboard shortcuts and desktop additions.
- Android/Windows SQLite schema and backup compatibility.
