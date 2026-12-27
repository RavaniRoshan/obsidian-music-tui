use obsidian_audio::{
    apply_audio_settings, spawn_mpv_with_args, AudioError, MpvHandle, MpvOptions,
};
use obsidian_core::{
    DownloadRecord, HistoryRecord, LyricsFetchResponse, Playlist, PlaylistTrack, Settings,
    SourceKind, Track,
};
use obsidian_downloads::{DownloadManager, DownloadRequest, DownloadResult};
use obsidian_imports::{
    import_backup_json, import_folder_to_playlist, import_spotify_link, import_youtube_link,
    is_spotify_input, parse_youtube_input, YouTubeImportResult,
};
use obsidian_library::{
    is_wsl, now_ms, wsl_music_candidate, Library, Paths, ScanResult, SettingsStore, TrackInput,
};
use obsidian_lyrics::{LyricsQuery, LyricsRepository};
use obsidian_sources::{
    build_all_configs, ResolveOptions, ResolvedSourceStream, SourceDescriptor, SourceResolver,
    StreamRequest, YouTubeClient,
};
use std::sync::Arc;

pub struct Backend {
    pub paths: Paths,
    pub library: Library,
    pub settings_store: SettingsStore,
    pub resolver: SourceResolver,
    pub lyrics: Arc<LyricsRepository>,
    pub downloads: DownloadManager,
    pub mpv_path: String,
    pub audio_device: Option<String>,
    pub http: reqwest::Client,
}

pub fn format_history_timestamp(ms: i64) -> String {
    // Compact ISO-8601-like UTC timestamp.
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    let rem = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

impl Backend {
    /// Opens the database and settings, builds the resolvers and prepares the audio handle.
    pub async fn open(
        paths: Paths,
        mpv_path_override: Option<String>,
        audio_device: Option<String>,
    ) -> anyhow::Result<Self> {
        paths.ensure()?;
        let settings_store = SettingsStore::load(paths.settings_file())?;
        if !settings_store.exists() {
            let _ = settings_store.save();
        }
        let library = Library::open(paths.db_file())?;
        let settings = settings_store.get_all().clone();
        let resolver = SourceResolver::new(settings.clone());
        let lyrics = Arc::new(LyricsRepository::new(Some(library.clone())));
        let downloads = DownloadManager::new(library.clone(), paths.clone(), settings.clone());
        let mpv_path = mpv_path_override.unwrap_or_else(|| settings.mpv_path());
        let http = reqwest::Client::new();
        Ok(Self {
            paths,
            library,
            settings_store,
            resolver,
            lyrics,
            downloads,
            mpv_path,
            audio_device,
            http,
        })
    }

    pub async fn spawn_audio(&self) -> Result<MpvHandle, AudioError> {
        let options = MpvOptions {
            binary: std::path::PathBuf::from(&self.mpv_path),
            audio_output: None,
        };
        let mut extra: Vec<String> = Vec::new();
        if let Some(device) = &self.audio_device {
            if !device.trim().is_empty() {
                extra.push(format!("--audio-device={device}"));
            }
        }
        spawn_mpv_with_args(options, &extra).await
    }

    pub fn settings(&self) -> &Settings {
        self.settings_store.get_all()
    }

    /// Seeds first-run data: Liked Songs, the Downloads download folder, and the default local
    /// music folders (including the WSL `/mnt/c/Users/<user>/Music` candidate). Returns true when
    /// settings were changed.
    pub fn bootstrap_first_run(&mut self) -> anyhow::Result<bool> {
        self.library.ensure_liked_songs()?;
        self.library.ensure_download_folder("Downloads")?;
        let mut changed = false;
        let folders = self.settings_store.get_all().local_folders();
        if folders.is_empty() {
            let mut detected: Vec<String> = Vec::new();
            let home_music = std::env::var("HOME")
                .map(|h| std::path::PathBuf::from(h).join("Music"))
                .ok()
                .filter(|p| p.is_dir());
            if let Some(p) = home_music {
                detected.push(p.to_string_lossy().to_string());
            } else if let Some(p) = wsl_music_candidate() {
                detected.push(p.to_string_lossy().to_string());
            }
            for folder in detected {
                self.library.add_local_folder(&folder)?;
                let mut list = self.settings_store.get_all().local_folders();
                if !list.contains(&folder) {
                    list.push(folder);
                    self.settings_store
                        .set("local_folders", serde_json::json!(list))?;
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    pub fn local_tracks(&self) -> Vec<Track> {
        self.library
            .list_local_tracks()
            .map(|tracks| tracks.iter().map(|t| t.to_track()).collect())
            .unwrap_or_default()
    }

    pub fn playlists(&self) -> Vec<Playlist> {
        self.library.list_playlists().unwrap_or_default()
    }

    pub fn playlist_tracks(&self, playlist_id: i64) -> Vec<PlaylistTrack> {
        self.library.list_tracks(playlist_id).unwrap_or_default()
    }

    pub fn track_from_playlist_track(&self, pt: &PlaylistTrack) -> Track {
        if pt.video_id.starts_with("local:") {
            if let Ok(Some(local)) = self.library.get_local_track(&pt.video_id) {
                return local.to_track();
            }
        }
        pt.to_track()
    }

    pub fn playlist_tracks_as_tracks(&self, playlist_id: i64) -> Vec<Track> {
        self.playlist_tracks(playlist_id)
            .iter()
            .map(|pt| self.track_from_playlist_track(pt))
            .collect()
    }

    pub fn liked_tracks(&self) -> Vec<PlaylistTrack> {
        match self.library.get_liked_songs_playlist() {
            Ok(Some(pl)) => self.playlist_tracks(pl.id),
            _ => Vec::new(),
        }
    }

    pub fn liked_ids(&self) -> std::collections::HashSet<String> {
        self.library
            .liked_video_ids()
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    pub fn source_descriptors(&self) -> Vec<SourceDescriptor> {
        build_all_configs(self.settings())
    }

    pub fn refresh_after_settings_change(&mut self) {
        let settings = self.settings_store.get_all().clone();
        self.resolver = SourceResolver::new(settings.clone());
        self.downloads.update_settings(settings);
    }

    pub fn set_setting(&mut self, key: &str, value: serde_json::Value) -> Result<(), String> {
        self.settings_store
            .set(key, value)
            .map_err(|e| e.to_string())?;
        self.refresh_after_settings_change();
        Ok(())
    }

    pub fn apply_eq_preset(&mut self, name: &str) -> Result<(), String> {
        let mut settings = self.settings_store.get_all().clone();
        settings.apply_eq_preset(name).map_err(|e| e.to_string())?;
        let gains = settings
            .get("band_gains")
            .cloned()
            .unwrap_or(serde_json::json!([]));
        self.settings_store
            .set_many(&[
                ("band_gains".to_string(), gains),
                ("selected_preset".to_string(), serde_json::json!(name)),
            ])
            .map_err(|e| e.to_string())?;
        self.refresh_after_settings_change();
        Ok(())
    }

    /// Re-applies DSP filters, speed and volume to the running mpv instance.
    pub fn apply_audio_settings(&self, handle: &MpvHandle, volume: u8) -> u8 {
        let (_, effective) = apply_audio_settings(handle, self.settings(), volume);
        effective
    }

    pub fn scan_library_blocking(&self, force: bool) -> anyhow::Result<ScanResult> {
        obsidian_library::scan_all_folders(&self.library, &self.paths, &mut |_progress| {}, force)
    }

    pub async fn scan_library(&self, force: bool) -> anyhow::Result<ScanResult> {
        let library = self.library.clone();
        let paths = self.paths.clone();
        tokio::task::spawn_blocking(move || {
            obsidian_library::scan_all_folders(&library, &paths, &mut |_progress| {}, force)
        })
        .await?
    }

    pub async fn search_youtube(&self, query: &str) -> Result<Vec<Track>, String> {
        let candidates = self.resolver.registry.youtube.search(query, 20).await?;
        Ok(candidates
            .into_iter()
            .map(|c| {
                let mut track = Track::new(SourceKind::YouTube, &c.track_id, &c.title, &c.artist);
                track.album = c.album;
                track.duration = c
                    .duration_sec
                    .filter(|d| *d > 0.0)
                    .map(std::time::Duration::from_secs_f64);
                track.thumbnail_url = c.thumbnail_url;
                track.isrc = c.isrc;
                track
            })
            .collect())
    }

    pub fn build_lyrics_query(&self, track: &Track) -> LyricsQuery {
        let settings = self.settings();
        let mut q = LyricsQuery::new(
            track.source_id.clone(),
            track.title.clone(),
            track.artist.clone(),
            track.duration.map(|d| d.as_millis() as u64).unwrap_or(0),
        );
        q.album = track.album.clone();
        q.isrc = track.isrc.clone();
        q.sources = settings.lyrics_sources();
        q.order = settings.lyrics_source_order();
        q.prioritize_syllable_sync = settings.bool("prioritize_syllable_sync");
        if matches!(track.source, SourceKind::Local | SourceKind::Downloaded) {
            let p = std::path::Path::new(&track.source_id);
            if p.is_file() {
                q.local_path = Some(track.source_id.clone());
            } else if let Ok(Some(local)) = self.library.get_local_track(&track.source_id) {
                q.local_path = Some(local.path);
            }
        }
        q
    }

    pub async fn fetch_lyrics(&self, track: &Track) -> LyricsFetchResponse {
        let query = self.build_lyrics_query(track);
        self.lyrics.fetch_lyrics(&query).await
    }

    /// Converts `local:<sha1>` playlist ids into the actual local file path so mpv can play them.
    pub fn resolve_local_track(&self, track: &Track) -> Track {
        if matches!(track.source, SourceKind::Local | SourceKind::Downloaded)
            && !std::path::Path::new(&track.source_id).is_file()
        {
            if let Ok(Some(local)) = self.library.get_local_track(&track.source_id) {
                return local.to_track();
            }
        }
        track.clone()
    }

    pub async fn resolve_track(&self, track: &Track) -> Result<ResolvedSourceStream, String> {
        let fixed = self.resolve_local_track(track);
        self.resolver
            .resolve_best_stream(&fixed, Some(&self.library), &ResolveOptions::default())
            .await
    }

    /// Resolves and loads a track into mpv.
    pub async fn play_track(
        &self,
        handle: &MpvHandle,
        track: &Track,
        volume: u8,
    ) -> Result<ResolvedSourceStream, String> {
        let resolved = self.resolve_track(track).await?;
        let is_url = resolved.stream.url.starts_with("http://")
            || resolved.stream.url.starts_with("https://");
        if is_url && !resolved.stream.headers.is_empty() {
            handle.set_http_headers(&resolved.stream.headers);
        }
        self.apply_audio_settings(handle, volume);
        handle.load(std::path::Path::new(&resolved.stream.url));
        Ok(resolved)
    }

    pub fn toggle_pause(&self, handle: &MpvHandle, _paused: bool) {
        handle.toggle_pause();
    }

    pub fn seek_by(&self, handle: &MpvHandle, seconds: f64) {
        handle.seek_by(seconds);
    }

    pub fn set_volume(&self, handle: &MpvHandle, volume: u8) {
        let _ = apply_audio_settings(handle, self.settings(), volume.min(100));
    }

    pub fn set_speed(&self, handle: &MpvHandle, speed: f64) {
        handle.set_speed(speed.clamp(0.5, 2.0));
    }

    pub fn toggle_like(&self, track: &Track) -> bool {
        let liked = self.library.is_liked(&track.source_id).unwrap_or(false);
        self.library
            .set_liked(
                &track.source_id,
                &track.title,
                &track.artist,
                track.thumbnail_url.as_deref(),
                !liked,
            )
            .unwrap_or(liked)
    }

    pub fn record_history(&self, track: &Track) {
        let ts = now_ms();
        let record = HistoryRecord {
            video_id: track.source_id.clone(),
            title: track.title.clone(),
            uploader: track.artist.clone(),
            thumbnail_url: track.thumbnail_url.clone().unwrap_or_default(),
            timestamp_ms: ts,
            timestamp_str: format_history_timestamp(ts),
            play_count: 1,
            last_source: "player".to_string(),
        };
        let _ = self.library.record_play(&record);
    }

    pub fn download_request_for(&self, track: &Track) -> DownloadRequest {
        DownloadRequest::from_track(track, None)
    }

    pub async fn download_track(&self, track: &Track) -> DownloadResult {
        let req = self.download_request_for(track);
        self.downloads.download_track(&req).await
    }

    pub fn refresh_download_lists(&self) -> (Vec<DownloadRecord>, Vec<Playlist>) {
        (
            self.library.list_downloads().unwrap_or_default(),
            self.library.list_playlists().unwrap_or_default(),
        )
    }

    /// Handles the Import input modal: YouTube/Spotify link, local folder, audio file or backup JSON.
    pub async fn import_input(&self, text: &str) -> Result<String, String> {
        run_import(
            &self.library,
            &self.paths,
            self.settings(),
            &self.http,
            text,
        )
        .await
    }

    pub fn reload_views(&self) -> Views {
        Views {
            local_tracks: self.local_tracks(),
            playlists: self.playlists(),
            liked_tracks: self.liked_tracks(),
            liked_ids: self.liked_ids(),
            downloads: self.library.list_downloads().unwrap_or_default(),
            history: self.library.list_history(200).unwrap_or_default(),
            sources: self.source_descriptors(),
        }
    }

    pub fn export_backup(&self) -> Result<String, String> {
        obsidian_imports::export_backup_json(&self.library).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Views {
    pub local_tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub liked_tracks: Vec<PlaylistTrack>,
    pub liked_ids: std::collections::HashSet<String>,
    pub downloads: Vec<DownloadRecord>,
    pub history: Vec<HistoryRecord>,
    pub sources: Vec<SourceDescriptor>,
}

pub fn apply_views(app: &mut crate::App, views: &Views) {
    app.set_local_tracks(views.local_tracks.clone());
    app.set_playlists(views.playlists.clone());
    app.set_liked_tracks(views.liked_tracks.clone());
    app.set_liked_ids(views.liked_ids.clone());
    app.set_downloads(views.downloads.clone());
    app.set_history(views.history.clone());
    app.set_sources(views.sources.clone());
}

pub fn request_tier_for_settings(settings: &Settings) -> StreamRequest {
    StreamRequest::for_settings(settings)
}

pub fn wsl_hint() -> Option<String> {
    if is_wsl() {
        wsl_music_candidate()
            .map(|p| format!("WSL detected. Windows Music folder: {}", p.display()))
    } else {
        None
    }
}

pub fn add_folder_to_library(
    library: &Library,
    paths: &Paths,
    folder: &std::path::Path,
) -> anyhow::Result<usize> {
    import_folder_to_playlist(library, paths, folder, None, false).map(|r| r.added)
}

pub fn track_input_for(track: &Track) -> TrackInput {
    TrackInput::from_track(track)
}

/// Import implementation shared by the TUI and CLI (runs without mutating Backend).
pub async fn run_import(
    library: &Library,
    paths: &Paths,
    settings: &Settings,
    http: &reqwest::Client,
    text: &str,
) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Nothing to import".to_string());
    }
    let path = std::path::Path::new(trimmed);
    if path.exists() {
        if path.is_dir() {
            let result = import_folder_to_playlist(library, paths, path, None, false)
                .map_err(|e| e.to_string())?;
            return Ok(format!(
                "Imported {} track(s) into playlist {}",
                result.added, result.name
            ));
        }
        if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if ext == "json" {
                let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
                let summary = import_backup_json(library, &content).map_err(|e| e.to_string())?;
                return Ok(format!(
                    "Backup restored: {} history, {} search, {} playlists, {} tracks, {} shelves",
                    summary.history,
                    summary.search_history,
                    summary.playlists,
                    summary.tracks,
                    summary.home_shelves
                ));
            }
            if obsidian_library::is_audio_extension(path) {
                let outcome = obsidian_library::scan_file(library, paths, path, false);
                if let Some(err) = outcome.error {
                    return Err(err);
                }
                return Ok(format!("Indexed {}", path.display()));
            }
        }
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let summary = import_backup_json(library, trimmed).map_err(|e| e.to_string())?;
        return Ok(format!(
            "Backup restored: {} history, {} search, {} playlists, {} tracks, {} shelves",
            summary.history,
            summary.search_history,
            summary.playlists,
            summary.tracks,
            summary.home_shelves
        ));
    }
    if is_spotify_input(trimmed) {
        let yt = YouTubeClient::new(settings.ytdlp_path());
        match import_spotify_link(library, &yt, http, trimmed).await? {
            obsidian_imports::SpotifyImportResult::Track { track } => Ok(format!(
                "Matched Spotify track: {} — {}",
                track.title, track.artist
            )),
            obsidian_imports::SpotifyImportResult::Playlist {
                name,
                total,
                matched,
                skipped,
                ..
            } => Ok(format!(
                "Imported Spotify playlist {name}: {matched}/{total} matched ({skipped} skipped)"
            )),
        }
    } else if parse_youtube_input(trimmed).is_some() {
        let ytdlp = settings.ytdlp_path();
        match import_youtube_link(library, &ytdlp, trimmed).await? {
            YouTubeImportResult::Video { track } => Ok(format!(
                "Loaded YouTube track: {} — {}",
                track.title, track.artist
            )),
            YouTubeImportResult::Playlist {
                name, total, added, ..
            } => Ok(format!(
                "Imported YouTube playlist {name}: {total} tracks ({added} new)"
            )),
        }
    } else {
        Err("Unrecognized import input (expected a YouTube/Spotify link, folder path, audio file or backup JSON)".to_string())
    }
}
