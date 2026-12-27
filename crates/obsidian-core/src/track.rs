use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceKind {
    Local,
    Addon,
    Monochrome,
    JioSaavn,
    YouTube,
    Downloaded,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::Local => "local",
            SourceKind::Addon => "addon",
            SourceKind::Monochrome => "monochrome",
            SourceKind::JioSaavn => "jiosaavn",
            SourceKind::YouTube => "youtube",
            SourceKind::Downloaded => "downloaded",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "local" => Some(SourceKind::Local),
            "addon" => Some(SourceKind::Addon),
            "monochrome" => Some(SourceKind::Monochrome),
            "jiosaavn" => Some(SourceKind::JioSaavn),
            "youtube" => Some(SourceKind::YouTube),
            "downloaded" | "download" => Some(SourceKind::Downloaded),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrackId(pub String);

impl TrackId {
    pub fn new(source: SourceKind, source_id: &str) -> Self {
        let mut hash: u64 = 0xcbf29ce484222325;
        let input = format!("{source:?}:{source_id}");
        for byte in input.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        Self(format!("{:016x}", hash))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration: Option<Duration>,
    pub source: SourceKind,
    pub source_id: String,
    pub artwork: Option<PathBuf>,
    pub isrc: Option<String>,
    pub thumbnail_url: Option<String>,
}

impl Track {
    pub fn from_local_path(path: &std::path::Path) -> Self {
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let source_id = path.to_string_lossy().to_string();
        let id = TrackId::new(SourceKind::Local, &source_id);
        Self {
            id,
            title,
            artist: String::new(),
            album: None,
            duration: None,
            source: SourceKind::Local,
            source_id,
            artwork: None,
            isrc: None,
            thumbnail_url: None,
        }
    }

    pub fn new(
        source: SourceKind,
        source_id: impl Into<String>,
        title: impl Into<String>,
        artist: impl Into<String>,
    ) -> Self {
        let source_id = source_id.into();
        let id = TrackId::new(source, &source_id);
        Self {
            id,
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration: None,
            source,
            source_id,
            artwork: None,
            isrc: None,
            thumbnail_url: None,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self.source, SourceKind::Local | SourceKind::Downloaded)
    }

    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = Some(album.into());
        self
    }

    pub fn with_duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    pub fn with_thumbnail(mut self, url: impl Into<String>) -> Self {
        self.thumbnail_url = Some(url.into());
        self
    }

    pub fn with_artwork(mut self, path: impl Into<PathBuf>) -> Self {
        self.artwork = Some(path.into());
        self
    }
}
