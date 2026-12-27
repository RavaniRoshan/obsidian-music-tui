use async_trait::async_trait;
use obsidian_core::{Quality, Settings, SourceKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StreamFormat {
    pub codec: Option<String>,
    pub kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u32>,
    pub channels: Option<u32>,
    pub is_lossless: bool,
    pub is_dolby_atmos: bool,
}

impl StreamFormat {
    pub fn lossless(codec: &str, sample_rate_hz: u32, bit_depth: u32, channels: u32) -> Self {
        let kbps =
            (((sample_rate_hz as u64 * bit_depth as u64 * channels as u64) / 2000) as u32).max(320);
        Self {
            codec: Some(codec.to_string()),
            kbps: Some(kbps),
            sample_rate_hz: Some(sample_rate_hz),
            bit_depth: Some(bit_depth),
            channels: Some(channels),
            is_lossless: true,
            is_dolby_atmos: false,
        }
    }

    pub fn lossy(codec: &str, kbps: u32) -> Self {
        Self {
            codec: Some(codec.to_string()),
            kbps: Some(kbps),
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_lossless: false,
            is_dolby_atmos: false,
        }
    }
}

/// Audio quality request (mirrors the Android `StreamRequest` sealed interface).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamRequest {
    Lossless {
        wants_dolby_atmos: bool,
    },
    Capped {
        max_kbps: u32,
        wants_dolby_atmos: bool,
    },
    Best {
        wants_dolby_atmos: bool,
    },
}

impl StreamRequest {
    pub fn wants_dolby_atmos(&self) -> bool {
        match self {
            StreamRequest::Lossless { wants_dolby_atmos }
            | StreamRequest::Capped {
                wants_dolby_atmos, ..
            }
            | StreamRequest::Best { wants_dolby_atmos } => *wants_dolby_atmos,
        }
    }

    pub fn is_lossless(&self) -> bool {
        matches!(self, StreamRequest::Lossless { .. })
    }

    pub fn tier_str(&self) -> &'static str {
        match self {
            StreamRequest::Lossless { .. } => "lossless",
            StreamRequest::Best { .. } => "high",
            StreamRequest::Capped { max_kbps, .. } => {
                if *max_kbps <= 128 {
                    "low"
                } else {
                    "medium"
                }
            }
        }
    }

    pub fn for_settings(settings: &Settings) -> Self {
        let wants_dolby_atmos = settings.bool("dolby_atmos");
        match Quality::parse(settings.str("audio_quality_wifi")) {
            Some(Quality::Low) => StreamRequest::Capped {
                max_kbps: 96,
                wants_dolby_atmos,
            },
            Some(Quality::Medium) => StreamRequest::Capped {
                max_kbps: 192,
                wants_dolby_atmos,
            },
            Some(Quality::High) => StreamRequest::Best { wants_dolby_atmos },
            _ => StreamRequest::Lossless { wants_dolby_atmos },
        }
    }

    pub fn for_download_settings(settings: &Settings) -> Self {
        let wants_dolby_atmos = settings.bool("dolby_atmos");
        match settings.str("download_quality") {
            "STANDARD" => StreamRequest::Capped {
                max_kbps: 128,
                wants_dolby_atmos,
            },
            "HIGH" => StreamRequest::Best { wants_dolby_atmos },
            _ => StreamRequest::Lossless { wants_dolby_atmos },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceCandidate {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    #[serde(default)]
    pub duration_text: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub is_lossless: bool,
    #[serde(default)]
    pub is_dolby_atmos: bool,
    #[serde(default)]
    pub is_explicit: Option<bool>,
    #[serde(default)]
    pub source_quality: Option<String>,
    #[serde(default)]
    pub isrc: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceStream {
    pub url: String,
    pub format: StreamFormat,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub below_request: bool,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    #[serde(default)]
    pub source_config_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceHealthResult {
    pub ok: bool,
    pub detail: String,
}

impl SourceHealthResult {
    pub fn ok(detail: impl Into<String>) -> Self {
        Self {
            ok: true,
            detail: detail.into(),
        }
    }

    pub fn fail(detail: impl Into<String>) -> Self {
        Self {
            ok: false,
            detail: detail.into(),
        }
    }
}

#[async_trait]
pub trait MusicSource: Send + Sync {
    fn config_id(&self) -> &str;
    fn kind(&self) -> SourceKind;
    fn display_name(&self) -> &str;

    async fn health(&self) -> SourceHealthResult;

    async fn search(
        &self,
        query: &str,
        limit: usize,
        request: &StreamRequest,
    ) -> anyhow::Result<Vec<SourceCandidate>>;

    async fn stream(
        &self,
        track_id: &str,
        request: &StreamRequest,
    ) -> anyhow::Result<Option<SourceStream>>;
}

/// Same ranking as Android `SourceKind.rank`: Addon(0) > Monochrome(1) > JioSaavn(2) > YouTube(3).
pub fn source_rank(kind: SourceKind) -> u8 {
    match kind {
        SourceKind::Addon => 0,
        SourceKind::Monochrome => 1,
        SourceKind::JioSaavn => 2,
        SourceKind::YouTube => 3,
        SourceKind::Local | SourceKind::Downloaded => 0,
    }
}
