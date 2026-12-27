# Notices

## License

**obsidian-music-tui** is licensed under the GNU General Public License v3.0.
See [`LICENSE`](LICENSE) for the full license text.

## Upstream projects

This project is a terminal port of **Obsidian Music for Windows**:

- Source: https://github.com/RavaniRoshan/obsidian-music-windows
- License: GNU General Public License v3.0 (see `LICENSE`)

Obsidian Music for Windows is itself a derivative of **Obsidian Music** for Android, by Varun7009:

- Source: https://github.com/Varun7009/Obsidian-Music
- Version ported: 3.5.4 (versionCode 18), commit `4fb343803a59d0837329b1170f4e1032d7decd79`
- License: GNU General Public License v3.0 (see `LICENSE`)

The upstream projects' architecture, feature set, source ordering, lyrics model, DSP design and UI
concepts were used as the reference for this implementation.

## Third-party components

| Component | Version | License | Use |
|---|---|---|---|
| [ratatui](https://github.com/ratatui-org/ratatui) | 0.29.0 | MIT | Terminal UI rendering |
| [crossterm](https://github.com/crossterm-rs/crossterm) | 0.28.1 | MIT | Terminal input and screen control |
| [tokio](https://github.com/tokio-rs/tokio) | 1.55.0 | MIT | Async runtime and Unix socket IPC |
| [clap](https://github.com/clap-rs/clap) | 4.6.10 | MIT OR Apache-2.0 | Command-line argument parsing |
| [serde](https://github.com/serde-rs/serde) / [serde_json](https://github.com/serde-rs/json) | 1.0.230 / 1.0.157 | MIT OR Apache-2.0 | Settings, backup and IPC JSON |
| [rusqlite](https://github.com/rusqlite/rusqlite) | 0.43.0 | MIT | SQLite bindings (bundled SQLite, public domain) |
| [lofty](https://github.com/Serial-ATA/lofty-rs) | 0.26.0 | MIT OR Apache-2.0 | Local audio metadata and embedded artwork |
| [walkdir](https://github.com/BurntSushi/walkdir) | 2.5.1 | Unlicense OR MIT | Recursive local folder scanning |
| [sha1](https://github.com/RustCrypto/hashes) | 0.10.7 | MIT OR Apache-2.0 | Stable local track ids and Musixmatch signing |
| [regex](https://github.com/rust-lang/regex) | 1.13.2 | MIT OR Apache-2.0 | Title/lyric/URL parsing |
| [reqwest](https://github.com/seanmonstar/reqwest) | 0.12.28 | MIT OR Apache-2.0 | HTTP clients for sources, lyrics and downloads |
| [url](https://github.com/servo/rust-url) | 2.5.9 | MIT OR Apache-2.0 | URL parsing |
| [percent-encoding](https://github.com/servo/rust-url) | 2.3.2 | MIT OR Apache-2.0 | Query escaping |
| [base64](https://github.com/marshallpierce/rust-base64) | 0.22.1 | MIT OR Apache-2.0 | Kitty graphics, Monochrome manifests |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | 0.21.3 | MIT OR Apache-2.0 | TTML lyrics parsing |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | 0.1.26 | MIT OR Apache-2.0 | Track title/artist normalization |
| [async-trait](https://github.com/dtolnay/async-trait) | 0.1.95 | MIT OR Apache-2.0 | Async source/provider traits |
| [thiserror](https://github.com/dtolnay/thiserror) | 2.0.24 | MIT OR Apache-2.0 | Error types |
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0.105 | MIT OR Apache-2.0 | Error propagation |
| [futures-util](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | Async stream utilities |
| [mpris-server](https://github.com/SeaDve/mpris-server) | 0.11.0 | MPL-2.0 | MPRIS D-Bus service (via zbus) |
| [tempfile](https://github.com/Stebalien/tempfile) | 3.27.0 | MIT OR Apache-2.0 | Temporary files in tests |

### External runtime dependency

| Component | Version | License | Use |
|---|---|---|---|
| [mpv](https://mpv.io) | User-installed (tested with 0.42.0) | GPL-2.0-or-later AND LGPL-2.1-or-later | Audio decoding, playback, seeking and volume; spawned as an external process and controlled over its JSON IPC socket |
