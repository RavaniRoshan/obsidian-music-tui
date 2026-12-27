use crate::types::SourceCandidate;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

/// Port of Android `core/sources/TrackMatcher.kt`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackTarget {
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<f64>,
    pub album: Option<String>,
    pub is_explicit: Option<bool>,
    pub is_video: bool,
    pub is_direct_youtube: bool,
    pub isrc: Option<String>,
}

pub const DURATION_LIMIT_SEC: f64 = 40.0;
pub const VIDEO_DURATION_LIMIT_SEC: f64 = 75.0;
pub const MIN_FULL_TRACK_SEC: f64 = 45.0;

const PREVIEW_MARKERS: [&str; 7] = [
    "preview", "sample", "snippet", "teaser", "ringtone", "30s", "30sec",
];

pub const DISTRIBUTOR_LABELS: [&str; 62] = [
    "t-series",
    "tseries",
    "zee music",
    "zeemusic",
    "sony music",
    "sonymusic",
    "yrf",
    "yash raj",
    "yashraj",
    "tips official",
    "tips music",
    "tipsofficial",
    "tipsmusic",
    "speed records",
    "speedrecords",
    "saregama",
    "aditya music",
    "adityamusic",
    "lahari music",
    "laharimusic",
    "geet mp3",
    "geetmp3",
    "desire music",
    "white hill",
    "whitehill",
    "eros now",
    "erosnow",
    "shemaroo",
    "venus",
    "ishtar",
    "pen movies",
    "pen music",
    "think music",
    "thinkmusic",
    "anand audio",
    "anandaudio",
    "muzik247",
    "manorama music",
    "sathyam videos",
    "divo",
    "times music",
    "timesmusic",
    "universal music",
    "universalmusic",
    "warner music",
    "warnermusic",
    "svf",
    "junglee music",
    "jungleemusic",
    "desi music factory",
    "vyrl",
    "jjust music",
    "filmi gaane",
    "filmigaane",
    "bollywood classics",
    "bollywoodclassics",
    "goldmines",
    "ultra bollywood",
    "ultramusic",
    "rajshri",
    "worldwide records",
    "wave music",
];

pub fn version_keywords() -> &'static [&'static str] {
    &[
        "remix",
        "mix",
        "live",
        "acoustic",
        "instrumental",
        "karaoke",
        "slowed",
        "reverb",
        "speed",
        "sped",
        "edit",
        "unplugged",
        "orchestral",
        "extended",
        "clean",
        "radio",
        "cover",
        "covers",
        "tribute",
        "parody",
        "remake",
        "mashup",
        "lofi",
        "lo-fi",
        "flip",
        "rework",
        "session",
        "dance",
        "club",
        "bass boosted",
        "8d",
    ]
}

pub fn altered_recording_keywords() -> &'static [&'static str] {
    &[
        "remix",
        "mix",
        "live",
        "acoustic",
        "instrumental",
        "karaoke",
        "slowed",
        "reverb",
        "speed",
        "sped",
        "unplugged",
        "orchestral",
        "cover",
        "covers",
        "tribute",
        "parody",
        "remake",
        "mashup",
        "lofi",
        "lo-fi",
        "flip",
        "rework",
        "session",
        "dance",
        "club",
        "bass boosted",
        "8d",
    ]
}

fn strip_keywords() -> &'static [&'static str] {
    &[
        "official", "audio", "video", "music", "lyric", "lyrics", "hd", "4k", "hq", "full",
    ]
}

pub fn normalize(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let replaced = text.replace('_', " ");
    let decomposed: String = replaced.nfd().collect();
    let stripped: String = decomposed
        .chars()
        .filter(|c| {
            let code = *c as u32;
            !(0x0300..=0x036f).contains(&code)
        })
        .collect();
    stripped.trim().to_string()
}

fn alphanumeric_only(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn is_distributor_label(artist: Option<&str>) -> bool {
    let Some(artist) = artist else { return false };
    if artist.trim().is_empty() {
        return false;
    }
    let clean = normalize(artist).to_lowercase();
    let alphanumeric = alphanumeric_only(&clean);
    if alphanumeric.is_empty() {
        return false;
    }
    let in_list = DISTRIBUTOR_LABELS.iter().any(|label| {
        let label_alpha = alphanumeric_only(label);
        alphanumeric == label_alpha || alphanumeric.contains(&label_alpha)
    });
    in_list
        || alphanumeric.ends_with("vevo")
        || alphanumeric.ends_with("records")
        || alphanumeric.ends_with("official")
        || alphanumeric.ends_with("company")
}

pub fn clean_title(title: &str, artist: &str) -> String {
    static VIDEO_TAG: OnceLock<Regex> = OnceLock::new();
    static TRAILING_DASH: OnceLock<Regex> = OnceLock::new();
    static SPANISH: OnceLock<Regex> = OnceLock::new();
    static SONG: OnceLock<Regex> = OnceLock::new();
    static WS: OnceLock<Regex> = OnceLock::new();
    let video_tag = VIDEO_TAG.get_or_init(|| {
        Regex::new(r"(?i)[\(\[\{]\s*(?:official\s*(?:music\s*)?video|video|official\s*audio|audio|lyric(?:s)?(?:\s*video)?|full\s*(?:video\s*)?song|hd|4k|hq|visualizer|remastered?|extended|deluxe(?:\s+edition|\s+version)?|bonus\s+track|radio\s+edit|single\s+version|original\s+mix|(?:with|feat\.?|ft\.?)\s+[^\)\]\}]+|from\s+[^\)\]\}]+)\s*[\)\]\}]").unwrap()
    });
    let trailing_dash = TRAILING_DASH.get_or_init(|| {
        Regex::new(r"(?i)\s*[-–—]\s*(?:\d{4}\s*)?remaster(?:ed)?(?:\s*\d{4})?|\s*[-–—]\s*(?:radio\s*edit|single\s*version|original\s*mix|\d{4}\s*mix)").unwrap()
    });
    let spanish = SPANISH.get_or_init(|| {
        Regex::new(r"(?i)\b(?:subtitulad[oa]s?(?:\s+(?:en|al)\s+espa[nñ]ol)?|traducid[oa]s?(?:\s+(?:en|al)\s+espa[nñ]ol)?|con\s+letras?|sub\.?\s*espa[nñ]ol)\b").unwrap()
    });
    let song = SONG.get_or_init(|| Regex::new(r"(?i)\b(?:song|lyrical|full song)\b").unwrap());
    let ws = WS.get_or_init(|| Regex::new(r"\s+").unwrap());

    let mut t = title.replace('_', " ");
    t = video_tag.replace_all(&t, " ").to_string();
    t = trailing_dash.replace_all(&t, " ").to_string();

    let first_section = t
        .split(['|', '•', '·'])
        .next()
        .unwrap_or(&t)
        .trim()
        .to_string();
    let mut dash_split: Vec<String> = Vec::new();
    {
        let chars: Vec<char> = first_section.chars().collect();
        let mut current = String::new();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if ch == ' '
                && i + 2 < chars.len()
                && matches!(chars[i + 1], '-' | '–' | '—')
                && chars[i + 2] == ' '
            {
                dash_split.push(current.trim().to_string());
                current.clear();
                i += 3;
                continue;
            }
            current.push(ch);
            i += 1;
        }
        dash_split.push(current.trim().to_string());
    }
    let candidate_title = if dash_split.len() == 2 {
        let p0 = dash_split[0].trim().to_string();
        let p1 = dash_split[1].trim().to_string();
        let a_norm = normalize(artist).to_lowercase();
        let p0_norm = normalize(&p0).to_lowercase();
        if !a_norm.is_empty()
            && (p0_norm == a_norm || p0_norm.contains(&a_norm) || a_norm.contains(&p0_norm))
        {
            p1
        } else {
            p0
        }
    } else {
        first_section
    };

    let mut cleaned = spanish.replace_all(&candidate_title, " ").to_string();
    cleaned = song.replace_all(&cleaned, " ").to_string();
    cleaned = ws.replace_all(&cleaned, " ").trim().to_string();
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

fn tokenize_words(text: &str) -> Vec<String> {
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    let re = TOKEN.get_or_init(|| Regex::new(r"[\p{L}\p{N}]+").unwrap());
    re.find_iter(text)
        .map(|m| m.as_str().to_lowercase())
        .collect()
}

pub fn extract_altered_versions(title: &str) -> HashSet<String> {
    extract_keywords(title, altered_recording_keywords())
}

pub fn extract_versions(title: &str) -> HashSet<String> {
    extract_keywords(title, version_keywords())
}

fn extract_keywords(title: &str, keywords: &[&str]) -> HashSet<String> {
    let norm = normalize(title).to_lowercase();
    let tokens: HashSet<String> = tokenize_words(&norm).into_iter().collect();
    let mut found = HashSet::new();
    for keyword in keywords {
        if keyword.contains(' ') || keyword.contains('-') {
            if norm.contains(keyword) {
                found.insert(keyword.to_string());
            }
        } else if tokens.contains(*keyword) {
            found.insert(keyword.to_string());
        }
    }
    found
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleParts {
    pub words: Vec<String>,
    pub versions: HashSet<String>,
    pub context: Vec<String>,
}

fn strip_between_apostrophes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, ch) in chars.iter().enumerate() {
        let is_apostrophe = matches!(ch, '\'' | '’' | '\u{02BC}' | '`');
        if is_apostrophe {
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            if prev.map(|c| c.is_alphanumeric()).unwrap_or(false)
                && next.map(|c| c.is_alphanumeric()).unwrap_or(false)
            {
                continue;
            }
        }
        out.push(*ch);
    }
    out
}

pub fn parse_title(title: &str, _artist: &str) -> TitleParts {
    let norm = strip_between_apostrophes(&normalize(title).to_lowercase());
    let mut words = Vec::new();
    let mut versions = HashSet::new();
    let mut context = Vec::new();
    for token in tokenize_words(&norm) {
        if version_keywords().contains(&token.as_str()) {
            versions.insert(token);
        } else if strip_keywords().contains(&token.as_str()) {
            context.push(token);
        } else {
            words.push(token);
        }
    }
    TitleParts {
        words,
        versions,
        context,
    }
}

pub fn core_of(parts: &TitleParts) -> String {
    parts.words.join(" ")
}

pub fn searchable_title(title: &str, artist: &str) -> String {
    let p = parse_title(title, artist);
    let mut out = p.words;
    out.extend(p.versions);
    out.join(" ")
}

fn tokenize_title(title: &str) -> HashSet<String> {
    let norm = normalize(title).to_lowercase();
    tokenize_words(&norm)
        .into_iter()
        .filter(|t| !t.is_empty() && !strip_keywords().contains(&t.as_str()))
        .collect()
}

pub fn is_title_similar(target_title: &str, candidate_title: &str, min_overlap_ratio: f64) -> bool {
    let target_altered = extract_altered_versions(target_title);
    let candidate_altered = extract_altered_versions(candidate_title);
    if candidate_altered
        .iter()
        .any(|v| !target_altered.contains(v))
    {
        return false;
    }
    if target_altered
        .iter()
        .any(|v| !candidate_altered.contains(v))
    {
        return false;
    }
    let t_tokens = tokenize_title(&clean_title(target_title, ""));
    let c_tokens = tokenize_title(&clean_title(candidate_title, ""));
    if t_tokens.is_empty() || c_tokens.is_empty() {
        return false;
    }
    let overlap = t_tokens.iter().filter(|t| c_tokens.contains(*t)).count();
    let min_size = t_tokens.len().min(c_tokens.len());
    overlap as f64 / min_size as f64 >= min_overlap_ratio
}

pub fn primary_artist(artist: &str) -> String {
    static TOPIC: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    static INITIALS: OnceLock<Regex> = OnceLock::new();
    static WS: OnceLock<Regex> = OnceLock::new();
    let topic = TOPIC.get_or_init(|| Regex::new(r"(?i)\s*-\s*Topic\b").unwrap());
    let sep = SEP
        .get_or_init(|| Regex::new(r"(?i)[,;&/•|]|\b(?:feat|ft|featuring|with|and|x)\b").unwrap());
    let initials =
        INITIALS.get_or_init(|| Regex::new(r"^(?:[A-Za-z]\s*\.\s*){1,4}[A-Za-z]?$").unwrap());
    let ws = WS.get_or_init(|| Regex::new(r"\s+").unwrap());
    let replaced = artist.replace('_', " ");
    let cleaned = normalize(&topic.replace_all(&replaced, ""));
    let parts: Vec<String> = sep
        .split(&cleaned)
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    let first = parts[0].clone();
    let merged = if parts.len() > 1 && initials.is_match(&first) {
        format!("{} {}", first, parts[1])
    } else {
        first
    };
    ws.replace_all(&merged, " ")
        .trim()
        .trim_end_matches('.')
        .to_string()
}

pub fn artist_names(artist: &str) -> HashSet<String> {
    static TOPIC: OnceLock<Regex> = OnceLock::new();
    static SEP: OnceLock<Regex> = OnceLock::new();
    let topic = TOPIC.get_or_init(|| Regex::new(r"(?i)\s*-\s*Topic\b").unwrap());
    let sep = SEP
        .get_or_init(|| Regex::new(r"(?i)[,;&/•|]|\b(?:feat|ft|featuring|with|and|x)\b").unwrap());
    let replaced = artist.replace('_', " ");
    let cleaned = normalize(&topic.replace_all(&replaced, ""));
    sep.split(&cleaned)
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect()
}

fn same_artist(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let a_alpha: String = a.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let b_alpha: String = b.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if a_alpha.is_empty() || b_alpha.is_empty() {
        return false;
    }
    if a_alpha == b_alpha {
        return true;
    }
    if a_alpha.len() > 3
        && b_alpha.len() > 3
        && (a_alpha.contains(&b_alpha) || b_alpha.contains(&a_alpha))
    {
        return true;
    }
    a.chars().count() > 3 && b.chars().count() > 3 && (a.contains(b) || b.contains(a))
}

fn artist_score(wanted: &str, got: &str) -> Option<f64> {
    let want = artist_names(wanted);
    let have = artist_names(got);
    if want.is_empty() || have.is_empty() {
        return Some(0.0);
    }
    let mut overlap = 0usize;
    for w in &want {
        if have.iter().any(|h| same_artist(w, h)) {
            overlap += 1;
        }
    }
    if overlap > 0 {
        Some((overlap * 100) as f64)
    } else {
        None
    }
}

pub fn shares_artist(wanted: &str, got: &str) -> bool {
    let want = artist_names(wanted);
    let have = artist_names(got);
    if want.is_empty() || have.is_empty() {
        return false;
    }
    want.iter().any(|w| have.iter().any(|h| same_artist(w, h)))
}

pub fn is_preview_snippet(text: Option<&str>) -> bool {
    let Some(text) = text else { return false };
    let lower = text.to_lowercase();
    PREVIEW_MARKERS.iter().any(|m| lower.contains(m))
}

pub fn is_preview_url(url: Option<&str>) -> bool {
    let Some(url) = url else { return false };
    let lower = url.to_lowercase();
    lower.contains("p.scdn.co")
        || lower.contains("audio-preview")
        || lower.contains("dzcdn.net/preview")
        || lower.contains("/preview/")
        || lower.contains("preview.mp3")
        || lower.contains("preview-")
}

pub fn seconds_of(duration: Option<&str>) -> Option<f64> {
    let duration = duration?;
    let trimmed = duration.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(as_int) = trimmed.parse::<i64>() {
        if as_int.to_string() == trimmed {
            return Some(as_int as f64);
        }
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() == 2 {
        let m = parts[0].trim().parse::<f64>().ok()?;
        let s = parts[1].trim().parse::<f64>().ok()?;
        return Some(m * 60.0 + s);
    }
    if parts.len() == 3 {
        let h = parts[0].trim().parse::<f64>().ok()?;
        let m = parts[1].trim().parse::<f64>().ok()?;
        let s = parts[2].trim().parse::<f64>().ok()?;
        return Some(h * 3600.0 + m * 60.0 + s);
    }
    None
}

pub fn is_severe_mismatch(
    expected_sec: Option<f64>,
    actual_sec: Option<f64>,
    allow_video_drift: bool,
) -> bool {
    let (Some(expected), Some(actual)) = (expected_sec, actual_sec) else {
        return false;
    };
    let limit = if allow_video_drift {
        VIDEO_DURATION_LIMIT_SEC
    } else {
        DURATION_LIMIT_SEC
    };
    (actual - expected).abs() > limit
}

fn duration_score(
    wanted_sec: Option<f64>,
    got_sec: Option<f64>,
    allow_video_drift: bool,
) -> Option<f64> {
    let (Some(wanted), Some(got)) = (wanted_sec, got_sec) else {
        return Some(0.0);
    };
    if is_severe_mismatch(Some(wanted), Some(got), allow_video_drift) {
        return None;
    }
    let diff = (wanted - got).abs();
    let max_slack = if allow_video_drift {
        VIDEO_DURATION_LIMIT_SEC
    } else {
        35.0
    };
    if diff > max_slack {
        return None;
    }
    Some((max_slack - diff) * 10.0)
}

pub fn queries(target: &TrackTarget) -> Vec<String> {
    let clean = clean_title(&target.title, &target.artist);
    let clean_parsed = searchable_title(&clean, &target.artist);
    let full_parsed = searchable_title(&target.title, &target.artist);
    let artist = primary_artist(&target.artist);
    let is_label = is_distributor_label(Some(&target.artist));
    let mut out: Vec<String> = Vec::new();
    let has_specific_artist = !artist.is_empty() && !is_label;
    if !clean_parsed.is_empty() {
        out.push(if has_specific_artist {
            format!("{clean_parsed} {artist}")
        } else {
            clean_parsed.clone()
        });
    }
    let clean_word_count = clean_parsed.split(' ').filter(|w| !w.is_empty()).count();
    if !full_parsed.is_empty() && full_parsed != clean_parsed && clean_word_count < 2 {
        out.push(if has_specific_artist {
            format!("{full_parsed} {artist}")
        } else {
            full_parsed
        });
    }
    // Deduplicate preserving order (like Array.from(new Set(out))).
    let mut unique = Vec::new();
    for q in out {
        if !unique.contains(&q) {
            unique.push(q);
        }
    }
    unique
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af | 0x1100..=0x11ff)
    })
}

fn has_cyrillic(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x0400..=0x04ff))
}

pub fn score_candidate(
    candidate: &SourceCandidate,
    target: &TrackTarget,
    dolby_preferred: bool,
) -> Option<f64> {
    let target_isrc = target.isrc.as_deref().filter(|s| !s.is_empty());
    let cand_isrc = candidate.isrc.as_deref().filter(|s| !s.is_empty());
    let has_both_isrc = target_isrc.is_some() && cand_isrc.is_some();
    let same_isrc =
        has_both_isrc && target_isrc.unwrap().to_lowercase() == cand_isrc.unwrap().to_lowercase();
    if has_both_isrc && !same_isrc {
        return None;
    }

    let clean_target_title = clean_title(&target.title, &target.artist);
    let clean_candidate_title = clean_title(&candidate.title, &candidate.artist);
    let wanted = parse_title(&target.title, &target.artist);
    let wanted_clean = parse_title(&clean_target_title, &target.artist);
    let got = parse_title(&candidate.title, &candidate.artist);
    let got_clean = parse_title(&clean_candidate_title, &candidate.artist);
    let wanted_core = core_of(&wanted);
    let wanted_clean_core = core_of(&wanted_clean);
    let got_core = core_of(&got);
    let got_clean_core = core_of(&got_clean);
    if got_core.is_empty() && got_clean_core.is_empty() {
        return None;
    }
    if wanted_core.is_empty() && wanted_clean_core.is_empty() {
        return None;
    }

    let is_title_match = wanted_core == got_core
        || wanted_clean_core == got_core
        || (!got_clean_core.is_empty()
            && (wanted_core == got_clean_core || wanted_clean_core == got_clean_core))
        || (wanted_core.len() > 3
            && got_core.len() > 3
            && (wanted_clean_core.contains(&got_core)
                || got_core.contains(&wanted_clean_core)
                || (got_clean_core.len() > 3
                    && (wanted_clean_core.contains(&got_clean_core)
                        || got_clean_core.contains(&wanted_clean_core)))))
        || (wanted_core.len() > 3
            && got_core.len() > 3
            && (wanted_core.contains(&got_core) || got_core.contains(&wanted_core)));
    if !is_title_match {
        return None;
    }

    if wanted.versions != got.versions
        && wanted_clean.versions != got.versions
        && wanted_clean.versions != got_clean.versions
    {
        return None;
    }

    if is_preview_snippet(Some(&candidate.title)) || is_preview_snippet(Some(&candidate.track_id)) {
        return None;
    }

    let cand_duration = candidate
        .duration_sec
        .or_else(|| seconds_of(candidate.duration_text.as_deref()));
    if let Some(cd) = cand_duration {
        if cd <= MIN_FULL_TRACK_SEC
            && (target.duration_sec.is_none()
                || target.duration_sec.unwrap_or(0.0) > MIN_FULL_TRACK_SEC)
        {
            return None;
        }
    }

    let target_has_cjk = has_cjk(&target.title) || has_cjk(&target.artist);
    let cand_has_cjk = has_cjk(&candidate.title) || has_cjk(&candidate.artist);
    if target_has_cjk != cand_has_cjk {
        return None;
    }
    let target_has_cyrillic = has_cyrillic(&target.title) || has_cyrillic(&target.artist);
    let cand_has_cyrillic = has_cyrillic(&candidate.title) || has_cyrillic(&candidate.artist);
    if target_has_cyrillic != cand_has_cyrillic {
        return None;
    }

    let target_artist_blank = target.artist.trim().is_empty();
    let candidate_artist_blank = candidate.artist.trim().is_empty();
    let is_target_label = is_distributor_label(Some(&target.artist));
    let is_candidate_label = is_distributor_label(Some(&candidate.artist));
    let cand_artist_tokens = artist_names(&candidate.artist);
    let target_artist_tokens = artist_names(&target.artist);
    let target_title_norm = normalize(&target.title).to_lowercase();
    let candidate_title_norm = normalize(&candidate.title).to_lowercase();
    let mut title_words_set: HashSet<String> = HashSet::new();
    for w in &wanted.words {
        title_words_set.insert(w.to_lowercase());
    }
    for w in &wanted_clean.words {
        title_words_set.insert(w.to_lowercase());
    }

    let artist_in_target_title = cand_artist_tokens.iter().any(|a| {
        if a.chars().count() < 3 || title_words_set.contains(a) {
            return false;
        }
        if target_title_norm.contains(a) {
            return true;
        }
        a.split(' ').any(|part| {
            part.chars().count() >= 4
                && !title_words_set.contains(part)
                && target_title_norm.contains(part)
        })
    });
    let candidate_title_lower = candidate.title.to_lowercase();
    let target_artist_in_cand_title = target_artist_tokens.iter().any(|a| {
        if a.chars().count() < 3 {
            return false;
        }
        if candidate_title_norm.contains(a) || candidate_title_lower.contains(a) {
            return true;
        }
        a.split(' ').any(|part| {
            part.chars().count() >= 4
                && (candidate_title_norm.contains(part) || candidate_title_lower.contains(part))
        })
    });

    let credited_artist_score = artist_score(&target.artist, &candidate.artist);
    let has_artist_match =
        credited_artist_score.is_some() || (is_candidate_label && target_artist_in_cand_title);

    let is_video_cand = candidate_title_lower.contains("video")
        || candidate
            .format
            .as_deref()
            .map(|f| f.to_lowercase().contains("video"))
            .unwrap_or(false);
    let allow_video_drift = has_artist_match || is_video_cand;

    if let (Some(t), Some(c)) = (target.duration_sec, cand_duration) {
        if is_severe_mismatch(Some(t), Some(c), allow_video_drift) {
            return None;
        }
    }
    let dur_score = duration_score(target.duration_sec, cand_duration, allow_video_drift)?;

    let artist_score_val: f64 = if candidate_artist_blank {
        if !target_artist_blank && !is_target_label {
            return None;
        }
        0.0
    } else if is_target_label {
        if !artist_in_target_title {
            return None;
        }
        100.0
    } else if is_candidate_label {
        if let Some(score) = credited_artist_score {
            score
        } else if target_artist_in_cand_title {
            100.0
        } else {
            return None;
        }
    } else if target_artist_blank {
        if !artist_in_target_title {
            return None;
        }
        100.0
    } else {
        let credited = credited_artist_score.or(if target_artist_in_cand_title {
            Some(100.0)
        } else {
            None
        });
        credited?
    };

    let isrc_bonus = if same_isrc { 500.0 } else { 0.0 };
    let atmos_bonus = if candidate.is_dolby_atmos && dolby_preferred {
        300.0
    } else {
        0.0
    };
    let source_quality = candidate
        .source_quality
        .clone()
        .unwrap_or_default()
        .to_uppercase();
    let quality_bonus = if source_quality == "HI_RES_LOSSLESS" {
        60.0
    } else if candidate.is_lossless || source_quality == "LOSSLESS" {
        20.0
    } else {
        0.0
    };
    Some(1000.0 + isrc_bonus + artist_score_val + dur_score + atmos_bonus + quality_bonus)
}

pub fn ranked(
    candidates: &[SourceCandidate],
    target: &TrackTarget,
    dolby_preferred: bool,
) -> Vec<SourceCandidate> {
    let mut scored: Vec<(usize, &SourceCandidate, f64)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(i, c)| score_candidate(c, target, dolby_preferred).map(|s| (i, c, s)))
        .collect();
    scored.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    scored.into_iter().map(|(_, c, _)| c.clone()).collect()
}

pub fn best(
    candidates: &[SourceCandidate],
    target: &TrackTarget,
    dolby_preferred: bool,
) -> Option<SourceCandidate> {
    ranked(candidates, target, dolby_preferred)
        .into_iter()
        .next()
}

pub fn same_recording_as(candidate_sec: Option<f64>, expected_sec: Option<f64>) -> bool {
    match (candidate_sec, expected_sec) {
        (Some(c), Some(e)) => (c - e).abs() <= 4.0,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(
        track_id: &str,
        title: &str,
        artist: &str,
        duration_sec: Option<f64>,
    ) -> SourceCandidate {
        SourceCandidate {
            track_id: track_id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            duration_sec,
            ..Default::default()
        }
    }

    fn target(title: &str, artist: &str, duration_sec: Option<f64>) -> TrackTarget {
        TrackTarget {
            title: title.to_string(),
            artist: artist.to_string(),
            duration_sec,
            ..Default::default()
        }
    }

    #[test]
    fn exact_title_and_artist_match() {
        let t = target("Blinding Lights", "The Weeknd", Some(200.0));
        let mut c = cand("cand-1", "Blinding Lights", "The Weeknd", Some(200.0));
        c.is_lossless = true;
        let score = score_candidate(&c, &t, false).unwrap();
        assert!(score > 1000.0);
        assert_eq!(best(&[c], &t, false).unwrap().track_id, "cand-1");
    }

    #[test]
    fn remix_does_not_match_original() {
        let t = target("Levitating", "Dua Lipa", Some(203.0));
        let remix = cand(
            "cand-remix",
            "Levitating (The Blessed Madonna Remix)",
            "Dua Lipa",
            Some(250.0),
        );
        assert!(score_candidate(&remix, &t, false).is_none());
    }

    #[test]
    fn generates_search_queries() {
        let t = target(
            "Starboy (Official Music Video)",
            "The Weeknd feat. Daft Punk",
            None,
        );
        let qs = queries(&t);
        assert!(!qs.is_empty());
        assert!(qs.iter().any(|q| q.to_lowercase().contains("starboy")));
    }

    #[test]
    fn duration_tolerance_and_mismatch() {
        let t = target("Save Your Tears", "The Weeknd", Some(215.0));
        let near = cand("cand-near", "Save Your Tears", "The Weeknd", Some(217.0));
        assert!(score_candidate(&near, &t, false).is_some());
        let far = cand("cand-far", "Save Your Tears", "The Weeknd", Some(350.0));
        assert!(score_candidate(&far, &t, false).is_none());
        assert!(!is_severe_mismatch(Some(200.0), Some(204.0), false));
        assert!(is_severe_mismatch(Some(200.0), Some(245.0), false));
        assert!(!is_severe_mismatch(None, Some(200.0), false));
        assert!(!is_severe_mismatch(Some(200.0), None, false));
    }

    #[test]
    fn rejects_30_second_previews() {
        let t = target("Blinding Lights", "The Weeknd", Some(200.0));
        let preview = cand("cand-preview", "Blinding Lights", "The Weeknd", Some(30.0));
        assert!(score_candidate(&preview, &t, false).is_none());
        let unknown = target("Blinding Lights", "The Weeknd", None);
        assert!(score_candidate(&preview, &unknown, false).is_none());
    }

    #[test]
    fn detects_preview_keywords_and_urls() {
        let t = target("Starboy", "The Weeknd", Some(230.0));
        let preview_title = cand(
            "cand-snippet",
            "Starboy (Preview)",
            "The Weeknd",
            Some(230.0),
        );
        assert!(score_candidate(&preview_title, &t, false).is_none());
        assert!(is_preview_url(Some(
            "https://p.scdn.co/mp3-preview/abc123xyz"
        )));
        assert!(is_preview_url(Some(
            "https://cdns-preview-d.dzcdn.net/stream/c-d.mp3"
        )));
        assert!(is_preview_url(Some(
            "https://audio-preview.spotifycdn.com/test"
        )));
        assert!(!is_preview_url(Some(
            "https://rr1---sn-oxunx-a.googlevideo.com/videoplayback"
        )));
    }

    #[test]
    fn different_artist_does_not_match() {
        let t = target("Hero", "Arijit Singh", Some(210.0));
        let mut english = cand("cand-enrique", "Hero", "Enrique Iglesias", Some(210.0));
        english.is_lossless = true;
        assert!(score_candidate(&english, &t, false).is_none());
        assert!(best(&[english], &t, false).is_none());
    }

    #[test]
    fn cleans_youtube_hindi_title_and_matches_accurately() {
        let t = target(
            "Kesariya - Brahmāstra | Ranbir | Alia | Pritam | Arijit Singh | Amitabh B",
            "Arijit Singh",
            Some(268.0),
        );
        assert_eq!(clean_title(&t.title, &t.artist), "Kesariya");
        let qs = queries(&t);
        assert!(qs.iter().any(|q| q.to_lowercase().starts_with("kesariya")));
        let mut valid = cand(
            "cand-kesariya-lossless",
            "Kesariya",
            "Pritam, Arijit Singh",
            Some(268.0),
        );
        valid.is_lossless = true;
        let score = score_candidate(&valid, &t, false).unwrap();
        assert!(score > 1000.0);
        assert_eq!(
            best(&[valid], &t, false).unwrap().track_id,
            "cand-kesariya-lossless"
        );
    }

    #[test]
    fn recognizes_distributor_labels() {
        assert!(is_distributor_label(Some("T-Series")));
        assert!(is_distributor_label(Some("Zee Music Company")));
        assert!(is_distributor_label(Some("Sony Music India")));
        assert!(!is_distributor_label(Some("Arijit Singh")));
        assert!(!is_distributor_label(Some("The Weeknd")));
        assert!(is_distributor_label(Some("T-Series Apna Punjab")));
        assert!(is_distributor_label(Some("SonyMusicIndiaVEVO")));
        assert!(is_distributor_label(Some("Zee Music Classic")));
        assert!(is_distributor_label(Some("Saregama Hum Bhojpuri")));
        assert!(is_distributor_label(Some("YRF Music")));
        assert!(is_distributor_label(Some("Tips Official")));
    }

    #[test]
    fn distributor_label_target_rules() {
        let t = target("Rockstar", "T-Series", Some(220.0));
        let mut english = cand("cand-post-malone", "Rockstar", "Post Malone", Some(220.0));
        english.is_lossless = true;
        assert!(score_candidate(&english, &t, false).is_none());

        let t2 = target(
            "Kesariya - Brahmastra | Ranbir, Alia | Pritam, Arijit Singh",
            "Sony Music India",
            Some(268.0),
        );
        let mut valid = cand(
            "cand-kesariya",
            "Kesariya",
            "Arijit Singh, Pritam",
            Some(268.0),
        );
        valid.is_lossless = true;
        assert!(score_candidate(&valid, &t2, false).unwrap() > 1000.0);
    }

    #[test]
    fn blank_target_artist_requires_artist_in_title() {
        let t = target("Stay", "", Some(140.0));
        let mut c = cand(
            "cand-bieber",
            "Stay",
            "The Kid LAROI, Justin Bieber",
            Some(140.0),
        );
        c.is_lossless = true;
        assert!(score_candidate(&c, &t, false).is_none());
    }

    #[test]
    fn cjk_and_artist_mismatches_are_rejected() {
        let t = target("I am flying", "Akull", Some(175.0));
        assert!(queries(&t)
            .iter()
            .all(|q| q.to_lowercase().contains("akull")));
        let mut wrong = cand(
            "cand-wrong-flying",
            "I am flying",
            "Flying Colors",
            Some(175.0),
        );
        wrong.is_lossless = true;
        assert!(score_candidate(&wrong, &t, false).is_none());
        let mut cjk = cand("cand-cjk", "I am flying 我在飞", "张三", Some(175.0));
        cjk.is_lossless = true;
        assert!(score_candidate(&cjk, &t, false).is_none());
        let mut correct = cand("cand-correct-akull", "I am flying", "Akull", Some(175.0));
        correct.is_lossless = true;
        assert!(score_candidate(&correct, &t, false).is_some());
        assert_eq!(
            best(&[wrong, cjk, correct], &t, false).unwrap().track_id,
            "cand-correct-akull"
        );
    }

    #[test]
    fn different_song_same_artist_rejected() {
        let t = target("One Dance", "Drake", Some(174.0));
        let other = cand("cand-gods-plan", "God's Plan", "Drake", Some(198.0));
        assert!(score_candidate(&other, &t, false).is_none());
        assert!(!is_title_similar("One Dance", "God's Plan", 0.6));
    }

    #[test]
    fn spotify_style_titles_match() {
        let t = target("STAY (with Justin Bieber)", "The Kid LAROI", Some(141.0));
        let ytm = cand(
            "cand-stay",
            "STAY",
            "The Kid LAROI, Justin Bieber",
            Some(141.0),
        );
        assert!(score_candidate(&ytm, &t, false).unwrap() > 1000.0);
        let remastered = target("Bohemian Rhapsody - Remastered 2011", "Queen", Some(354.0));
        let queen = cand("cand-queen", "Bohemian Rhapsody", "Queen", Some(354.0));
        assert!(score_candidate(&queen, &remastered, false).unwrap() > 1000.0);
    }

    #[test]
    fn title_similarity_helper() {
        assert!(is_title_similar(
            "Save Your Tears",
            "Save Your Tears (Official Audio)",
            0.6
        ));
        assert!(is_title_similar(
            "Blinding Lights - Radio Edit",
            "Blinding Lights",
            0.6
        ));
        assert!(is_title_similar("STAY (with Justin Bieber)", "STAY", 0.6));
        assert!(!is_title_similar("One Dance", "God's Plan", 0.6));
        assert!(!is_title_similar("Starboy", "Blinding Lights", 0.6));
    }

    #[test]
    fn vevo_channel_name_matches_artist() {
        let t = target("Blinding Lights", "The Weeknd", Some(200.0));
        let vevo = cand("cand-vevo", "Blinding Lights", "TheWeekndVEVO", Some(200.0));
        assert!(score_candidate(&vevo, &t, false).unwrap() > 1000.0);
    }

    #[test]
    fn label_candidate_with_artist_in_title_matches() {
        let t = target("Kesariya", "Arijit Singh", Some(268.0));
        let label = cand(
            "cand-tseries",
            "Kesariya - Arijit Singh | Brahmāstra",
            "Sony Music India",
            Some(268.0),
        );
        assert!(score_candidate(&label, &t, false).unwrap() > 1000.0);
    }

    #[test]
    fn video_intro_and_audio_duration_drift() {
        let t = target("Starboy", "The Weeknd", Some(230.0));
        let video = cand(
            "cand-video-intro",
            "Starboy (Official Music Video)",
            "The Weeknd",
            Some(265.0),
        );
        assert!(score_candidate(&video, &t, false).is_some());
        let after_target = target("After Hours", "The Weeknd", Some(360.0));
        let audio = cand("cand-audio-drift", "After Hours", "The Weeknd", Some(388.0));
        assert!(score_candidate(&audio, &after_target, false).is_some());
    }

    #[test]
    fn query_sanitization_matches_windows_tests() {
        assert_eq!(
            queries(&target("What's Next", "Drake", None)),
            vec!["whats next Drake"]
        );
        assert_eq!(
            queries(&target(
                "Nila Paithale (From \"Olympian Anthony Aadam\")",
                "K.J • Yesudas",
                None
            )),
            vec!["nila paithale K.J Yesudas"]
        );
        assert_eq!(
            clean_title("Woman John Lennon Subtitulada en espanol", "Mar Marquez"),
            "Woman John Lennon"
        );
        assert_eq!(
            queries(&target("Start Wit Me (feat. Gunna)", "Roddy Ricch", None)),
            vec!["start wit me Roddy Ricch"]
        );
    }

    #[test]
    fn ranks_hires_over_lossless_over_lossy() {
        let t = target("Random Access Memories", "Daft Punk", Some(240.0));
        let mut aac = cand("aac", "Random Access Memories", "Daft Punk", Some(240.0));
        aac.source_quality = Some("HIGH".into());
        let mut cd16 = cand("cd16", "Random Access Memories", "Daft Punk", Some(240.0));
        cd16.is_lossless = true;
        cd16.source_quality = Some("LOSSLESS".into());
        let mut hires = cand(
            "hires24",
            "Random Access Memories",
            "Daft Punk",
            Some(240.0),
        );
        hires.is_lossless = true;
        hires.source_quality = Some("HI_RES_LOSSLESS".into());
        let ids: Vec<String> = ranked(&[aac, cd16, hires], &t, false)
            .into_iter()
            .map(|c| c.track_id)
            .collect();
        assert_eq!(ids, vec!["hires24", "cd16", "aac"]);
    }

    #[test]
    fn underscores_and_isrc_matching() {
        let mut t = target("Blinding Lights", "The Weeknd", Some(200.0));
        t.isrc = Some("USUG11904206".into());
        let mut underscore = cand(
            "u1",
            "The_Weeknd_-_Blinding_Lights_(Official_Audio)",
            "The_Weeknd",
            Some(201.0),
        );
        underscore.isrc = Some("USUG11904206".into());
        let mut wrong = underscore.clone();
        wrong.track_id = "u2".into();
        wrong.isrc = Some("USUG11900000".into());
        assert!(score_candidate(&underscore, &t, false).is_some());
        assert!(score_candidate(&wrong, &t, false).is_none());
    }

    #[test]
    fn primary_artist_handles_initials_and_separators() {
        assert_eq!(primary_artist("K.J • Yesudas"), "K.J Yesudas");
        assert_eq!(primary_artist("The Weeknd feat. Daft Punk"), "The Weeknd");
        assert_eq!(primary_artist("A. R. Rahman, Someone"), "A. R. Rahman");
        assert_eq!(primary_artist(""), "");
        assert!(shares_artist("The Weeknd", "TheWeekndVEVO"));
        assert!(!shares_artist("Arijit Singh", "Enrique Iglesias"));
    }

    #[test]
    fn seconds_helper() {
        assert_eq!(seconds_of(Some("3:45")), Some(225.0));
        assert_eq!(seconds_of(Some("1:02:03")), Some(3723.0));
        assert_eq!(seconds_of(Some("300")), Some(300.0));
        assert_eq!(seconds_of(Some("abc")), None);
        assert_eq!(seconds_of(None), None);
    }
}
