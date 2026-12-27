use crate::tagger::{embed_tags_with, TagMetadata};
use futures_util::StreamExt;
use obsidian_core::{DownloadQuality, DownloadRecord, DownloadStatus, Settings, SourceKind, Track};
use obsidian_library::{now_ms, Library, Paths, TrackInput};
use obsidian_sources::{
    clean_title, is_manifest_url, ResolveOptions, SourceResolver, StreamFormat, StreamRequest,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::sync::{broadcast, watch, Semaphore};

pub const MAX_CONCURRENT: usize = 3;

#[derive(Debug, Clone, Default)]
pub struct DownloadRequest {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration_sec: Option<f64>,
    pub playlist_name: Option<String>,
    pub folder_id: Option<i64>,
    pub lyrics: Option<String>,
}

impl DownloadRequest {
    pub fn from_track(track: &Track, playlist_name: Option<String>) -> Self {
        Self {
            video_id: track.source_id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            thumbnail_url: track.thumbnail_url.clone(),
            duration_sec: track.duration.map(|d| d.as_secs_f64()),
            playlist_name,
            folder_id: None,
            lyrics: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadProgressEvent {
    pub video_id: String,
    pub status: DownloadStatus,
    pub progress: f64,
    pub title: String,
    pub error: Option<String>,
    pub local_file_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DownloadResult {
    pub ok: bool,
    pub file_path: Option<String>,
    pub error: Option<String>,
}

impl DownloadResult {
    pub fn success(file_path: impl Into<String>) -> Self {
        Self {
            ok: true,
            file_path: Some(file_path.into()),
            error: None,
        }
    }
    pub fn failure(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            file_path: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaylistDownloadSummary {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: bool,
}

/// Port of `DownloadManager.sanitizeFileComponent`.
pub fn sanitize_file_component(name: &str, fallback: &str) -> String {
    let mut cleaned = String::new();
    for ch in name.chars() {
        match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => cleaned.push('_'),
            '\r' | '\n' | '\t' => cleaned.push(' '),
            _ => cleaned.push(ch),
        }
    }
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        fallback.to_string()
    } else {
        collapsed
    }
}

pub fn clean_artist_for_display(artist: &str) -> String {
    let mut cleaned = artist.to_string();
    for pattern in [" - Topic", "- Topic", "-Topic"] {
        while let Some(idx) = cleaned.to_lowercase().find(&pattern.to_lowercase()) {
            cleaned.replace_range(idx..idx + pattern.len(), "");
        }
    }
    // remove VEVO suffix anywhere, case-insensitive (like replace(/VEVO/gi, ''))
    loop {
        let lower = cleaned.to_lowercase();
        match lower.find("vevo") {
            Some(idx) => {
                cleaned.replace_range(idx..idx + 4, "");
            }
            None => break,
        }
    }
    let mut out = String::new();
    for ch in cleaned.chars() {
        match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => out.push('_'),
            _ => out.push(ch),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Port of `DownloadManager.buildOutputFileName`: `Title - Artist.ext`, capped at 120 chars.
pub fn build_output_file_name(title: &str, artist: &str, ext: &str) -> String {
    let clean_ext = if ext.trim().is_empty() {
        "m4a".to_string()
    } else {
        ext.trim_start_matches('.').to_lowercase()
    };
    let cleaned_title = clean_title(title, artist);
    let title_for_name = if cleaned_title.is_empty() {
        title
    } else {
        &cleaned_title
    };
    let safe_title = sanitize_file_component(title_for_name, "Track");
    let artist_clean = clean_artist_for_display(artist);
    let weak_artist = artist_clean.is_empty()
        || matches!(
            artist_clean.to_lowercase().as_str(),
            "unknown artist" | "various artists"
        );
    let mut base = safe_title.clone();
    if !weak_artist
        && !safe_title
            .to_lowercase()
            .contains(&artist_clean.to_lowercase())
    {
        base = format!("{safe_title} - {artist_clean}");
    }
    let base: String = base.chars().take(120).collect();
    let base = base.trim_end();
    format!("{base}.{clean_ext}")
}

/// Port of `DownloadManager.resolveDownloadExtension`.
pub fn resolve_download_extension(format: Option<&StreamFormat>, url: &str) -> String {
    let codec = format
        .and_then(|f| f.codec.as_deref())
        .unwrap_or("")
        .to_lowercase();
    let path_lower = url
        .split('?')
        .next()
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if codec.contains("wav")
        || codec.contains("pcm")
        || codec.contains("lpcm")
        || path_lower.ends_with(".wav")
    {
        return "wav".to_string();
    }
    if codec.contains("aiff") || path_lower.ends_with(".aiff") || path_lower.ends_with(".aif") {
        return "aiff".to_string();
    }
    if codec.contains("alac") {
        return "m4a".to_string();
    }
    if codec.contains("flac") || path_lower.ends_with(".flac") {
        return "flac".to_string();
    }
    if codec.contains("mp3") || codec.contains("mpeg") || path_lower.ends_with(".mp3") {
        return "mp3".to_string();
    }
    if codec == "ogg" || codec.contains("vorbis") || path_lower.ends_with(".ogg") {
        return "ogg".to_string();
    }
    if codec.contains("opus") {
        return "opus".to_string();
    }
    if codec.contains("webm") || path_lower.ends_with(".webm") {
        return "webm".to_string();
    }
    if format.map(|f| f.is_lossless).unwrap_or(false) {
        return "flac".to_string();
    }
    "m4a".to_string()
}

pub fn request_for_download_quality(
    quality: DownloadQuality,
    wants_dolby_atmos: bool,
) -> StreamRequest {
    match quality {
        DownloadQuality::Standard => StreamRequest::Capped {
            max_kbps: 128,
            wants_dolby_atmos,
        },
        DownloadQuality::High => StreamRequest::Best { wants_dolby_atmos },
        DownloadQuality::Lossless | DownloadQuality::MonochromeLossless => {
            StreamRequest::Lossless { wants_dolby_atmos }
        }
    }
}

fn current_year() -> i32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + if m <= 2 { 1 } else { 0 }) as i32
}

#[derive(Clone)]
pub struct DownloadManager {
    pub library: Library,
    pub paths: Paths,
    pub settings: Settings,
    resolver: SourceResolver,
    semaphore: Arc<Semaphore>,
    active: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    progress_tx: broadcast::Sender<DownloadProgressEvent>,
}

impl DownloadManager {
    pub fn new(library: Library, paths: Paths, settings: Settings) -> Self {
        let (progress_tx, _) = broadcast::channel(256);
        let resolver = SourceResolver::new(settings.clone());
        Self {
            library,
            paths,
            settings,
            resolver,
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT)),
            active: Arc::new(Mutex::new(HashMap::new())),
            progress_tx,
        }
    }

    pub fn update_settings(&mut self, settings: Settings) {
        self.resolver = SourceResolver::new(settings.clone());
        self.settings = settings;
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DownloadProgressEvent> {
        self.progress_tx.subscribe()
    }

    pub fn is_active(&self, video_id: &str) -> bool {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(video_id)
    }

    pub fn cancel_download(&self, video_id: &str) -> bool {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        match active.get(video_id) {
            Some(sender) => {
                let _ = sender.send(true);
                true
            }
            None => false,
        }
    }

    pub fn cancel_all(&self) {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        for sender in active.values() {
            let _ = sender.send(true);
        }
    }

    fn emit(&self, event: DownloadProgressEvent) {
        let _ = self.progress_tx.send(event);
    }

    pub fn downloads_dir(&self) -> PathBuf {
        match self.settings.download_directory() {
            Some(dir) => PathBuf::from(dir),
            None => self.paths.downloads_dir.clone(),
        }
    }

    async fn fetch_to_file(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        dest: &Path,
        cancel_rx: &watch::Receiver<bool>,
        video_id: &str,
        title: &str,
    ) -> Result<(), String> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| format!("http client error: {e}"))?;
        let mut req = client.get(url);
        for (k, v) in headers {
            req = req.header(k, v);
        }
        let response = req
            .send()
            .await
            .map_err(|e| format!("download request failed: {e}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "HTTP {} while downloading audio",
                response.status().as_u16()
            ));
        }
        let total = response.content_length().unwrap_or(0);
        let mut file = tokio::fs::File::create(dest)
            .await
            .map_err(|e| format!("could not create staging file: {e}"))?;
        let mut stream = response.bytes_stream();
        let mut received: u64 = 0;
        let mut last_emit = std::time::Instant::now();
        while let Some(chunk) = stream.next().await {
            if *cancel_rx.borrow() {
                return Err("Cancelled".to_string());
            }
            let chunk = chunk.map_err(|e| format!("download stream error: {e}"))?;
            file.write_all(&chunk)
                .await
                .map_err(|e| format!("could not write staging file: {e}"))?;
            received += chunk.len() as u64;
            if total > 0 {
                let now = std::time::Instant::now();
                if now.duration_since(last_emit) >= Duration::from_millis(50) {
                    last_emit = now;
                    let fraction = (received as f64 / total as f64).min(0.99) * 0.9;
                    self.library
                        .update_download_progress(video_id, fraction, DownloadStatus::Downloading)
                        .ok();
                    self.emit(DownloadProgressEvent {
                        video_id: video_id.to_string(),
                        status: DownloadStatus::Downloading,
                        progress: fraction,
                        title: title.to_string(),
                        error: None,
                        local_file_path: None,
                    });
                }
            }
        }
        file.flush()
            .await
            .map_err(|e| format!("could not flush staging file: {e}"))?;
        if *cancel_rx.borrow() {
            return Err("Cancelled".to_string());
        }
        if total > 0 && received < total {
            return Err(format!("Incomplete download ({received}/{total} bytes)"));
        }
        Ok(())
    }

    async fn fetch_artwork(&self, video_id: &str, thumbnail_url: Option<&str>) -> Option<String> {
        let url = thumbnail_url?;
        if !url.to_lowercase().starts_with("http://") && !url.to_lowercase().starts_with("https://")
        {
            return None;
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .ok()?;
        let response = client.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
        let bytes = response.bytes().await.ok()?;
        if bytes.is_empty() {
            return None;
        }
        let ext = if content_type.contains("png") {
            ".png"
        } else if content_type.contains("webp") {
            ".webp"
        } else {
            ".jpg"
        };
        let dir = self.downloads_dir().join("artwork");
        std::fs::create_dir_all(&dir).ok()?;
        let safe_id = sanitize_file_component(video_id, "artwork");
        let file = dir.join(format!("{safe_id}{ext}"));
        std::fs::write(&file, &bytes).ok()?;
        Some(file.to_string_lossy().to_string())
    }

    /// Downloads a single track: resolves the best stream for the configured download quality,
    /// streams to a staging file, embeds tags + cover with ffmpeg, publishes the final file into
    /// the download folder, and updates the database.
    pub async fn download_track(&self, req: &DownloadRequest) -> DownloadResult {
        if req.video_id.is_empty() {
            return DownloadResult::failure("Missing track id");
        }
        if let Ok(Some(existing)) = self.library.get_download(&req.video_id) {
            if existing.status == DownloadStatus::Completed {
                if let Some(path) = &existing.local_file_path {
                    if Path::new(path).is_file() {
                        return DownloadResult::success(path.clone());
                    }
                }
            }
        }
        let cancel_tx = {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            if active.contains_key(&req.video_id) {
                return DownloadResult::failure("Already downloading");
            }
            let (tx, _rx) = watch::channel(false);
            active.insert(req.video_id.clone(), tx.clone());
            tx
        };
        let cancel_rx = cancel_tx.subscribe();

        let downloads_dir = self.downloads_dir();
        if let Err(err) = std::fs::create_dir_all(&downloads_dir) {
            self.finish_active(&req.video_id, &cancel_tx, None, &req.video_id, None);
            return DownloadResult::failure(format!("could not create downloads dir: {err}"));
        }
        let folder_name = sanitize_file_component(
            req.playlist_name.as_deref().unwrap_or("").trim(),
            "Downloads",
        );
        let folder_name = if req
            .playlist_name
            .as_deref()
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
        {
            "Downloads".to_string()
        } else {
            folder_name
        };
        let folder_id = match req.folder_id {
            Some(id) => Some(id),
            None => match self.library.ensure_download_folder(&folder_name) {
                Ok(id) => Some(id),
                Err(err) => {
                    self.finish_active(&req.video_id, &cancel_tx, None, &req.video_id, None);
                    return DownloadResult::failure(format!(
                        "could not create download folder: {err}"
                    ));
                }
            },
        };
        let folder_id = folder_id.unwrap_or(0);
        let _ = self.library.add_track_with_options(
            folder_id,
            &TrackInput {
                video_id: req.video_id.clone(),
                title: req.title.clone(),
                artist: req.artist.clone(),
                thumbnail_url: req.thumbnail_url.clone().unwrap_or_default(),
                duration_sec: req.duration_sec,
                ..Default::default()
            },
            true,
        );
        let existing_record = self.library.get_download(&req.video_id).ok().flatten();
        let record = DownloadRecord {
            video_id: req.video_id.clone(),
            title: req.title.clone(),
            artist: req.artist.clone(),
            thumbnail_url: req.thumbnail_url.clone().unwrap_or_default(),
            local_artwork_path: existing_record
                .as_ref()
                .and_then(|r| r.local_artwork_path.clone()),
            local_file_path: existing_record
                .as_ref()
                .and_then(|r| r.local_file_path.clone()),
            progress: 0.0,
            status: DownloadStatus::Pending,
            added_at: existing_record
                .as_ref()
                .map(|r| r.added_at)
                .unwrap_or_else(now_ms),
        };
        let _ = self.library.upsert_download(&record);
        self.emit(DownloadProgressEvent {
            video_id: req.video_id.clone(),
            status: DownloadStatus::Pending,
            progress: 0.0,
            title: req.title.clone(),
            error: None,
            local_file_path: None,
        });

        let permit = match self.semaphore.clone().acquire_owned().await {
            Ok(permit) => permit,
            Err(err) => {
                self.finish_active(
                    &req.video_id,
                    &cancel_tx,
                    Some(folder_id),
                    &req.video_id,
                    None,
                );
                return DownloadResult::failure(format!("download queue closed: {err}"));
            }
        };

        let mut tmp_raw: Option<PathBuf> = None;
        let mut tmp_out: Option<PathBuf> = None;
        let outcome: Result<String, String> = async {
            if *cancel_rx.borrow() {
                return Err("Cancelled".to_string());
            }
            let _ = self.library.update_download_progress(
                &req.video_id,
                0.0,
                DownloadStatus::Downloading,
            );
            self.emit(DownloadProgressEvent {
                video_id: req.video_id.clone(),
                status: DownloadStatus::Downloading,
                progress: 0.0,
                title: req.title.clone(),
                error: None,
                local_file_path: None,
            });

            let track = Track::new(
                SourceKind::YouTube,
                &req.video_id,
                &req.title,
                &req.artist,
            );
            let download_request = request_for_download_quality(
                DownloadQuality::parse(self.settings.str("download_quality"))
                    .unwrap_or(DownloadQuality::Lossless),
                self.settings.bool("dolby_atmos"),
            );
            let resolved = self
                .resolver
                .resolve_best_stream(
                    &track,
                    Some(&self.library),
                    &ResolveOptions {
                        for_download: true,
                        request: Some(download_request),
                    },
                )
                .await?;
            if is_manifest_url(Some(&resolved.stream.url)) {
                return Err(
                    "The source returned a streaming manifest (HLS/DASH) that cannot be saved as a file"
                        .to_string(),
                );
            }
            let mut stream = resolved.stream.clone();
            if stream.format.is_dolby_atmos {
                // Fall back to standard YouTube audio for downloads (E-AC-3 is not a portable download).
                let yt = self
                    .resolver
                    .youtube()
                    .resolve_stream(&req.video_id, false, false)
                    .await?;
                stream.url = yt.url;
                stream.headers = yt.headers;
                stream.format = yt.format;
                stream.below_request = true;
            }

            let ext = resolve_download_extension(Some(&stream.format), &stream.url);
            let staging_dir = downloads_dir.join(".staging");
            tokio::fs::create_dir_all(&staging_dir)
                .await
                .map_err(|e| format!("could not create staging dir: {e}"))?;
            let safe_id = sanitize_file_component(&req.video_id, "track");
            let raw_path = staging_dir.join(format!("{safe_id}.raw.{ext}"));
            let tagged_path = staging_dir.join(format!("{safe_id}.tagged.{ext}"));
            let _ = std::fs::remove_file(&raw_path);
            let _ = std::fs::remove_file(&tagged_path);
            tmp_raw = Some(raw_path.clone());
            tmp_out = Some(tagged_path.clone());

            self.fetch_to_file(
                &stream.url,
                &stream.headers,
                &raw_path,
                &cancel_rx,
                &req.video_id,
                &req.title,
            )
            .await?;
            if *cancel_rx.borrow() {
                return Err("Cancelled".to_string());
            }

            let artwork = self
                .fetch_artwork(&req.video_id, req.thumbnail_url.as_deref())
                .await;
            let metadata = TagMetadata {
                title: Some(req.title.clone()),
                artist: Some(req.artist.clone()),
                album: req.album.clone(),
                album_artist: Some(req.artist.clone()),
                date: Some(current_year().to_string()),
                lyrics: req.lyrics.clone(),
                ..Default::default()
            };
            let final_name = build_output_file_name(&req.title, &req.artist, &ext);
            let final_dir = downloads_dir.join(&folder_name);
            tokio::fs::create_dir_all(&final_dir)
                .await
                .map_err(|e| format!("could not create download folder: {e}"))?;
            let final_path = final_dir.join(final_name);

            let ffmpeg = self.settings.ffmpeg_path();
            let tag_result = embed_tags_with(
                &ffmpeg,
                &raw_path,
                &tagged_path,
                &metadata,
                artwork.as_deref().map(Path::new),
            )
            .await;
            if !tag_result.ok || !tagged_path.is_file() || std::fs::metadata(&tagged_path).map(|m| m.len() == 0).unwrap_or(true) {
                std::fs::copy(&raw_path, &tagged_path)
                    .map_err(|e| format!("could not copy staged audio: {e}"))?;
            }
            std::fs::rename(&tagged_path, &final_path)
                .map_err(|e| format!("could not publish download: {e}"))?;
            tmp_out = None;

            let final_path_str = final_path.to_string_lossy().to_string();
            self.library
                .mark_download_completed(
                    &req.video_id,
                    &final_path_str,
                    artwork.as_deref(),
                    Some(&req.title),
                    Some(&req.artist),
                    Some(req.thumbnail_url.as_deref().unwrap_or("")),
                )
                .map_err(|e| format!("could not update download record: {e}"))?;
            self.emit(DownloadProgressEvent {
                video_id: req.video_id.clone(),
                status: DownloadStatus::Completed,
                progress: 1.0,
                title: req.title.clone(),
                error: None,
                local_file_path: Some(final_path_str.clone()),
            });
            Ok(final_path_str)
        }
        .await;

        drop(permit);
        self.finish_active(
            &req.video_id,
            &cancel_tx,
            Some(folder_id),
            &req.video_id,
            None,
        );
        if let Some(path) = &tmp_raw {
            let _ = std::fs::remove_file(path);
        }
        if let Some(path) = &tmp_out {
            let _ = std::fs::remove_file(path);
        }
        match outcome {
            Ok(path) => DownloadResult::success(path),
            Err(message) => {
                if message == "Cancelled" {
                    let _ = self.library.delete_download(&req.video_id);
                    self.cancel_event_cleanup(&req.video_id);
                } else {
                    let _ = self.library.mark_download_failed(&req.video_id);
                }
                self.emit(DownloadProgressEvent {
                    video_id: req.video_id.clone(),
                    status: DownloadStatus::Failed,
                    progress: 0.0,
                    title: req.title.clone(),
                    error: Some(message.clone()),
                    local_file_path: None,
                });
                DownloadResult::failure(message)
            }
        }
    }

    fn cancel_event_cleanup(&self, _video_id: &str) {}

    fn finish_active(
        &self,
        video_id: &str,
        sender: &watch::Sender<bool>,
        folder_id: Option<i64>,
        _title: &str,
        _err: Option<&str>,
    ) {
        {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            if active
                .get(video_id)
                .map(|existing| existing.same_channel(sender))
                .unwrap_or(false)
            {
                active.remove(video_id);
            }
        }
        if let Some(folder_id) = folder_id {
            if folder_id > 0 {
                let _ = self.library.update_track_count(folder_id);
            }
        }
    }

    /// Downloads every track of a playlist into a download folder named after the playlist,
    /// with a maximum of 3 parallel downloads.
    pub async fn download_playlist(
        &self,
        playlist_id: i64,
        playlist_name: &str,
    ) -> PlaylistDownloadSummary {
        let folder_name = if playlist_name.trim().is_empty() {
            "Downloads"
        } else {
            playlist_name.trim()
        };
        let folder_id = match self.library.ensure_download_folder(folder_name) {
            Ok(id) => id,
            Err(_) => return PlaylistDownloadSummary::default(),
        };
        let tracks = match self.library.list_tracks(playlist_id) {
            Ok(t) => t,
            Err(_) => return PlaylistDownloadSummary::default(),
        };
        let requests: Vec<DownloadRequest> = tracks
            .iter()
            .map(|t| DownloadRequest {
                video_id: t.video_id.clone(),
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: None,
                thumbnail_url: if t.thumbnail_url.is_empty() {
                    None
                } else {
                    Some(t.thumbnail_url.clone())
                },
                duration_sec: t.duration_sec,
                playlist_name: Some(folder_name.to_string()),
                folder_id: Some(folder_id),
                lyrics: None,
            })
            .collect();
        let mut summary = PlaylistDownloadSummary {
            total: requests.len(),
            ..Default::default()
        };
        for chunk in requests.chunks(MAX_CONCURRENT) {
            let futures = chunk.iter().map(|r| self.download_track(r));
            let results = futures_util::future::join_all(futures).await;
            for res in results {
                if res.ok {
                    summary.completed += 1;
                } else if res.error.as_deref() == Some("Cancelled") {
                    summary.cancelled = true;
                } else {
                    summary.failed += 1;
                }
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagger::probe_with_ffmpeg;
    use obsidian_sources::{serialize_addon_configs, SourceConfig};
    use std::collections::BTreeMap;

    #[test]
    fn sanitizes_file_name_components() {
        assert_eq!(
            sanitize_file_component("a/b:c*d?e\"f<g>h|i", "fallback"),
            "a_b_c_d_e_f_g_h_i"
        );
        assert_eq!(sanitize_file_component("   ", "fallback"), "fallback");
        assert_eq!(
            sanitize_file_component("  hello   world  ", "x"),
            "hello world"
        );
    }

    #[test]
    fn builds_output_file_names_like_android() {
        assert_eq!(
            build_output_file_name("Blinding Lights", "The Weeknd", "flac"),
            "Blinding Lights - The Weeknd.flac"
        );
        assert_eq!(
            build_output_file_name("Blinding Lights", "The Weeknd - Topic", "mp3"),
            "Blinding Lights - The Weeknd.mp3"
        );
        assert_eq!(
            build_output_file_name("The Weeknd - Blinding Lights", "The Weeknd", "m4a"),
            "Blinding Lights - The Weeknd.m4a"
        );
        assert_eq!(build_output_file_name("A", "", "mp3"), "A.mp3");
        let long = build_output_file_name(&"x".repeat(200), "artist", "flac");
        assert!(long.chars().count() <= 120 + 5);
        assert!(long.ends_with(".flac"));
    }

    #[test]
    fn resolves_extensions_from_format_and_url() {
        let flac = StreamFormat::lossless("flac", 44_100, 16, 2);
        let opus = StreamFormat::lossy("opus", 160);
        let aac = StreamFormat::lossy("aac", 320);
        let mp3 = StreamFormat::lossy("mp3", 320);
        let vorbis = StreamFormat::lossy("vorbis", 320);
        let wav = StreamFormat::lossless("wav", 44_100, 16, 2);
        let alac = StreamFormat::lossless("alac", 44_100, 16, 2);
        assert_eq!(
            resolve_download_extension(Some(&flac), "https://x/a"),
            "flac"
        );
        assert_eq!(
            resolve_download_extension(Some(&opus), "https://x/a"),
            "opus"
        );
        assert_eq!(resolve_download_extension(Some(&aac), "https://x/a"), "m4a");
        assert_eq!(resolve_download_extension(Some(&mp3), "https://x/a"), "mp3");
        assert_eq!(
            resolve_download_extension(Some(&vorbis), "https://x/a"),
            "ogg"
        );
        assert_eq!(resolve_download_extension(Some(&wav), ""), "wav");
        assert_eq!(resolve_download_extension(Some(&alac), ""), "m4a");
        assert_eq!(
            resolve_download_extension(
                Some(&StreamFormat {
                    is_lossless: true,
                    ..Default::default()
                }),
                ""
            ),
            "flac"
        );
        assert_eq!(
            resolve_download_extension(None, "https://x/song.flac"),
            "flac"
        );
        assert_eq!(resolve_download_extension(None, ""), "m4a");
    }

    #[test]
    fn maps_download_quality_to_requests() {
        assert_eq!(
            request_for_download_quality(DownloadQuality::Standard, false),
            StreamRequest::Capped {
                max_kbps: 128,
                wants_dolby_atmos: false
            }
        );
        assert_eq!(
            request_for_download_quality(DownloadQuality::High, true),
            StreamRequest::Best {
                wants_dolby_atmos: true
            }
        );
        assert_eq!(
            request_for_download_quality(DownloadQuality::Lossless, true),
            StreamRequest::Lossless {
                wants_dolby_atmos: true
            }
        );
        assert_eq!(
            request_for_download_quality(DownloadQuality::MonochromeLossless, false),
            StreamRequest::Lossless {
                wants_dolby_atmos: false
            }
        );
    }

    fn fixture(rel: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(rel)
    }

    async fn serve(req: &str, audio: &[u8], cover: &[u8]) -> (u16, &'static str, Vec<u8>) {
        let first_line = req.lines().next().unwrap_or("");
        let path = first_line.split_whitespace().nth(1).unwrap_or("/");
        if path.starts_with("/manifest.json") {
            let body = r#"{"id":"mock-addon","name":"Mock Addon","version":"1.0.0","resources":["search","stream"],"allowDownloads":true,"lossless":true}"#;
            return (200, "application/json", body.as_bytes().to_vec());
        }
        if path.starts_with("/search") {
            let body = r#"{"tracks":[{"id":"mock-flac","title":"Blinding Lights","artist":"The Weeknd","album":"After Hours","duration":200,"format":"flac","audioQuality":"FLAC"}]}"#;
            return (200, "application/json", body.as_bytes().to_vec());
        }
        if path.starts_with("/stream/mock-flac") {
            let body = format!(
                r#"{{"url":"http://127.0.0.1:{}/audio/flac","format":"flac","quality":"16-bit/44.1kHz"}}"#,
                0
            );
            return (200, "application/json", body.into_bytes());
        }
        if path.starts_with("/audio/flac") {
            return (200, "audio/flac", audio.to_vec());
        }
        if path.starts_with("/cover.jpg") {
            return (200, "image/jpeg", cover.to_vec());
        }
        (
            404,
            "application/json",
            br#"{"error":"not found"}"#.to_vec(),
        )
    }

    #[tokio::test]
    async fn downloads_tags_and_publishes_flac_from_mock_addon() {
        let audio = std::fs::read(fixture("audio/Tone Two.flac")).unwrap();
        let cover = std::fs::read(fixture("downloads/cover.jpg")).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let audio_for_server = Arc::new(audio.clone());
        let cover_for_server = Arc::new(cover.clone());
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let audio_for_task = audio_for_server.clone();
                let cover_for_task = cover_for_server.clone();
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = vec![0u8; 8192];
                    let Ok(n) = socket.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let (status, content_type, mut body) =
                        serve(&req, &audio_for_task, &cover_for_task).await;
                    if content_type == "application/json" && req.starts_with("GET /stream/") {
                        let text = String::from_utf8_lossy(&body).to_string();
                        let text = text.replace(
                            "\"http://127.0.0.1:0/audio/flac\"",
                            &format!("\"http://127.0.0.1:{}/audio/flac\"", addr.port()),
                        );
                        body = text.into_bytes();
                    }
                    let reason = if status == 200 { "OK" } else { "Not Found" };
                    let header = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let paths = Paths::new(
            base.join("config"),
            base.join("data"),
            base.join("cache"),
            base.join("downloads"),
        );
        paths.ensure().unwrap();
        let library = Library::open(paths.db_file()).unwrap();
        let addon_config = SourceConfig {
            id: "mock-addon".into(),
            kind: SourceKind::Addon,
            label: "Mock Addon".into(),
            base_url: format!("http://{}", addr),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: true,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            custom_headers: BTreeMap::new(),
        };
        let mut settings = Settings::default();
        settings.set_bool("jiosaavn_enabled", false).unwrap();
        settings
            .set_str(
                "addon_sources_json",
                &serialize_addon_configs(&[addon_config]),
            )
            .unwrap();
        settings.set_str("download_quality", "LOSSLESS").unwrap();
        let manager = DownloadManager::new(library.clone(), paths.clone(), settings);
        let mut rx = manager.subscribe();
        let request = DownloadRequest {
            video_id: "mock-flac".into(),
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            album: Some("After Hours".into()),
            thumbnail_url: Some(format!("http://{}/cover.jpg", addr)),
            duration_sec: Some(200.0),
            playlist_name: None,
            folder_id: None,
            lyrics: None,
        };
        let result = manager.download_track(&request).await;
        server.abort();
        assert!(result.ok, "download failed: {:?}", result.error);
        let file_path = result.file_path.unwrap();
        assert!(Path::new(&file_path).is_file(), "missing {file_path}");
        assert!(file_path.ends_with("Downloads/Blinding Lights - The Weeknd.flac"));

        let record = library.get_download("mock-flac").unwrap().unwrap();
        assert_eq!(record.status, DownloadStatus::Completed);
        assert_eq!(record.local_file_path.as_deref(), Some(file_path.as_str()));
        assert!(record.local_artwork_path.is_some());

        let downloads_folder = library
            .get_download_folder_by_name("Downloads")
            .unwrap()
            .unwrap();
        assert_eq!(library.list_tracks(downloads_folder.id).unwrap().len(), 1);

        let info = probe_with_ffmpeg(Path::new(&file_path)).await;
        let json: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(
            json.pointer("/format/tags/title").and_then(|v| v.as_str()),
            Some("Blinding Lights")
        );
        assert_eq!(
            json.pointer("/format/tags/artist").and_then(|v| v.as_str()),
            Some("The Weeknd")
        );
        let has_video = json
            .get("streams")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("video"))
            })
            .unwrap_or(false);
        assert!(has_video, "cover was not embedded: {info}");

        // events include completion
        let mut saw_completed = false;
        while let Ok(ev) = rx.try_recv() {
            if ev.status == DownloadStatus::Completed {
                saw_completed = true;
                assert_eq!(ev.progress, 1.0);
                assert_eq!(ev.local_file_path.as_deref(), Some(file_path.as_str()));
            }
        }
        assert!(saw_completed);
    }

    #[tokio::test]
    async fn completed_download_is_returned_without_redownloading() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let paths = Paths::new(
            base.join("config"),
            base.join("data"),
            base.join("cache"),
            base.join("downloads"),
        );
        paths.ensure().unwrap();
        let library = Library::open(paths.db_file()).unwrap();
        let file = paths.downloads_dir.join("already.flac");
        std::fs::write(&file, b"fLaC").unwrap();
        library
            .upsert_download(&DownloadRecord {
                video_id: "v1".into(),
                title: "T".into(),
                artist: "A".into(),
                thumbnail_url: "".into(),
                local_artwork_path: None,
                local_file_path: Some(file.to_string_lossy().to_string()),
                progress: 1.0,
                status: DownloadStatus::Completed,
                added_at: 1,
            })
            .unwrap();
        let manager = DownloadManager::new(library, paths, Settings::default());
        let res = manager
            .download_track(&DownloadRequest {
                video_id: "v1".into(),
                title: "T".into(),
                artist: "A".into(),
                ..Default::default()
            })
            .await;
        assert!(res.ok);
        assert_eq!(res.file_path.unwrap(), file.to_string_lossy());
        assert!(!manager.is_active("v1"));
    }

    #[tokio::test]
    async fn missing_track_id_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let paths = Paths::new(
            base.join("config"),
            base.join("data"),
            base.join("cache"),
            base.join("downloads"),
        );
        paths.ensure().unwrap();
        let library = Library::open(paths.db_file()).unwrap();
        let manager = DownloadManager::new(library, paths, Settings::default());
        let res = manager.download_track(&DownloadRequest::default()).await;
        assert!(!res.ok);
        assert_eq!(res.error.as_deref(), Some("Missing track id"));
    }
}
