# Known limitations

`obsidian-music-tui` implements the M0–M9 scope from the design specification
([`docs/superpowers/specs/2026-12-27-obsidian-music-tui.md`](superpowers/specs/2026-12-27-obsidian-music-tui.md)).
This file records the places where the terminal implementation differs from the Windows/Android
app, or where a feature is intentionally simplified.

## Playback and audio

- **Crossfade / AutoMix:** the dual-mpv `DualPlayer`, equal-power planner and linear/equal-power
  volume ramps are implemented and tested in `obsidian-audio` (`crates/obsidian-audio/src/crossfade.rs`),
  and the relevant settings are stored with the Android/Windows key names. The TUI event loop
  (`obsidian-tui/src/run.rs`) plays tracks through a single active mpv instance; automatic
  dual-instance crossfading during normal playback is not wired into the event loop yet.
- **Bit-perfect mode** bypasses every TUI/DSP audio filter and pins mpv volume to 100%, but it
  cannot guarantee exclusive hardware access (WASAPI/ASIO-style) on Linux; true bit-perfect output
  depends on the user's PipeWire/ALSA configuration.
- **DSP approximations:** the Windows app uses a custom Web Audio graph; the TUI maps the same
  controls onto mpv/ffmpeg audio filters (see the table in `README.md`). Exact filter curves will not
  be sample-identical to the Web Audio implementation. Specific approximations: SBC conditioning uses
  the documented 15-band curve, spatial audio uses a `stereotools` delay instead of the exact Haas
  processor, and loudness/HDR dynamics use shelf/compressor approximations.
- **Dolby Atmos** playback relies on mpv/ffmpeg's native E-AC-3 JOC decoding. There is no local
  stream proxy or WAV transcode stage; downloads of Atmos streams fall back to standard YouTube audio,
  as specified in §12.3.
- **Sleep timer** supports 15 / 30 / 60 second presets (cycled with `z`) and end-of-track (toggled
  with `Z`); the Windows full-player menu offers finer duration input.
- **Download over Wi-Fi only** is persisted as a setting for compatibility, but Linux network-cost /
  metered-connection detection is not implemented, so downloads are not blocked on metered links.

## Sources and network

- **YouTube** catalogue search and stream resolution use the `yt-dlp` sidecar (`ytsearchN:` and
  `-J`). There is no youtubei.js fallback, and **YouTube account sign-in / library sync is not
  implemented** — yt-dlp runs anonymously (unless you configure cookies outside the app).
- **Radio continuation** asks `yt-dlp` for the YouTube `RD<videoId>` mix and appends fresh tracks
  when a continuous queue ends. If YouTube rate-limits or blocks the request, the queue simply stops.
- **Monochrome / Native Lossless:** Cloudflare Turnstile cannot run in a terminal. Use the browser
  challenge at `https://monochrome.st/challenge`, then paste the resulting session token (`m` on the
  Sources screen or `monochrome-login <TOKEN>`). Expired sessions require a fresh token.
- **JioSaavn** uses the public web API and the well-known DES key; availability depends on JioSaavn.
- **Addon servers:** REST, OpenSubsonic and Jellyfin manifests are auto-detected and queried.
  Authentication beyond custom HTTP headers is not implemented.
- **Live-network tests** are not part of the default CI/test suite; all network sources are tested
  with mock HTTP servers, fixture payloads and fake `yt-dlp` scripts. Real third-party endpoints can
  change or rate-limit at any time.

## Lyrics

- The 16 providers and parsers match the Windows implementation, but provider endpoints are
  third-party and may change; failures simply mark a provider empty and fall back to the next one.
- YouTube Music lyrics and YouTube captions depend on InnerTube / `yt-dlp` and may be unavailable for
  some videos or regions.
- Translation uses Google Translate's key-less endpoint in batches of up to 3,200 characters.
- Only one visual lyric style is rendered in the terminal: the active line is highlighted, word-level
  progress is shown with ANSI styles, background vocals are dimmed, and translation lines appear
  below when translation is toggled on (`t`). The five Windows visual styles are not separate themes.
- Array-valued settings such as `lyrics_sources` / `lyrics_source_order` are edited through
  `settings.json` (string and boolean settings are editable in the Settings screen).

## Library and UI

- **Home** shows library/queue summaries and the local library; YouTube Music home shelves are not
  rendered in the TUI, although the `home_shelves` / `home_tracks` tables and backup round-trip are
  supported.
- **Not implemented from the Windows app:** YouTube account sync, Discover / Best Part story cards,
  Spotify Canvas lookup, artist concert shows (Songkick), custom playlist covers, playlist sort
  options, favourite artists, drag-and-drop, and mouse support.
- **Artwork** uses `chafa` for ANSI/sixel output, the Kitty graphics protocol, or an ASCII
  placeholder. It is disabled by default (`terminal_artwork_mode = none`), and falls back to the ASCII
  placeholder whenever the selected renderer/binary is unavailable.
- **Notifications** are sent via `notify-send` on track change when enabled. Terminal-focus detection
  is not implemented, so notifications are not suppressed when the terminal is focused; if
  `notify-send` is not installed the notification is silently skipped.
- **MPRIS** is exposed through `mpris-server` on the session D-Bus when `mpris_enabled` is true.
  Without a D-Bus session bus (common in minimal WSL setups) the service is skipped and the player
  still works.
- **Single instance** uses a Unix socket in the data directory. A second invocation forwards its
  file argument to the running instance and exits; if the socket is stale it is replaced.
- **Large libraries:** lists are windowed around the selection and the scanner is incremental
  (mtime + size), but there is no background indexing or search index beyond the local-library list.

## WSL and Linux integration

- Audio under WSL requires WSLg or a PulseAudio/PipeWire bridge. If mpv cannot reach an audio device,
  set `PULSE_SERVER` (for example `export PULSE_SERVER=unix:/mnt/wslg/PulseServer`) or pass
  `--audio-device <name>`; `mpv --audio-device=help` lists devices.
- The XDG paths are used by default:
  - Config: `~/.config/obsidian-music-tui/settings.json`
  - Data: `~/.local/share/obsidian-music-tui/obsidian.db`
  - Cache: `~/.cache/obsidian-music-tui/`
  - Downloads: `~/Music/Obsidian/`
  They can be overridden with `OBSIDIAN_CONFIG_DIR`, `OBSIDIAN_DATA_DIR`, `OBSIDIAN_CACHE_DIR`
  and `OBSIDIAN_DOWNLOADS_DIR`.
- `ydlp` / `ffmpeg` / `mpv` paths are configurable through `mpv_path`, `ytdlp_path`, `ffmpeg_path`
  (and `--mpv-path` on the command line).

## Packaging and release

- The `.deb` and `.rpm` packages contain the dynamically linked release binary; the separately built
  `x86_64-unknown-linux-musl` binary is fully static. Both require `mpv` at runtime; `ffmpeg` is
  needed for download tagging and `yt-dlp` for YouTube search/streams.
- `cargo install` from crates.io is not available until the crates are published there; build from
  source or use the packaged artifacts.
