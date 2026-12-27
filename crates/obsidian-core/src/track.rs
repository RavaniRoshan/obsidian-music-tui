use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    Local,
    Addon,
    Monochrome,
    JioSaavn,
    YouTube,
    Downloaded,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

#[derive(Debug, Clone)]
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
        }
    }
}
