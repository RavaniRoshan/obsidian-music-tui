use crate::types::{
    MusicSource, SourceCandidate, SourceHealthResult, SourceStream, StreamFormat, StreamRequest,
};
use crate::util::now_ms;
use async_trait::async_trait;
use obsidian_core::SourceKind;
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
pub const STREAM_URL_MAX_AGE_MS: u64 = 4 * 3600 * 1000;
pub const EXPIRY_SAFETY_BUFFER_MS: u64 = 120_000;
pub const MAX_CACHE: usize = 48;
pub const YTDLP_TIMEOUT_MS: u64 = 45_000;

pub const YOUTUBE_CLIENT_ORDER: [&str; 6] =
    ["IOS", "ANDROID_VR", "ANDROID", "WEB", "MWEB", "YTMUSIC"];

#[derive(Debug, Clone, PartialEq)]
pub struct YouTubeStreamResult {
    pub url: String,
    pub headers: HashMap<String, String>,
    pub format: StreamFormat,
    pub duration_sec: Option<f64>,
    pub client: String,
    pub itag: i64,
}

#[derive(Debug, Clone)]
pub struct YtDlpOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
}

/// Pure helpers matching the Windows `YouTubeStreamResolver` contract.
pub fn is_stream_url_stale(url: &str, now_ms: u64) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if let Some((_, expire)) = parsed.query_pairs().find(|(k, _)| k == "expire") {
        if let Ok(secs) = expire.parse::<i128>() {
            if secs > 0 {
                let ms = secs * 1000;
                return (ms - now_ms as i128) < EXPIRY_SAFETY_BUFFER_MS as i128;
            }
        }
    }
    false
}

pub fn build_ytdlp_args(video_id: &str) -> Vec<String> {
    vec![
        "--no-warnings".to_string(),
        "--no-playlist".to_string(),
        "--skip-download".to_string(),
        "-f".to_string(),
        "bestaudio/best".to_string(),
        "-J".to_string(),
        format!("https://www.youtube.com/watch?v={video_id}"),
    ]
}

pub fn build_search_args(query: &str, limit: usize) -> Vec<String> {
    vec![
        "--no-warnings".to_string(),
        "--skip-download".to_string(),
        "--flat-playlist".to_string(),
        "--dump-single-json".to_string(),
        format!("ytsearch{}:{}", limit.max(1), query),
    ]
}

pub fn build_up_next_args(video_id: &str, limit: usize) -> Vec<String> {
    vec![
        "--no-warnings".to_string(),
        "--skip-download".to_string(),
        "--flat-playlist".to_string(),
        "--dump-single-json".to_string(),
        "--playlist-end".to_string(),
        limit.max(1).to_string(),
        format!("https://www.youtube.com/watch?v={video_id}&list=RD{video_id}"),
    ]
}

pub fn parse_ytdlp_info(info: &Value) -> Option<YouTubeStreamResult> {
    let url = info.get("url").and_then(|v| v.as_str())?;
    if url.is_empty() {
        return None;
    }
    let acodec = info
        .get("acodec")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    const LOSSLESS_ACODECS: [&str; 8] = [
        "flac",
        "alac",
        "pcm_s16le",
        "pcm_s24le",
        "pcm_s32le",
        "wav",
        "ape",
        "wv",
    ];
    let format = StreamFormat {
        codec: if !acodec.is_empty() && acodec != "none" {
            Some(acodec.clone())
        } else {
            None
        },
        kbps: info
            .get("abr")
            .and_then(|v| v.as_f64())
            .filter(|v| *v > 0.0)
            .map(|v| v.round() as u32),
        sample_rate_hz: info
            .get("asr")
            .and_then(|v| v.as_f64())
            .filter(|v| *v > 0.0)
            .map(|v| v as u32),
        bit_depth: None,
        channels: info
            .get("audio_channels")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32),
        is_lossless: LOSSLESS_ACODECS.contains(&acodec.as_str()),
        is_dolby_atmos: false,
    };
    let mut headers: HashMap<String, String> = HashMap::new();
    if let Some(h) = info.get("http_headers").and_then(|v| v.as_object()) {
        for (k, v) in h {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    headers.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    headers
        .entry("User-Agent".to_string())
        .or_insert_with(|| BROWSER_USER_AGENT.to_string());
    let duration_sec = info
        .get("duration")
        .and_then(|v| v.as_f64())
        .filter(|d| *d > 0.0);
    let itag = info
        .get("format_id")
        .and_then(|v| match v {
            Value::String(s) => s.parse::<i64>().ok(),
            Value::Number(n) => n.as_i64(),
            _ => None,
        })
        .unwrap_or(0);
    Some(YouTubeStreamResult {
        url: url.to_string(),
        headers,
        format,
        duration_sec,
        client: "yt-dlp".to_string(),
        itag,
    })
}

pub fn parse_ytdlp_stderr(stderr: &str, code: Option<i32>) -> String {
    let last = stderr
        .lines()
        .rev()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let cleaned = last.trim_start_matches("ERROR:").trim();
    if cleaned.is_empty() {
        format!(
            "yt-dlp exited with code {}",
            code.map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".to_string())
        )
    } else {
        cleaned.to_string()
    }
}

pub async fn run_ytdlp(
    binary: &str,
    args: &[String],
    timeout_ms: u64,
) -> Result<YtDlpOutput, String> {
    let mut cmd = tokio::process::Command::new(binary);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut busy_attempts = 0u32;
    let child = loop {
        match cmd.spawn() {
            Ok(child) => break child,
            // ETXTBSY (26) can happen transiently when the binary is being written by another
            // process (e.g. a test creating a fake yt-dlp script while another test forks).
            Err(e) if e.raw_os_error() == Some(26) && busy_attempts < 25 => {
                busy_attempts += 1;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(e) => {
                if e.kind() == std::io::ErrorKind::NotFound {
                    return Err(format!("yt-dlp not found at {binary}"));
                }
                return Err(format!("failed to start yt-dlp: {e}"));
            }
        }
    };
    let output = tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output())
        .await
        .map_err(|_| format!("yt-dlp timed out after {timeout_ms} ms"))?
        .map_err(|e| e.to_string())?;
    Ok(YtDlpOutput {
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        code: output.status.code(),
    })
}

pub fn parse_total_bytes_from_content_range(content_range: Option<&str>) -> Option<u64> {
    let content_range = content_range?;
    let slash = content_range.split('/').next_back()?;
    let total = slash.trim().parse::<u64>().ok()?;
    if total > 0 {
        Some(total)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullRangeProbe {
    pub ok: bool,
    pub head: u16,
    pub mid: u16,
    pub total_bytes: Option<u64>,
}

async fn probe_range(
    http: &reqwest::Client,
    url: &str,
    headers: &HashMap<String, String>,
    range: &str,
) -> (u16, Option<String>) {
    let mut req = http
        .get(url)
        .header("Range", range)
        .timeout(Duration::from_secs(8));
    for (k, v) in headers {
        req = req.header(k, v);
    }
    match req.send().await {
        Ok(res) => {
            let status = res.status().as_u16();
            let content_range = res
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            (status, content_range)
        }
        Err(_) => (0, None),
    }
}

/// Retries head then mid-file range probes to verify a stream URL is not truncated.
pub async fn probe_full_range(
    http: &reqwest::Client,
    url: &str,
    headers: &HashMap<String, String>,
) -> FullRangeProbe {
    let head_delays = [0u64, 400, 800, 1200, 1800, 2500];
    let mid_delays = [0u64, 600, 1000, 1500, 2000];
    let mut head: (u16, Option<String>) = (0, None);
    for delay in head_delays {
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        head = probe_range(http, url, headers, "bytes=0-63").await;
        if head.0 == 200 || head.0 == 206 {
            break;
        }
        if head.0 != 403 && head.0 != 0 {
            break;
        }
    }
    let total_bytes = parse_total_bytes_from_content_range(head.1.as_deref());
    if head.0 != 200 && head.0 != 206 {
        return FullRangeProbe {
            ok: false,
            head: head.0,
            mid: 0,
            total_bytes,
        };
    }
    if let Some(total) = total_bytes {
        if total <= 1_048_576 {
            return FullRangeProbe {
                ok: true,
                head: head.0,
                mid: 0,
                total_bytes,
            };
        }
    }
    let mid_start = match total_bytes {
        Some(total) => total / 2,
        None => 1_048_576,
    };
    let mut mid: (u16, Option<String>) = (0, None);
    for delay in mid_delays {
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        mid = probe_range(
            http,
            url,
            headers,
            &format!("bytes={mid_start}-{}", mid_start + 63),
        )
        .await;
        if mid.0 == 200 || mid.0 == 206 {
            break;
        }
        if mid.0 != 403 && mid.0 != 0 {
            break;
        }
    }
    let ok = mid.0 == 200 || mid.0 == 206;
    FullRangeProbe {
        ok,
        head: head.0,
        mid: mid.0,
        total_bytes,
    }
}

pub fn entries_to_candidates(json: &Value, exclude_id: Option<&str>) -> Vec<SourceCandidate> {
    let entries = json
        .get("entries")
        .and_then(|v| v.as_array())
        .cloned()
        .or_else(|| json.as_array().cloned())
        .unwrap_or_default();
    let mut out = Vec::new();
    for entry in entries {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                obj.get("url")
                    .and_then(|v| v.as_str())
                    .and_then(|u| url::Url::parse(u).ok())
                    .and_then(|u| {
                        u.query_pairs()
                            .find(|(k, _)| k == "v")
                            .map(|(_, v)| v.to_string())
                    })
            })
            .unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        if exclude_id.map(|e| e == id).unwrap_or(false) {
            continue;
        }
        let title = obj
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let artist = obj
            .get("artist")
            .and_then(|v| v.as_str())
            .or_else(|| obj.get("creator").and_then(|v| v.as_str()))
            .or_else(|| obj.get("uploader").and_then(|v| v.as_str()))
            .or_else(|| obj.get("channel").and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim()
            .trim_end_matches(" - Topic")
            .to_string();
        let duration_sec = obj
            .get("duration")
            .and_then(|v| v.as_f64())
            .filter(|d| *d > 0.0);
        let thumbnail_url = obj
            .get("thumbnails")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.last())
            .and_then(|t| t.get("url"))
            .and_then(|v| v.as_str())
            .or_else(|| obj.get("thumbnail").and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        let album = obj
            .get("album")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        out.push(SourceCandidate {
            track_id: id,
            title,
            artist,
            album,
            duration_sec,
            duration_text: None,
            thumbnail_url,
            format: None,
            is_lossless: false,
            is_dolby_atmos: false,
            is_explicit: None,
            source_quality: Some("HIGH".to_string()),
            isrc: None,
        });
    }
    out
}

#[derive(Debug, Clone)]
struct CacheEntry {
    video_id: String,
    result: YouTubeStreamResult,
    resolved_at_ms: u64,
}

pub struct YouTubeClient {
    pub binary: String,
    cache: Mutex<Vec<CacheEntry>>,
}

impl YouTubeClient {
    pub fn new(binary: impl Into<String>) -> Self {
        Self {
            binary: binary.into(),
            cache: Mutex::new(Vec::new()),
        }
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn cache_get(&self, video_id: &str) -> Option<YouTubeStreamResult> {
        let now = now_ms() as u64;
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let entry = cache.iter().find(|e| e.video_id == video_id)?;
        if now.saturating_sub(entry.resolved_at_ms) >= STREAM_URL_MAX_AGE_MS {
            return None;
        }
        if is_stream_url_stale(&entry.result.url, now) {
            return None;
        }
        Some(entry.result.clone())
    }

    fn cache_put(&self, video_id: &str, result: YouTubeStreamResult) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|e| e.video_id != video_id);
        cache.push(CacheEntry {
            video_id: video_id.to_string(),
            result,
            resolved_at_ms: now_ms() as u64,
        });
        while cache.len() > MAX_CACHE {
            cache.remove(0);
        }
    }

    pub async fn resolve_with_ytdlp(&self, video_id: &str) -> Result<YouTubeStreamResult, String> {
        let args = build_ytdlp_args(video_id);
        let output = run_ytdlp(&self.binary, &args, YTDLP_TIMEOUT_MS).await?;
        if output.code != Some(0) {
            return Err(parse_ytdlp_stderr(&output.stderr, output.code));
        }
        let info: Value = serde_json::from_str(&output.stdout)
            .map_err(|e| format!("yt-dlp returned invalid JSON: {e}"))?;
        parse_ytdlp_info(&info).ok_or_else(|| "yt-dlp returned no audio URL".to_string())
    }

    pub async fn resolve_stream(
        &self,
        video_id: &str,
        force_fresh: bool,
        skip_probe: bool,
    ) -> Result<YouTubeStreamResult, String> {
        if !force_fresh {
            if let Some(cached) = self.cache_get(video_id) {
                return Ok(cached);
            }
        }
        let mut failures: Vec<String> = Vec::new();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        for _attempt in 0..2 {
            match self.resolve_with_ytdlp(video_id).await {
                Ok(result) => {
                    if skip_probe {
                        self.cache_put(video_id, result.clone());
                        return Ok(result);
                    }
                    let probe = probe_full_range(&http, &result.url, &result.headers).await;
                    if probe.ok {
                        self.cache_put(video_id, result.clone());
                        return Ok(result);
                    }
                    if probe.head == 200 || probe.head == 206 {
                        // A head-valid yt-dlp URL is still preferable to a capped fallback.
                        self.cache_put(video_id, result.clone());
                        return Ok(result);
                    }
                    failures.push(format!(
                        "yt-dlp: stream URL failed range probe (head={} mid={})",
                        probe.head, probe.mid
                    ));
                }
                Err(err) => {
                    failures.push(format!("yt-dlp: {err}"));
                    break;
                }
            }
        }
        Err(format!(
            "Could not resolve audio stream from YouTube: {}",
            failures.join(" | ")
        ))
    }

    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<SourceCandidate>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let args = build_search_args(trimmed, limit);
        let output = run_ytdlp(&self.binary, &args, YTDLP_TIMEOUT_MS).await?;
        if output.code != Some(0) {
            return Err(parse_ytdlp_stderr(&output.stderr, output.code));
        }
        let json: Value = serde_json::from_str(&output.stdout)
            .map_err(|e| format!("yt-dlp returned invalid JSON: {e}"))?;
        Ok(entries_to_candidates(&json, None))
    }

    pub async fn up_next(
        &self,
        video_id: &str,
        limit: usize,
    ) -> Result<Vec<SourceCandidate>, String> {
        let args = build_up_next_args(video_id, limit);
        let output = run_ytdlp(&self.binary, &args, YTDLP_TIMEOUT_MS).await?;
        if output.code != Some(0) {
            return Err(parse_ytdlp_stderr(&output.stderr, output.code));
        }
        let json: Value = serde_json::from_str(&output.stdout)
            .map_err(|e| format!("yt-dlp returned invalid JSON: {e}"))?;
        Ok(entries_to_candidates(&json, Some(video_id)))
    }
}

/// YouTube as a `MusicSource`.
pub struct YouTubeSource {
    pub client: Arc<YouTubeClient>,
}

impl YouTubeSource {
    pub fn new(client: Arc<YouTubeClient>) -> Self {
        Self { client }
    }
}

#[async_trait]
impl MusicSource for YouTubeSource {
    fn config_id(&self) -> &str {
        "youtube"
    }

    fn kind(&self) -> SourceKind {
        SourceKind::YouTube
    }

    fn display_name(&self) -> &str {
        "YouTube Music"
    }

    async fn health(&self) -> SourceHealthResult {
        match run_ytdlp(&self.binary(), &["--version".to_string()], 5000).await {
            Ok(out) if out.code == Some(0) => SourceHealthResult::ok(out.stdout.trim().to_string()),
            Ok(out) => SourceHealthResult::fail(parse_ytdlp_stderr(&out.stderr, out.code)),
            Err(err) => SourceHealthResult::fail(err),
        }
    }

    async fn search(
        &self,
        query: &str,
        limit: usize,
        _request: &StreamRequest,
    ) -> anyhow::Result<Vec<SourceCandidate>> {
        match self.client.search(query, limit).await {
            Ok(results) => Ok(results),
            Err(err) => Err(anyhow::anyhow!(err)),
        }
    }

    async fn stream(
        &self,
        track_id: &str,
        request: &StreamRequest,
    ) -> anyhow::Result<Option<SourceStream>> {
        match self.client.resolve_stream(track_id, false, false).await {
            Ok(result) => {
                let below_request = request.is_lossless() && !result.format.is_lossless;
                Ok(Some(SourceStream {
                    url: result.url,
                    format: result.format,
                    headers: result.headers,
                    below_request,
                    duration_sec: result.duration_sec,
                    source_config_id: Some("youtube".to_string()),
                }))
            }
            Err(err) => Err(anyhow::anyhow!(err)),
        }
    }
}

impl YouTubeSource {
    fn binary(&self) -> String {
        self.client.binary.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_ytdlp_info() {
        let info = json!({
            "url": "https://rr1.googlevideo.com/videoplayback?expire=9999999999",
            "acodec": "opus",
            "abr": 160.4,
            "asr": 48000,
            "audio_channels": 2,
            "duration": 212.5,
            "format_id": "251",
            "http_headers": {"User-Agent": "custom", "Referer": "https://youtube.com"}
        });
        let parsed = parse_ytdlp_info(&info).unwrap();
        assert_eq!(
            parsed.url,
            "https://rr1.googlevideo.com/videoplayback?expire=9999999999"
        );
        assert_eq!(parsed.format.codec.as_deref(), Some("opus"));
        assert_eq!(parsed.format.kbps, Some(160));
        assert_eq!(parsed.format.sample_rate_hz, Some(48000));
        assert_eq!(parsed.format.channels, Some(2));
        assert!(!parsed.format.is_lossless);
        assert_eq!(parsed.duration_sec, Some(212.5));
        assert_eq!(parsed.itag, 251);
        assert_eq!(
            parsed.headers.get("User-Agent").map(|s| s.as_str()),
            Some("custom")
        );
        assert_eq!(
            parsed.headers.get("Referer").map(|s| s.as_str()),
            Some("https://youtube.com")
        );

        assert!(parse_ytdlp_info(&json!({"acodec": "opus"})).is_none());
        assert!(parse_ytdlp_info(&json!({"url": ""})).is_none());
    }

    #[test]
    fn parses_stderr_and_stale_urls() {
        assert_eq!(
            parse_ytdlp_stderr("WARNING: x\nERROR: Video unavailable\n", Some(1)),
            "Video unavailable"
        );
        assert_eq!(
            parse_ytdlp_stderr("", None),
            "yt-dlp exited with code unknown"
        );
        assert_eq!(parse_ytdlp_stderr("boom", Some(2)), "boom");
        let now = 10_000_000u64;
        assert!(is_stream_url_stale(
            "https://rr1.googlevideo.com/videoplayback?expire=10050",
            now
        ));
        assert!(!is_stream_url_stale(
            "https://rr1.googlevideo.com/videoplayback?expire=11000",
            now
        ));
        assert!(!is_stream_url_stale("not a url", now));
        assert_eq!(
            parse_total_bytes_from_content_range(Some("bytes 0-63/12345")),
            Some(12345)
        );
        assert_eq!(
            parse_total_bytes_from_content_range(Some("bytes 0-63/*")),
            None
        );
        assert_eq!(parse_total_bytes_from_content_range(None), None);
        assert_eq!(
            build_ytdlp_args("abc"),
            vec![
                "--no-warnings",
                "--no-playlist",
                "--skip-download",
                "-f",
                "bestaudio/best",
                "-J",
                "https://www.youtube.com/watch?v=abc"
            ]
        );
        assert_eq!(build_search_args("q", 5).last().unwrap(), "ytsearch5:q");
    }

    #[tokio::test]
    async fn mock_ytdlp_search_and_stream() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ytdlp");
        std::fs::write(
            &script,
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "2026.12.12"; exit 0; fi
case "$*" in
  *ytsearch*) echo '{"entries":[{"id":"v1","title":"Song One","uploader":"Artist - Topic","duration":200,"thumbnails":[{"url":"http://img"}]},{"id":"v2","title":"Song Two","channel":"Channel","duration":180}]}' ;;
  *list=RD*) echo '{"entries":[{"id":"v1","title":"Current","uploader":"A"},{"id":"v3","title":"Next","uploader":"B","duration":210}]}' ;;
  *watch*) echo '{"url":"https://cdn.example/audio.webm?expire=9999999999","acodec":"opus","abr":160,"duration":200,"format_id":"251"}' ;;
  *) echo "ERROR: unexpected args $*" >&2; exit 1 ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let client = YouTubeClient::new(script.to_string_lossy().to_string());

        let results = client.search("Song", 5).await.unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].track_id, "v1");
        assert_eq!(results[0].artist, "Artist");
        assert_eq!(results[0].duration_sec, Some(200.0));
        assert_eq!(results[0].thumbnail_url.as_deref(), Some("http://img"));
        assert_eq!(results[1].artist, "Channel");

        let up = client.up_next("v1", 5).await.unwrap();
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].track_id, "v3");

        let stream = client.resolve_stream("v1", false, true).await.unwrap();
        assert_eq!(
            stream.url,
            "https://cdn.example/audio.webm?expire=9999999999"
        );
        assert_eq!(stream.format.codec.as_deref(), Some("opus"));
        // cached result is returned
        let cached = client.resolve_stream("v1", false, true).await.unwrap();
        assert_eq!(cached.url, stream.url);

        let source = YouTubeSource::new(Arc::new(client));
        let health = source.health().await;
        assert!(health.ok);
        assert_eq!(health.detail, "2026.12.12");
    }

    #[tokio::test]
    async fn missing_ytdlp_binary_reports_clear_error() {
        let client = YouTubeClient::new("/nonexistent/yt-dlp");
        let err = client.search("x", 1).await.unwrap_err();
        assert_eq!(err, "yt-dlp not found at /nonexistent/yt-dlp");
    }
}

#[cfg(test)]
mod txtbsy_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn run_ytdlp_retries_when_executable_is_temporarily_busy() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("busy-ytdlp");
        std::fs::write(
            &script,
            "#!/bin/sh\necho '{\"url\":\"https://x/a\",\"acodec\":\"opus\"}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Hold the script open for writing to force ETXTBSY on execve, then release it.
        let write_handle = std::fs::OpenOptions::new()
            .write(true)
            .open(&script)
            .unwrap();
        let release = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            drop(write_handle);
        });
        let args: Vec<String> = Vec::new();
        let out = run_ytdlp(script.to_string_lossy().as_ref(), &args, 5000)
            .await
            .unwrap();
        release.await.unwrap();
        assert_eq!(out.code, Some(0));
        assert!(out.stdout.contains("https://x/a"));
    }
}
