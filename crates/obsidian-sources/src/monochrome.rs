use crate::flac::parse_flac_stream_info;
use crate::types::{
    MusicSource, SourceCandidate, SourceHealthResult, SourceStream, StreamFormat, StreamRequest,
};
use crate::util::{encode_uri_component, now_secs};
use async_trait::async_trait;
use obsidian_core::{Settings, SourceKind};
use regex::Regex;
use serde_json::Value;
use std::time::Duration;

pub const MONOCHROME_API_V2_DEFAULT_BASE: &str = "https://apiv2.monochrome.st/default";
pub const MONOCHROME_API_V2_CATALOG_BASE: &str = "https://apiv2.monochrome.st/catalog";
pub const MONOCHROME_API_V2_LISTEN_BASE: &str = "https://apiv2.monochrome.st/listen";
pub const MONOCHROME_SESSION_ENDPOINT: &str = "https://apiv2.monochrome.st/session";
pub const MONOCHROME_CHALLENGE_URL: &str = "https://monochrome.st/challenge";
pub const MONOCHROME_USER_AGENT: &str = "ObsidianMusic/3.5.4 (Android)";
pub const VALIDITY_SAFETY_MARGIN_SEC: i64 = 60;
pub const REFRESH_BEFORE_EXPIRY_SEC: i64 = 120;

pub fn normalize_session_expiry_epoch_sec(raw_expires: i64, now_epoch_sec: i64) -> i64 {
    if raw_expires <= 0 {
        return 0;
    }
    if raw_expires > 10_000_000_000 {
        return raw_expires / 1000;
    }
    if raw_expires < 100_000_000 {
        return now_epoch_sec + raw_expires;
    }
    raw_expires
}

pub fn has_valid_monochrome_session(token: &str, expires_at_sec: i64, now_epoch_sec: i64) -> bool {
    if token.trim().is_empty() {
        return false;
    }
    if expires_at_sec <= 0 {
        return true;
    }
    expires_at_sec > now_epoch_sec + VALIDITY_SAFETY_MARGIN_SEC
}

pub fn is_monochrome_session_near_expiry(expires_at_sec: i64, now_epoch_sec: i64) -> bool {
    expires_at_sec > 0 && expires_at_sec - REFRESH_BEFORE_EXPIRY_SEC <= now_epoch_sec
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonochromeFocusQuality {
    HiResLossless,
    Lossless,
    DolbyAtmos,
    High,
    Low,
}

impl MonochromeFocusQuality {
    pub const ORDER: [MonochromeFocusQuality; 5] = [
        MonochromeFocusQuality::HiResLossless,
        MonochromeFocusQuality::Lossless,
        MonochromeFocusQuality::DolbyAtmos,
        MonochromeFocusQuality::High,
        MonochromeFocusQuality::Low,
    ];

    pub fn key(&self) -> &'static str {
        match self {
            MonochromeFocusQuality::HiResLossless => "HI_RES_LOSSLESS",
            MonochromeFocusQuality::Lossless => "LOSSLESS",
            MonochromeFocusQuality::DolbyAtmos => "DOLBY_ATMOS",
            MonochromeFocusQuality::High => "HIGH",
            MonochromeFocusQuality::Low => "LOW",
        }
    }

    pub fn api_token(&self) -> &'static str {
        match self {
            MonochromeFocusQuality::HiResLossless => "HI_RES_LOSSLESS",
            MonochromeFocusQuality::Lossless => "LOSSLESS",
            MonochromeFocusQuality::DolbyAtmos => "DOLBY_ATMOS_EAC3_HIGH",
            MonochromeFocusQuality::High => "HIGH",
            MonochromeFocusQuality::Low => "LOW",
        }
    }

    pub fn listen_param(&self) -> &'static str {
        match self {
            MonochromeFocusQuality::HiResLossless
            | MonochromeFocusQuality::Lossless
            | MonochromeFocusQuality::DolbyAtmos => "lossless",
            MonochromeFocusQuality::High => "high",
            MonochromeFocusQuality::Low => "low",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            MonochromeFocusQuality::HiResLossless => "Hi-Res Lossless",
            MonochromeFocusQuality::Lossless => "Lossless (CD)",
            MonochromeFocusQuality::DolbyAtmos => "Dolby Atmos",
            MonochromeFocusQuality::High => "High (AAC 320)",
            MonochromeFocusQuality::Low => "Low Data (AAC 96)",
        }
    }

    pub fn detail(&self) -> &'static str {
        match self {
            MonochromeFocusQuality::HiResLossless => {
                "Up to 24-bit / 192 kHz FLAC (FLAC_HIRES) · studio master when available"
            }
            MonochromeFocusQuality::Lossless => {
                "16-bit / 44.1 kHz FLAC (FLAC) · bit-exact CD quality"
            }
            MonochromeFocusQuality::DolbyAtmos => {
                "E-AC-3 JOC spatial mix (EAC3_JOC) · falls back to Lossless if stereo-only"
            }
            MonochromeFocusQuality::High => "Up to 320 kbps AAC-LC · balanced clarity & bandwidth",
            MonochromeFocusQuality::Low => "96 kbps HE-AAC · minimal data consumption",
        }
    }

    pub fn codec_summary(&self) -> &'static str {
        match self {
            MonochromeFocusQuality::HiResLossless => "FLAC 24-bit Hi-Res",
            MonochromeFocusQuality::Lossless => "FLAC 16-bit",
            MonochromeFocusQuality::DolbyAtmos => "Dolby Atmos E-AC-3",
            MonochromeFocusQuality::High => "AAC 320kbps",
            MonochromeFocusQuality::Low => "AAC 96kbps",
        }
    }

    pub fn is_lossless_tier(&self) -> bool {
        matches!(
            self,
            MonochromeFocusQuality::HiResLossless | MonochromeFocusQuality::Lossless
        )
    }

    pub fn is_hi_res_tier(&self) -> bool {
        matches!(self, MonochromeFocusQuality::HiResLossless)
    }

    pub fn is_dolby_atmos_tier(&self) -> bool {
        matches!(self, MonochromeFocusQuality::DolbyAtmos)
    }
}

pub fn monochrome_quality_from_name(raw: Option<&str>) -> MonochromeFocusQuality {
    use MonochromeFocusQuality::*;
    let Some(raw) = raw else {
        return HiResLossless;
    };
    if raw.trim().is_empty() {
        return HiResLossless;
    }
    let upper = raw.trim().to_uppercase();
    for q in MonochromeFocusQuality::ORDER {
        if upper == q.key() {
            return q;
        }
    }
    for q in MonochromeFocusQuality::ORDER {
        if upper == q.api_token() {
            return q;
        }
    }
    if upper.contains("HI_RES") || upper.contains("HIRES") {
        return HiResLossless;
    }
    if upper.contains("ATMOS") || upper.contains("EAC3") {
        return DolbyAtmos;
    }
    if upper.contains("LOSS") || upper.contains("FLAC") {
        return Lossless;
    }
    if upper.contains("LOW") {
        return Low;
    }
    if upper.contains("HIGH") {
        return High;
    }
    HiResLossless
}

pub fn fallback_chain(
    focus: MonochromeFocusQuality,
    allow_dolby_atmos: bool,
) -> Vec<MonochromeFocusQuality> {
    use MonochromeFocusQuality::*;
    let ranked: Vec<MonochromeFocusQuality> = if allow_dolby_atmos && focus == DolbyAtmos {
        vec![DolbyAtmos, HiResLossless, Lossless, High, Low]
    } else {
        match focus {
            HiResLossless => vec![HiResLossless, Lossless, High, Low],
            Lossless => vec![Lossless, HiResLossless, High, Low],
            DolbyAtmos => vec![HiResLossless, Lossless, High, Low],
            High => vec![High, Lossless, Low],
            Low => vec![Low, High],
        }
    };
    ranked
}

pub fn normalize_track_id(raw_id: &str) -> String {
    let trimmed = raw_id.trim();
    if let Some(rest) = trimmed.strip_prefix("tracks:") {
        rest.strip_prefix("track:").unwrap_or(rest).to_string()
    } else if let Some(rest) = trimmed.strip_prefix("mono:") {
        rest.strip_prefix("track:").unwrap_or(rest).to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn is_numeric_snowflake_id(raw_track_id: &str) -> bool {
    let re = Regex::new(r"^\d{17,20}$").expect("valid regex");
    re.is_match(&normalize_track_id(raw_track_id))
}

pub fn build_listen_url(
    raw_track_id: &str,
    tier: MonochromeFocusQuality,
    session_token: &str,
    attempt: usize,
) -> String {
    let clean = normalize_track_id(raw_track_id);
    let mut url = format!(
        "{}/{}?q={}",
        MONOCHROME_API_V2_LISTEN_BASE,
        encode_uri_component(&clean),
        tier.listen_param()
    );
    if attempt > 0 {
        url.push_str(&format!("&n={attempt}"));
    }
    if !session_token.is_empty() {
        url.push_str(&format!("&s={}", encode_uri_component(session_token)));
    }
    url
}

pub fn build_default_track_url(raw_track_id: &str, session_token: &str) -> String {
    let clean = normalize_track_id(raw_track_id);
    let mut url = format!("{MONOCHROME_API_V2_DEFAULT_BASE}/track/{clean}");
    if !session_token.is_empty() {
        url.push_str(&format!("?s={}", encode_uri_component(session_token)));
    }
    url
}

fn padded(n: u64) -> String {
    format!("{n:02}")
}

/// Port of `MonochromeSource.parseCatalogSearchResponse`.
pub fn parse_catalog_search_response(body: &str, limit: usize) -> Vec<SourceCandidate> {
    if body.trim().is_empty() {
        return Vec::new();
    }
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let arr: &[Value] = if let Some(tracks) = root.get("tracks").and_then(|v| v.as_array()) {
        tracks
    } else if let Some(items) = root
        .get("data")
        .and_then(|d| d.get("items"))
        .and_then(|v| v.as_array())
    {
        items
    } else if let Some(items) = root.get("items").and_then(|v| v.as_array()) {
        items
    } else {
        &[]
    };
    let mut out = Vec::new();
    for obj in arr {
        if out.len() >= limit {
            break;
        }
        let Some(obj) = obj.as_object() else { continue };
        let id = obj
            .get("id")
            .or_else(|| obj.get("trackId"))
            .and_then(|v| match v {
                Value::String(s) => Some(s.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        let title = obj
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        if obj.get("playable").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let artist = extract_primary_artist(obj);
        let album = obj
            .get("albumTitle")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                obj.get("album")
                    .and_then(|a| a.get("title"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });
        let raw_duration = obj.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let duration_sec = if raw_duration <= 0.0 {
            None
        } else if raw_duration > 1800.0 {
            Some((raw_duration / 1000.0).floor().max(1.0))
        } else {
            Some(raw_duration.floor())
        };
        let thumbnail_url = obj
            .get("artwork")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let is_explicit = obj.get("explicit").map(|v| match v {
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
            Value::String(s) => !s.is_empty() && s != "0" && s.to_lowercase() != "false",
            _ => false,
        });
        let source_quality = obj
            .get("audioQuality")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "LOSSLESS".to_string());
        let isrc = obj
            .get("isrc")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        out.push(SourceCandidate {
            track_id: id,
            title,
            artist,
            album,
            duration_sec,
            duration_text: duration_sec
                .map(|d| format!("{}:{}", (d / 60.0).floor() as u64, padded(d as u64 % 60))),
            thumbnail_url,
            format: Some("flac".to_string()),
            is_lossless: true,
            is_dolby_atmos: false,
            is_explicit,
            source_quality: Some(source_quality),
            isrc,
        });
    }
    out
}

fn extract_primary_artist(obj: &serde_json::Map<String, Value>) -> String {
    if let Some(arr) = obj.get("artistNames").and_then(|v| v.as_array()) {
        if let Some(first) = arr.first().and_then(|v| v.as_str()) {
            let t = first.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    if let Some(arr) = obj.get("artists").and_then(|v| v.as_array()) {
        if let Some(a0) = arr.first() {
            let n = a0.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            let n = if n.is_empty() {
                a0.get("displayName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
            } else {
                n
            };
            if !n.is_empty() {
                return n.to_string();
            }
        }
    }
    obj.get("artist")
        .and_then(|a| a.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Port of `MonochromeSource.parseStreamFormat`. Returns `None` for non-audio payloads.
pub fn parse_stream_format(
    head: &[u8],
    content_type: &str,
    tier: MonochromeFocusQuality,
    header_bitrate_kbps: Option<u32>,
) -> Option<StreamFormat> {
    let ct = content_type.to_lowercase();
    if ct.contains("text/html") || ct.contains("application/json") {
        return None;
    }
    if let Some(&first) = head.first() {
        if first == b'<' || first == b'{' {
            return None;
        }
    }
    if let Some(flac) = parse_flac_stream_info(head) {
        let est_kbps = if flac.sample_rate_hz > 0 && flac.bit_depth > 0 && flac.channels > 0 {
            let est =
                (flac.sample_rate_hz as u64 * flac.bit_depth as u64 * flac.channels as u64) / 2000;
            Some(est.max(320) as u32)
        } else {
            None
        };
        return Some(StreamFormat {
            codec: Some("flac".to_string()),
            kbps: est_kbps,
            sample_rate_hz: Some(flac.sample_rate_hz),
            bit_depth: Some(flac.bit_depth as u32),
            channels: Some(flac.channels as u32),
            is_lossless: true,
            is_dolby_atmos: false,
        });
    }
    if ct.contains("flac") {
        return Some(StreamFormat {
            codec: Some("flac".to_string()),
            kbps: None,
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            is_lossless: true,
            is_dolby_atmos: false,
        });
    }
    if ct.contains("ec-3") || ct.contains("eac3") {
        return Some(StreamFormat {
            codec: Some("eac3".to_string()),
            kbps: Some(header_bitrate_kbps.unwrap_or(448)),
            sample_rate_hz: None,
            bit_depth: None,
            channels: Some(6),
            is_lossless: false,
            is_dolby_atmos: true,
        });
    }
    let has_ftyp =
        head.len() >= 8 && head[4] == 0x66 && head[5] == 0x74 && head[6] == 0x79 && head[7] == 0x70;
    if has_ftyp || ct.contains("mp4") || ct.contains("aac") {
        return Some(StreamFormat {
            codec: Some("aac".to_string()),
            kbps: Some(
                header_bitrate_kbps.unwrap_or(if tier == MonochromeFocusQuality::Low {
                    96
                } else {
                    320
                }),
            ),
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_lossless: false,
            is_dolby_atmos: false,
        });
    }
    let has_id3 = head.len() >= 3 && head[0] == 0x49 && head[1] == 0x44 && head[2] == 0x33;
    let has_mpeg_sync = head.len() >= 2 && head[0] == 0xff && (head[1] & 0xe0) == 0xe0;
    if has_id3 || has_mpeg_sync || ct.contains("mpeg") {
        return Some(StreamFormat {
            codec: Some("mp3".to_string()),
            kbps: Some(header_bitrate_kbps.unwrap_or(320)),
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_lossless: false,
            is_dolby_atmos: false,
        });
    }
    let has_ogg =
        head.len() >= 4 && head[0] == 0x4f && head[1] == 0x67 && head[2] == 0x67 && head[3] == 0x53;
    if has_ogg || ct.contains("ogg") || ct.contains("opus") {
        return Some(StreamFormat {
            codec: Some("ogg".to_string()),
            kbps: Some(header_bitrate_kbps.unwrap_or(160)),
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_lossless: false,
            is_dolby_atmos: false,
        });
    }
    match tier.listen_param() {
        "lossless" => Some(StreamFormat {
            codec: Some("flac".to_string()),
            kbps: None,
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            is_lossless: true,
            is_dolby_atmos: false,
        }),
        "high" => Some(StreamFormat {
            codec: Some("aac".to_string()),
            kbps: Some(header_bitrate_kbps.unwrap_or(320)),
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_lossless: false,
            is_dolby_atmos: false,
        }),
        _ => Some(StreamFormat {
            codec: Some("aac".to_string()),
            kbps: Some(header_bitrate_kbps.unwrap_or(96)),
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_lossless: false,
            is_dolby_atmos: false,
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonochromeSession {
    pub session: String,
    pub expires: i64,
}

pub async fn exchange_challenge_token(
    http: &reqwest::Client,
    endpoint: &str,
    token: &str,
) -> Result<MonochromeSession, String> {
    let response = http
        .post(endpoint)
        .header("User-Agent", MONOCHROME_USER_AGENT)
        .header("Content-Type", "application/json; charset=utf-8")
        .json(&serde_json::json!({ "token": token }))
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Native Lossless session check failed: {e}"))?;
    let status = response.status();
    let raw = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Native Lossless session check failed (HTTP {})",
            status.as_u16()
        ));
    }
    let json: Value = serde_json::from_str(&raw)
        .map_err(|_| "Native Lossless returned an invalid response".to_string())?;
    let session = json
        .get("session")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if session.is_empty() {
        return Err("Native Lossless returned an empty session".to_string());
    }
    let raw_expires = json.get("expires").and_then(|v| v.as_i64()).unwrap_or(0);
    Ok(MonochromeSession {
        session,
        expires: normalize_session_expiry_epoch_sec(raw_expires, now_secs()),
    })
}

enum ProbeOutcome {
    Found {
        format: StreamFormat,
        below_request: bool,
    },
    SessionRequired,
    NotFoundOnListen,
    Retry,
}

pub struct MonochromeSource {
    pub settings: Settings,
    pub http: reqwest::Client,
    pub catalog_base: String,
    pub listen_base: String,
    pub default_base: String,
    pub session_endpoint: String,
}

impl MonochromeSource {
    pub fn new(settings: Settings) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            settings,
            http,
            catalog_base: MONOCHROME_API_V2_CATALOG_BASE.to_string(),
            listen_base: MONOCHROME_API_V2_LISTEN_BASE.to_string(),
            default_base: MONOCHROME_API_V2_DEFAULT_BASE.to_string(),
            session_endpoint: MONOCHROME_SESSION_ENDPOINT.to_string(),
        }
    }

    pub fn with_bases(
        settings: Settings,
        catalog_base: &str,
        listen_base: &str,
        default_base: &str,
    ) -> Self {
        let mut s = Self::new(settings);
        s.catalog_base = catalog_base.to_string();
        s.listen_base = listen_base.to_string();
        s.default_base = default_base.to_string();
        s
    }

    fn session_token(&self) -> String {
        self.settings.str("monochrome_session_token").to_string()
    }

    fn session_expires(&self) -> i64 {
        self.settings.i64("monochrome_session_expires_sec")
    }

    fn build_listen_url(
        &self,
        raw_track_id: &str,
        tier: MonochromeFocusQuality,
        token: &str,
        attempt: usize,
    ) -> String {
        let clean = normalize_track_id(raw_track_id);
        let mut url = format!(
            "{}/{}?q={}",
            self.listen_base,
            encode_uri_component(&clean),
            tier.listen_param()
        );
        if attempt > 0 {
            url.push_str(&format!("&n={attempt}"));
        }
        if !token.is_empty() {
            url.push_str(&format!("&s={}", encode_uri_component(token)));
        }
        url
    }

    fn build_default_url(&self, raw_track_id: &str, token: &str) -> String {
        let clean = normalize_track_id(raw_track_id);
        let mut url = format!("{}/track/{clean}", self.default_base);
        if !token.is_empty() {
            url.push_str(&format!("?s={}", encode_uri_component(token)));
        }
        url
    }

    async fn probe_candidate_url(
        &self,
        probe_url: &str,
        tier: MonochromeFocusQuality,
        focus: MonochromeFocusQuality,
        _session_token: &str,
    ) -> ProbeOutcome {
        let response = self
            .http
            .get(probe_url)
            .header("User-Agent", MONOCHROME_USER_AGENT)
            .header("Accept", "audio/*, */*")
            .header("Range", "bytes=0-63")
            .timeout(Duration::from_millis(2500))
            .send()
            .await;
        let Ok(response) = response else {
            return ProbeOutcome::Retry;
        };
        let status = response.status().as_u16();
        if status == 401 || status == 403 {
            let body = response.text().await.unwrap_or_default();
            if status == 401 || body.to_lowercase().contains("session_required") {
                return ProbeOutcome::SessionRequired;
            }
            return ProbeOutcome::Retry;
        }
        if status == 404 {
            return if probe_url.starts_with(&self.listen_base) {
                ProbeOutcome::NotFoundOnListen
            } else {
                ProbeOutcome::Retry
            };
        }
        if status == 204 || !(response.status().is_success() || status == 206) {
            return ProbeOutcome::Retry;
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let header_bitrate = response
            .headers()
            .get("x-bitrate")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u32>().ok());
        let head = response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .unwrap_or_default();
        let Some(format) = parse_stream_format(&head, &content_type, tier, header_bitrate) else {
            return ProbeOutcome::Retry;
        };
        let below_request = if focus.is_dolby_atmos_tier() {
            !format.is_dolby_atmos
        } else if focus.is_hi_res_tier() {
            !format.is_lossless
                || (format.bit_depth.unwrap_or(16) <= 16
                    && format.sample_rate_hz.unwrap_or(44_100) <= 48_000)
        } else if focus.is_lossless_tier() {
            !format.is_lossless
        } else {
            tier != focus
        };
        ProbeOutcome::Found {
            format,
            below_request,
        }
    }
}

#[async_trait]
impl MusicSource for MonochromeSource {
    fn config_id(&self) -> &str {
        "monochrome"
    }

    fn kind(&self) -> SourceKind {
        SourceKind::Monochrome
    }

    fn display_name(&self) -> &str {
        "Native Lossless"
    }

    async fn health(&self) -> SourceHealthResult {
        let token = self.session_token();
        let expires = self.session_expires();
        if !has_valid_monochrome_session(&token, expires, now_secs()) {
            return SourceHealthResult::fail("Session verification required");
        }
        let url = format!("{}/search/tracks?q=test&limit=1", self.catalog_base);
        match self
            .http
            .get(url)
            .header("User-Agent", MONOCHROME_USER_AGENT)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        {
            Ok(res) if res.status().is_success() => {
                SourceHealthResult::ok("Native Lossless Online")
            }
            Ok(res) => SourceHealthResult::fail(format!("HTTP {}", res.status().as_u16())),
            Err(err) => SourceHealthResult::fail(err.to_string()),
        }
    }

    async fn search(
        &self,
        query: &str,
        limit: usize,
        _request: &StreamRequest,
    ) -> anyhow::Result<Vec<SourceCandidate>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let clamped = limit.clamp(1, 25);
        let url = format!(
            "{}/search/tracks?q={}&limit={}",
            self.catalog_base,
            encode_uri_component(q),
            clamped
        );
        let res = self
            .http
            .get(url)
            .header("User-Agent", MONOCHROME_USER_AGENT)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;
        if !res.status().is_success() {
            return Ok(Vec::new());
        }
        let body = res.text().await?;
        Ok(parse_catalog_search_response(&body, limit))
    }

    async fn stream(
        &self,
        track_id: &str,
        request: &StreamRequest,
    ) -> anyhow::Result<Option<SourceStream>> {
        if track_id.trim().is_empty() {
            return Ok(None);
        }
        let token = self.session_token();
        let expires = self.session_expires();
        if !has_valid_monochrome_session(&token, expires, now_secs()) {
            return Ok(None);
        }
        let focus =
            monochrome_quality_from_name(Some(self.settings.str("monochrome_focus_quality")));
        let chain = fallback_chain(focus, request.wants_dolby_atmos());
        let is_snowflake = is_numeric_snowflake_id(track_id);
        for tier in chain {
            let mut candidates: Vec<String> = Vec::new();
            candidates.push(self.build_listen_url(track_id, tier, &token, 0));
            if tier.listen_param() == "lossless" && is_snowflake {
                candidates.push(self.build_default_url(track_id, &token));
            }
            candidates.push(self.build_listen_url(track_id, tier, &token, 1));
            let mut skip_listen_retries = false;
            for probe_url in candidates {
                if skip_listen_retries && probe_url.starts_with(&self.listen_base) {
                    continue;
                }
                match self
                    .probe_candidate_url(&probe_url, tier, focus, &token)
                    .await
                {
                    ProbeOutcome::Found {
                        format,
                        below_request,
                    } => {
                        let mut headers = std::collections::HashMap::new();
                        headers.insert("User-Agent".to_string(), MONOCHROME_USER_AGENT.to_string());
                        return Ok(Some(SourceStream {
                            url: probe_url,
                            format,
                            headers,
                            below_request,
                            duration_sec: None,
                            source_config_id: Some(self.config_id().to_string()),
                        }));
                    }
                    ProbeOutcome::SessionRequired => return Ok(None),
                    ProbeOutcome::NotFoundOnListen => {
                        skip_listen_retries = true;
                    }
                    ProbeOutcome::Retry => {}
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flac::{build_flac_head, parse_flac_stream_info};

    #[test]
    fn flac_streaminfo_parser_works() {
        let head = build_flac_head(44100, 2, 16, 123456);
        let info = parse_flac_stream_info(&head).unwrap();
        assert_eq!(info.sample_rate_hz, 44100);
        assert_eq!(info.bit_depth, 16);
    }

    #[test]
    fn quality_names_and_tokens_map() {
        assert_eq!(
            monochrome_quality_from_name(Some("HI_RES_LOSSLESS")),
            MonochromeFocusQuality::HiResLossless
        );
        assert_eq!(
            monochrome_quality_from_name(Some("DOLBY_ATMOS_EAC3_HIGH")),
            MonochromeFocusQuality::DolbyAtmos
        );
        assert_eq!(
            monochrome_quality_from_name(Some("lossless")),
            MonochromeFocusQuality::Lossless
        );
        assert_eq!(
            monochrome_quality_from_name(Some("high")),
            MonochromeFocusQuality::High
        );
        assert_eq!(
            monochrome_quality_from_name(Some("low")),
            MonochromeFocusQuality::Low
        );
        assert_eq!(
            monochrome_quality_from_name(None),
            MonochromeFocusQuality::HiResLossless
        );
        assert_eq!(
            monochrome_quality_from_name(Some("something atmos")),
            MonochromeFocusQuality::DolbyAtmos
        );
    }

    #[test]
    fn fallback_chains_match_windows() {
        use MonochromeFocusQuality::*;
        assert_eq!(
            fallback_chain(HiResLossless, true),
            vec![HiResLossless, Lossless, High, Low]
        );
        assert_eq!(
            fallback_chain(Lossless, true),
            vec![Lossless, HiResLossless, High, Low]
        );
        assert_eq!(
            fallback_chain(DolbyAtmos, true),
            vec![DolbyAtmos, HiResLossless, Lossless, High, Low]
        );
        assert_eq!(
            fallback_chain(DolbyAtmos, false),
            vec![HiResLossless, Lossless, High, Low]
        );
        assert_eq!(fallback_chain(High, true), vec![High, Lossless, Low]);
        assert_eq!(fallback_chain(Low, true), vec![Low, High]);
        assert_eq!(
            MonochromeFocusQuality::ORDER,
            [HiResLossless, Lossless, DolbyAtmos, High, Low]
        );
    }

    #[test]
    fn track_ids_and_urls() {
        assert_eq!(normalize_track_id("tracks:123"), "123");
        assert_eq!(normalize_track_id("mono:track:abc"), "abc");
        assert_eq!(normalize_track_id("  abc  "), "abc");
        assert!(is_numeric_snowflake_id("1234567890123456789"));
        assert!(!is_numeric_snowflake_id("abc"));
        use MonochromeFocusQuality::*;
        assert_eq!(
            build_listen_url("abc", HiResLossless, "sess-1", 0),
            "https://apiv2.monochrome.st/listen/abc?q=lossless&s=sess-1"
        );
        assert_eq!(
            build_listen_url("abc", Lossless, "sess-1", 1),
            "https://apiv2.monochrome.st/listen/abc?q=lossless&n=1&s=sess-1"
        );
        assert_eq!(
            build_listen_url("abc", High, "", 0),
            "https://apiv2.monochrome.st/listen/abc?q=high"
        );
        assert_eq!(
            build_listen_url("abc", Low, "s", 0),
            "https://apiv2.monochrome.st/listen/abc?q=low&s=s"
        );
        assert_eq!(
            build_default_track_url("abc", "sess"),
            "https://apiv2.monochrome.st/default/track/abc?s=sess"
        );
        assert_eq!(
            build_default_track_url("abc", ""),
            "https://apiv2.monochrome.st/default/track/abc"
        );
    }

    #[test]
    fn catalog_search_parsing() {
        let body = r#"{
          "tracks": [
            { "id": "t1", "title": "First", "artistNames": ["A"], "albumTitle": "Alb", "duration": 200, "artwork": "https://img/1.jpg", "audioQuality": "FLAC_HIRES", "isrc": "ISRC1", "explicit": true },
            { "trackId": "t2", "title": "Second", "artists": [{ "name": "B", "displayName": "Bee" }], "duration": 185000, "album": { "title": "Alb2" } },
            { "id": "t3", "title": "Third", "artist": { "name": "C" }, "duration": 0, "playable": false },
            { "id": "t4", "title": "Fourth", "artist": { "name": "D" }, "duration": 245 }
          ]
        }"#;
        let res = parse_catalog_search_response(body, 25);
        assert_eq!(res.len(), 3);
        assert_eq!(res[0].track_id, "t1");
        assert_eq!(res[0].artist, "A");
        assert_eq!(res[0].album.as_deref(), Some("Alb"));
        assert_eq!(res[0].duration_sec, Some(200.0));
        assert_eq!(res[0].thumbnail_url.as_deref(), Some("https://img/1.jpg"));
        assert_eq!(res[0].source_quality.as_deref(), Some("FLAC_HIRES"));
        assert_eq!(res[0].isrc.as_deref(), Some("ISRC1"));
        assert_eq!(res[0].is_explicit, Some(true));
        assert!(res[0].is_lossless);
        assert_eq!(res[0].format.as_deref(), Some("flac"));
        assert_eq!(res[1].duration_sec, Some(185.0));
        assert_eq!(res[1].duration_text.as_deref(), Some("3:05"));
        assert_eq!(res[2].track_id, "t4");
        assert_eq!(res[2].duration_sec, Some(245.0));

        let nested = r#"{"data":{"items":[{"id":"x","title":"X"}]}}"#;
        assert_eq!(parse_catalog_search_response(nested, 10).len(), 1);
        let items = r#"{"items":[{"id":"y","title":"Y"}]}"#;
        assert_eq!(parse_catalog_search_response(items, 10).len(), 1);
        assert!(parse_catalog_search_response("not json", 10).is_empty());
        assert!(parse_catalog_search_response("", 10).is_empty());
        let many = serde_json::json!({"tracks": (0..30).map(|i| serde_json::json!({"id": format!("t{i}"), "title": format!("T{i}")})).collect::<Vec<_>>()}).to_string();
        assert_eq!(parse_catalog_search_response(&many, 5).len(), 5);
    }

    #[test]
    fn stream_format_inference() {
        use MonochromeFocusQuality::*;
        let head = build_flac_head(96000, 2, 24, 0);
        let fmt = parse_stream_format(&head, "audio/flac", HiResLossless, None).unwrap();
        assert_eq!(fmt.codec.as_deref(), Some("flac"));
        assert_eq!(fmt.sample_rate_hz, Some(96000));
        assert_eq!(fmt.bit_depth, Some(24));
        assert_eq!(fmt.channels, Some(2));
        assert!(fmt.is_lossless);
        assert_eq!(fmt.kbps, Some(((96000 * 24 * 2) / 2000) as u32));

        let ftyp = [
            0x00u8, 0x00, 0x00, 0x18, 0x66, 0x74, 0x79, 0x70, 0x4d, 0x34, 0x41,
        ];
        let fmt = parse_stream_format(&ftyp, "audio/mp4", High, Some(320)).unwrap();
        assert_eq!(fmt.codec.as_deref(), Some("aac"));
        assert_eq!(fmt.kbps, Some(320));
        assert!(!fmt.is_lossless);
        let fmt = parse_stream_format(&[], "audio/mp4", Low, None).unwrap();
        assert_eq!(fmt.codec.as_deref(), Some("aac"));
        assert_eq!(fmt.kbps, Some(96));

        let ogg = [0x4fu8, 0x67, 0x67, 0x53, 0, 0, 0, 0];
        let fmt = parse_stream_format(&ogg, "audio/ogg", High, Some(160)).unwrap();
        assert_eq!(fmt.codec.as_deref(), Some("ogg"));
        assert_eq!(fmt.kbps, Some(160));
        let id3 = [0x49u8, 0x44, 0x33, 0x04];
        let fmt = parse_stream_format(&id3, "audio/mpeg", High, Some(320)).unwrap();
        assert_eq!(fmt.codec.as_deref(), Some("mp3"));
        assert_eq!(fmt.kbps, Some(320));
        let fmt = parse_stream_format(&[], "audio/eac3", Lossless, Some(448)).unwrap();
        assert_eq!(fmt.codec.as_deref(), Some("eac3"));
        assert_eq!(fmt.kbps, Some(448));
        assert!(fmt.is_dolby_atmos);
        assert_eq!(fmt.channels, Some(6));

        assert!(parse_stream_format(&[], "text/html", Lossless, None).is_none());
        assert!(parse_stream_format(&[], "application/json", Lossless, None).is_none());
        assert!(parse_stream_format(b"<html>", "audio/flac", Lossless, None).is_none());
        assert!(parse_stream_format(b"{\"error\":\"x\"}", "audio/aac", Lossless, None).is_none());
    }

    #[test]
    fn session_helpers() {
        let now = 1_800_000_000i64;
        assert_eq!(normalize_session_expiry_epoch_sec(0, now), 0);
        assert_eq!(
            normalize_session_expiry_epoch_sec(now + 3600, now),
            now + 3600
        );
        assert_eq!(
            normalize_session_expiry_epoch_sec((now + 3600) * 1000, now),
            now + 3600
        );
        assert_eq!(normalize_session_expiry_epoch_sec(3600, now), now + 3600);
        assert!(!has_valid_monochrome_session("", 0, now));
        assert!(has_valid_monochrome_session("tok", 0, now));
        assert!(!has_valid_monochrome_session("tok", now + 30, now));
        assert!(has_valid_monochrome_session("tok", now + 61, now));
        assert!(is_monochrome_session_near_expiry(now + 100, now));
        assert!(!is_monochrome_session_near_expiry(0, now));
    }

    #[tokio::test]
    async fn source_search_and_stream_against_mock_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, content_type, body): (&str, &str, Vec<u8>) = if req
                    .contains("/catalog/search/tracks")
                {
                    ("200 OK", "application/json", br#"{"tracks":[{"id":"t1","title":"Mock","artistNames":["A"],"duration":200}]}"#.to_vec())
                } else {
                    let flac_head = build_flac_head(96000, 2, 24, 1000);
                    ("206 Partial Content", "audio/flac", flac_head)
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        let mut settings = Settings::default();
        settings.set_str("monochrome_session_token", "tok").unwrap();
        settings
            .set_i64("monochrome_session_expires_sec", 9999999999)
            .unwrap();
        settings
            .set_str("audio_quality_wifi", "MONOCHROME_LOSSLESS")
            .unwrap();
        let base = format!("http://{addr}");
        let source = MonochromeSource::with_bases(
            settings,
            &format!("{base}/catalog"),
            &format!("{base}/listen"),
            &format!("{base}/default"),
        );
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: true,
        };
        let candidates = source.search("mock", 10, &request).await.unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].title, "Mock");
        let stream = source.stream("track123", &request).await.unwrap().unwrap();
        assert_eq!(stream.format.codec.as_deref(), Some("flac"));
        assert_eq!(stream.format.bit_depth, Some(24));
        assert!(stream
            .url
            .starts_with(&format!("{base}/listen/track123?q=lossless")));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn stream_requires_valid_session() {
        let settings = Settings::default();
        let source = MonochromeSource::new(settings);
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: true,
        };
        assert!(source.stream("t1", &request).await.unwrap().is_none());
    }
}
