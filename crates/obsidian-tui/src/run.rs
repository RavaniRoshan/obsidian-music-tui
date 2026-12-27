use crate::app::{Action, App, InputPurpose, LibraryTab, Screen};
use crate::backend::{apply_views, run_import, Backend};
use crate::mpris::{MprisEvent, MprisService};
use crate::notifications::send_track_notification;
use crate::single_instance::InstanceLock;
use anyhow::Context;
use crossterm::cursor::{Hide, Show};
use crossterm::event::{Event, EventStream, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, LeaveAlternateScreen};
use futures_util::StreamExt;
use obsidian_audio::{AudioEvent, MpvHandle};
use obsidian_core::{
    parse_checkpoint, LyricsResult, QueueSourceType, QueueState, SourceKind, Track,
};
use obsidian_downloads::DownloadRequest;
use obsidian_library::ScanResult;
use obsidian_sources::{
    identify_addon_source, parse_addon_configs, serialize_addon_configs, SourceCandidate,
    SourceConfig, SourceHealthResult, MONOCHROME_CHALLENGE_URL, MONOCHROME_SESSION_ENDPOINT,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{stdout, Stdout};
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;

struct TerminalGuard {
    terminal: Option<Terminal<CrosstermBackend<Stdout>>>,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        if let Some(mut terminal) = self.terminal.take() {
            let _ = execute!(terminal.backend_mut(), Show, LeaveAlternateScreen);
        }
    }
}

fn setup_terminal() -> anyhow::Result<TerminalGuard> {
    enable_raw_mode().context("failed to enable raw mode")?;
    let mut terminal = match Terminal::new(CrosstermBackend::new(stdout())) {
        Ok(terminal) => terminal,
        Err(err) => {
            let _ = disable_raw_mode();
            return Err(err).context("failed to create terminal");
        }
    };
    if let Err(err) = execute!(
        terminal.backend_mut(),
        crossterm::terminal::EnterAlternateScreen,
        Hide
    ) {
        let _ = disable_raw_mode();
        return Err(err).context("failed to enter alternate screen");
    }
    Ok(TerminalGuard {
        terminal: Some(terminal),
    })
}

/// Legacy M0 entry point (mpv handle + app only, no backend services).
pub async fn run_tui(mut handle: MpvHandle, app: App) -> anyhow::Result<()> {
    let mut guard = setup_terminal()?;
    let mut app = app;
    if let Some(track) = &app.track {
        if track.is_local() {
            handle.load(Path::new(&track.source_id));
        }
    }
    handle.set_volume(app.volume);

    let mut events = EventStream::new();
    let result = run_loop(&mut guard, &mut handle, &mut app, &mut events).await;
    drop(guard);
    handle.quit();
    result
}

async fn run_loop(
    guard: &mut TerminalGuard,
    handle: &mut MpvHandle,
    app: &mut App,
    events: &mut EventStream,
) -> anyhow::Result<()> {
    let mut result = Ok(());
    loop {
        if let Err(err) = guard
            .terminal
            .as_mut()
            .expect("terminal is initialized")
            .draw(|frame| crate::render(frame, app))
        {
            result = Err(err.into());
            break;
        }

        tokio::select! {
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
                        match app.handle_key(key) {
                            Action::Quit => break,
                            Action::TogglePause => handle.toggle_pause(),
                            Action::SeekBy(seconds) => handle.seek_by(seconds),
                            Action::SetVolume(volume) => handle.set_volume(volume),
                            Action::SetSpeed(speed) => handle.set_speed(speed.clamp(0.5, 2.0)),
                            Action::PlayTrack(track) if track.is_local() => {
                                handle.load(Path::new(&track.source_id));
                            }
                            _ => {}
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(err)) => {
                        result = Err(err.into());
                        break;
                    }
                    None => break,
                }
            }
            maybe_event = handle.events.recv() => {
                match maybe_event {
                    Some(event) => app.apply_audio_event(event),
                    None => break,
                }
            }
        }
    }
    result
}

enum UiEvent {
    SearchDone(Result<Vec<Track>, String>),
    LyricsDone(Option<LyricsResult>),
    ImportDone(Result<String, String>),
    ScanDone(Result<ScanResult, String>),
    SourceHealth(String, SourceHealthResult),
    AddonIdentified(Result<(String, String), String>),
    MonochromeTokenDone(Result<(String, i64), String>),
    Status(String),
    RadioTracks(Vec<Track>),
}

fn candidates_to_tracks(candidates: Vec<SourceCandidate>) -> Vec<Track> {
    candidates
        .into_iter()
        .map(|c| {
            let mut track = Track::new(SourceKind::YouTube, &c.track_id, &c.title, &c.artist);
            track.album = c.album;
            track.duration = c
                .duration_sec
                .filter(|d| *d > 0.0)
                .map(Duration::from_secs_f64);
            track.thumbnail_url = c.thumbnail_url;
            track.isrc = c.isrc;
            track
        })
        .collect()
}

fn save_checkpoint(backend: &Backend, app: &App) {
    let checkpoint = app.queue.to_checkpoint(app.position.as_millis() as u64);
    if let Ok(json) = serde_json::to_string(&checkpoint) {
        if let Some(parent) = backend.paths.queue_checkpoint_file().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(backend.paths.queue_checkpoint_file(), json);
    }
}

async fn fetch_lyrics_async(
    backend: &Backend,
    app: &mut App,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
) {
    let Some(track) = app.track.clone() else {
        return;
    };
    let query = backend.build_lyrics_query(&track);
    let repo = backend.lyrics.clone();
    let tx = ui_tx.clone();
    app.lyrics_loading = true;
    app.status = Some(format!("Fetching lyrics for {}…", track.title));
    tokio::spawn(async move {
        let response = repo.fetch_lyrics(&query).await;
        let _ = tx.send(UiEvent::LyricsDone(response.result));
    });
}

async fn start_track(
    backend: &Backend,
    app: &mut App,
    handle: &MpvHandle,
    track: &Track,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
    mpris: &Option<MprisService>,
) {
    app.track = Some(track.clone());
    app.position = Duration::ZERO;
    app.duration = track.duration;
    app.paused = false;
    app.history_recorded = false;
    app.set_lyrics(None);
    app.lyrics_loading = true;
    app.status = Some(format!("Resolving {} — {}…", track.title, track.artist));
    match backend.play_track(handle, track, app.volume).await {
        Ok(resolved) => {
            let label = obsidian_sources::format_quality_label(Some(&resolved.stream.format));
            app.status = Some(format!("Playing {} [{}]", track.title, label));
            app.bitrate_label = Some(label);
            if let Some(m) = mpris {
                m.update_track(
                    track,
                    track.duration.map(|d| d.as_millis() as i64).unwrap_or(0),
                    track.thumbnail_url.clone(),
                );
                m.set_playing(true);
                m.set_volume(app.volume);
            }
            if backend.settings().bool("notifications_enabled")
                || backend.settings().bool("show_os_notifications")
            {
                send_track_notification(backend.settings(), track);
            }
            if app.screen == Screen::Lyrics || app.lyrics.is_some() {
                fetch_lyrics_async(backend, app, ui_tx).await;
            }
        }
        Err(err) => {
            app.status = Some(format!("Playback failed: {err}"));
            app.paused = true;
        }
    }
    save_checkpoint(backend, app);
}

async fn start_queue_index(
    backend: &Backend,
    app: &mut App,
    handle: &MpvHandle,
    index: usize,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
    mpris: &Option<MprisService>,
) {
    if let Some(track) = app.queue.queue.get(index).cloned() {
        app.queue.index = index as isize;
        app.queue_cursor = index;
        start_track(backend, app, handle, &track, ui_tx, mpris).await;
    }
}

async fn advance_queue(
    backend: &Backend,
    app: &mut App,
    handle: &MpvHandle,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
    mpris: &Option<MprisService>,
    auto: bool,
    sleep_end_of_track: bool,
) {
    if sleep_end_of_track {
        handle.set_pause(true);
        app.paused = true;
        app.status = Some("Sleep timer: paused at end of track".to_string());
        return;
    }
    match app.queue.next_step(auto) {
        QueueStep::Play(index) => {
            start_queue_index(backend, app, handle, index, ui_tx, mpris).await;
        }
        QueueStep::RepeatCurrent | QueueStep::ReplayCurrent => {
            handle.play_index(0);
            handle.set_pause(false);
            app.position = Duration::ZERO;
            app.history_recorded = false;
        }
        QueueStep::End => {
            if obsidian_core::can_continue_with_radio(app.queue.source_type) {
                if let Some(last) = app.queue.queue.last().cloned() {
                    let yt = backend.resolver.registry.youtube.clone();
                    let tx = ui_tx.clone();
                    let known: std::collections::HashSet<String> = app
                        .queue
                        .queue
                        .iter()
                        .map(|t| t.source_id.clone())
                        .collect();
                    app.status = Some("Fetching radio continuation…".to_string());
                    tokio::spawn(async move {
                        if let Ok(cands) = yt.up_next(&last.source_id, 20).await {
                            let tracks: Vec<Track> = candidates_to_tracks(cands)
                                .into_iter()
                                .filter(|t| !known.contains(&t.source_id))
                                .collect();
                            let _ = tx.send(UiEvent::RadioTracks(tracks));
                        }
                    });
                    return;
                }
            }
            app.paused = true;
            app.status = Some("Queue finished".to_string());
        }
    }
    save_checkpoint(backend, app);
}

use obsidian_core::QueueStep;

async fn recv_mpris(rx: &mut Option<mpsc::UnboundedReceiver<MprisEvent>>) -> Option<MprisEvent> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

struct ActionContext<'a> {
    backend: &'a mut Backend,
    app: &'a mut App,
    handle: &'a MpvHandle,
    ui_tx: &'a mpsc::UnboundedSender<UiEvent>,
    mpris: &'a Option<MprisService>,
    sleep_deadline: &'a mut Option<tokio::time::Instant>,
    sleep_end_of_track: &'a mut bool,
}

async fn handle_action(mut action: Action, ctx: ActionContext<'_>) -> bool {
    let ActionContext {
        backend,
        app,
        handle,
        ui_tx,
        mpris,
        sleep_deadline,
        sleep_end_of_track,
    } = ctx;
    loop {
        match action {
            Action::None => return false,
            Action::Quit => return true,
            Action::TogglePause => {
                handle.toggle_pause();
                return false;
            }
            Action::SeekBy(seconds) => {
                handle.seek_by(seconds);
                return false;
            }
            Action::SetVolume(_) => {
                backend.apply_audio_settings(handle, app.volume);
                if let Some(m) = mpris {
                    m.set_volume(app.volume);
                }
                return false;
            }
            Action::NextTrack => {
                advance_queue(
                    backend,
                    app,
                    handle,
                    ui_tx,
                    mpris,
                    true,
                    *sleep_end_of_track,
                )
                .await;
                return false;
            }
            Action::PreviousTrack => {
                match app.queue.previous_step(app.position.as_millis() as u64) {
                    QueueStep::Play(index) => {
                        start_queue_index(backend, app, handle, index, ui_tx, mpris).await;
                    }
                    QueueStep::ReplayCurrent | QueueStep::RepeatCurrent => {
                        handle.play_index(0);
                        handle.set_pause(false);
                        app.position = Duration::ZERO;
                    }
                    QueueStep::End => {}
                }
                return false;
            }
            Action::ToggleShuffle => {
                app.status = Some(format!(
                    "Shuffle: {}",
                    if app.queue.shuffle { "on" } else { "off" }
                ));
                save_checkpoint(backend, app);
                return false;
            }
            Action::CycleRepeat => {
                app.status = Some(format!("Repeat: {}", app.queue.repeat.as_str()));
                save_checkpoint(backend, app);
                return false;
            }
            Action::ToggleLike => {
                if let Some(track) = app.track.clone() {
                    let liked = backend.toggle_like(&track);
                    if liked {
                        app.liked_ids.insert(track.source_id.clone());
                        app.status = Some(format!("Liked: {}", track.title));
                    } else {
                        app.liked_ids.remove(&track.source_id);
                        app.status = Some(format!("Unliked: {}", track.title));
                    }
                    let views = backend.reload_views();
                    apply_views(app, &views);
                }
                return false;
            }
            Action::ToggleFullPlayer => {
                return false;
            }
            Action::ToggleLyrics => {
                if app.screen == Screen::Lyrics && app.lyrics.is_none() {
                    fetch_lyrics_async(backend, app, ui_tx).await;
                }
                return false;
            }
            Action::SetSpeed(speed) => {
                handle.set_speed(speed.clamp(0.5, 2.0));
                let _ = backend.set_setting("playback_speed", serde_json::json!(speed));
                app.set_settings(backend.settings().clone());
                app.status = Some(format!("Speed: {:.2}×", speed));
                return false;
            }
            Action::SetSleepTimer(secs) => {
                if secs == 0 {
                    *sleep_deadline = None;
                    app.sleep_timer_remaining_secs = None;
                    app.status = Some("Sleep timer off".to_string());
                } else {
                    *sleep_deadline = Some(tokio::time::Instant::now() + Duration::from_secs(secs));
                    app.sleep_timer_remaining_secs = Some(secs);
                    app.status = Some(format!("Sleep timer: {secs}s"));
                }
                return false;
            }
            Action::SetSleepTimerEndOfTrack => {
                *sleep_end_of_track = !*sleep_end_of_track;
                app.sleep_timer_end_of_track = *sleep_end_of_track;
                app.status = Some(format!(
                    "Sleep at end of track: {}",
                    if *sleep_end_of_track { "on" } else { "off" }
                ));
                return false;
            }
            Action::PlayTrack(track) => {
                if app.screen == Screen::Search {
                    let _ =
                        backend
                            .library
                            .add_search_history(&obsidian_core::SearchHistoryRecord {
                                video_id: track.source_id.clone(),
                                title: track.title.clone(),
                                uploader: track.artist.clone(),
                                thumbnail_url: track.thumbnail_url.clone().unwrap_or_default(),
                                timestamp_ms: obsidian_library::now_ms(),
                            });
                }
                start_track(backend, app, handle, &track, ui_tx, mpris).await;
                return false;
            }
            Action::PlayPlaylist(id) => {
                if let Ok(Some(pl)) = backend.library.get_playlist(id) {
                    let tracks = backend.playlist_tracks_as_tracks(id);
                    if !tracks.is_empty() {
                        app.queue.set_queue(
                            tracks,
                            0,
                            QueueSourceType::Playlist,
                            Some(id.to_string()),
                            app.queue.shuffle,
                            (obsidian_library::now_ms() as u32).max(1),
                        );
                        start_queue_index(backend, app, handle, 0, ui_tx, mpris).await;
                        app.status = Some(format!("Playing playlist {}", pl.name));
                    }
                }
                return false;
            }
            Action::OpenPlaylist(id) => {
                let tracks = backend.playlist_tracks(id);
                app.set_playlist_tracks(Some(id), tracks);
                app.screen = Screen::Playlist;
                app.list_cursor = 0;
                return false;
            }
            Action::Search(query) => {
                if query.trim().is_empty() {
                    app.status = Some("Type a search query with /".to_string());
                    return false;
                }
                app.search_query = query.clone();
                app.status = Some(format!("Searching YouTube Music for \"{query}\"…"));
                let yt = backend.resolver.registry.youtube.clone();
                let tx = ui_tx.clone();
                tokio::spawn(async move {
                    match yt.search(&query, 20).await {
                        Ok(candidates) => {
                            let tracks = candidates_to_tracks(candidates);
                            let _ = tx.send(UiEvent::SearchDone(Ok(tracks)));
                        }
                        Err(err) => {
                            let _ = tx.send(UiEvent::SearchDone(Err(err)));
                        }
                    }
                });
                return false;
            }
            Action::ScanLibrary | Action::ScanFolders => {
                app.scan_progress = Some("Scanning local folders…".to_string());
                let lib = backend.library.clone();
                let paths = backend.paths.clone();
                let tx = ui_tx.clone();
                tokio::spawn(async move {
                    let res = tokio::task::spawn_blocking(move || {
                        obsidian_library::scan_all_folders(&lib, &paths, &mut |_p| {}, false)
                            .map_err(|e| e.to_string())
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                    let _ = tx.send(UiEvent::ScanDone(res));
                });
                return false;
            }
            Action::DownloadTrack(track) => {
                if track.is_local() {
                    app.status = Some("Local files do not need downloading".to_string());
                    return false;
                }
                let dm = backend.downloads.clone();
                let tx = ui_tx.clone();
                app.status = Some(format!("Downloading {} — {}…", track.title, track.artist));
                tokio::spawn(async move {
                    let req = DownloadRequest::from_track(&track, None);
                    let res = dm.download_track(&req).await;
                    let msg = if res.ok {
                        format!("Downloaded: {}", res.file_path.unwrap_or_default())
                    } else {
                        format!("Download failed: {}", res.error.unwrap_or_default())
                    };
                    let _ = tx.send(UiEvent::Status(msg));
                });
                return false;
            }
            Action::DownloadPlaylist(id) => {
                let name = backend
                    .library
                    .get_playlist(id)
                    .ok()
                    .flatten()
                    .map(|p| p.name)
                    .unwrap_or_else(|| "Downloads".to_string());
                let dm = backend.downloads.clone();
                let tx = ui_tx.clone();
                app.status = Some(format!("Downloading playlist {name}…"));
                tokio::spawn(async move {
                    let summary = dm.download_playlist(id, &name).await;
                    let _ = tx.send(UiEvent::Status(format!(
                        "Playlist download: {}/{} completed, {} failed",
                        summary.completed, summary.total, summary.failed
                    )));
                });
                return false;
            }
            Action::AddSelectedToQueue => {
                app.status = Some("Added to queue".to_string());
                save_checkpoint(backend, app);
                return false;
            }
            Action::PlayNextSelected => {
                app.status = Some("Will play next".to_string());
                save_checkpoint(backend, app);
                return false;
            }
            Action::AddToPlaylist {
                track,
                playlist_name,
            } => {
                let name = playlist_name.trim().to_string();
                if name.is_empty() {
                    app.status = Some("Playlist name cannot be empty".to_string());
                    return false;
                }
                let playlist_id = match backend.library.get_playlist_by_name(&name) {
                    Ok(Some(pl)) => pl.id,
                    _ => match backend.library.create_playlist(&name) {
                        Ok(id) => id,
                        Err(err) => {
                            app.status = Some(format!("Could not create playlist: {err}"));
                            return false;
                        }
                    },
                };
                match backend.library.add_track(
                    playlist_id,
                    &obsidian_library::TrackInput::from_track(&track),
                ) {
                    Ok(id) if id < 0 => {
                        app.status =
                            Some(format!("\"{}\" is already in playlist {name}", track.title));
                    }
                    Ok(_) => {
                        app.status = Some(format!("Added \"{}\" to playlist {name}", track.title));
                    }
                    Err(err) => {
                        app.status = Some(format!("Could not add to playlist: {err}"));
                    }
                }
                let views = backend.reload_views();
                apply_views(app, &views);
                return false;
            }
            Action::RemoveQueueAt(_) | Action::MoveQueueItem { .. } => {
                save_checkpoint(backend, app);
                return false;
            }
            Action::JumpToQueue(index) => {
                start_queue_index(backend, app, handle, index, ui_tx, mpris).await;
                return false;
            }
            Action::ClearQueue => {
                app.queue = QueueState::new();
                app.queue_cursor = 0;
                app.list_cursor = 0;
                handle.stop();
                app.track = None;
                app.paused = true;
                app.status = Some("Queue cleared".to_string());
                save_checkpoint(backend, app);
                return false;
            }
            Action::CreatePlaylist(name) => {
                match backend.library.create_playlist(&name) {
                    Ok(id) => {
                        let views = backend.reload_views();
                        apply_views(app, &views);
                        app.status = Some(format!("Created playlist {} (#{id})", name));
                    }
                    Err(err) => app.status = Some(format!("Could not create playlist: {err}")),
                }
                return false;
            }
            Action::RenamePlaylist { id, name } => {
                match backend.library.rename_playlist(id, &name) {
                    Ok(()) => {
                        let views = backend.reload_views();
                        apply_views(app, &views);
                        let tracks = backend.playlist_tracks(id);
                        app.set_playlist_tracks(Some(id), tracks);
                        app.status = Some(format!("Renamed playlist to {name}"));
                    }
                    Err(err) => app.status = Some(format!("Could not rename playlist: {err}")),
                }
                return false;
            }
            Action::DeletePlaylist(id) => {
                match backend.library.delete_playlist(id) {
                    Ok(()) => {
                        let views = backend.reload_views();
                        apply_views(app, &views);
                        app.screen = Screen::Library;
                        app.library_tab = LibraryTab::Playlists;
                        app.set_playlist_tracks(None, Vec::new());
                        app.status = Some("Playlist deleted".to_string());
                    }
                    Err(err) => app.status = Some(format!("Could not delete playlist: {err}")),
                }
                return false;
            }
            Action::RemoveTrackFromPlaylist {
                playlist_id,
                track_id,
            } => {
                let _ = backend.library.remove_track_by_id(track_id);
                let tracks = backend.playlist_tracks(playlist_id);
                app.set_playlist_tracks(Some(playlist_id), tracks);
                if app.list_cursor >= app.playlist_tracks.len() && app.list_cursor > 0 {
                    app.list_cursor -= 1;
                }
                app.status = Some("Removed track from playlist".to_string());
                return false;
            }
            Action::MovePlaylistTrack {
                playlist_id,
                track_id,
                delta,
            } => {
                if backend
                    .library
                    .move_track(playlist_id, track_id, delta)
                    .unwrap_or(false)
                {
                    let tracks = backend.playlist_tracks(playlist_id);
                    app.set_playlist_tracks(Some(playlist_id), tracks);
                    let new_cursor = app.list_cursor as isize + delta as isize;
                    app.list_cursor = new_cursor
                        .clamp(0, app.playlist_tracks.len().saturating_sub(1) as isize)
                        as usize;
                }
                return false;
            }
            Action::ImportInput(text) => {
                app.status = Some("Importing…".to_string());
                let library = backend.library.clone();
                let paths = backend.paths.clone();
                let settings = backend.settings().clone();
                let http = backend.http.clone();
                let tx = ui_tx.clone();
                tokio::spawn(async move {
                    let res = run_import(&library, &paths, &settings, &http, &text).await;
                    let _ = tx.send(UiEvent::ImportDone(res));
                });
                return false;
            }
            Action::ExportBackup => {
                match backend.export_backup() {
                    Ok(json) => {
                        let file = backend.paths.downloads_dir.join("obsidian-backup.json");
                        if let Some(parent) = file.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match std::fs::write(&file, json) {
                            Ok(()) => {
                                app.status = Some(format!("Backup exported to {}", file.display()))
                            }
                            Err(err) => app.status = Some(format!("Could not write backup: {err}")),
                        }
                    }
                    Err(err) => app.status = Some(format!("Could not export backup: {err}")),
                }
                return false;
            }
            Action::SetSetting { key, value } => {
                match backend.set_setting(&key, value) {
                    Ok(()) => {
                        app.set_settings(backend.settings().clone());
                        backend.apply_audio_settings(handle, app.volume);
                        if key == "playback_speed" {
                            handle.set_speed(backend.settings().playback_speed());
                        }
                        let views = backend.reload_views();
                        apply_views(app, &views);
                        app.status = Some(format!("Saved {key}"));
                        if (key.starts_with("lyrics") || key == "prioritize_syllable_sync")
                            && app.track.is_some()
                        {
                            fetch_lyrics_async(backend, app, ui_tx).await;
                        }
                        if key == "mpris_enabled" {
                            app.status = Some(format!("Saved {key} (applies next launch)"));
                        }
                    }
                    Err(err) => app.status = Some(format!("Could not save {key}: {err}")),
                }
                return false;
            }
            Action::ApplyEqPreset(name) => {
                match backend.apply_eq_preset(&name) {
                    Ok(()) => {
                        app.set_settings(backend.settings().clone());
                        backend.apply_audio_settings(handle, app.volume);
                        app.status = Some(format!("EQ preset: {name}"));
                    }
                    Err(err) => app.status = Some(format!("Could not apply preset: {err}")),
                }
                return false;
            }
            Action::AddAddon(url) => {
                app.status = Some(format!("Identifying addon at {url}…"));
                let tx = ui_tx.clone();
                tokio::spawn(async move {
                    let res = identify_addon_source(&url)
                        .await
                        .map(|(manifest, base_url)| (manifest.name, base_url));
                    let _ = tx.send(UiEvent::AddonIdentified(res));
                });
                return false;
            }
            Action::ToggleAddon(id) => {
                let mut configs = parse_addon_configs(backend.settings());
                if let Some(cfg) = configs.iter_mut().find(|c| c.id == id) {
                    cfg.enabled = !cfg.enabled;
                }
                let json = serialize_addon_configs(&configs);
                match backend.set_setting("addon_sources_json", serde_json::json!(json)) {
                    Ok(()) => {
                        app.set_settings(backend.settings().clone());
                        let views = backend.reload_views();
                        apply_views(app, &views);
                        app.status = Some("Addon toggled".to_string());
                    }
                    Err(err) => app.status = Some(format!("Could not save addon: {err}")),
                }
                return false;
            }
            Action::RefreshSourceHealth(id) => {
                if let Some(desc) = backend
                    .source_descriptors()
                    .into_iter()
                    .find(|d| d.id == id)
                {
                    app.status = Some(format!("Checking health of {}…", desc.label));
                    let resolver = backend.resolver.clone();
                    let settings = backend.settings().clone();
                    let tx = ui_tx.clone();
                    tokio::spawn(async move {
                        let health = resolver
                            .registry
                            .health_for_descriptor(&settings, &desc)
                            .await;
                        let _ = tx.send(UiEvent::SourceHealth(id, health));
                    });
                }
                return false;
            }
            Action::OpenMonochromeChallenge => {
                if open_in_browser(MONOCHROME_CHALLENGE_URL) {
                    app.status = Some(
                        "Opened Monochrome challenge in your browser; paste the token with m."
                            .to_string(),
                    );
                } else {
                    app.status = Some(format!(
                        "Open {MONOCHROME_CHALLENGE_URL} in your browser, then press m to paste the token."
                    ));
                }
                return false;
            }
            Action::PasteMonochromeToken(token) => {
                app.status = Some("Verifying Monochrome session…".to_string());
                let http = backend.http.clone();
                let tx = ui_tx.clone();
                tokio::spawn(async move {
                    let res = obsidian_sources::exchange_challenge_token(
                        &http,
                        MONOCHROME_SESSION_ENDPOINT,
                        &token,
                    )
                    .await
                    .map(|s| (s.session, s.expires));
                    let _ = tx.send(UiEvent::MonochromeTokenDone(res));
                });
                return false;
            }
            Action::AnswerInput(purpose, text) => match purpose {
                InputPurpose::Search => {
                    action = Action::Search(text);
                    continue;
                }
                InputPurpose::NewPlaylist => {
                    action = Action::CreatePlaylist(text);
                    continue;
                }
                InputPurpose::RenamePlaylist(id) => {
                    action = Action::RenamePlaylist { id, name: text };
                    continue;
                }
                InputPurpose::Import => {
                    action = Action::ImportInput(text);
                    continue;
                }
                InputPurpose::AddAddon => {
                    action = Action::AddAddon(text);
                    continue;
                }
                InputPurpose::MonochromeToken => {
                    action = Action::PasteMonochromeToken(text);
                    continue;
                }
                InputPurpose::EditSetting(key) => {
                    action = Action::SetSetting {
                        key,
                        value: serde_json::json!(text),
                    };
                    continue;
                }
                InputPurpose::AddToPlaylist => {
                    return false;
                }
                InputPurpose::AddLocalFolder => {
                    if let Err(err) = backend.library.add_local_folder(&text) {
                        app.status = Some(format!("Could not add folder: {err}"));
                    } else {
                        let mut folders = backend.settings().local_folders();
                        if !folders.contains(&text) {
                            folders.push(text.clone());
                            let _ =
                                backend.set_setting("local_folders", serde_json::json!(folders));
                            app.set_settings(backend.settings().clone());
                        }
                        app.status = Some(format!("Added folder {text}"));
                        action = Action::ScanLibrary;
                        continue;
                    }
                    return false;
                }
            },
            Action::CancelInput => {
                app.status = Some("Cancelled".to_string());
                return false;
            }
            Action::Navigate(screen) => {
                if screen == Screen::Lyrics && app.lyrics.is_none() && app.track.is_some() {
                    fetch_lyrics_async(backend, app, ui_tx).await;
                }
                return false;
            }
        }
    }
}

async fn recv_instance(lock: &Option<InstanceLock>) -> Option<Vec<String>> {
    match lock {
        Some(l) => l.next_message().await.ok(),
        None => std::future::pending().await,
    }
}

/// Full interactive TUI with all services wired: library, sources, lyrics, downloads, MPRIS.
pub async fn run_tui_with_backend(backend: Backend, app: App) -> anyhow::Result<()> {
    run_tui_with_backend_and_lock(backend, app, None).await
}

/// Same as [`run_tui_with_backend`], but also listens for requests from a second invocation
/// through the single-instance socket.
pub async fn run_tui_with_backend_and_lock(
    mut backend: Backend,
    app: App,
    instance_lock: Option<InstanceLock>,
) -> anyhow::Result<()> {
    let mut guard = setup_terminal()?;
    let mut app = app;
    let mut handle = backend.spawn_audio().await?;
    let views = backend.reload_views();
    apply_views(&mut app, &views);
    app.set_settings(backend.settings().clone());
    app.speed = backend.settings().playback_speed();
    app.volume = app.volume.min(100);
    let _ = backend.apply_audio_settings(&handle, 70);
    // Restore persisted queue checkpoint when no track was passed on the command line.
    if app.track.is_none() && app.queue.is_empty() {
        if let Ok(text) = std::fs::read_to_string(backend.paths.queue_checkpoint_file()) {
            if let Some(checkpoint) = parse_checkpoint(&text) {
                let position = checkpoint.position_ms;
                app.queue = QueueState::from_checkpoint(checkpoint);
                if let Some(current) = app.queue.current().cloned() {
                    app.track = Some(current);
                    app.duration = app.track.as_ref().and_then(|t| t.duration);
                    app.position = Duration::from_millis(position);
                    app.status = Some("Queue restored from checkpoint".to_string());
                }
            }
        }
    }
    if app.track.is_some() && app.queue.is_empty() {
        if let Some(track) = app.track.clone() {
            app.queue.set_queue(
                vec![track.clone()],
                0,
                QueueSourceType::SingleTrack,
                Some(track.source_id.clone()),
                false,
                1,
            );
        }
    }

    let (ui_tx, mut ui_rx) = mpsc::unbounded_channel::<UiEvent>();
    let mut download_rx = backend.downloads.subscribe();
    let (mpris, mut mpris_rx) = if backend.settings().bool("mpris_enabled") {
        let (mpris_tx, mpris_rx) = mpsc::unbounded_channel::<MprisEvent>();
        match MprisService::start(mpris_tx) {
            Some(service) => (Some(service), Some(mpris_rx)),
            None => (None, None),
        }
    } else {
        (None, None)
    };

    let mut events = EventStream::new();
    let mut sleep_deadline: Option<tokio::time::Instant> = None;
    let mut sleep_end_of_track = false;

    if app.track.is_some() {
        if let Some(track) = app.track.clone() {
            start_track(&backend, &mut app, &handle, &track, &ui_tx, &mpris).await;
        }
    }

    let mut result: anyhow::Result<()> = Ok(());
    let mut pending_actions: Vec<Action> = Vec::new();
    loop {
        if let Err(err) = guard
            .terminal
            .as_mut()
            .expect("terminal is initialized")
            .draw(|frame| crate::render(frame, &app))
        {
            result = Err(err.into());
            break;
        }

        pending_actions.clear();
        let mut auto_advance = false;

        tokio::select! {
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
                        let action = app.handle_key(key);
                        pending_actions.push(action);
                    }
                    Some(Ok(_)) => {}
                    Some(Err(err)) => {
                        result = Err(err.into());
                        break;
                    }
                    None => break,
                }
            }
            maybe_audio = handle.events.recv() => {
                match maybe_audio {
                    Some(event) => {
                        match &event {
                            AudioEvent::Position(d) => {
                                if !app.history_recorded && d.as_millis() as u64 >= 20_000 {
                                    if let Some(track) = &app.track {
                                        backend.record_history(track);
                                        app.history_recorded = true;
                                        let views = backend.reload_views();
                                        apply_views(&mut app, &views);
                                    }
                                }
                                if let Some(m) = &mpris {
                                    m.set_position(d.as_millis() as i64);
                                }
                            }
                            AudioEvent::EndOfFile { error: None } => {
                                auto_advance = true;
                            }
                            AudioEvent::Paused(p) => {
                                if let Some(m) = &mpris {
                                    m.set_playing(!*p);
                                }
                            }
                            _ => {}
                        }
                        app.apply_audio_event(event);
                    }
                    None => break,
                }
            }
            maybe_ui = ui_rx.recv() => {
                if let Some(ui_event) = maybe_ui {
                    match ui_event {
                        UiEvent::SearchDone(Ok(tracks)) => {
                            let count = tracks.len();
                            app.set_search_results(tracks);
                            app.status = Some(format!("Found {count} result(s)"));
                        }
                        UiEvent::SearchDone(Err(err)) => {
                            app.status = Some(format!("Search failed: {err}"));
                        }
                        UiEvent::LyricsDone(result) => {
                            app.set_lyrics(result);
                            if app.lyrics.is_none() {
                                app.status = Some("No lyrics found".to_string());
                            }
                        }
                        UiEvent::ImportDone(Ok(msg)) => {
                            let views = backend.reload_views();
                            apply_views(&mut app, &views);
                            app.status = Some(msg);
                        }
                        UiEvent::ImportDone(Err(err)) => {
                            app.status = Some(format!("Import failed: {err}"));
                        }
                        UiEvent::ScanDone(Ok(scan)) => {
                            app.scan_progress = None;
                            let views = backend.reload_views();
                            apply_views(&mut app, &views);
                            app.status = Some(format!(
                                "Scan complete: {} files, {} added, {} skipped, {} removed, {} errors",
                                scan.total, scan.added, scan.skipped, scan.removed, scan.errors
                            ));
                        }
                        UiEvent::ScanDone(Err(err)) => {
                            app.scan_progress = None;
                            app.status = Some(format!("Scan failed: {err}"));
                        }
                        UiEvent::SourceHealth(id, health) => {
                            app.status = Some(format!(
                                "Source {id}: {} {}",
                                if health.ok { "ok" } else { "fail" },
                                health.detail
                            ));
                            app.set_source_health(&id, health);
                        }
                        UiEvent::AddonIdentified(Ok((name, base_url))) => {
                            let config = SourceConfig {
                                id: format!("addon-{}", obsidian_library::now_ms()),
                                kind: SourceKind::Addon,
                                label: if name.trim().is_empty() { base_url.clone() } else { name.clone() },
                                base_url: base_url.clone(),
                                enabled: true,
                                allow_downloads: true,
                                check_valid_lossless: false,
                                supports_lossless: true,
                                supports_hi_res: false,
                                supports_dolby_atmos: false,
                                custom_headers: Default::default(),
                            };
                            let mut configs = parse_addon_configs(backend.settings());
                            configs.push(config);
                            let json = serialize_addon_configs(&configs);
                            match backend.set_setting("addon_sources_json", serde_json::json!(json)) {
                                Ok(()) => {
                                    app.set_settings(backend.settings().clone());
                                    let views = backend.reload_views();
                                    apply_views(&mut app, &views);
                                    app.status = Some(format!("Added addon {name} ({base_url})"));
                                }
                                Err(err) => app.status = Some(format!("Could not save addon: {err}")),
                            }
                        }
                        UiEvent::AddonIdentified(Err(err)) => {
                            app.status = Some(format!("Addon identification failed: {err}"));
                        }
                        UiEvent::MonochromeTokenDone(Ok((session, expires))) => {
                            let _ = backend.set_setting(
                                "monochrome_session_token",
                                serde_json::json!(session),
                            );
                            let _ = backend.set_setting(
                                "monochrome_session_expires_sec",
                                serde_json::json!(expires),
                            );
                            app.set_settings(backend.settings().clone());
                            app.status = Some("Native Lossless session verified".to_string());
                        }
                        UiEvent::MonochromeTokenDone(Err(err)) => {
                            app.status = Some(format!("Monochrome session failed: {err}"));
                        }
                        UiEvent::Status(msg) => {
                            app.status = Some(msg);
                        }
                        UiEvent::RadioTracks(tracks) => {
                            if !tracks.is_empty() {
                                let count = tracks.len();
                                let start = app.queue.append_tracks(tracks);
                                if let Some(start) = start {
                                    app.status = Some(format!("Added {count} radio track(s)"));
                                    if let Some(track) = app.queue.queue.get(start).cloned() {
                                        app.queue.index = start as isize;
                                        start_track(&backend, &mut app, &handle, &track, &ui_tx, &mpris).await;
                                    }
                                }
                            } else {
                                app.paused = true;
                                app.status = Some("Queue finished".to_string());
                            }
                        }
                    }
                }
            }
            maybe_download = download_rx.recv() => {
                if let Ok(event) = maybe_download {
                    app.apply_download_event(event);
                    let views = backend.reload_views();
                    apply_views(&mut app, &views);
                }
            }
            maybe_instance = recv_instance(&instance_lock) => {
                if let Some(args) = maybe_instance {
                    if let Some(last) = args.last() {
                        let p = std::path::PathBuf::from(last);
                        if p.is_file() {
                            let track = Track::from_local_path(&p);
                            pending_actions.push(Action::PlayTrack(track));
                        }
                    }
                }
            }
            maybe_mpris = recv_mpris(&mut mpris_rx) => {
                if let Some(ev) = maybe_mpris {
                    match ev {
                        MprisEvent::Play => handle.set_pause(false),
                        MprisEvent::Pause => handle.set_pause(true),
                        MprisEvent::PlayPause => handle.toggle_pause(),
                        MprisEvent::Stop => handle.stop(),
                        MprisEvent::Next => pending_actions.push(Action::NextTrack),
                        MprisEvent::Previous => pending_actions.push(Action::PreviousTrack),
                        MprisEvent::SeekByMs(ms) => handle.seek_by(ms as f64 / 1000.0),
                        MprisEvent::SeekAbsoluteMs(ms) => handle.seek_absolute(ms as f64 / 1000.0),
                        MprisEvent::SetVolume(v) => {
                            app.volume = ((v.clamp(0.0, 1.0)) * 100.0).round() as u8;
                            pending_actions.push(Action::SetVolume(app.volume));
                        }
                        MprisEvent::Quit => pending_actions.push(Action::Quit),
                    }
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(100)) => {
                if let Some(deadline) = sleep_deadline {
                    if tokio::time::Instant::now() >= deadline {
                        sleep_deadline = None;
                        app.sleep_timer_remaining_secs = None;
                        handle.set_pause(true);
                        app.status = Some("Sleep timer finished".to_string());
                    } else {
                        app.sleep_timer_remaining_secs = Some(
                            deadline.saturating_duration_since(tokio::time::Instant::now()).as_secs(),
                        );
                    }
                }
            }
        }

        if auto_advance {
            advance_queue(
                &backend,
                &mut app,
                &handle,
                &ui_tx,
                &mpris,
                true,
                sleep_end_of_track,
            )
            .await;
        }
        let actions = std::mem::take(&mut pending_actions);
        let mut quit = false;
        for action in actions {
            let ctx = ActionContext {
                backend: &mut backend,
                app: &mut app,
                handle: &handle,
                ui_tx: &ui_tx,
                mpris: &mpris,
                sleep_deadline: &mut sleep_deadline,
                sleep_end_of_track: &mut sleep_end_of_track,
            };
            if handle_action(action, ctx).await {
                quit = true;
                break;
            }
        }
        if quit {
            break;
        }
    }

    if let Some(m) = &mpris {
        m.shutdown();
    }
    save_checkpoint(&backend, &app);
    drop(guard);
    handle.quit();
    result
}

fn open_in_browser(url: &str) -> bool {
    use std::process::Stdio;
    for (program, args) in [
        ("xdg-open", vec![url]),
        ("gio", vec!["open", url]),
        ("open", vec![url]),
    ] {
        let mut cmd = std::process::Command::new(program);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if cmd.spawn().is_ok() {
            return true;
        }
    }
    false
}
