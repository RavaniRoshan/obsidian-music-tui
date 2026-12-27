use crate::track::{SourceKind, Track, TrackId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Quality {
    Low,
    Medium,
    High,
    Lossless,
    MonochromeLossless,
}

impl Quality {
    pub fn as_android_str(&self) -> &'static str {
        match self {
            Quality::Low => "LOW",
            Quality::Medium => "MEDIUM",
            Quality::High => "HIGH",
            Quality::Lossless => "LOSSLESS",
            Quality::MonochromeLossless => "MONOCHROME_LOSSLESS",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "LOW" => Some(Quality::Low),
            "MEDIUM" => Some(Quality::Medium),
            "HIGH" => Some(Quality::High),
            "LOSSLESS" => Some(Quality::Lossless),
            "MONOCHROME_LOSSLESS" | "HI_RES_LOSSLESS" => Some(Quality::MonochromeLossless),
            _ => None,
        }
    }

    /// Minimum bitrate heuristic used when a source returns a stream without explicit format info.
    pub fn minimum_kbps(&self) -> u32 {
        match self {
            Quality::Low => 64,
            Quality::Medium => 128,
            Quality::High => 192,
            Quality::Lossless => 320,
            Quality::MonochromeLossless => 600,
        }
    }

    pub fn is_lossless_request(&self) -> bool {
        matches!(self, Quality::Lossless | Quality::MonochromeLossless)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DownloadQuality {
    Standard,
    High,
    Lossless,
    MonochromeLossless,
}

impl DownloadQuality {
    pub fn as_android_str(&self) -> &'static str {
        match self {
            DownloadQuality::Standard => "STANDARD",
            DownloadQuality::High => "HIGH",
            DownloadQuality::Lossless => "LOSSLESS",
            DownloadQuality::MonochromeLossless => "MONOCHROME_LOSSLESS",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "STANDARD" => Some(DownloadQuality::Standard),
            "HIGH" => Some(DownloadQuality::High),
            "LOSSLESS" => Some(DownloadQuality::Lossless),
            "MONOCHROME_LOSSLESS" | "HI_RES_LOSSLESS" => Some(DownloadQuality::MonochromeLossless),
            _ => None,
        }
    }

    pub fn to_quality(&self) -> Quality {
        match self {
            DownloadQuality::Standard => Quality::Medium,
            DownloadQuality::High => Quality::High,
            DownloadQuality::Lossless => Quality::Lossless,
            DownloadQuality::MonochromeLossless => Quality::MonochromeLossless,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchFilter {
    #[default]
    All,
    Songs,
    Albums,
    Artists,
    Playlists,
}

impl SearchFilter {
    pub const ALL: [SearchFilter; 5] = [
        SearchFilter::All,
        SearchFilter::Songs,
        SearchFilter::Albums,
        SearchFilter::Artists,
        SearchFilter::Playlists,
    ];

    pub fn cycle(&self) -> Self {
        let idx = Self::ALL.iter().position(|f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn label(&self) -> &'static str {
        match self {
            SearchFilter::All => "All",
            SearchFilter::Songs => "Songs",
            SearchFilter::Albums => "Albums",
            SearchFilter::Artists => "Artists",
            SearchFilter::Playlists => "Playlists",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub is_liked_songs: bool,
    pub is_download_folder: bool,
    pub cover_art_url: Option<String>,
    pub track_count: i64,
    pub spotify_playlist_id: Option<String>,
    pub sync_state: String,
    pub sync_progress: i64,
    pub sync_total: i64,
    pub last_played_timestamp: i64,
    pub custom_cover_uri: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistTrack {
    pub id: i64,
    pub playlist_id: i64,
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: String,
    pub timestamp: i64,
    pub occurrence: i64,
    pub source_position: i64,
    pub recording_language: Option<String>,
    pub duration_sec: Option<f64>,
}

impl PlaylistTrack {
    pub fn to_track(&self) -> Track {
        let source = if self.video_id.starts_with("local:")
            || self.video_id.starts_with("content:")
            || self.video_id.starts_with("file:")
            || self.video_id.starts_with('/')
        {
            SourceKind::Local
        } else {
            SourceKind::YouTube
        };
        let mut track = Track::new(source, &self.video_id, &self.title, &self.artist);
        track.thumbnail_url = Some(self.thumbnail_url.clone());
        if let Some(secs) = self.duration_sec {
            if secs > 0.0 {
                track.duration = Some(std::time::Duration::from_secs_f64(secs));
            }
        }
        track
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadStatus {
    Pending,
    Downloading,
    Completed,
    Failed,
}

impl DownloadStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            DownloadStatus::Pending => "PENDING",
            DownloadStatus::Downloading => "DOWNLOADING",
            DownloadStatus::Completed => "COMPLETED",
            DownloadStatus::Failed => "FAILED",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "DOWNLOADING" => DownloadStatus::Downloading,
            "COMPLETED" => DownloadStatus::Completed,
            "FAILED" => DownloadStatus::Failed,
            _ => DownloadStatus::Pending,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: String,
    pub local_artwork_path: Option<String>,
    pub local_file_path: Option<String>,
    pub progress: f64,
    pub status: DownloadStatus,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub video_id: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    pub timestamp_ms: i64,
    pub timestamp_str: String,
    pub play_count: i64,
    pub last_source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHistoryRecord {
    pub video_id: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalTrack {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub duration_sec: Option<f64>,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub artwork_path: Option<String>,
    pub file_size: i64,
    pub mtime_ms: i64,
    pub added_at: i64,
}

impl LocalTrack {
    pub fn to_track(&self) -> Track {
        let mut track = Track::from_local_path(std::path::Path::new(&self.path));
        track.id = TrackId::new(SourceKind::Local, &self.path);
        track.title = self.title.clone();
        track.artist = self.artist.clone();
        track.album = self.album.clone();
        track.duration = self
            .duration_sec
            .filter(|d| *d > 0.0)
            .map(std::time::Duration::from_secs_f64);
        track.artwork = self.artwork_path.as_ref().map(std::path::PathBuf::from);
        track
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFolder {
    pub path: String,
    pub added_at: i64,
    pub last_scan_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeTrack {
    pub video_id: String,
    pub shelf_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: String,
    pub duration_seconds: i64,
    pub is_official: bool,
    #[serde(rename = "type")]
    pub track_type: String,
    pub browse_id: Option<String>,
    pub display_order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeShelf {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub display_order: i64,
    pub tracks: Vec<HomeTrack>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbStats {
    pub playlists: i64,
    pub playlist_tracks: i64,
    pub downloads: i64,
    pub history: i64,
    pub search_history: i64,
    pub local_tracks: i64,
    pub home_shelves: i64,
    pub lyrics_cache: i64,
}
