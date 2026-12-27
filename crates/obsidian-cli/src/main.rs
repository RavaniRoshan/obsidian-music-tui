use clap::{Parser, Subcommand};
use obsidian_core::{format_duration, SourceKind, Track};
use obsidian_library::Paths;
use obsidian_sources::{build_all_configs, exchange_challenge_token, MONOCHROME_SESSION_ENDPOINT};
use obsidian_tui::single_instance::{acquire, AcquireResult};
use obsidian_tui::{App, Backend};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "obsidian-music-tui",
    version,
    about = "Obsidian Music TUI — a terminal music player powered by mpv",
    long_about = None
)]
#[command(
    args_conflicts_with_subcommands = true,
    subcommand_precedence_over_arg = true
)]
struct Cli {
    /// Local audio file to play.
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// Path to the mpv binary (defaults to "mpv" on PATH).
    #[arg(long, global = true)]
    mpv_path: Option<PathBuf>,

    /// Audio output device passed to mpv (--audio-device).
    #[arg(long, global = true)]
    audio_device: Option<String>,

    /// Do not enforce the single-instance lock.
    #[arg(long)]
    no_single_instance: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Play a local audio file in the TUI.
    Play {
        #[arg(value_name = "PATH")]
        path: PathBuf,
    },
    /// Search YouTube Music and print results.
    Search {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Import a YouTube/Spotify link, local folder, audio file or backup JSON.
    Import { input: String },
    /// Scan configured local music folders.
    Scan,
    /// Export the Android/Windows-compatible backup JSON.
    Export {
        #[arg(value_name = "FILE")]
        file: Option<PathBuf>,
    },
    /// List configured music sources and run their health checks.
    Sources,
    /// Fetch lyrics for a title/artist headlessly.
    Lyrics {
        title: String,
        #[arg(long, default_value = "")]
        artist: String,
    },
    /// Verify a Monochrome session token and store it in settings.
    MonochromeLogin { token: String },
}

fn mpv_available(path: &str) -> bool {
    if path.contains('/') {
        std::path::Path::new(path).is_file()
    } else {
        std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(path).is_file()))
            .unwrap_or(false)
    }
}

async fn open_backend(
    paths: Paths,
    mpv_path: Option<String>,
    audio_device: Option<String>,
) -> Backend {
    match Backend::open(paths, mpv_path, audio_device).await {
        Ok(backend) => backend,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let paths = Paths::from_env();
    let requested_path: Option<PathBuf> = match &cli.command {
        Some(Commands::Play { path }) => Some(path.clone()),
        None => cli.path.clone(),
        _ => None,
    };
    if let Some(path) = &requested_path {
        if !path.exists() {
            eprintln!("File not found: {}", path.display());
            std::process::exit(2);
        }
    }

    let is_tui = matches!(cli.command, None | Some(Commands::Play { .. }));
    let settings_store = obsidian_library::SettingsStore::load(paths.settings_file()).ok();
    let configured_mpv = cli
        .mpv_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .or_else(|| settings_store.as_ref().map(|s| s.get_all().mpv_path()))
        .unwrap_or_else(|| "mpv".to_string());

    if is_tui && !mpv_available(&configured_mpv) {
        eprintln!("mpv not found at {configured_mpv} (install mpv or pass --mpv-path)");
        std::process::exit(1);
    }

    match cli.command {
        Some(Commands::Search { query, limit }) => {
            let backend = open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            match backend
                .resolver
                .registry
                .youtube
                .search(&query, limit)
                .await
            {
                Ok(results) => {
                    if results.is_empty() {
                        println!("No results for \"{query}\"");
                    }
                    for (i, c) in results.iter().enumerate() {
                        let dur = c
                            .duration_sec
                            .map(|d| {
                                format_duration(std::time::Duration::from_secs_f64(d.max(0.0)))
                            })
                            .unwrap_or_else(|| "--:--".to_string());
                        println!(
                            "{}. {} — {} [{}] ({})",
                            i + 1,
                            c.title,
                            c.artist,
                            dur,
                            c.track_id
                        );
                    }
                    return;
                }
                Err(err) => {
                    eprintln!("Search failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Import { input }) => {
            let backend = open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            match backend.import_input(&input).await {
                Ok(msg) => {
                    println!("{msg}");
                    return;
                }
                Err(err) => {
                    eprintln!("Import failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Scan) => {
            let backend = open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            match backend.scan_library(false).await {
                Ok(scan) => {
                    println!(
                        "Scan complete: {} files, {} added, {} skipped, {} removed, {} errors",
                        scan.total, scan.added, scan.skipped, scan.removed, scan.errors
                    );
                    return;
                }
                Err(err) => {
                    eprintln!("Scan failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Export { file }) => {
            let backend = open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            let json = match backend.export_backup() {
                Ok(json) => json,
                Err(err) => {
                    eprintln!("Export failed: {err}");
                    std::process::exit(1);
                }
            };
            let file =
                file.unwrap_or_else(|| backend.paths.downloads_dir.join("obsidian-backup.json"));
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&file, json) {
                Ok(()) => {
                    println!("Backup exported to {}", file.display());
                    return;
                }
                Err(err) => {
                    eprintln!("Could not write {}: {err}", file.display());
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Sources) => {
            let backend = open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            let settings = backend.settings().clone();
            for (i, desc) in build_all_configs(&settings).into_iter().enumerate() {
                let health = backend
                    .resolver
                    .registry
                    .health_for_descriptor(&settings, &desc)
                    .await;
                println!(
                    "{}. {} [{}] enabled={} {} health={} {}",
                    i + 1,
                    desc.label,
                    desc.kind.as_str(),
                    desc.enabled,
                    desc.base_url,
                    if health.ok { "ok" } else { "fail" },
                    health.detail
                );
            }
            return;
        }
        Some(Commands::Lyrics { title, artist }) => {
            let backend = open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            let track = Track::new(SourceKind::YouTube, "cli", title, artist);
            let response = backend.fetch_lyrics(&track).await;
            match response.result {
                Some(result) => {
                    println!("Source: {}", result.source_label);
                    for line in result.lines {
                        if line.text.trim().is_empty() {
                            println!();
                        } else if line.time_ms > 0 {
                            println!(
                                "[{}] {}",
                                format_duration(std::time::Duration::from_millis(line.time_ms)),
                                line.text
                            );
                        } else {
                            println!("{}", line.text);
                        }
                        if let Some(tr) = line.translated_text {
                            println!("    {tr}");
                        }
                    }
                    return;
                }
                None => {
                    eprintln!(
                        "No lyrics found{}",
                        response.error.map(|e| format!(": {e}")).unwrap_or_default()
                    );
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::MonochromeLogin { token }) => {
            let http = reqwest::Client::new();
            let session =
                match exchange_challenge_token(&http, MONOCHROME_SESSION_ENDPOINT, &token).await {
                    Ok(s) => s,
                    Err(err) => {
                        eprintln!("{err}");
                        std::process::exit(1);
                    }
                };
            let mut backend =
                open_backend(paths, Some(configured_mpv), cli.audio_device.clone()).await;
            let _ = backend.set_setting(
                "monochrome_session_token",
                serde_json::json!(session.session),
            );
            let _ = backend.set_setting(
                "monochrome_session_expires_sec",
                serde_json::json!(session.expires),
            );
            println!("Monochrome session verified (expires={})", session.expires);
            return;
        }
        Some(Commands::Play { .. }) | None => {}
    }

    // ── Interactive TUI ─────────────────────────────────────────────────
    if let Err(err) = paths.ensure() {
        eprintln!("Could not create app directories: {err}");
        std::process::exit(1);
    }
    let backend = open_backend(
        paths.clone(),
        Some(configured_mpv),
        cli.audio_device.clone(),
    )
    .await;

    // Single-instance lock: a second invocation forwards its arguments and exits.
    let lock = if backend.settings().bool("single_instance") && !cli.no_single_instance {
        let args: Vec<String> = requested_path
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        match acquire(&paths.lock_file(), &args).await {
            Ok(AcquireResult::Primary(lock)) => Some(lock),
            Ok(AcquireResult::Secondary) => {
                println!("Sent to the running obsidian-music-tui instance.");
                return;
            }
            Err(err) => {
                eprintln!("Single-instance lock unavailable: {err}");
                None
            }
        }
    } else {
        None
    };

    let mut backend = backend;
    if let Err(err) = backend.bootstrap_first_run() {
        eprintln!("First-run bootstrap failed: {err}");
    }
    let first_run = backend.settings().i64("bootstrap_version") < 2;
    if first_run {
        if let Ok(scan) = backend.scan_library(false).await {
            let _ = backend.set_setting("bootstrap_version", serde_json::json!(2));
            let _ = scan;
        }
    }

    let app = App::new(requested_path.as_ref().map(|p| Track::from_local_path(p)));
    match obsidian_tui::run_tui_with_backend_and_lock(backend, app, lock).await {
        Ok(()) => {}
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}
