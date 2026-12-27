use std::path::PathBuf;

use clap::Parser;
use obsidian_audio::{spawn_mpv, MpvOptions};
use obsidian_core::Track;
use obsidian_tui::App;

/// Obsidian Music TUI — a terminal music player powered by mpv.
#[derive(Parser, Debug)]
#[command(name = "obsidian-music-tui", version, about, long_about = None)]
struct Cli {
    /// Local audio file to play.
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// Path to the mpv binary (defaults to "mpv" on PATH).
    #[arg(long)]
    mpv_path: Option<PathBuf>,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    if let Some(path) = &cli.path {
        if !path.exists() {
            eprintln!("File not found: {}", path.display());
            std::process::exit(2);
        }
    }

    let track = cli.path.as_ref().map(|path| Track::from_local_path(path));
    let options = MpvOptions {
        binary: cli.mpv_path.unwrap_or_else(|| PathBuf::from("mpv")),
        audio_output: None,
    };

    let handle = match spawn_mpv(options).await {
        Ok(handle) => handle,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };

    if let Err(err) = obsidian_tui::run_tui(handle, App::new(track)).await {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
