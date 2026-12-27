use regex::Regex;
use std::sync::OnceLock;

/// Port of Android `core/utils/TrackNormalizer.kt`.
pub fn normalize_title(title: &str) -> String {
    if title.trim().is_empty() {
        return String::new();
    }
    static VIDEO_TAG: OnceLock<Regex> = OnceLock::new();
    static FEAT_BRACKET: OnceLock<Regex> = OnceLock::new();
    static FEAT_INLINE: OnceLock<Regex> = OnceLock::new();
    static CLEAN_PUNCT: OnceLock<Regex> = OnceLock::new();
    static WHITESPACE: OnceLock<Regex> = OnceLock::new();
    let video_tag = VIDEO_TAG.get_or_init(|| {
        Regex::new(r"(?i)\s*[\(\[\{]\s*(?:official\s+(?:music\s+)?video|official\s+audio|audio|visualizer|lyric\s+video|lyrics|4k|hd|remastered|video\s+clip)\s*[\)\]\}]").unwrap()
    });
    let feat_bracket = FEAT_BRACKET.get_or_init(|| {
        Regex::new(r"(?i)\s*[\(\[\{]\s*(?:feat|ft|featuring)\.?\s+[^\)\]\}]+[\)\]\}]").unwrap()
    });
    let feat_inline =
        FEAT_INLINE.get_or_init(|| Regex::new(r"(?i)\s+(?:feat|ft|featuring)\.?\s+.*$").unwrap());
    let clean_punct = CLEAN_PUNCT.get_or_init(|| Regex::new(r"[^\p{L}\p{N}\s]").unwrap());
    let whitespace = WHITESPACE.get_or_init(|| Regex::new(r"\s+").unwrap());

    let mut cleaned = title.to_string();
    cleaned = video_tag.replace_all(&cleaned, "").to_string();
    cleaned = feat_bracket.replace_all(&cleaned, "").to_string();
    cleaned = feat_inline.replace_all(&cleaned, "").to_string();
    cleaned = clean_punct.replace_all(&cleaned, " ").to_string();
    cleaned = whitespace.replace_all(&cleaned, " ").trim().to_string();
    cleaned.to_lowercase()
}

pub fn normalize_artist(artist: &str) -> String {
    if artist.trim().is_empty() {
        return String::new();
    }
    static TOPIC_SUFFIX: OnceLock<Regex> = OnceLock::new();
    static VEVO_SUFFIX: OnceLock<Regex> = OnceLock::new();
    static FEAT_BRACKET: OnceLock<Regex> = OnceLock::new();
    static FEAT_INLINE: OnceLock<Regex> = OnceLock::new();
    static CLEAN_PUNCT: OnceLock<Regex> = OnceLock::new();
    static WHITESPACE: OnceLock<Regex> = OnceLock::new();
    let topic = TOPIC_SUFFIX.get_or_init(|| Regex::new(r"(?i)\s*-\s*topic\b").unwrap());
    let vevo = VEVO_SUFFIX.get_or_init(|| Regex::new(r"(?i)\bvevo\b").unwrap());
    let feat_bracket = FEAT_BRACKET.get_or_init(|| {
        Regex::new(r"(?i)\s*[\(\[\{]\s*(?:feat|ft|featuring)\.?\s+[^\)\]\}]+[\)\]\}]").unwrap()
    });
    let feat_inline =
        FEAT_INLINE.get_or_init(|| Regex::new(r"(?i)\s+(?:feat|ft|featuring)\.?\s+.*$").unwrap());
    let clean_punct = CLEAN_PUNCT.get_or_init(|| Regex::new(r"[^\p{L}\p{N}\s]").unwrap());
    let whitespace = WHITESPACE.get_or_init(|| Regex::new(r"\s+").unwrap());

    let mut cleaned = artist.to_string();
    cleaned = topic.replace_all(&cleaned, "").to_string();
    cleaned = vevo.replace_all(&cleaned, "").to_string();
    cleaned = feat_bracket.replace_all(&cleaned, "").to_string();
    cleaned = feat_inline.replace_all(&cleaned, "").to_string();
    cleaned = clean_punct.replace_all(&cleaned, " ").to_string();
    cleaned = whitespace.replace_all(&cleaned, " ").trim().to_string();
    cleaned.to_lowercase()
}

pub fn create_track_key(title: &str, artist: &str) -> String {
    let norm_title = {
        let n = normalize_title(title);
        if n.is_empty() {
            title.to_lowercase().trim().to_string()
        } else {
            n
        }
    };
    let norm_artist = {
        let n = normalize_artist(artist);
        if n.is_empty() {
            artist.to_lowercase().trim().to_string()
        } else {
            n
        }
    };
    format!("{norm_title}::{norm_artist}")
}

pub fn is_metadata_noise_token(token: &str) -> bool {
    let lower = token.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    const TYPE_KEYWORDS: [&str; 8] = [
        "song", "video", "artist", "album", "single", "ep", "playlist", "live",
    ];
    if TYPE_KEYWORDS.contains(&lower.as_str()) {
        return true;
    }
    if lower.contains("view")
        || lower.contains("play")
        || lower.contains("subscriber")
        || lower.contains("audience")
        || lower.contains("listener")
    {
        return true;
    }
    if lower.ends_with("ago") || lower.contains(" ago") {
        return true;
    }
    static DURATION: OnceLock<Regex> = OnceLock::new();
    static YEAR: OnceLock<Regex> = OnceLock::new();
    static NUM: OnceLock<Regex> = OnceLock::new();
    let duration = DURATION.get_or_init(|| Regex::new(r"^\d{1,2}:\d{2}(?::\d{2})?$").unwrap());
    let year = YEAR.get_or_init(|| Regex::new(r"^(?:19|20)\d{2}$").unwrap());
    let num = NUM.get_or_init(|| Regex::new(r"(?i)^[\d,.]+\s*[kmb]?$").unwrap());
    duration.is_match(&lower) || year.is_match(&lower) || num.is_match(&lower)
}

/// Splits a subtitle like "Song • 1.2M views • The Weeknd".
fn split_subtitle(subtitle: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let separators = ['•', '·', '・', '|'];
    let mut current = String::new();
    let chars: Vec<char> = subtitle.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if separators.contains(&ch) {
            parts.push(current.clone());
            current.clear();
            i += 1;
            continue;
        }
        if ch == ' '
            && i + 2 < chars.len()
            && matches!(chars[i + 1], '-' | '–' | '—')
            && chars[i + 2] == ' '
        {
            parts.push(current.clone());
            current.clear();
            i += 3;
            continue;
        }
        if ch == '.' && i + 1 < chars.len() && chars[i + 1] == ' ' && !current.is_empty() {
            let last = current.chars().last().unwrap_or(' ');
            if last.is_alphanumeric() || last == '_' {
                parts.push(current.clone());
                current.clear();
                i += 2;
                continue;
            }
        }
        current.push(ch);
        i += 1;
    }
    parts.push(current);
    parts
        .into_iter()
        .map(|p| p.trim().trim_end_matches('.').to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Extracts a clean artist name and view count from a subtitle.
pub fn parse_subtitle_artist_and_views(subtitle: &str) -> (String, f64) {
    if subtitle.trim().is_empty() {
        return (String::new(), 0.0);
    }
    const TYPE_KEYWORDS: [&str; 8] = [
        "song", "video", "artist", "album", "single", "ep", "playlist", "live",
    ];
    let parts = split_subtitle(subtitle);
    let mut clean_artist = String::new();
    let mut parsed_views: f64 = 0.0;
    static DIGITS: OnceLock<Regex> = OnceLock::new();
    static PURE_NUM: OnceLock<Regex> = OnceLock::new();
    static YEAR: OnceLock<Regex> = OnceLock::new();
    let digits_re = DIGITS.get_or_init(|| Regex::new(r"(?i)([\d,.]+)\s*([kmb])?").unwrap());
    let pure_num = PURE_NUM.get_or_init(|| Regex::new(r"(?i)^[\d,.]+\s*[kmb]?$").unwrap());
    let year_re = YEAR.get_or_init(|| Regex::new(r"^(?:19|20)\d{2}$").unwrap());
    for part in parts {
        let lower = part.to_lowercase();
        if TYPE_KEYWORDS.contains(&lower.as_str()) {
            continue;
        }
        if lower.contains("view")
            || lower.contains("play")
            || lower.contains("subscriber")
            || pure_num.is_match(&lower)
        {
            if let Some(caps) = digits_re.captures(&part) {
                if !year_re.is_match(part.trim()) {
                    let num_str = caps
                        .get(1)
                        .map(|m| m.as_str())
                        .unwrap_or("")
                        .replace(',', "");
                    let multiplier = caps.get(2).map(|m| m.as_str().to_lowercase());
                    let base = num_str.parse::<f64>().unwrap_or(f64::NAN);
                    let value = if base.is_finite() {
                        match multiplier.as_deref() {
                            Some("k") => base * 1_000.0,
                            Some("m") => base * 1_000_000.0,
                            Some("b") => base * 1_000_000_000.0,
                            _ => base,
                        }
                    } else {
                        0.0
                    };
                    if value > parsed_views
                        && (lower.contains("view")
                            || lower.contains("play")
                            || multiplier.is_some())
                    {
                        parsed_views = value;
                    }
                }
            }
            continue;
        }
        if is_metadata_noise_token(&part) {
            continue;
        }
        if clean_artist.is_empty() {
            clean_artist = part;
        }
    }
    if clean_artist.is_empty()
        && !is_metadata_noise_token(subtitle)
        && !subtitle.contains('•')
        && !subtitle.contains('·')
    {
        clean_artist = subtitle.to_string();
    }
    (clean_artist, parsed_views)
}

pub fn format_views(views: f64) -> String {
    if views <= 0.0 {
        return String::new();
    }
    if views >= 1_000_000_000.0 {
        format!("{:.1}B views", views / 1e9)
    } else if views >= 1_000_000.0 {
        format!("{:.1}M views", views / 1e6)
    } else if views >= 1_000.0 {
        format!("{:.1}K views", views / 1e3)
    } else {
        format!("{} views", views as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_normalization_strips_video_tags_and_feat() {
        assert_eq!(
            normalize_title("Dreaming of Noise (Official Music Video) [HD]"),
            "dreaming of noise"
        );
        assert_eq!(normalize_title("Song (feat. Someone)"), "song");
        assert_eq!(normalize_title("Song ft. Someone"), "song");
        assert_eq!(normalize_title("  "), "");
    }

    #[test]
    fn artist_normalization_strips_topic_vevo_and_feat() {
        assert_eq!(normalize_artist("Artist - Topic"), "artist");
        assert_eq!(normalize_artist("The Weeknd VEVO"), "the weeknd");
        assert_eq!(normalize_artist("A feat. B"), "a");
        assert_eq!(normalize_artist(""), "");
    }

    #[test]
    fn track_key_uses_normalized_parts_with_raw_fallback() {
        assert_eq!(
            create_track_key("Song (Official Audio)", "Artist - Topic"),
            "song::artist"
        );
        assert_eq!(create_track_key("!!!", ""), "!!!::");
    }

    #[test]
    fn subtitle_parsing_extracts_artist_and_views() {
        let (artist, views) = parse_subtitle_artist_and_views("Song • 1.2M views • The Weeknd");
        assert_eq!(artist, "The Weeknd");
        assert!((views - 1_200_000.0).abs() < 1.0);
        let (artist, views) = parse_subtitle_artist_and_views("Tame Impala • 45M plays");
        assert_eq!(artist, "Tame Impala");
        assert!((views - 45_000_000.0).abs() < 1.0);
        let (artist, views) = parse_subtitle_artist_and_views("Just An Artist");
        assert_eq!(artist, "Just An Artist");
        assert_eq!(views, 0.0);
    }

    #[test]
    fn noise_token_detection() {
        assert!(is_metadata_noise_token("1:23"));
        assert!(is_metadata_noise_token("2024"));
        assert!(is_metadata_noise_token("1.2M"));
        assert!(is_metadata_noise_token("album"));
        assert!(is_metadata_noise_token("3 weeks ago"));
        assert!(!is_metadata_noise_token("Radiohead"));
    }

    #[test]
    fn view_formatting() {
        assert_eq!(format_views(0.0), "");
        assert_eq!(format_views(1_500.0), "1.5K views");
        assert_eq!(format_views(2_000_000.0), "2.0M views");
        assert_eq!(format_views(3_000_000_000.0), "3.0B views");
        assert_eq!(format_views(42.0), "42 views");
    }
}
