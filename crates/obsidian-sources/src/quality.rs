use crate::types::{StreamFormat, StreamRequest};
use obsidian_core::Settings;

/// Port of `SourceResolver.AudioQualityTier`. Higher rank = better quality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum AudioQualityTier {
    Standard = 1,
    High = 2,
    Lossless = 3,
    HiResLossless = 4,
}

pub fn is_lossless_codec(codec: Option<&str>) -> bool {
    let Some(codec) = codec else { return false };
    let c = codec.to_lowercase();
    c.contains("flac")
        || c.contains("alac")
        || c.contains("wav")
        || c.contains("pcm")
        || c.contains("aiff")
        || c.contains("lpcm")
        || matches!(c.as_str(), "ape" | "wv" | "dsf" | "dff" | "dsd" | "mqa")
}

pub fn quality_tier_of(format: Option<&StreamFormat>) -> AudioQualityTier {
    let Some(format) = format else {
        return AudioQualityTier::Standard;
    };
    let lossless = format.is_lossless || is_lossless_codec(format.codec.as_deref());
    if lossless {
        let depth = format.bit_depth.unwrap_or(16);
        let rate = format.sample_rate_hz.unwrap_or(44_100);
        if depth > 16 || rate > 48_000 {
            AudioQualityTier::HiResLossless
        } else {
            AudioQualityTier::Lossless
        }
    } else {
        let kbps = format.kbps.unwrap_or(160);
        if kbps >= 256 {
            AudioQualityTier::High
        } else {
            AudioQualityTier::Standard
        }
    }
}

/// Port of `SourceResolver.isBetterQuality`.
pub fn is_better_quality(
    candidate: &StreamFormat,
    current: Option<&StreamFormat>,
    wants_dolby: bool,
    wants_lossless: bool,
) -> bool {
    let Some(current) = current else {
        return wants_lossless || (wants_dolby && candidate.is_dolby_atmos);
    };
    if !wants_dolby && candidate.is_dolby_atmos && !current.is_dolby_atmos {
        return false;
    }
    if wants_dolby {
        if candidate.is_dolby_atmos && !current.is_dolby_atmos {
            return true;
        }
        if current.is_dolby_atmos && !candidate.is_dolby_atmos {
            return false;
        }
        if candidate.is_dolby_atmos && current.is_dolby_atmos {
            let cand_kbps = candidate.kbps.unwrap_or(448);
            let curr_kbps = current.kbps.unwrap_or(448);
            return cand_kbps > curr_kbps;
        }
    }
    if !wants_lossless {
        return false;
    }
    let cand_tier = quality_tier_of(Some(candidate));
    let curr_tier = quality_tier_of(Some(current));
    if cand_tier < curr_tier {
        return false;
    }
    if cand_tier > curr_tier {
        return true;
    }
    match curr_tier {
        AudioQualityTier::HiResLossless => {
            let cand_bits = candidate.bit_depth.unwrap_or(24);
            let curr_bits = current.bit_depth.unwrap_or(24);
            let cand_rate = candidate.sample_rate_hz.unwrap_or(48_000);
            let curr_rate = current.sample_rate_hz.unwrap_or(48_000);
            (cand_bits > curr_bits && cand_rate >= curr_rate)
                || (cand_rate > curr_rate && cand_bits >= curr_bits)
        }
        AudioQualityTier::Lossless => false,
        AudioQualityTier::High => {
            let cand_kbps = candidate.kbps.unwrap_or(256);
            let curr_kbps = current.kbps.unwrap_or(256);
            cand_kbps >= curr_kbps + 64
        }
        AudioQualityTier::Standard => false,
    }
}

pub fn format_summary(format: Option<&StreamFormat>) -> String {
    let Some(format) = format else {
        return "Audio Stream".to_string();
    };
    let mut parts: Vec<String> = Vec::new();
    if format.is_dolby_atmos {
        parts.push("Dolby Atmos".to_string());
    } else if format.is_lossless {
        parts.push("Lossless".to_string());
    }
    if let Some(codec) = &format.codec {
        parts.push(codec.to_uppercase());
    }
    if let Some(depth) = format.bit_depth {
        parts.push(format!("{depth}-bit"));
    }
    if let Some(rate) = format.sample_rate_hz {
        parts.push(format!("{}kHz", (rate as f64 / 1000.0).round() as u32));
    }
    if let Some(kbps) = format.kbps {
        parts.push(format!("{kbps}kbps"));
    }
    if parts.is_empty() {
        "Audio Stream".to_string()
    } else {
        parts.join(" ")
    }
}

pub fn format_quality_label(format: Option<&StreamFormat>) -> String {
    let Some(format) = format else {
        return String::new();
    };
    if format.is_lossless {
        if format.bit_depth.unwrap_or(16) > 16 || format.sample_rate_hz.unwrap_or(44_100) > 48_000 {
            return "Hi-Res Lossless".to_string();
        }
        return "Lossless".to_string();
    }
    if format.is_dolby_atmos {
        return "Dolby Atmos".to_string();
    }
    if let Some(codec) = &format.codec {
        return match format.kbps {
            Some(kbps) => format!("{} {kbps} kbps", codec.to_uppercase()),
            None => codec.to_uppercase(),
        };
    }
    "Audio".to_string()
}

pub fn parse_stream_format_from_mime(
    mime: &str,
    bitrate: Option<f64>,
    sample_rate: Option<f64>,
) -> StreamFormat {
    let m = mime.to_lowercase();
    let mut codec: Option<&str> = None;
    let mut is_lossless = false;
    if m.contains("opus") {
        codec = Some("opus");
    } else if m.contains("mp4a") || m.contains("audio/mp4") || m.contains("aac") {
        codec = Some("aac");
    } else if m.contains("mpeg") || m.contains("mp3") {
        codec = Some("mp3");
    } else if m.contains("flac") {
        codec = Some("flac");
        is_lossless = true;
    } else if m.contains("vorbis") {
        codec = Some("vorbis");
    } else if m.contains("webm") {
        codec = Some("webm");
    } else if m.contains("eac3") || m.contains("ec-3") {
        codec = Some("eac3");
    } else if m.contains("wav") {
        codec = Some("wav");
        is_lossless = true;
    }
    StreamFormat {
        codec: codec.map(|c| c.to_string()),
        kbps: bitrate
            .filter(|b| *b > 0.0)
            .map(|b| (b / 1000.0).round() as u32),
        sample_rate_hz: sample_rate.filter(|s| *s > 0.0).map(|s| s as u32),
        bit_depth: None,
        channels: None,
        is_lossless,
        is_dolby_atmos: false,
    }
}

pub fn request_for_settings(settings: &Settings) -> StreamRequest {
    StreamRequest::for_settings(settings)
}

pub fn wants_lossless(settings: &Settings) -> bool {
    matches!(
        settings.str("audio_quality_wifi"),
        "LOSSLESS" | "MONOCHROME_LOSSLESS"
    )
}

pub fn should_attempt_substitution(settings: &Settings, non_youtube_count: usize) -> bool {
    (wants_lossless(settings) || settings.bool("dolby_atmos")) && non_youtube_count > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lossless_codecs_and_tiers() {
        assert!(is_lossless_codec(Some("FLAC")));
        assert!(is_lossless_codec(Some("alac")));
        assert!(!is_lossless_codec(Some("aac")));
        let flac = StreamFormat::lossless("flac", 44_100, 16, 2);
        assert_eq!(quality_tier_of(Some(&flac)), AudioQualityTier::Lossless);
        let hires = StreamFormat::lossless("flac", 96_000, 24, 2);
        assert_eq!(
            quality_tier_of(Some(&hires)),
            AudioQualityTier::HiResLossless
        );
        let aac320 = StreamFormat::lossy("aac", 320);
        assert_eq!(quality_tier_of(Some(&aac320)), AudioQualityTier::High);
        let aac128 = StreamFormat::lossy("aac", 128);
        assert_eq!(quality_tier_of(Some(&aac128)), AudioQualityTier::Standard);
        assert_eq!(quality_tier_of(None), AudioQualityTier::Standard);
    }

    #[test]
    fn better_quality_prefers_hires_then_lossless() {
        let lossless = StreamFormat::lossless("flac", 44_100, 16, 2);
        let hires = StreamFormat::lossless("flac", 96_000, 24, 2);
        let aac = StreamFormat::lossy("aac", 320);
        assert!(is_better_quality(&hires, Some(&lossless), false, true));
        assert!(!is_better_quality(&lossless, Some(&hires), false, true));
        assert!(is_better_quality(&lossless, Some(&aac), false, true));
        assert!(!is_better_quality(&aac, Some(&lossless), false, true));
        // first candidate accepted only for lossless or atmos when wanted
        assert!(!is_better_quality(&aac, None, false, false));
        assert!(is_better_quality(&lossless, None, false, true));
        let mut atmos = aac.clone();
        atmos.is_dolby_atmos = true;
        assert!(is_better_quality(&atmos, None, true, false));
    }

    #[test]
    fn summary_and_label() {
        let hires = StreamFormat::lossless("flac", 96_000, 24, 2);
        assert_eq!(
            format_summary(Some(&hires)),
            "Lossless FLAC 24-bit 96kHz 2304kbps"
        );
        assert_eq!(format_quality_label(Some(&hires)), "Hi-Res Lossless");
        let lossless = StreamFormat::lossless("flac", 44_100, 16, 2);
        assert_eq!(format_quality_label(Some(&lossless)), "Lossless");
        let aac = StreamFormat::lossy("aac", 320);
        assert_eq!(format_quality_label(Some(&aac)), "AAC 320 kbps");
        assert_eq!(format_quality_label(None), "");
    }

    #[test]
    fn mime_parsing() {
        let f = parse_stream_format_from_mime(
            "audio/mp4; codecs=mp4a.40.2",
            Some(128_000.0),
            Some(44_100.0),
        );
        assert_eq!(f.codec.as_deref(), Some("aac"));
        assert_eq!(f.kbps, Some(128));
        assert_eq!(f.sample_rate_hz, Some(44_100));
        let flac = parse_stream_format_from_mime("audio/flac", Some(900_000.0), None);
        assert!(flac.is_lossless);
        assert_eq!(flac.codec.as_deref(), Some("flac"));
    }

    #[test]
    fn settings_map_to_stream_requests() {
        let mut s = Settings::default();
        s.set_str("audio_quality_wifi", "HIGH").unwrap();
        assert_eq!(
            request_for_settings(&s),
            StreamRequest::Best {
                wants_dolby_atmos: true
            }
        );
        s.set_str("audio_quality_wifi", "LOW").unwrap();
        assert_eq!(
            request_for_settings(&s),
            StreamRequest::Capped {
                max_kbps: 96,
                wants_dolby_atmos: true
            }
        );
        s.set_str("audio_quality_wifi", "LOSSLESS").unwrap();
        assert!(wants_lossless(&s));
        assert!(should_attempt_substitution(&s, 1));
        assert!(!should_attempt_substitution(&s, 0));
    }
}
