use obsidian_core::{format_duration, SourceKind, Track, TrackId};
use std::path::Path;
use std::time::Duration;

#[test]
fn local_track_title_is_the_file_stem() {
    let track = Track::from_local_path(Path::new("/music/Tone One.mp3"));
    assert_eq!(track.title, "Tone One");
    assert_eq!(track.artist, "");
    assert_eq!(track.source, SourceKind::Local);
    assert_eq!(track.source_id, "/music/Tone One.mp3");
    assert_eq!(track.duration, None);
}

#[test]
fn local_track_handles_non_utf8_names() {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.mp3");
    let track = Track::from_local_path(&Path::new("/music").join(name));
    assert!(track.title.starts_with("caf"));
    assert!(!track.title.is_empty());
}

#[test]
fn track_id_is_stable_and_source_sensitive() {
    let a = TrackId::new(SourceKind::Local, "/music/a.mp3");
    let b = TrackId::new(SourceKind::Local, "/music/a.mp3");
    let c = TrackId::new(SourceKind::YouTube, "/music/a.mp3");
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.0.len(), 16);
}

#[test]
fn format_duration_renders_minutes_and_hours() {
    assert_eq!(format_duration(Duration::from_secs(0)), "0:00");
    assert_eq!(format_duration(Duration::from_secs(83)), "1:23");
    assert_eq!(format_duration(Duration::from_secs(3_723)), "1:02:03");
}
