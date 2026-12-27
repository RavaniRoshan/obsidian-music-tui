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
| [serde_json](https://github.com/serde-rs/json) | 1.0.157 | MIT OR Apache-2.0 | mpv JSON IPC messages |
| [thiserror](https://github.com/dtolnay/thiserror) | 2.0.24 | MIT OR Apache-2.0 | Error types |
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0.105 | MIT OR Apache-2.0 | Error propagation |
| [futures-util](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | Async stream utilities |
| [tempfile](https://github.com/Stebalien/tempfile) | 3.27.0 | MIT OR Apache-2.0 | Temporary files in tests |

### External runtime dependency

| Component | Version | License | Use |
|---|---|---|---|
| [mpv](https://mpv.io) | User-installed (tested with 0.42.0) | GPL-2.0-or-later AND LGPL-2.1-or-later | Audio decoding, playback, seeking and volume; spawned as an external process and controlled over its JSON IPC socket |
