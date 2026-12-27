use crate::types::{SourceStream, StreamFormat};
use obsidian_core::{SourceKind, Track};
use std::collections::HashMap;
use std::path::Path;

/// Infers a stream format from a local file extension.
pub fn format_for_local_file(path: &Path) -> StreamFormat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "flac" => StreamFormat::lossless("flac", 44_100, 16, 2),
        "wav" => StreamFormat::lossless("wav", 44_100, 16, 2),
        "aiff" | "aif" => StreamFormat::lossless("aiff", 44_100, 16, 2),
        "m4a" | "aac" => StreamFormat::lossy("aac", 256),
        "mp3" => StreamFormat::lossy("mp3", 320),
        "ogg" | "opus" => StreamFormat::lossy("opus", 160),
        "webm" => StreamFormat::lossy("opus", 160),
        other => StreamFormat {
            codec: if other.is_empty() {
                None
            } else {
                Some(other.to_string())
            },
            ..Default::default()
        },
    }
}

pub fn local_stream_for_file(
    path: &Path,
    duration_sec: Option<f64>,
    below_request: bool,
) -> SourceStream {
    SourceStream {
        url: path.to_string_lossy().to_string(),
        format: format_for_local_file(path),
        headers: HashMap::new(),
        below_request,
        duration_sec,
        source_config_id: None,
    }
}

/// Local / Downloaded tracks resolve directly to their file path; no network is used.
pub fn local_stream_for_track(track: &Track) -> Option<SourceStream> {
    if !matches!(track.source, SourceKind::Local | SourceKind::Downloaded) {
        return None;
    }
    let path = Path::new(&track.source_id);
    if !path.is_file() {
        return None;
    }
    Some(local_stream_for_file(
        path,
        track.duration.map(|d| d.as_secs_f64()),
        false,
    ))
}
