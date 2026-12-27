use obsidian_core::{SourceKind, Track};
use obsidian_library::{Library, TrackInput};
use obsidian_sources::youtube::entries_to_candidates;
use obsidian_sources::{run_ytdlp, YTDLP_TIMEOUT_MS};
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YouTubeTargetKind {
    Playlist,
    Video,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubeInputTarget {
    pub kind: YouTubeTargetKind,
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum YouTubeImportResult {
    Video {
        track: Track,
    },
    Playlist {
        playlist_id: i64,
        name: String,
        total: usize,
        added: usize,
    },
}

fn playlist_id_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:PL|LL|WL|FL|OLAK5uy_|RD|UU|VLPL)[A-Za-z0-9_-]{10,}$").unwrap()
    })
}

fn video_id_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").unwrap())
}

/// Parses a YouTube / YouTube Music playlist, album or song link (or raw id).
pub fn parse_youtube_input(raw: &str) -> Option<YouTubeInputTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if playlist_id_regex().is_match(trimmed) {
        let id = trimmed.strip_prefix("VL").unwrap_or(trimmed).to_string();
        return Some(YouTubeInputTarget {
            kind: YouTubeTargetKind::Playlist,
            url: format!("https://www.youtube.com/playlist?list={id}"),
            id,
        });
    }
    if video_id_regex().is_match(trimmed) {
        return Some(YouTubeInputTarget {
            kind: YouTubeTargetKind::Video,
            id: trimmed.to_string(),
            url: format!("https://www.youtube.com/watch?v={trimmed}"),
        });
    }
    let with_scheme = if trimmed.to_lowercase().starts_with("http://")
        || trimmed.to_lowercase().starts_with("https://")
    {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    if !(host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com")) {
        return None;
    }
    let path = parsed.path().to_string();
    let list_param = parsed
        .query_pairs()
        .find(|(k, _)| k == "list")
        .map(|(_, v)| v.to_string())
        .unwrap_or_default();
    let playlist_path = Regex::new(r"^/playlist/([A-Za-z0-9_-]+)")
        .unwrap()
        .captures(&path)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();
    let playlist_id = if !list_param.trim().is_empty() {
        list_param.trim().to_string()
    } else {
        playlist_path
    };
    if !playlist_id.is_empty()
        && Regex::new(r"^[A-Za-z0-9_-]{10,}$")
            .unwrap()
            .is_match(&playlist_id)
    {
        let id = playlist_id
            .strip_prefix("VL")
            .unwrap_or(&playlist_id)
            .to_string();
        return Some(YouTubeInputTarget {
            kind: YouTubeTargetKind::Playlist,
            id: id.clone(),
            url: format!("https://www.youtube.com/playlist?list={id}"),
        });
    }
    let v = parsed
        .query_pairs()
        .find(|(k, _)| k == "v")
        .map(|(_, v)| v.to_string());
    let shorts = Regex::new(r"^/shorts/([A-Za-z0-9_-]{11})")
        .unwrap()
        .captures(&path)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string());
    let be_id = if host == "youtu.be" {
        path.split('/')
            .find(|s| !s.is_empty())
            .map(|s| s.to_string())
    } else {
        None
    };
    let video_id = [v, shorts, be_id]
        .into_iter()
        .flatten()
        .find(|x| video_id_regex().is_match(x));
    if let Some(id) = video_id {
        return Some(YouTubeInputTarget {
            kind: YouTubeTargetKind::Video,
            id: id.clone(),
            url: format!("https://www.youtube.com/watch?v={id}"),
        });
    }
    None
}

fn thumbnail_of(json: &Value) -> Option<String> {
    if let Some(thumbs) = json.get("thumbnails").and_then(|v| v.as_array()) {
        if let Some(first) = thumbs.first() {
            if let Some(url) = first.get("url").and_then(|v| v.as_str()) {
                return Some(url.to_string());
            }
        }
    }
    json.get("thumbnail")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

async fn fetch_video_track(ytdlp: &str, id: &str) -> Result<Track, String> {
    let args: Vec<String> = vec![
        "--no-warnings".into(),
        "--no-playlist".into(),
        "--skip-download".into(),
        "-J".into(),
        format!("https://www.youtube.com/watch?v={id}"),
    ];
    let output = run_ytdlp(ytdlp, &args, YTDLP_TIMEOUT_MS).await?;
    if output.code != Some(0) {
        return Err("Could not load details for that YouTube video".to_string());
    }
    let json: Value = serde_json::from_str(&output.stdout)
        .map_err(|_| "Could not load details for that YouTube video".to_string())?;
    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return Err("Could not load details for that YouTube video".to_string());
    }
    let artist = json
        .get("artist")
        .and_then(|v| v.as_str())
        .or_else(|| json.get("creator").and_then(|v| v.as_str()))
        .or_else(|| json.get("uploader").and_then(|v| v.as_str()))
        .or_else(|| json.get("channel").and_then(|v| v.as_str()))
        .unwrap_or("Unknown Artist")
        .trim()
        .trim_end_matches(" - Topic")
        .to_string();
    let artist = if artist.is_empty() {
        "Unknown Artist".to_string()
    } else {
        artist
    };
    let mut track = Track::new(SourceKind::YouTube, id, title, artist);
    if let Some(dur) = json.get("duration").and_then(|v| v.as_f64()) {
        if dur > 0.0 && dur.is_finite() {
            track.duration = Some(std::time::Duration::from_secs_f64(dur));
        }
    }
    track.thumbnail_url = thumbnail_of(&json);
    Ok(track)
}

async fn fetch_playlist(
    ytdlp: &str,
    target: &YouTubeInputTarget,
) -> Result<(String, Option<String>, Vec<TrackInput>), String> {
    let args: Vec<String> = vec![
        "--no-warnings".into(),
        "--skip-download".into(),
        "--flat-playlist".into(),
        "--dump-single-json".into(),
        target.url.clone(),
    ];
    let output = run_ytdlp(ytdlp, &args, YTDLP_TIMEOUT_MS).await?;
    if output.code != Some(0) {
        return Err(output.stderr.trim().to_string());
    }
    let json: Value = serde_json::from_str(&output.stdout)
        .map_err(|e| format!("yt-dlp returned invalid JSON: {e}"))?;
    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("YouTube Playlist")
        .trim()
        .to_string();
    let title = if title.is_empty() {
        "YouTube Playlist".to_string()
    } else {
        title
    };
    let thumbnail = thumbnail_of(&json);
    let candidates = entries_to_candidates(&json, None);
    let inputs: Vec<TrackInput> = candidates
        .into_iter()
        .filter(|c| !c.title.trim().is_empty())
        .map(|c| TrackInput {
            video_id: c.track_id,
            title: c.title,
            artist: c.artist,
            thumbnail_url: c.thumbnail_url.unwrap_or_default(),
            duration_sec: c.duration_sec,
            ..Default::default()
        })
        .collect();
    Ok((title, thumbnail, inputs))
}

/// Imports a YouTube playlist / album, or loads a single video's details.
pub async fn import_youtube_link(
    library: &Library,
    ytdlp: &str,
    raw_input: &str,
) -> Result<YouTubeImportResult, String> {
    let Some(target) = parse_youtube_input(raw_input) else {
        return Err("Could not extract a valid YouTube or YouTube Music link".to_string());
    };
    match target.kind {
        YouTubeTargetKind::Video => {
            let track = fetch_video_track(ytdlp, &target.id).await?;
            Ok(YouTubeImportResult::Video { track })
        }
        YouTubeTargetKind::Playlist => {
            let (name, thumbnail, inputs) = fetch_playlist(ytdlp, &target).await?;
            if inputs.is_empty() {
                return Err("That YouTube playlist has no playable tracks".to_string());
            }
            let tag = format!("yt:{}", target.id);
            let existing = library
                .list_playlists()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|p| p.spotify_playlist_id.as_deref() == Some(tag.as_str()));
            let playlist_id = match existing {
                Some(p) => p.id,
                None => library
                    .create_playlist_full(&name, false, false, Some(&tag), thumbnail.as_deref())
                    .map_err(|e| e.to_string())?,
            };
            let added = library
                .add_tracks(playlist_id, &inputs)
                .map_err(|e| e.to_string())?;
            if let Some(thumb) = &thumbnail {
                let _ = library.update_playlist_cover(playlist_id, Some(thumb));
            }
            let total = library
                .count_tracks(playlist_id)
                .map_err(|e| e.to_string())? as usize;
            Ok(YouTubeImportResult::Playlist {
                playlist_id,
                name,
                total,
                added,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obsidian_library::Paths;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn parses_playlist_links() {
        assert_eq!(
            parse_youtube_input(
                "https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"
            ),
            Some(YouTubeInputTarget {
                kind: YouTubeTargetKind::Playlist,
                id: "PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI".into(),
                url: "https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"
                    .into(),
            })
        );
        let t = parse_youtube_input("https://music.youtube.com/playlist?list=OLAK5uy_kABCDEFGHIJ")
            .unwrap();
        assert_eq!(t.kind, YouTubeTargetKind::Playlist);
        assert_eq!(t.id, "OLAK5uy_kABCDEFGHIJ");
        let t = parse_youtube_input(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1234567890123456",
        )
        .unwrap();
        assert_eq!(t.kind, YouTubeTargetKind::Playlist);
        assert_eq!(t.id, "PL1234567890123456");
        let t = parse_youtube_input("PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI").unwrap();
        assert_eq!(t.kind, YouTubeTargetKind::Playlist);
        let t = parse_youtube_input("VLPLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI").unwrap();
        assert_eq!(t.kind, YouTubeTargetKind::Playlist);
        assert_eq!(t.id, "PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI");
    }

    #[test]
    fn parses_video_links() {
        for input in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&feature=share",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "dQw4w9WgXcQ",
            "music.youtube.com/watch?v=dQw4w9WgXcQ",
        ] {
            let target = parse_youtube_input(input).unwrap_or_else(|| panic!("failed {input}"));
            assert_eq!(target.kind, YouTubeTargetKind::Video, "{input}");
            assert_eq!(target.id, "dQw4w9WgXcQ");
        }
    }

    #[test]
    fn rejects_non_youtube_and_empty_input() {
        assert!(parse_youtube_input("").is_none());
        assert!(
            parse_youtube_input("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M")
                .is_none()
        );
        assert!(parse_youtube_input("hello world").is_none());
        assert!(parse_youtube_input("https://example.com/watch?v=dQw4w9WgXcQ").is_none());
        assert!(parse_youtube_input("short").is_none());
    }

    fn fake_ytdlp(dir: &std::path::Path) -> String {
        let script = dir.join("fake-ytdlp");
        std::fs::write(
            &script,
            r#"#!/bin/sh
case "$*" in
  *watch*) echo '{"title":"Single Song","uploader":"Single Artist","duration":210,"thumbnails":[{"url":"http://img/s.jpg"}]}' ;;
  *playlist*) echo '{"title":"Fake Playlist","thumbnails":[{"url":"http://img/p.jpg"}],"entries":[{"id":"v1","title":"Song One","uploader":"Artist One","duration":200,"thumbnails":[{"url":"http://img/1.jpg"}]},{"id":"v2","title":"Song Two","uploader":"Artist Two","duration":180}]}' ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script.to_string_lossy().to_string()
    }

    #[tokio::test]
    async fn imports_youtube_playlist_with_mock_ytdlp() {
        let dir = tempfile::tempdir().unwrap();
        let ytdlp = fake_ytdlp(dir.path());
        let library = Library::open_in_memory().unwrap();
        let result = import_youtube_link(
            &library,
            &ytdlp,
            "https://www.youtube.com/playlist?list=PL1234567890123456",
        )
        .await
        .unwrap();
        match result {
            YouTubeImportResult::Playlist {
                playlist_id,
                name,
                total,
                added,
            } => {
                assert_eq!(name, "Fake Playlist");
                assert_eq!(total, 2);
                assert_eq!(added, 2);
                let playlist = library.get_playlist(playlist_id).unwrap().unwrap();
                assert_eq!(
                    playlist.spotify_playlist_id.as_deref(),
                    Some("yt:PL1234567890123456")
                );
                assert_eq!(playlist.cover_art_url.as_deref(), Some("http://img/p.jpg"));
                let tracks = library.list_tracks(playlist_id).unwrap();
                assert_eq!(tracks[0].title, "Song One");
                assert_eq!(tracks[0].artist, "Artist One");
                assert_eq!(tracks[0].duration_sec, Some(200.0));
            }
            other => panic!("unexpected {other:?}"),
        }
        // Importing again reuses the playlist and does not duplicate tracks
        let again = import_youtube_link(&library, &ytdlp, "PL1234567890123456")
            .await
            .unwrap();
        match again {
            YouTubeImportResult::Playlist {
                playlist_id,
                total,
                added,
                ..
            } => {
                assert_eq!(playlist_id, 1);
                assert_eq!(total, 2);
                assert_eq!(added, 0);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn imports_youtube_video_with_mock_ytdlp() {
        let dir = tempfile::tempdir().unwrap();
        let ytdlp = fake_ytdlp(dir.path());
        let library = Library::open_in_memory().unwrap();
        let result = import_youtube_link(&library, &ytdlp, "dQw4w9WgXcQ")
            .await
            .unwrap();
        match result {
            YouTubeImportResult::Video { track } => {
                assert_eq!(track.title, "Single Song");
                assert_eq!(track.artist, "Single Artist");
                assert_eq!(track.source_id, "dQw4w9WgXcQ");
                assert_eq!(track.thumbnail_url.as_deref(), Some("http://img/s.jpg"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn rejects_invalid_youtube_input() {
        let library = Library::open_in_memory().unwrap();
        let err = import_youtube_link(&library, "yt-dlp", "not a link")
            .await
            .unwrap_err();
        assert_eq!(
            err,
            "Could not extract a valid YouTube or YouTube Music link"
        );
        let _ = Paths::new("/c", "/d", "/ca", "/dl");
    }
}
