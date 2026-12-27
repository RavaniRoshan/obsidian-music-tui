use crate::des::des_ecb_decrypt;
use crate::types::{
    MusicSource, SourceCandidate, SourceHealthResult, SourceStream, StreamFormat, StreamRequest,
};
use async_trait::async_trait;
use base64::Engine;
use obsidian_core::SourceKind;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const BASE_URL: &str = "https://www.jiosaavn.com/api.php";
pub const COOLDOWN_MS: u64 = 45_000;
pub const FAILURE_THRESHOLD: u32 = 3;
pub const JIOSAAVN_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
const MIN_USABLE_KBPS: u32 = 160;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaavnSongItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: Option<f64>,
    pub image: String,
    pub encrypted_media_url: String,
    pub supports_320: bool,
    pub is_explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaavnStream {
    pub url: String,
    pub kbps: Option<u32>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Default)]
pub struct SaavnState {
    pub cooldown_until_ms: u64,
    pub consecutive_failures: u32,
}

/// DES/ECB/PKCS5 decrypt of JioSaavn's `encrypted_media_url` using the well-known 8-byte key.
pub fn decrypt_saavn_url(encrypted_url: &str) -> String {
    let trimmed = encrypted_url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(trimmed) else {
        return String::new();
    };
    match des_ecb_decrypt(&decoded, b"38346591") {
        Ok(decrypted) => String::from_utf8_lossy(&decrypted).trim().to_string(),
        Err(_) => String::new(),
    }
}

/// Rewrites a 48/96/160/320 kbps rendition URL to `_320.<ext>` when offered.
pub fn select_best_saavn_stream(decrypted_url: &str, supports_320: bool) -> Option<SaavnStream> {
    if decrypted_url.is_empty() {
        return None;
    }
    let re = Regex::new(r"(?i)_(48|96|160|320)\.(mp4|aac|mp3)").expect("valid regex");
    let rendition = re.find_iter(decrypted_url).find(|m| {
        matches!(
            decrypted_url[m.end()..].chars().next(),
            None | Some('?') | Some('#')
        )
    });
    let Some(rendition) = rendition else {
        return Some(SaavnStream {
            url: decrypted_url.to_string(),
            kbps: None,
        });
    };
    let caps = re.captures(rendition.as_str()).expect("captures");
    let offered: u32 = caps
        .get(1)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    if !supports_320 {
        return Some(SaavnStream {
            url: decrypted_url.to_string(),
            kbps: Some(offered),
        });
    }
    let ext = caps.get(2).map(|m| m.as_str()).unwrap_or("mp4");
    let mut replaced = String::new();
    replaced.push_str(&decrypted_url[..rendition.start()]);
    replaced.push_str(&format!("_320.{ext}"));
    replaced.push_str(&decrypted_url[rendition.end()..]);
    Some(SaavnStream {
        url: replaced,
        kbps: Some(320),
    })
}

pub fn parse_search_response(body: &str) -> Vec<SaavnSongItem> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(results) = json.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for obj in results {
        let more_info = obj.get("more_info").unwrap_or(&serde_json::Value::Null);
        let artist_map = more_info
            .get("artistMap")
            .unwrap_or(&serde_json::Value::Null);
        let artists: Vec<String> = artist_map
            .get("primary_artists")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let artist = if !artists.is_empty() {
            artists.join(", ")
        } else {
            obj.get("artist")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown Artist")
                .to_string()
        };
        let duration_sec = more_info
            .get("duration")
            .and_then(|v| match v {
                serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
                serde_json::Value::Number(n) => n.as_f64(),
                _ => None,
            })
            .filter(|v| v.is_finite());
        let supports_320 = more_info
            .get("320kbps")
            .map(|v| match v {
                serde_json::Value::String(s) => s.to_lowercase() == "true",
                serde_json::Value::Bool(b) => *b,
                _ => false,
            })
            .unwrap_or(false);
        let encrypted_media_url = more_info
            .get("encrypted_media_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let is_explicit = match obj.get("explicit_content") {
            Some(serde_json::Value::String(s)) => s == "1",
            Some(serde_json::Value::Number(n)) => n.as_i64() == Some(1),
            Some(serde_json::Value::Bool(b)) => *b,
            _ => false,
        };
        let image = obj
            .get("image")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .replace("150x150", "500x500")
            .replace("50x50", "500x500");
        items.push(SaavnSongItem {
            id: obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            title: obj
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            artist,
            album: more_info
                .get("album")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            duration_sec,
            image,
            encrypted_media_url,
            supports_320,
            is_explicit,
        });
    }
    items
}

pub fn parse_stream_response(body: &str, song_id: &str) -> Option<SaavnStream> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let song_obj = if let Some(songs) = json.get("songs").and_then(|v| v.as_array()) {
        songs.first().cloned()
    } else if json.get(song_id).map(|v| v.is_object()).unwrap_or(false) {
        json.get(song_id).cloned()
    } else {
        json.as_object()
            .and_then(|o| o.values().find(|v| v.is_object()).cloned())
    }?;
    let more_info = song_obj
        .get("more_info")
        .unwrap_or(&serde_json::Value::Null);
    let enc_url = more_info
        .get("encrypted_media_url")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let has_320 = match more_info.get("320kbps") {
        Some(serde_json::Value::String(s)) => s.to_lowercase() == "true",
        Some(serde_json::Value::Bool(b)) => *b,
        _ => false,
    };
    let decrypted = decrypt_saavn_url(enc_url);
    select_best_saavn_stream(&decrypted, has_320)
}

pub struct JioSaavnClient {
    pub base_url: String,
    pub http: reqwest::Client,
    pub state: Arc<Mutex<SaavnState>>,
}

impl Default for JioSaavnClient {
    fn default() -> Self {
        Self::new(BASE_URL)
    }
}

impl JioSaavnClient {
    pub fn new(base_url: &str) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            base_url: base_url.to_string(),
            http,
            state: Arc::new(Mutex::new(SaavnState::default())),
        }
    }

    pub fn is_cooling_down(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        now_ms() < state.cooldown_until_ms
    }

    pub fn record_success(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.consecutive_failures = 0;
        state.cooldown_until_ms = 0;
    }

    pub fn record_failure(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let next = state.consecutive_failures + 1;
        if next >= FAILURE_THRESHOLD {
            state.cooldown_until_ms = now_ms() + COOLDOWN_MS;
            state.consecutive_failures = 0;
        } else {
            state.consecutive_failures = next;
        }
    }

    pub async fn fetch_text(&self, url: &str) -> Option<String> {
        if self.is_cooling_down() {
            return None;
        }
        for attempt in 0..=1 {
            let result = self
                .http
                .get(url)
                .header("User-Agent", JIOSAAVN_USER_AGENT)
                .header("Accept", "application/json")
                .header("X-Forwarded-For", "49.36.0.1")
                .send()
                .await;
            match result {
                Ok(res) => {
                    let status = res.status();
                    if !status.is_success() {
                        if status.as_u16() >= 500 || status.as_u16() == 429 {
                            self.record_failure();
                        }
                        return None;
                    }
                    match res.text().await {
                        Ok(body) => {
                            self.record_success();
                            return Some(body);
                        }
                        Err(_) => {
                            if attempt == 0 {
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                continue;
                            }
                        }
                    }
                }
                Err(_) => {
                    if attempt == 0 {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                }
            }
        }
        self.record_failure();
        None
    }

    pub async fn search_songs(&self, query: &str) -> Vec<SaavnSongItem> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let url = format!(
            "{}?__call=search.getResults&_format=json&_marker=0&api_version=4&ctx=android&q={}&p=1&n=10",
            self.base_url,
            url_encode(trimmed)
        );
        match self.fetch_text(&url).await {
            Some(body) => parse_search_response(&body),
            None => Vec::new(),
        }
    }

    pub async fn get_stream_url(&self, saavn_song_id: &str) -> Option<SaavnStream> {
        let url = format!(
            "{}?__call=song.getDetails&_format=json&_marker=0&api_version=4&ctx=android&pids={}",
            self.base_url,
            url_encode(saavn_song_id)
        );
        let body = self.fetch_text(&url).await?;
        parse_stream_response(&body, saavn_song_id)
    }
}

fn url_encode(value: &str) -> String {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

fn padded(n: u64) -> String {
    format!("{n:02}")
}

/// Port of `Android core/sources/jiosaavn/JioSaavnSource.kt`.
pub struct JioSaavnSource {
    pub client: Arc<JioSaavnClient>,
}

impl Default for JioSaavnSource {
    fn default() -> Self {
        Self {
            client: Arc::new(JioSaavnClient::default()),
        }
    }
}

impl JioSaavnSource {
    pub fn new(client: Arc<JioSaavnClient>) -> Self {
        Self { client }
    }
}

#[async_trait]
impl MusicSource for JioSaavnSource {
    fn config_id(&self) -> &str {
        "jiosaavn"
    }

    fn kind(&self) -> SourceKind {
        SourceKind::JioSaavn
    }

    fn display_name(&self) -> &str {
        "JioSaavn"
    }

    async fn health(&self) -> SourceHealthResult {
        if self.client.is_cooling_down() {
            SourceHealthResult::fail("JioSaavn temporarily unavailable (network timeout cooldown)")
        } else {
            SourceHealthResult::ok("JioSaavn")
        }
    }

    async fn search(
        &self,
        query: &str,
        limit: usize,
        _request: &StreamRequest,
    ) -> anyhow::Result<Vec<SourceCandidate>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let results = self.client.search_songs(query).await;
        Ok(results
            .into_iter()
            .take(limit)
            .map(|raw| SourceCandidate {
                track_id: raw.id,
                title: raw.title,
                artist: raw.artist,
                album: if raw.album.is_empty() {
                    None
                } else {
                    Some(raw.album)
                },
                duration_sec: raw.duration_sec,
                duration_text: raw
                    .duration_sec
                    .map(|d| format!("{}:{}", (d / 60.0).floor() as u64, padded(d as u64 % 60))),
                thumbnail_url: Some(raw.image),
                format: Some("mp4".to_string()),
                is_lossless: false,
                is_dolby_atmos: false,
                is_explicit: Some(raw.is_explicit),
                source_quality: Some(if raw.supports_320 { "HIGH" } else { "MEDIUM" }.to_string()),
                isrc: None,
            })
            .collect())
    }

    async fn stream(
        &self,
        track_id: &str,
        _request: &StreamRequest,
    ) -> anyhow::Result<Option<SourceStream>> {
        let Some(stream) = self.client.get_stream_url(track_id).await else {
            return Ok(None);
        };
        if stream.url.is_empty() {
            return Ok(None);
        }
        if let Some(kbps) = stream.kbps {
            if kbps <= MIN_USABLE_KBPS {
                return Ok(None);
            }
        }
        let mut headers = std::collections::HashMap::new();
        headers.insert("User-Agent".to_string(), JIOSAAVN_USER_AGENT.to_string());
        Ok(Some(SourceStream {
            url: stream.url,
            format: StreamFormat {
                codec: Some("aac".to_string()),
                kbps: Some(stream.kbps.unwrap_or(320)),
                sample_rate_hz: None,
                bit_depth: None,
                channels: None,
                is_lossless: false,
                is_dolby_atmos: false,
            },
            headers,
            below_request: false,
            duration_sec: None,
            source_config_id: Some(self.config_id().to_string()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypt_and_select_320_rendition() {
        use crate::des::des_ecb_encrypt;
        let key = b"38346591";
        let enc = des_ecb_encrypt(b"https://aac.saavncdn.com/123/abcdef_96.mp4?x=1", key).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(enc);
        let dec = decrypt_saavn_url(&b64);
        assert_eq!(dec, "https://aac.saavncdn.com/123/abcdef_96.mp4?x=1");
        let selected = select_best_saavn_stream(&dec, true).unwrap();
        assert_eq!(
            selected.url,
            "https://aac.saavncdn.com/123/abcdef_320.mp4?x=1"
        );
        assert_eq!(selected.kbps, Some(320));
        let selected_no_320 = select_best_saavn_stream(&dec, false).unwrap();
        assert_eq!(selected_no_320.url, dec);
        assert_eq!(selected_no_320.kbps, Some(96));
    }

    #[test]
    fn select_handles_urls_without_rendition() {
        let s = select_best_saavn_stream("https://cdn.example/song.mp4", true).unwrap();
        assert_eq!(s.url, "https://cdn.example/song.mp4");
        assert_eq!(s.kbps, None);
        assert!(select_best_saavn_stream("", true).is_none());
        // rendition marker not followed by ?/#/end is not matched
        let weird = "https://cdn.example/song_96.mp4/extra";
        let s = select_best_saavn_stream(weird, true).unwrap();
        assert_eq!(s.url, weird);
        assert_eq!(s.kbps, None);
    }

    #[test]
    fn decrypt_empty_and_invalid_inputs_return_empty() {
        assert_eq!(decrypt_saavn_url(""), "");
        assert_eq!(decrypt_saavn_url("not-base64!!!"), "");
    }

    #[test]
    fn parses_search_response() {
        let body = r#"{
          "results": [
            {
              "id": "song1",
              "title": "Song One",
              "artist": "Fallback Artist",
              "explicit_content": "0",
              "image": "https://img/150x150.jpg",
              "more_info": {
                "album": "Album",
                "duration": "210",
                "320kbps": "true",
                "encrypted_media_url": "abc",
                "artistMap": {"primary_artists": [{"name": "A"}, {"name": "B"}]}
              }
            },
            {
              "id": "song2",
              "title": "Song Two",
              "artist": "Only Artist",
              "explicit_content": "1",
              "image": "https://img/50x50.jpg",
              "more_info": {"album": "", "duration": "180", "320kbps": "false", "encrypted_media_url": "def"}
            }
          ]
        }"#;
        let items = parse_search_response(body);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].artist, "A, B");
        assert_eq!(items[0].image, "https://img/500x500.jpg");
        assert!(items[0].supports_320);
        assert_eq!(items[0].duration_sec, Some(210.0));
        assert!(!items[0].is_explicit);
        assert_eq!(items[1].artist, "Only Artist");
        assert_eq!(items[1].image, "https://img/500x500.jpg");
        assert!(items[1].is_explicit);
        assert!(!items[1].supports_320);
    }

    #[test]
    fn parses_stream_response_variants() {
        use crate::des::des_ecb_encrypt;
        let key = b"38346591";
        let enc = base64::engine::general_purpose::STANDARD
            .encode(des_ecb_encrypt(b"https://cdn/x_48.mp4", key).unwrap());
        let body = serde_json::json!({
            "songs": [{"more_info": {"encrypted_media_url": enc, "320kbps": "false"}}]
        })
        .to_string();
        let stream = parse_stream_response(&body, "id").unwrap();
        assert_eq!(stream.url, "https://cdn/x_48.mp4");
        assert_eq!(stream.kbps, Some(48));

        let body2 = serde_json::json!({
            "song9": {"more_info": {"encrypted_media_url": enc, "320kbps": true}}
        })
        .to_string();
        let stream2 = parse_stream_response(&body2, "song9").unwrap();
        assert_eq!(stream2.url, "https://cdn/x_320.mp4");
        assert_eq!(stream2.kbps, Some(320));
        assert!(parse_stream_response("{}", "x").is_none());
    }

    #[test]
    fn cooldown_after_three_failures() {
        let client = JioSaavnClient::default();
        assert!(!client.is_cooling_down());
        client.record_failure();
        client.record_failure();
        assert!(!client.is_cooling_down());
        client.record_failure();
        assert!(client.is_cooling_down());
        client.record_success();
        assert!(!client.is_cooling_down());
    }

    #[tokio::test]
    async fn source_search_and_stream_against_mock_server() {
        use crate::des::des_ecb_encrypt;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let enc = base64::engine::general_purpose::STANDARD
            .encode(des_ecb_encrypt(b"https://cdn.example/song_48.mp4", b"38346591").unwrap());
        let enc_for_server = enc.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.contains("search.getResults") {
                    serde_json::json!({
                        "results": [{
                            "id": "s1", "title": "Mock Song", "artist": "Mock",
                            "image": "",
                            "more_info": {
                                "album": "Alb", "duration": "200", "320kbps": "true",
                                "encrypted_media_url": enc_for_server,
                                "artistMap": {"primary_artists": [{"name": "Mock Artist"}]}
                            }
                        }]
                    })
                    .to_string()
                } else {
                    serde_json::json!({
                        "songs": [{"more_info": {"encrypted_media_url": enc_for_server, "320kbps": "true"}}]
                    })
                    .to_string()
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        let base = format!("http://{}/api.php", addr);
        let source = JioSaavnSource::new(Arc::new(JioSaavnClient::new(&base)));
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: false,
        };
        let candidates = source.search("mock", 10, &request).await.unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].title, "Mock Song");
        assert_eq!(candidates[0].artist, "Mock Artist");
        let stream = source.stream("s1", &request).await.unwrap().unwrap();
        assert_eq!(stream.url, "https://cdn.example/song_320.mp4");
        assert_eq!(stream.format.codec.as_deref(), Some("aac"));
        assert_eq!(stream.format.kbps, Some(320));
        server.await.unwrap();
    }
}
