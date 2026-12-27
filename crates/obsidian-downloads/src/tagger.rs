use regex::Regex;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct TagMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub date: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub genre: Option<String>,
    pub comment: Option<String>,
    pub lyrics: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagEmbedResult {
    pub ok: bool,
    pub used_artwork: bool,
    pub error: Option<String>,
}

/// Locates ffmpeg: `OBSIDIAN_FFMPEG_PATH` override, then system `ffmpeg`.
pub fn get_ffmpeg_path() -> String {
    match std::env::var("OBSIDIAN_FFMPEG_PATH") {
        Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => "ffmpeg".to_string(),
    }
}

/// Runs ffmpeg and returns `(exit code, stderr)`.
pub async fn run_ffmpeg(ffmpeg: &str, args: &[String], timeout_ms: u64) -> (Option<i32>, String) {
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => return (Some(-1), err.to_string()),
    };
    match tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let truncated: String = stderr.chars().take(8000).collect();
            (output.status.code(), truncated)
        }
        Ok(Err(err)) => (Some(-1), err.to_string()),
        Err(_) => (Some(-1), "ffmpeg timed out".to_string()),
    }
}

fn clean_value(value: Option<&str>) -> String {
    value
        .unwrap_or("")
        .replace('\0', "")
        .replace("\r\n", "\n")
        .trim()
        .to_string()
}

/// Builds the ffmpeg argument list used to copy the audio stream into `output_path` while
/// attaching metadata and (optionally) embedded cover art as an attached picture.
pub fn build_ffmpeg_tag_args(
    input_path: &str,
    output_path: &str,
    meta: &TagMetadata,
    artwork_path: Option<&str>,
    output_ext: &str,
) -> Vec<String> {
    let ext = output_ext.trim_start_matches('.').to_lowercase();
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-i".into(),
        input_path.to_string(),
    ];
    if let Some(art) = artwork_path {
        args.push("-i".into());
        args.push(art.to_string());
    }
    args.push("-map".into());
    args.push("0:a".into());
    if artwork_path.is_some() {
        args.push("-map".into());
        args.push("1:v".into());
        args.push("-c:v".into());
        args.push("copy".into());
        args.push("-disposition:v:0".into());
        args.push("attached_pic".into());
    }
    args.push("-c:a".into());
    args.push("copy".into());

    let mut add = |key: &str, value: Option<&str>| {
        let v = clean_value(value);
        if !v.is_empty() {
            args.push("-metadata".into());
            args.push(format!("{key}={v}"));
        }
    };
    add("title", meta.title.as_deref());
    add("artist", meta.artist.as_deref());
    add("album", meta.album.as_deref());
    let album_artist = meta
        .album_artist
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .or(meta.artist.as_deref());
    add("album_artist", album_artist);
    add("date", meta.date.as_deref());
    if let Some(track) = meta.track.filter(|t| *t > 0) {
        add("track", Some(&track.to_string()));
    }
    if let Some(disc) = meta.disc.filter(|d| *d > 0) {
        add("disc", Some(&disc.to_string()));
    }
    add("genre", meta.genre.as_deref());
    add("comment", meta.comment.as_deref());
    add("lyrics", meta.lyrics.as_deref());

    if artwork_path.is_some() {
        args.push("-metadata:s:v:0".into());
        args.push("title=Album cover".into());
        args.push("-metadata:s:v:0".into());
        args.push("comment=Cover (front)".into());
    }
    if ext == "mp3" {
        args.push("-id3v2_version".into());
        args.push("3".into());
    }
    if let Some(muxer) = muxer_for_extension(&ext) {
        args.push("-f".into());
        args.push(muxer.to_string());
    }
    args.push(output_path.to_string());
    args
}

/// Explicit ffmpeg muxer for each output extension.
pub fn muxer_for_extension(ext: &str) -> Option<&'static str> {
    match ext.trim_start_matches('.').to_lowercase().as_str() {
        "mp3" => Some("mp3"),
        "flac" => Some("flac"),
        "m4a" | "mp4" | "aac" | "alac" => Some("ipod"),
        "ogg" | "opus" => Some("ogg"),
        "wav" => Some("wav"),
        "aiff" | "aif" => Some("aiff"),
        "webm" => Some("webm"),
        _ => None,
    }
}

/// Embeds tags + cover art into an audio file by remuxing with ffmpeg (`-c copy`, no re-encode).
/// Falls back to tagging without artwork when the container does not support attached pictures.
pub async fn embed_tags(
    input_path: &Path,
    output_path: &Path,
    meta: &TagMetadata,
    artwork_path: Option<&Path>,
) -> TagEmbedResult {
    embed_tags_with(
        &get_ffmpeg_path(),
        input_path,
        output_path,
        meta,
        artwork_path,
    )
    .await
}

pub async fn embed_tags_with(
    ffmpeg: &str,
    input_path: &Path,
    output_path: &Path,
    meta: &TagMetadata,
    artwork_path: Option<&Path>,
) -> TagEmbedResult {
    let ext = output_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp3")
        .to_string();
    let input = input_path.to_string_lossy().to_string();
    let output = output_path.to_string_lossy().to_string();
    let art = artwork_path.map(|p| p.to_string_lossy().to_string());
    let args = build_ffmpeg_tag_args(&input, &output, meta, art.as_deref(), &ext);
    let (code, stderr) = run_ffmpeg(ffmpeg, &args, 180_000).await;
    if code == Some(0) {
        if let Ok(m) = std::fs::metadata(output_path) {
            if m.len() > 0 {
                return TagEmbedResult {
                    ok: true,
                    used_artwork: art.is_some(),
                    error: None,
                };
            }
        }
    }
    if art.is_some() {
        let args_no_art = build_ffmpeg_tag_args(&input, &output, meta, None, &ext);
        let (code2, stderr2) = run_ffmpeg(ffmpeg, &args_no_art, 180_000).await;
        if code2 == Some(0) {
            if let Ok(m) = std::fs::metadata(output_path) {
                if m.len() > 0 {
                    return TagEmbedResult {
                        ok: true,
                        used_artwork: false,
                        error: None,
                    };
                }
            }
        }
        return TagEmbedResult {
            ok: false,
            used_artwork: false,
            error: Some(
                stderr.chars().take(300).collect::<String>()
                    + &stderr2.chars().take(300).collect::<String>(),
            ),
        };
    }
    TagEmbedResult {
        ok: false,
        used_artwork: false,
        error: Some(stderr.chars().take(300).collect()),
    }
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex")
}

/// Parses the stderr of `ffmpeg -hide_banner -i <file>` into an ffprobe-like JSON string.
pub fn parse_ffmpeg_input_output(stderr: &str) -> String {
    let text = stderr;
    let format_re = regex(r"Input #0,\s*(.+?),\s*from ");
    let duration_re = regex(r"Duration:\s*(\d+):(\d+):(\d+(?:\.\d+)?)");
    let stream_re = regex(
        r"^\s*Stream #0:\d+(?:\[0x[0-9a-fA-F]+\])?(?:\([^)]*\))?:\s*(Audio|Video|Subtitle|Data):\s*([A-Za-z0-9_]+)",
    );
    let metadata_re = regex(r"^\s*Metadata:\s*$");
    let kv_re = regex(r"^\s+([^:]+?)\s*:\s?(.*)$");

    let format_name = format_re
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();
    let duration: Option<f64> = duration_re.captures(text).and_then(|c| {
        let h: f64 = c.get(1)?.as_str().parse().ok()?;
        let m: f64 = c.get(2)?.as_str().parse().ok()?;
        let s: f64 = c.get(3)?.as_str().parse().ok()?;
        Some(h * 3600.0 + m * 60.0 + s)
    });
    let mut format_tags: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    let mut streams: Vec<(String, String, serde_json::Map<String, serde_json::Value>)> = Vec::new();
    let mut current_stream: Option<usize> = None;
    let mut metadata_owner: Option<String> = None; // "format" or stream index

    for raw_line in text.lines() {
        if let Some(caps) = stream_re.captures(raw_line) {
            let codec_type = caps
                .get(1)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            let codec_name = caps
                .get(2)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            streams.push((codec_type, codec_name, serde_json::Map::new()));
            current_stream = Some(streams.len() - 1);
            metadata_owner = None;
            continue;
        }
        if metadata_re.is_match(raw_line) {
            metadata_owner = Some(match current_stream {
                None => "format".to_string(),
                Some(idx) => idx.to_string(),
            });
            continue;
        }
        if let Some(owner) = metadata_owner.clone() {
            if let Some(caps) = kv_re.captures(raw_line) {
                let key = caps
                    .get(1)
                    .map(|m| m.as_str().trim().to_string())
                    .unwrap_or_default();
                let value = caps
                    .get(2)
                    .map(|m| m.as_str().trim().to_string())
                    .unwrap_or_default();
                if owner == "format" {
                    format_tags.insert(key, serde_json::Value::String(value));
                } else if let Ok(idx) = owner.parse::<usize>() {
                    if let Some(stream) = streams.get_mut(idx) {
                        stream.2.insert(key, serde_json::Value::String(value));
                    }
                }
                continue;
            }
            if !raw_line.trim().is_empty() {
                metadata_owner = None;
            }
        }
    }
    let streams_json: Vec<serde_json::Value> = streams
        .into_iter()
        .map(|(codec_type, codec_name, tags)| {
            serde_json::json!({
                "codec_type": codec_type,
                "codec_name": codec_name,
                "tags": tags
            })
        })
        .collect();
    serde_json::json!({
        "format": {
            "format_name": format_name,
            "duration": duration,
            "tags": format_tags
        },
        "streams": streams_json
    })
    .to_string()
}

async fn run_capture(binary: &str, args: &[String], timeout_ms: u64) -> String {
    let mut cmd = tokio::process::Command::new(binary);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let Ok(child) = cmd.spawn() else {
        return String::new();
    };
    match tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            if !stdout.trim().is_empty() {
                stdout
            } else {
                stderr
            }
        }
        _ => String::new(),
    }
}

/// Returns ffprobe-style JSON for a media file, falling back to parsing `ffmpeg -i`.
pub async fn probe_with_ffmpeg_at(ffmpeg: &str, file_path: &Path) -> String {
    let file = file_path.to_string_lossy().to_string();
    let probe_args: Vec<String> = vec![
        "-v".into(),
        "error".into(),
        "-show_entries".into(),
        "format=format_name,duration:format_tags:stream=codec_name,codec_type:stream_tags".into(),
        "-of".into(),
        "json".into(),
        file.clone(),
    ];
    let sibling_ffprobe = Path::new(ffmpeg)
        .parent()
        .map(|p| p.join("ffprobe"))
        .unwrap_or_else(|| std::path::PathBuf::from("ffprobe"));
    if sibling_ffprobe.exists() {
        let out = run_capture(&sibling_ffprobe.to_string_lossy(), &probe_args, 60_000).await;
        if !out.trim().is_empty() {
            return out;
        }
    }
    let system_probe = run_capture("ffprobe", &probe_args, 60_000).await;
    if !system_probe.trim().is_empty() {
        return system_probe;
    }
    let ffmpeg_out = run_capture(
        ffmpeg,
        &["-hide_banner".to_string(), "-i".to_string(), file],
        60_000,
    )
    .await;
    parse_ffmpeg_input_output(&ffmpeg_out)
}

pub async fn probe_with_ffmpeg(file_path: &Path) -> String {
    probe_with_ffmpeg_at(&get_ffmpeg_path(), file_path).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn builds_ffmpeg_args_with_metadata_artwork_and_container_flags() {
        let meta = TagMetadata {
            title: Some("Title X".into()),
            artist: Some("Artist X".into()),
            album: Some("Album X".into()),
            album_artist: Some("Album Artist X".into()),
            date: Some("2026".into()),
            track: Some(3),
            disc: Some(1),
            genre: Some("Rock".into()),
            comment: Some("A comment".into()),
            lyrics: Some("[00:00.00]Line one".into()),
        };
        let mp3_args = build_ffmpeg_tag_args("in.mp3", "out.mp3", &meta, Some("cover.jpg"), "mp3");
        assert!(mp3_args.contains(&"-c:a".to_string()));
        assert!(mp3_args.contains(&"copy".to_string()));
        assert!(mp3_args.contains(&"attached_pic".to_string()));
        assert!(mp3_args.contains(&"title=Title X".to_string()));
        assert!(mp3_args.contains(&"lyrics=[00:00.00]Line one".to_string()));
        assert!(mp3_args.contains(&"-id3v2_version".to_string()));
        assert_eq!(mp3_args.last().unwrap(), "out.mp3");

        let opus_args = build_ffmpeg_tag_args("in.webm", "out.opus", &meta, None, "opus");
        assert!(opus_args.contains(&"-f".to_string()));
        assert!(opus_args.contains(&"ogg".to_string()));
        assert!(!opus_args.contains(&"attached_pic".to_string()));
    }

    #[test]
    fn muxer_mapping_matches_windows() {
        assert_eq!(muxer_for_extension("mp3"), Some("mp3"));
        assert_eq!(muxer_for_extension("flac"), Some("flac"));
        assert_eq!(muxer_for_extension("m4a"), Some("ipod"));
        assert_eq!(muxer_for_extension("opus"), Some("ogg"));
        assert_eq!(muxer_for_extension("wav"), Some("wav"));
        assert_eq!(muxer_for_extension("unknown"), None);
    }

    #[tokio::test]
    async fn embeds_tags_and_cover_into_mp3_and_probes_them() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("tagged.mp3");
        let meta = TagMetadata {
            title: Some("Tagged MP3".into()),
            artist: Some("Artist X".into()),
            album: Some("Album X".into()),
            album_artist: Some("Artist X".into()),
            date: Some("2026".into()),
            track: Some(4),
            disc: Some(1),
            genre: Some("Rock".into()),
            lyrics: Some("[00:01.00]hello".into()),
            ..Default::default()
        };
        let artwork = fixture("downloads/cover.jpg");
        let res = embed_tags(&fixture("audio/Tone One.mp3"), &out, &meta, Some(&artwork)).await;
        assert!(res.ok, "{:?}", res.error);
        assert!(res.used_artwork);
        let info = probe_with_ffmpeg(&out).await;
        let json: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(
            json.pointer("/format/tags/title").and_then(|v| v.as_str()),
            Some("Tagged MP3")
        );
        assert_eq!(
            json.pointer("/format/tags/artist").and_then(|v| v.as_str()),
            Some("Artist X")
        );
        assert_eq!(
            json.pointer("/format/tags/album").and_then(|v| v.as_str()),
            Some("Album X")
        );
        assert_eq!(
            json.pointer("/format/tags/lyrics").and_then(|v| v.as_str()),
            Some("[00:01.00]hello")
        );
        let has_video = json
            .get("streams")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("video"))
            })
            .unwrap_or(false);
        assert!(has_video, "cover art stream missing: {info}");
    }

    #[tokio::test]
    async fn embeds_tags_and_cover_into_flac() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("tagged.flac");
        let meta = TagMetadata {
            title: Some("Tagged FLAC".into()),
            artist: Some("Artist X".into()),
            album: Some("Album X".into()),
            album_artist: Some("Artist X".into()),
            date: Some("2026".into()),
            track: Some(2),
            lyrics: Some("[00:01.00]hola".into()),
            ..Default::default()
        };
        let artwork = fixture("downloads/cover.jpg");
        let res = embed_tags(&fixture("audio/Tone Two.flac"), &out, &meta, Some(&artwork)).await;
        assert!(res.ok, "{:?}", res.error);
        assert!(res.used_artwork);
        let info = probe_with_ffmpeg(&out).await;
        let json: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(
            json.pointer("/format/tags/title").and_then(|v| v.as_str()),
            Some("Tagged FLAC")
        );
        assert_eq!(
            json.pointer("/format/tags/lyrics").and_then(|v| v.as_str()),
            Some("[00:01.00]hola")
        );
        let has_flac = json
            .get("streams")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("codec_name").and_then(|c| c.as_str()) == Some("flac"))
            })
            .unwrap_or(false);
        assert!(has_flac);
        let has_video = json
            .get("streams")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("video"))
            })
            .unwrap_or(false);
        assert!(has_video);
    }

    #[tokio::test]
    async fn embeds_tags_and_cover_into_m4a() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("tagged.m4a");
        let meta = TagMetadata {
            title: Some("Tagged M4A".into()),
            artist: Some("Artist X".into()),
            album: Some("Album X".into()),
            album_artist: Some("Artist X".into()),
            date: Some("2026".into()),
            track: Some(1),
            ..Default::default()
        };
        let artwork = fixture("downloads/cover.jpg");
        let res = embed_tags(&fixture("audio/Tone Four.m4a"), &out, &meta, Some(&artwork)).await;
        assert!(res.ok, "{:?}", res.error);
        assert!(res.used_artwork);
        let info = probe_with_ffmpeg(&out).await;
        let json: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(
            json.pointer("/format/tags/title").and_then(|v| v.as_str()),
            Some("Tagged M4A")
        );
        assert_eq!(
            json.pointer("/format/tags/artist").and_then(|v| v.as_str()),
            Some("Artist X")
        );
    }

    #[tokio::test]
    async fn remuxes_webm_opus_to_ogg_and_falls_back_to_no_artwork() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("tagged.opus");
        let meta = TagMetadata {
            title: Some("Tagged Opus".into()),
            artist: Some("Artist X".into()),
            album: Some("Album X".into()),
            album_artist: Some("Artist X".into()),
            ..Default::default()
        };
        let artwork = fixture("downloads/cover.jpg");
        let res = embed_tags(
            &fixture("downloads/source.webm"),
            &out,
            &meta,
            Some(&artwork),
        )
        .await;
        assert!(res.ok, "{:?}", res.error);
        assert!(!res.used_artwork);
        let info = probe_with_ffmpeg(&out).await;
        let json: serde_json::Value = serde_json::from_str(&info).unwrap();
        let has_opus = json
            .get("streams")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("codec_name").and_then(|c| c.as_str()) == Some("opus"))
            })
            .unwrap_or(false);
        assert!(has_opus);
        assert!(info.contains("Tagged Opus"));
        assert!(info.contains("Artist X"));
    }

    #[tokio::test]
    async fn reports_failure_for_missing_input() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("missing-out.mp3");
        let res = embed_tags(
            &dir.path().join("does-not-exist.mp3"),
            &out,
            &TagMetadata {
                title: Some("X".into()),
                ..Default::default()
            },
            None,
        )
        .await;
        assert!(!res.ok);
        assert!(res.error.is_some());
    }

    #[test]
    fn parses_ffmpeg_input_output_into_ffprobe_json() {
        let stderr = "Input #0, flac, from 'fallback.flac':\n  Duration: 00:00:03.00, start: 0.000000, bitrate: 151 kbps\n  Metadata:\n    title           : Fallback FLAC\n    artist          : Artist X\n    lyrics          : [00:02.00]fallback lyric\n  Stream #0:0: Audio: flac, 44100 Hz, stereo, s16\n  Stream #0:1: Video: mjpeg (Baseline), yuvj420p(pc), 75x75, 90k tbr, 90k tbn (attached pic)\n";
        let parsed: serde_json::Value =
            serde_json::from_str(&parse_ffmpeg_input_output(stderr)).unwrap();
        assert_eq!(
            parsed
                .pointer("/format/format_name")
                .and_then(|v| v.as_str()),
            Some("flac")
        );
        assert_eq!(
            parsed
                .pointer("/format/tags/title")
                .and_then(|v| v.as_str()),
            Some("Fallback FLAC")
        );
        assert_eq!(
            parsed
                .pointer("/format/tags/artist")
                .and_then(|v| v.as_str()),
            Some("Artist X")
        );
        assert_eq!(
            parsed
                .pointer("/format/tags/lyrics")
                .and_then(|v| v.as_str()),
            Some("[00:02.00]fallback lyric")
        );
        let streams = parsed.get("streams").unwrap().as_array().unwrap();
        assert_eq!(streams.len(), 2);
        assert_eq!(
            streams[0].get("codec_type").and_then(|v| v.as_str()),
            Some("audio")
        );
        assert_eq!(
            streams[0].get("codec_name").and_then(|v| v.as_str()),
            Some("flac")
        );
        assert_eq!(
            streams[1].get("codec_type").and_then(|v| v.as_str()),
            Some("video")
        );
    }
}
