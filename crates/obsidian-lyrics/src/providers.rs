use crate::parsers::{
    artist_for_lyrics_search, decode_entities, for_lyrics_search, parse_enhanced_lrc, parse_lrc,
    parse_provider_lyrics, parse_ttml,
};
use async_trait::async_trait;
use base64::Engine;
use obsidian_core::lyrics::words_from_runs;
use obsidian_core::{with_instrumental_gaps, LyricsLine};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;

pub const LYRICS_AGENT: &str = "Obsidian/1.0";
pub const LYRICS_TIMEOUT_MS: u64 = 6000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricsProviderContext {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub album: Option<String>,
    pub isrc: Option<String>,
}

#[async_trait]
pub trait LyricsProvider: Send + Sync {
    fn key(&self) -> &str;
    async fn fetch(&self, ctx: &LyricsProviderContext) -> Option<Vec<LyricsLine>>;
}

// ── HTTP plumbing ────────────────────────────────────────────────────────

pub async fn lyrics_get(client: &reqwest::Client, url: &str, timeout_ms: u64) -> Option<String> {
    let res = client
        .get(url)
        .header("User-Agent", LYRICS_AGENT)
        .header(
            "Accept",
            "application/json, application/xml, text/xml, text/plain, */*",
        )
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.text().await.ok()
}

async fn lyrics_get_bearer(
    client: &reqwest::Client,
    url: &str,
    bearer: &str,
    timeout_ms: u64,
) -> Option<String> {
    if bearer.trim().is_empty() {
        return None;
    }
    let res = client
        .get(url)
        .header("User-Agent", LYRICS_AGENT)
        .header("Accept", "application/json, text/plain, */*")
        .header("Authorization", format!("Bearer {bearer}"))
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.text().await.ok()
}

async fn lyrics_get_authorized(
    client: &reqwest::Client,
    url: &str,
    bearer: &str,
    timeout_ms: u64,
) -> Option<String> {
    if bearer.trim().is_empty() {
        return None;
    }
    let res = client
        .get(url)
        .header("User-Agent", LYRICS_AGENT)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {bearer}"))
        .header("Origin", "https://music.apple.com")
        .header("Referer", "https://music.apple.com/")
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.text().await.ok()
}

pub fn safe_json_parse(raw: &str) -> Option<serde_json::Value> {
    serde_json::from_str(raw).ok()
}

fn non_empty(lines: Option<Vec<LyricsLine>>) -> Option<Vec<LyricsLine>> {
    lines.filter(|lines| lines.iter().any(|l| !l.text.trim().is_empty()))
}

fn url_encode(value: &str) -> String {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    // encodeURIComponent-compatible enough for query values; percent-encoding of all
    // non-alphanumerics is accepted by every provider endpoint.
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

// ── LRCLIB ────────────────────────────────────────────────────────────────

pub const LRCLIB_BASE: &str = "https://lrclib.net/api";

pub fn clean_lrclib_text(raw: &str) -> String {
    static NOISE: OnceLock<Regex> = OnceLock::new();
    let re = NOISE.get_or_init(|| {
        Regex::new(r"(?i)\((?:from|feat\.?|official|lyrical|video|audio|remix)[^)]*\)|\[[^]]*]|\b(?:official (?:video|audio|music video)|lyrical|full song|4k video)\b").unwrap()
    });
    let cleaned = re.replace_all(raw, " ").to_string();
    let first = cleaned.split(" | ").next().unwrap_or(&cleaned);
    let collapsed = first.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        raw.to_string()
    } else {
        collapsed
    }
}

pub async fn fetch_lrclib(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let title = clean_lrclib_text(&ctx.title);
    let artist = clean_lrclib_text(&ctx.artist);
    let seconds = ctx.duration_ms / 1000;
    let exact_url = format!(
        "{LRCLIB_BASE}/get?track_name={}&artist_name={}&duration={seconds}",
        url_encode(&title),
        url_encode(&artist)
    );
    if let Some(body) = lyrics_get(client, &exact_url, LYRICS_TIMEOUT_MS).await {
        if let Some(json) = safe_json_parse(&body) {
            if let Some(synced) = json.get("syncedLyrics").and_then(|v| v.as_str()) {
                if !synced.trim().is_empty() {
                    let lines = parse_lrc(synced);
                    if !lines.is_empty() {
                        return Some(lines);
                    }
                }
            }
        }
    }
    let search_url = format!(
        "{LRCLIB_BASE}/search?track_name={}&artist_name={}",
        url_encode(&title),
        url_encode(&artist)
    );
    let search_body = lyrics_get(client, &search_url, LYRICS_TIMEOUT_MS).await?;
    let hits = safe_json_parse(&search_body)?.as_array()?.clone();
    let mut with_synced: Vec<(f64, String)> = hits
        .iter()
        .filter_map(|h| {
            let synced = h.get("syncedLyrics").and_then(|v| v.as_str())?;
            if synced.trim().is_empty() {
                return None;
            }
            let duration = h.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            Some(((duration - seconds as f64).abs(), synced.to_string()))
        })
        .collect();
    with_synced.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if let Some((_, synced)) = with_synced.first() {
        let lines = parse_lrc(synced);
        if !lines.is_empty() {
            return Some(lines);
        }
    }
    None
}

// ── BetterLyrics / BetterLyrics Portato ──────────────────────────────────

pub const BETTER_LYRICS_BASE: &str = "https://lyrics-api.boidu.dev/getLyrics";
pub const BETTER_LYRICS_PORTATO: &str = "https://lyrics-api.boidu.dev/qq/getLyrics";

async fn fetch_better_lyrics_endpoint(
    client: &reqwest::Client,
    endpoint: &str,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let seconds = ctx.duration_ms / 1000;
    let mut params = vec![("s", ctx.title.clone()), ("a", ctx.artist.clone())];
    if seconds > 0 {
        params.push(("d", seconds.to_string()));
    }
    if let Some(album) = &ctx.album {
        if !album.trim().is_empty() {
            params.push(("al", album.clone()));
        }
    }
    let qs = params
        .iter()
        .map(|(k, v)| format!("{k}={}", url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let body = lyrics_get(client, &format!("{endpoint}?{qs}"), LYRICS_TIMEOUT_MS).await?;
    non_empty(parse_provider_lyrics(&body))
}

// ── BiniLyrics ────────────────────────────────────────────────────────────

pub const BINI_LYRICS_BASE: &str = "https://lyrics-api.binimum.org/";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BiniLyricsHit {
    pub track_name: Option<String>,
    pub artist_name: Option<String>,
    pub album_name: Option<String>,
    pub duration: Option<f64>,
    pub isrc: Option<String>,
    pub timing_type: Option<String>,
    pub lyrics_url: Option<String>,
}

pub fn build_bini_identify_url(
    title: &str,
    artist: &str,
    duration_ms: u64,
    album: Option<&str>,
    isrc: Option<&str>,
) -> String {
    let mut params: Vec<(&str, String)> = Vec::new();
    if let Some(isrc) = isrc.filter(|s| !s.trim().is_empty()) {
        params.push(("isrc", isrc.trim().to_string()));
    } else {
        params.push(("track", title.to_string()));
        params.push(("artist", artist.to_string()));
        if let Some(album) = album.filter(|a| !a.trim().is_empty()) {
            params.push(("album", album.to_string()));
        }
        let seconds = duration_ms / 1000;
        if seconds > 0 {
            params.push(("duration", seconds.to_string()));
        }
    }
    let qs = params
        .iter()
        .map(|(k, v)| format!("{k}={}", url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{BINI_LYRICS_BASE}?{qs}")
}

pub fn parse_bini_identify(body: &str) -> Option<BiniLyricsHit> {
    let json = safe_json_parse(body)?;
    let first = json.get("results")?.as_array()?.first()?.clone();
    Some(BiniLyricsHit {
        track_name: first
            .get("track_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        artist_name: first
            .get("artist_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        album_name: first
            .get("album_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        duration: first.get("duration").and_then(|v| v.as_f64()),
        isrc: first
            .get("isrc")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        timing_type: first
            .get("timing_type")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        lyrics_url: first
            .get("lyricsUrl")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    })
}

pub async fn identify_bini_lyrics(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<BiniLyricsHit> {
    let url = build_bini_identify_url(
        &for_lyrics_search(&ctx.title),
        &artist_for_lyrics_search(&ctx.artist),
        ctx.duration_ms,
        ctx.album.as_deref(),
        ctx.isrc.as_deref(),
    );
    let body = lyrics_get(client, &url, LYRICS_TIMEOUT_MS).await?;
    parse_bini_identify(&body)
}

// ── LyricsPlus ───────────────────────────────────────────────────────────

pub const LYRICS_PLUS_MIRRORS: [&str; 6] = [
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.prjktla.workers.dev",
    "https://lyricsplus-seven.vercel.app",
    "https://lyrics-plus-backend.vercel.app",
];

pub fn parse_lyrics_plus_response(response: &serde_json::Value) -> Vec<LyricsLine> {
    let mut lines: Vec<LyricsLine> = Vec::new();
    let Some(items) = response.get("lyrics").and_then(|v| v.as_array()) else {
        return lines;
    };
    for line in items {
        let Some(start) = line.get("time").and_then(|v| v.as_f64()) else {
            continue;
        };
        let start_ms = start.max(0.0) as u64;
        let syllabus = line
            .get("syllabus")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| {
                        let t = s.get("time").and_then(|v| v.as_f64())?;
                        let text = s.get("text").and_then(|v| v.as_str())?;
                        if text.is_empty() {
                            return None;
                        }
                        let dur = s.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        Some(obsidian_core::lyrics::TimedRun {
                            start_ms: t.max(0.0) as u64,
                            end_ms: (t + dur).max(0.0) as u64,
                            raw: text.to_string(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let words = words_from_runs(&syllabus, true);
        if !words.is_empty() {
            let text = words
                .iter()
                .map(|w| w.text.clone())
                .collect::<Vec<_>>()
                .join(" ");
            lines.push(LyricsLine {
                time_ms: start_ms.min(words[0].start_ms),
                text,
                words,
                sung_until_ms: None,
                translated_text: None,
                is_background: false,
            });
        } else if let Some(text) = line.get("text").and_then(|v| v.as_str()) {
            if !text.trim().is_empty() {
                let duration = line.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
                lines.push(LyricsLine {
                    time_ms: start_ms,
                    text: text.trim().to_string(),
                    words: Vec::new(),
                    sung_until_ms: if duration > 0.0 {
                        Some(start_ms + duration as u64)
                    } else {
                        None
                    },
                    translated_text: None,
                    is_background: false,
                });
            }
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    with_instrumental_gaps(&lines)
}

// ── LrcRed ────────────────────────────────────────────────────────────────

pub const LRC_RED_BASE: &str = "https://lrc.red/";

pub fn lrc_red_document_url(isrc: Option<&str>) -> Option<String> {
    let isrc = isrc?;
    let clean = isrc.trim().to_uppercase();
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Z]{2}[A-Z0-9]{3}\d{7}$").unwrap());
    if !re.is_match(&clean) {
        return None;
    }
    Some(format!("{LRC_RED_BASE}s/{clean}.ttml"))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LrcRedHit {
    pub isrc: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<i64>,
    pub duration: Option<f64>,
}

fn lrc_red_normalize(value: &str) -> String {
    let decomposed: String = value.nfd().collect();
    let stripped: String = decomposed
        .chars()
        .filter(|c| {
            let code = *c as u32;
            !(0x0300..=0x036f).contains(&code)
        })
        .collect::<String>()
        .to_lowercase();
    let mut out = String::new();
    for c in stripped.chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lrc_red_core(title: &str) -> String {
    static BRACKETED: OnceLock<Regex> = OnceLock::new();
    let re = BRACKETED.get_or_init(|| Regex::new(r"[(\[][^)\]]*[)\]]").unwrap());
    let stripped = re.replace_all(title, " ").to_string();
    let first = stripped.split(" - ").next().unwrap_or(&stripped);
    let norm = lrc_red_normalize(first);
    if norm.is_empty() {
        lrc_red_normalize(title)
    } else {
        norm
    }
}

fn lrc_red_version(title: &str) -> HashSet<String> {
    static BRACKETED_ALL: OnceLock<Regex> = OnceLock::new();
    let re = BRACKETED_ALL.get_or_init(|| Regex::new(r"[(\[][^)\]]*[)\]]").unwrap());
    let brackets: String = re
        .find_iter(title)
        .map(|m| m.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let dash_parts: String = title.split(" - ").skip(1).collect::<Vec<_>>().join(" ");
    let extras = format!("{brackets} {dash_parts}");
    let version_words: HashSet<&str> = [
        "live",
        "remix",
        "remixed",
        "mix",
        "acoustic",
        "unplugged",
        "instrumental",
        "karaoke",
        "cappella",
        "acapella",
        "demo",
        "edit",
        "version",
        "cover",
        "sped",
        "slowed",
        "reverb",
        "nightcore",
        "lofi",
        "orchestral",
        "extended",
    ]
    .into_iter()
    .collect();
    lrc_red_normalize(&extras)
        .split(' ')
        .filter(|w| version_words.contains(*w))
        .map(|w| w.to_string())
        .collect()
}

fn lrc_red_artists(artist: &str) -> HashSet<String> {
    static SEP: OnceLock<Regex> = OnceLock::new();
    let re = SEP.get_or_init(|| {
        Regex::new(r"(?i)\s*(?:,|&|;|/|\s+and\s+|\s+x\s+|\s+with\s+|\s+feat\.?\s+|\s+ft\.?\s+)\s*")
            .unwrap()
    });
    re.split(artist)
        .map(lrc_red_normalize)
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn best_lrc_red_hit(
    hits: &[LrcRedHit],
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> Option<LrcRedHit> {
    let wanted_title = lrc_red_core(title);
    let wanted_version = lrc_red_version(title);
    let wanted_artists = lrc_red_artists(artist);
    let seconds = duration_ms as f64 / 1000.0;
    let distance = |hit: &LrcRedHit| -> f64 {
        if duration_ms > 0 && hit.duration.is_some() {
            match hit.duration {
                Some(d) => (d - seconds).abs(),
                None => 0.0,
            }
        } else {
            0.0
        }
    };
    let mut candidates: Vec<&LrcRedHit> = hits
        .iter()
        .filter(|hit| {
            let Some(hit_title) = &hit.title else {
                return false;
            };
            if lrc_red_document_url(hit.isrc.as_deref()).is_none() {
                return false;
            }
            if lrc_red_core(hit_title) != wanted_title {
                return false;
            }
            if lrc_red_version(hit_title) != wanted_version {
                return false;
            }
            if !wanted_artists.is_empty() {
                let hit_artists = lrc_red_artists(hit.artist.as_deref().unwrap_or(""));
                if !hit_artists.iter().any(|a| wanted_artists.contains(a)) {
                    return false;
                }
            }
            distance(hit) <= 3.0
        })
        .collect();
    candidates.sort_by(|a, b| {
        distance(a)
            .partial_cmp(&distance(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates.first().cloned().cloned()
}

// ── KuGou ─────────────────────────────────────────────────────────────────

pub const KUGOU_DURATION_TOLERANCE_SECONDS: i64 = 8;

pub fn strip_kugou_credits(lrc: &str) -> String {
    static STAMPED: OnceLock<Regex> = OnceLock::new();
    static CREDIT: OnceLock<Regex> = OnceLock::new();
    let stamped = STAMPED.get_or_init(|| Regex::new(r"^\[\d{2}:\d{2}\.\d{2,3}]").unwrap());
    let credit = CREDIT.get_or_init(|| Regex::new(r".+][^\[]+[:：].+").unwrap());
    let lines: Vec<&str> = lrc
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| stamped.is_match(l))
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let head_limit = 30usize.min(lines.len() - 1);
    let mut head_cut = 0usize;
    for i in (0..=head_limit).rev() {
        if credit.is_match(lines[i]) {
            head_cut = i + 1;
            break;
        }
    }
    let body = &lines[head_cut..];
    if body.is_empty() {
        return String::new();
    }
    let tail_limit = 30usize.min(body.len() - 1);
    let mut tail_cut = 0usize;
    for i in 0..=tail_limit {
        if credit.is_match(body[body.len() - 1 - i]) {
            tail_cut = i + 1;
            break;
        }
    }
    if tail_cut > 0 {
        body[..body.len() - tail_cut].join("\n")
    } else {
        body.join("\n")
    }
}

pub fn kugou_keyword(title: &str, artist: &str, album: Option<&str>) -> String {
    static PARENS: OnceLock<Regex> = OnceLock::new();
    let re = PARENS.get_or_init(|| Regex::new(r"[(（].*?[)）]").unwrap());
    let strip_paren = |s: &str| -> String {
        let stripped = re.replace_all(s, "").trim().to_string();
        if stripped.is_empty() {
            s.to_string()
        } else {
            stripped
        }
    };
    let base = format!("{} - {}", strip_paren(title), strip_paren(artist));
    match album.filter(|a| !a.trim().is_empty()) {
        Some(a) => format!("{base} {}", a.trim()),
        None => base,
    }
}

// ── Megalobiz ─────────────────────────────────────────────────────────────

pub const MEGALOBIZ_BASE: &str = "https://www.megalobiz.com";

pub fn parse_megalobiz_search(body: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| Regex::new(r#"(?i)href=["'](/lrc/maker/download/[^"']+)["']"#).unwrap());
    re.captures(body)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().replace("&amp;", "&"))
}

pub fn parse_megalobiz_page(page: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?i)id=["']lrc_[^"']*_details["'][^>]*>([\s\S]*?)</span>"#).unwrap()
    });
    let raw = re.captures(page)?.get(1)?.as_str();
    let with_breaks = Regex::new(r"(?i)<br\s*/?>")
        .unwrap()
        .replace_all(raw, "\n")
        .to_string();
    let no_tags = Regex::new(r"<[^>]+>")
        .unwrap()
        .replace_all(&with_breaks, "")
        .to_string();
    Some(decode_entities(&no_tags))
}

// ── Musixmatch ───────────────────────────────────────────────────────────

pub const MUSIXMATCH_BASE: &str = "https://apic.musixmatch.com/ws/1.1";
pub const MUSIXMATCH_APP_ID: &str = "mobile-app-v1.0";
pub const MUSIXMATCH_SEARCH_PAGE: &str = "https://www.musixmatch.com/search";
pub const MUSIXMATCH_BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha1::digest(key);
        key_block[..20].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut i_key_pad = [0u8; 64];
    let mut o_key_pad = [0u8; 64];
    for i in 0..64 {
        i_key_pad[i] = key_block[i] ^ 0x36;
        o_key_pad[i] = key_block[i] ^ 0x5c;
    }
    let mut inner = Sha1::new();
    inner.update(i_key_pad);
    inner.update(message);
    let inner_digest = inner.finalize();
    let mut outer = Sha1::new();
    outer.update(o_key_pad);
    outer.update(inner_digest);
    outer.finalize().into()
}

fn current_utc_date_compact() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}{m:02}{d:02}")
}

pub fn musixmatch_sign_url(
    url: &str,
    params: &[(String, String)],
    secret: &str,
    date_utc: Option<&str>,
) -> String {
    let mut full = url::Url::parse(url).expect("valid url");
    {
        let mut pairs = full.query_pairs_mut();
        for (name, value) in params {
            pairs.append_pair(name, value);
        }
    }
    let date = date_utc
        .map(|d| d.to_string())
        .unwrap_or_else(current_utc_date_compact);
    let full_url = full.to_string();
    let mac = hmac_sha1(secret.as_bytes(), format!("{full_url}{date}").as_bytes());
    let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac);
    let mut signed = url::Url::parse(&full_url).expect("valid url");
    signed
        .query_pairs_mut()
        .append_pair("signature", &signature)
        .append_pair("signature_protocol", "sha1");
    signed.to_string()
}

fn musixmatch_normalize(value: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE
        .get_or_init(|| Regex::new(r"(?i)\(feat\..*?\)|\(ft\..*?\)|\(with.*?\)|\[.*?\]").unwrap());
    let stripped = re.replace_all(value, "").to_lowercase();
    stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .trim()
        .to_string()
}

fn musixmatch_clean(value: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE
        .get_or_init(|| Regex::new(r"(?i)\(feat\..*?\)|\(ft\..*?\)|\(with.*?\)|\[.*?\]").unwrap());
    let cleaned = re.replace_all(value, "").to_string();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        value.trim().to_string()
    } else {
        collapsed
    }
}

pub fn score_musixmatch_candidate(
    track_name: &str,
    artist_name: &str,
    track_length: Option<f64>,
    title: &str,
    artist: &str,
    seconds: i64,
) -> i32 {
    let ct = musixmatch_normalize(track_name);
    let tt = musixmatch_normalize(title);
    let ca = musixmatch_normalize(artist_name);
    let ta = musixmatch_normalize(artist);
    let mut points = 0i32;
    if ct == tt {
        points += 60;
    } else if ct.contains(&tt) || tt.contains(&ct) {
        points += 35;
    }
    if !ta.is_empty() && !ca.is_empty() {
        if ca == ta {
            points += 40;
        } else if ca.contains(&ta) || ta.contains(&ca) {
            points += 25;
        }
    }
    let len = track_length.unwrap_or(0.0) as i64;
    if seconds > 0 && len > 0 {
        let diff = (seconds - len).abs();
        if diff <= 2 {
            points += 30;
        } else if diff <= 5 {
            points += 20;
        } else if diff <= 10 {
            points += 10;
        } else if diff > 30 {
            points -= 25;
        }
    }
    points
}

// ── PaxSenix ──────────────────────────────────────────────────────────────

pub const PAXSENIX_API: &str = "https://api.paxsenix.org";
pub const PAXSENIX_PUBLIC_PROXY: &str = "https://lyrics.paxsenix.org";
pub const APPLE_CATALOG_SEARCH: &str = "https://amp-api.music.apple.com/v1/catalog/us/search";
pub const MINIMUM_PAXSENIX_MATCH_SCORE: i32 = 10;

pub fn normalize_paxsenix_api_key(value: &str) -> String {
    let trimmed = value.trim();
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)^Bearer\s+").unwrap());
    if re.is_match(trimmed) {
        trimmed[7..].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaxSenixCandidate {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<i64>,
}

fn pax_normalize(value: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE
        .get_or_init(|| Regex::new(r"(?i)\(feat\..*?\)|\(ft\..*?\)|\(with.*?\)|\[.*?\]").unwrap());
    re.replace_all(value, "")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
}

pub fn score_paxsenix_candidate(
    candidate: &PaxSenixCandidate,
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> i32 {
    let tt = pax_normalize(title);
    let ct = pax_normalize(&candidate.title);
    let ta = pax_normalize(artist);
    let ca = pax_normalize(&candidate.artist);
    let mut points = 0i32;
    if ct == tt {
        points += 60;
    } else if ct.contains(&tt) || tt.contains(&ct) {
        points += 35;
    }
    if !ta.is_empty() && !ca.is_empty() {
        if ca == ta {
            points += 40;
        } else if ca.contains(&ta) || ta.contains(&ca) {
            points += 25;
        }
    }
    if duration_ms > 0 {
        if let Some(cand_dur) = candidate.duration_ms {
            if cand_dur > 0 {
                let diff = (duration_ms as i64 - cand_dur).abs();
                if diff <= 1500 {
                    points += 30;
                } else if diff <= 3500 {
                    points += 20;
                } else if diff <= 8000 {
                    points += 10;
                } else if diff > 20_000 {
                    points -= 25;
                }
            }
        }
    }
    points
}

pub fn parse_paxsenix_response(raw: &str) -> Option<Vec<LyricsLine>> {
    if let Some(json) = safe_json_parse(raw) {
        if json.get("status").and_then(|v| v.as_bool()) == Some(false) {
            return None;
        }
    }
    parse_provider_lyrics(raw)
}

// ── Unison ────────────────────────────────────────────────────────────────

pub const UNISON_BASE: &str = "https://unison.boidu.dev/lyrics";

pub fn parse_unison_response(json: &serde_json::Value) -> Option<Vec<LyricsLine>> {
    if json.get("success").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let data = json.get("data")?.as_object()?;
    let text = data
        .get("lyrics")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())?;
    let format = data
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    let sync_type = data
        .get("syncType")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    let lines = if format == "ttml" {
        parse_ttml(text)
    } else if sync_type == "plain" {
        text.split('\n')
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .map(|l| LyricsLine::new(0, l))
            .collect()
    } else {
        let enhanced = parse_enhanced_lrc(text);
        if enhanced.is_empty() {
            parse_lrc(text)
        } else {
            enhanced
        }
    };
    non_empty(Some(lines))
}

// ── Genius ────────────────────────────────────────────────────────────────

pub const GENIUS_USER_AGENT: &str = "Obsidian";

pub fn strip_genius_artifacts(raw: &str) -> String {
    static YOU_MIGHT: OnceLock<Regex> = OnceLock::new();
    let you_might = YOU_MIGHT.get_or_init(|| Regex::new(r"(?i)\d*You might also like").unwrap());
    static TRAILING_EMBED: OnceLock<Regex> = OnceLock::new();
    let trailing_embed = TRAILING_EMBED.get_or_init(|| Regex::new(r"(?i)\d*Embed\s*$").unwrap());
    let replaced = raw.replace(&['\u{00A0}', '\u{200B}', '\u{FEFF}'][..], " ");
    let trimmed = replaced.trim();
    let no_you = you_might.replace_all(trimmed, "").to_string();
    let trimmed2 = no_you.trim().to_string();
    trailing_embed.replace(&trimmed2, "").trim().to_string()
}

pub fn genius_text_to_lyric_lines(text: &str) -> Vec<LyricsLine> {
    static TRAILING_EMBED: OnceLock<Regex> = OnceLock::new();
    let trailing_embed = TRAILING_EMBED.get_or_init(|| Regex::new(r"(?i)\d*Embed\s*$").unwrap());
    let mut result: Vec<LyricsLine> = Vec::new();
    let mut last_was_gap = false;
    for raw_line in text.split('\n') {
        let line = raw_line.trim();
        let line = trailing_embed.replace(line, "");
        let line = line.trim();
        if line.is_empty() {
            if !last_was_gap && !result.is_empty() {
                result.push(LyricsLine::new(0, ""));
                last_was_gap = true;
            }
        } else {
            result.push(LyricsLine::new(0, line));
            last_was_gap = false;
        }
    }
    while result.first().map(|l| l.text.is_empty()).unwrap_or(false) {
        result.remove(0);
    }
    while result.last().map(|l| l.text.is_empty()).unwrap_or(false) {
        result.pop();
    }
    result
}

pub fn parse_genius_html(html: &str) -> Option<Vec<LyricsLine>> {
    if html.is_empty() {
        return None;
    }
    static CONTAINER: OnceLock<Regex> = OnceLock::new();
    let container_re = CONTAINER.get_or_init(|| {
        Regex::new(r#"(?i)<div[^>]*data-lyrics-container\s*=\s*["']true["'][^>]*>"#).unwrap()
    });
    let starts: Vec<usize> = container_re.find_iter(html).map(|m| m.start()).collect();
    let mut blocks: Vec<String> = Vec::new();
    if !starts.is_empty() {
        for (i, start) in starts.iter().enumerate() {
            let end = if i + 1 < starts.len() {
                starts[i + 1]
            } else {
                html.len().min(start + 60_000)
            };
            blocks.push(html[*start..end].to_string());
        }
    } else {
        static LYR_CLASS: OnceLock<Regex> = OnceLock::new();
        let lyr_class = LYR_CLASS.get_or_init(|| {
            Regex::new(r#"(?i)<div[^>]*class\s*=\s*["'][^"']*lyrics[^"']*["'][^>]*>"#).unwrap()
        });
        let m = lyr_class.find(html)?;
        blocks.push(html[m.start()..html.len().min(m.start() + 60_000)].to_string());
    }
    static EXCLUDED: OnceLock<Regex> = OnceLock::new();
    let excluded = EXCLUDED.get_or_init(|| {
        Regex::new(r#"(?i)<div[^>]*(?:data-exclude-from-selection\s*=\s*["']true["']|LyricsHeader__Container|SongBioPreview__Container|InreadAd__Container)[\s\S]*?</div>"#).unwrap()
    });
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    let script = SCRIPT.get_or_init(|| {
        Regex::new(r"(?i)<(?:button|script|style)\b[\s\S]*?</(?:button|script|style)>").unwrap()
    });
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    let br_re = BR_RE.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    static P_RE: OnceLock<Regex> = OnceLock::new();
    let p_re = P_RE.get_or_init(|| Regex::new(r"(?i)<p\b[^>]*>").unwrap());
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let mut texts: Vec<String> = Vec::new();
    for block in blocks {
        let mut block = excluded.replace_all(&block, "").to_string();
        block = script.replace_all(&block, "").to_string();
        block = br_re.replace_all(&block, "\n").to_string();
        block = p_re.replace_all(&block, "\n").to_string();
        block = tag_re.replace_all(&block, "").to_string();
        let text = decode_entities(&block).trim().to_string();
        if !text.is_empty() {
            texts.push(text);
        }
    }
    let raw = texts.join("\n");
    if raw.trim().is_empty() {
        return None;
    }
    let cleaned = strip_genius_artifacts(&raw);
    let lines = genius_text_to_lyric_lines(&cleaned);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

pub fn parse_genius_search_url(
    body: &str,
    target_title: &str,
    target_artist: &str,
) -> Option<String> {
    let root = safe_json_parse(body)?;
    let sections = root.pointer("/response/sections")?.as_array()?;
    let song_section = sections
        .iter()
        .find(|s| s.get("type").and_then(|v| v.as_str()) == Some("song"))?;
    let hits = song_section.get("hits")?.as_array()?;
    let candidates: Vec<&serde_json::Value> = hits
        .iter()
        .filter_map(|h| h.get("result"))
        .filter(|r| r.is_object())
        .collect();
    let nt = target_title.to_lowercase();
    let na = target_artist.to_lowercase();
    let mut best: Option<(String, i32)> = None;
    for item in candidates {
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let artist = item
            .get("artist_names")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let title_matches =
            !nt.is_empty() && (title == nt || title.contains(&nt) || nt.contains(&title));
        let artist_matches =
            !na.is_empty() && (artist == na || artist.contains(&na) || na.contains(&artist));
        if !title_matches && !artist_matches {
            continue;
        }
        let mut score = 0i32;
        if title == nt {
            score += 50;
        } else if title_matches {
            score += 25;
        }
        if artist_matches {
            score += if artist == na { 40 } else { 20 };
        }
        let path = item
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        if path.contains("translation") && !nt.contains("translation") {
            score -= 30;
        }
        if path.contains("türkçe") || path.contains("polskie-tlumaczenie") {
            score -= 40;
        }
        if path.contains("tracklist") || path.contains("album-art") {
            score -= 50;
        }
        if score <= 0 {
            continue;
        }
        let url = item
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if best.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
            best = Some((url, score));
        }
    }
    best.map(|(url, _)| url).filter(|u| !u.is_empty())
}

// ── YouTube captions ─────────────────────────────────────────────────────

pub fn parse_youtube_json3_captions(body: &str) -> Option<Vec<LyricsLine>> {
    let json = safe_json_parse(body)?;
    let events = json.get("events")?.as_array()?;
    let mut lines: Vec<LyricsLine> = Vec::new();
    for ev in events {
        let Some(start) = ev.get("tStartMs").and_then(|v| v.as_f64()) else {
            continue;
        };
        let start_ms = start.max(0.0) as u64;
        let text = ev
            .get("segs")
            .and_then(|v| v.as_array())
            .map(|segs| {
                segs.iter()
                    .filter_map(|s| s.get("utf8").and_then(|v| v.as_str()))
                    .collect::<String>()
                    .replace('\n', " ")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let duration = ev
            .get("dDurationMs")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        lines.push(LyricsLine {
            time_ms: start_ms,
            text,
            words: Vec::new(),
            sung_until_ms: if duration > 0.0 {
                Some(start_ms + duration as u64)
            } else {
                None
            },
            translated_text: None,
            is_background: false,
        });
    }
    lines.sort_by_key(|l| l.time_ms);
    non_empty(Some(lines))
}

// ── Provider implementation ─────────────────────────────────────────────

async fn fetch_bini(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let hit = identify_bini_lyrics(client, ctx).await?;
    let url = hit.lyrics_url?;
    let ttml = lyrics_get(client, url.trim(), LYRICS_TIMEOUT_MS).await?;
    non_empty(Some(parse_ttml(&ttml)))
}

async fn fetch_lyrics_plus(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let seconds = ctx.duration_ms / 1000;
    let mut params: Vec<(&str, String)> =
        vec![("title", ctx.title.clone()), ("artist", ctx.artist.clone())];
    if seconds > 0 {
        params.push(("duration", seconds.to_string()));
    }
    if let Some(album) = &ctx.album {
        if !album.trim().is_empty() {
            params.push(("album", album.clone()));
        }
    }
    if let Some(isrc) = &ctx.isrc {
        if !isrc.trim().is_empty() {
            params.push(("isrc", isrc.trim().to_string()));
        }
    }
    let qs = params
        .iter()
        .map(|(k, v)| format!("{k}={}", url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    for host in LYRICS_PLUS_MIRRORS {
        let url = format!("{host}/v2/lyrics/get?{qs}");
        let Some(body) = lyrics_get(client, &url, 8000).await else {
            continue;
        };
        let Some(json) = safe_json_parse(&body) else {
            continue;
        };
        let lines = parse_lyrics_plus_response(&json);
        if !lines.is_empty() {
            return Some(lines);
        }
    }
    None
}

async fn fetch_lrc_red(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let known = lrc_red_document_url(ctx.isrc.as_deref());
    if let Some(url) = &known {
        if let Some(ttml) = lyrics_get(client, url, LYRICS_TIMEOUT_MS).await {
            if let Some(lines) = non_empty(Some(parse_ttml(&ttml))) {
                return Some(lines);
            }
        }
    }
    let q = format!(
        "{LRC_RED_BASE}search.json?q={}",
        url_encode(format!("{} {}", ctx.title, ctx.artist).trim())
    );
    let search_body = lyrics_get(client, &q, LYRICS_TIMEOUT_MS).await?;
    let json = safe_json_parse(&search_body)?;
    let hits: Vec<LrcRedHit> = json
        .get("hits")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let hit = best_lrc_red_hit(&hits, &ctx.title, &ctx.artist, ctx.duration_ms)?;
    let doc_url = lrc_red_document_url(hit.isrc.as_deref())?;
    if Some(&doc_url) == known.as_ref() {
        return None;
    }
    let ttml = lyrics_get(client, &doc_url, LYRICS_TIMEOUT_MS).await?;
    non_empty(Some(parse_ttml(&ttml)))
}

async fn fetch_kugou(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let keyword = kugou_keyword(&ctx.title, &ctx.artist, ctx.album.as_deref());
    let seconds = (ctx.duration_ms / 1000) as i64;
    let search_url = format!(
        "https://mobileservice.kugou.com/api/v3/search/song?version=9108&plat=0&pagesize=8&showtype=0&keyword={}",
        url_encode(&keyword)
    );
    let search_body = lyrics_get(client, &search_url, LYRICS_TIMEOUT_MS).await?;
    let search_json = safe_json_parse(&search_body)?;
    let mut info: Vec<serde_json::Value> = search_json
        .pointer("/data/info")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    info.retain(|i| {
        let dur = i.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
        seconds <= 0 || (dur - seconds).abs() <= KUGOU_DURATION_TOLERANCE_SECONDS
    });
    info.sort_by_key(|i| {
        let dur = i.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
        (dur - seconds).abs()
    });
    let hashes: Vec<String> = info
        .iter()
        .filter_map(|i| i.get("hash").and_then(|v| v.as_str()))
        .filter(|h| !h.is_empty())
        .map(|h| h.to_string())
        .collect();

    let search_lyrics =
        |client: reqwest::Client, params: Vec<(&'static str, String)>, _seconds: i64| async move {
            let qs = params
                .iter()
                .map(|(k, v)| format!("{k}={}", url_encode(v)))
                .collect::<Vec<_>>()
                .join("&");
            let body = lyrics_get(
                &client,
                &format!("https://lyrics.kugou.com/search?{qs}"),
                LYRICS_TIMEOUT_MS,
            )
            .await?;
            let json = safe_json_parse(&body)?;
            let candidates = json.get("candidates")?.as_array()?;
            candidates.iter().find_map(|c| {
                let id = c.get("id").and_then(|v| v.as_str())?;
                let accesskey = c.get("accesskey").and_then(|v| v.as_str())?;
                if id.is_empty() || accesskey.is_empty() {
                    None
                } else {
                    Some((id.to_string(), accesskey.to_string()))
                }
            })
        };

    let mut candidate: Option<(String, String)> = None;
    for hash in hashes {
        let params = vec![
            ("ver", "1".to_string()),
            ("man", "yes".to_string()),
            ("client", "pc".to_string()),
            ("hash", hash.clone()),
        ];
        if let Some(found) = search_lyrics(client.clone(), params, seconds).await {
            candidate = Some(found);
            break;
        }
    }
    if candidate.is_none() {
        let mut params = vec![
            ("ver", "1".to_string()),
            ("man", "yes".to_string()),
            ("client", "pc".to_string()),
            ("keyword", keyword.clone()),
        ];
        if seconds > 0 {
            params.push(("duration", (seconds * 1000).to_string()));
        }
        candidate = search_lyrics(client.clone(), params, seconds).await;
    }
    let (id, accesskey) = candidate?;
    let dl_url = format!(
        "https://lyrics.kugou.com/download?fmt=lrc&charset=utf8&client=pc&ver=1&id={}&accesskey={}",
        url_encode(&id),
        url_encode(&accesskey)
    );
    let dl_body = lyrics_get(client, &dl_url, LYRICS_TIMEOUT_MS).await?;
    let dl_json = safe_json_parse(&dl_body)?;
    let content = dl_json.get("content").and_then(|v| v.as_str())?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(content)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).to_string())?;
    let stripped = strip_kugou_credits(&decoded);
    if stripped.is_empty() {
        return None;
    }
    non_empty(Some(parse_lrc(&stripped)))
}

async fn fetch_megalobiz(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let search = format!(
        "{MEGALOBIZ_BASE}/searchall?qry={}",
        url_encode(format!("{} {}", ctx.artist, ctx.title).trim())
    );
    let results = lyrics_get(client, &search, LYRICS_TIMEOUT_MS).await?;
    let link = parse_megalobiz_search(&results)?;
    let page = lyrics_get(
        client,
        &format!("{MEGALOBIZ_BASE}{link}"),
        LYRICS_TIMEOUT_MS,
    )
    .await?;
    let lrc = parse_megalobiz_page(&page)?;
    non_empty(Some(parse_lrc(&lrc)))
}

async fn musixmatch_get(client: &reqwest::Client, url: &str) -> Option<String> {
    let res = client
        .get(url)
        .header("User-Agent", MUSIXMATCH_BROWSER_AGENT)
        .header("Accept", "application/json")
        .timeout(Duration::from_millis(8000))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.text().await.ok()
}

async fn scrape_musixmatch_secret(client: &reqwest::Client) -> Option<String> {
    let html = musixmatch_get(client, MUSIXMATCH_SEARCH_PAGE).await?;
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    let script_re =
        SCRIPT.get_or_init(|| Regex::new(r#"(?i)<script[^>]+src=["']([^"']+)["']"#).unwrap());
    static SECRET: OnceLock<Regex> = OnceLock::new();
    let secret_re = SECRET.get_or_init(|| Regex::new(r#"(?i)["']([a-f0-9]{32})["']"#).unwrap());
    for caps in script_re.captures_iter(&html) {
        let src = &caps[1];
        let absolute = if src.starts_with("http") {
            src.to_string()
        } else {
            format!("https://www.musixmatch.com{src}")
        };
        let Some(body) = musixmatch_get(client, &absolute).await else {
            continue;
        };
        if let Some(secret) = secret_re.captures(&body).and_then(|c| c.get(1)) {
            return Some(secret.as_str().to_string());
        }
    }
    None
}

async fn fetch_musixmatch(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let secret = scrape_musixmatch_secret(client).await?;
    let guid = format!(
        "{}-{}",
        std::process::id(),
        crate::parsers::ttml_time(Some("1ms")).unwrap_or(1)
    );
    let token_params = vec![
        ("app_id".to_string(), MUSIXMATCH_APP_ID.to_string()),
        ("guid".to_string(), guid),
    ];
    let token_url = musixmatch_sign_url(
        &format!("{MUSIXMATCH_BASE}/token.get"),
        &token_params,
        &secret,
        None,
    );
    let token_body = musixmatch_get(client, &token_url).await?;
    let token_json = safe_json_parse(&token_body)?;
    let token = token_json
        .pointer("/message/body/user_token")
        .and_then(|v| v.as_str())?
        .to_string();

    let seconds = (ctx.duration_ms / 1000) as i64;
    let title = musixmatch_clean(&ctx.title);
    let artist = musixmatch_clean(&ctx.artist);

    let search = |extra: Vec<(String, String)>| {
        let client = client.clone();
        let secret = secret.clone();
        let token = token.clone();
        async move {
            let mut params = extra;
            params.push(("usertoken".to_string(), token.clone()));
            params.push(("app_id".to_string(), MUSIXMATCH_APP_ID.to_string()));
            let url = musixmatch_sign_url(
                &format!("{MUSIXMATCH_BASE}/track.search"),
                &params,
                &secret,
                None,
            );
            let body = musixmatch_get(&client, &url).await?;
            let json = safe_json_parse(&body)?;
            let list = json.pointer("/message/body/track_list")?.as_array()?;
            Some(
                list.iter()
                    .filter_map(|item| item.get("track").cloned())
                    .collect::<Vec<_>>(),
            )
        }
    };

    let mut candidates = search(vec![
        ("q_track".to_string(), title.clone()),
        ("q_artist".to_string(), artist.clone()),
        ("s_track_rating".to_string(), "desc".to_string()),
    ])
    .await
    .unwrap_or_default();
    if candidates.is_empty() {
        candidates = search(vec![
            (
                "q".to_string(),
                format!("{} {}", artist, title).trim().to_string(),
            ),
            ("s_track_rating".to_string(), "desc".to_string()),
        ])
        .await
        .unwrap_or_default();
    }
    let scored: Vec<(serde_json::Value, i32)> = candidates
        .into_iter()
        .filter(|c| {
            c.get("has_subtitles").and_then(|v| v.as_i64()).unwrap_or(0) != 0
                || c.get("has_richsync").and_then(|v| v.as_i64()).unwrap_or(0) != 0
        })
        .map(|c| {
            let score = score_musixmatch_candidate(
                c.get("track_name").and_then(|v| v.as_str()).unwrap_or(""),
                c.get("artist_name").and_then(|v| v.as_str()).unwrap_or(""),
                c.get("track_length").and_then(|v| v.as_f64()),
                &title,
                &artist,
                seconds,
            );
            (c, score)
        })
        .filter(|(_, score)| *score >= 10)
        .collect();
    let mut scored = scored;
    scored.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let best = scored.first()?.0.clone();
    let track_id = best
        .get("track_id")
        .map(|v| v.to_string())
        .unwrap_or_default();
    if track_id.is_empty() {
        return None;
    }

    if best
        .get("has_richsync")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        != 0
    {
        let params = vec![
            ("track_id".to_string(), track_id.clone()),
            ("usertoken".to_string(), token.clone()),
            ("app_id".to_string(), MUSIXMATCH_APP_ID.to_string()),
        ];
        let url = musixmatch_sign_url(
            &format!("{MUSIXMATCH_BASE}/track.richsync.get"),
            &params,
            &secret,
            None,
        );
        if let Some(body) = musixmatch_get(client, &url).await {
            if let Some(raw) = safe_json_parse(&body).and_then(|j| {
                j.pointer("/message/body/richsync/richsync_body")
                    .and_then(|v| v.as_str().map(|s| s.to_string()))
            }) {
                if let Some(rich_lines) = safe_json_parse(&raw).and_then(|v| v.as_array().cloned())
                {
                    let mut parsed: Vec<LyricsLine> = Vec::new();
                    for line in rich_lines {
                        let start_ms = (line.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0)
                            * 1000.0)
                            .round() as u64;
                        let end_ms = (line.get("te").and_then(|v| v.as_f64()).unwrap_or(0.0)
                            * 1000.0)
                            .round() as u64;
                        let runs: Vec<obsidian_core::lyrics::TimedRun> = line
                            .get("l")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|w| {
                                        let text =
                                            w.get("c").and_then(|v| v.as_str()).unwrap_or("");
                                        if text.is_empty() {
                                            return None;
                                        }
                                        let o = (w.get("o").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                            * 1000.0)
                                            .round()
                                            as u64;
                                        let d = (w.get("d").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                            * 1000.0)
                                            .round()
                                            as u64;
                                        Some(obsidian_core::lyrics::TimedRun {
                                            start_ms: start_ms + o,
                                            end_ms: start_ms + o + d,
                                            raw: text.to_string(),
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let words = words_from_runs(&runs, false);
                        if words.is_empty() {
                            continue;
                        }
                        let text = words
                            .iter()
                            .map(|w| w.text.clone())
                            .collect::<Vec<_>>()
                            .join(" ");
                        parsed.push(LyricsLine {
                            time_ms: start_ms.min(words[0].start_ms),
                            text,
                            words: words.clone(),
                            sung_until_ms: Some(
                                end_ms.max(words.last().map(|w| w.end_ms).unwrap_or(0)),
                            ),
                            translated_text: None,
                            is_background: false,
                        });
                    }
                    parsed.sort_by_key(|l| l.time_ms);
                    let with_gaps = with_instrumental_gaps(&parsed);
                    if !with_gaps.is_empty() {
                        return Some(with_gaps);
                    }
                }
            }
        }
    }
    None
}

async fn fetch_paxsenix_catalog_token(client: &reqwest::Client) -> Option<String> {
    let html = lyrics_get(
        client,
        "https://music.apple.com/us/browse",
        LYRICS_TIMEOUT_MS,
    )
    .await?;
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    let script = SCRIPT
        .get_or_init(|| Regex::new(r#"/assets/index-[^"]+\.js"#).unwrap())
        .find(&html)?
        .as_str()
        .to_string();
    let body = lyrics_get(
        client,
        &format!("https://music.apple.com{script}"),
        LYRICS_TIMEOUT_MS,
    )
    .await?;
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    TOKEN
        .get_or_init(|| {
            Regex::new(r#"(?i)(?:developerToken|jwt)\s*[:=]\s*["']([^"']+)["']"#).unwrap()
        })
        .captures(&body)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn extract_paxsenix_candidates(value: &serde_json::Value) -> Vec<PaxSenixCandidate> {
    let parse_array = |v: &serde_json::Value| -> Vec<PaxSenixCandidate> {
        let arr: Option<&Vec<serde_json::Value>> = if let Some(a) = v.as_array() {
            Some(a)
        } else if let Some(o) = v.as_object() {
            o.get("data")
                .or_else(|| o.get("items"))
                .or_else(|| o.get("tracks"))
                .or_else(|| o.get("candidates"))
                .and_then(|x| x.as_array())
        } else {
            None
        };
        let Some(arr) = arr else { return Vec::new() };
        let mut out = Vec::new();
        for item in arr {
            let Some(o) = item.as_object() else { continue };
            let attrs = o.get("attributes").and_then(|v| v.as_object());
            let id = o
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| attrs.and_then(|a| a.get("id")).and_then(|v| v.as_str()))
                .or_else(|| o.get("trackId").and_then(|v| v.as_str()));
            let Some(id) = id else { continue };
            let title = attrs
                .and_then(|a| a.get("name"))
                .and_then(|v| v.as_str())
                .or_else(|| o.get("name").and_then(|v| v.as_str()))
                .or_else(|| o.get("title").and_then(|v| v.as_str()))
                .or_else(|| attrs.and_then(|a| a.get("title")).and_then(|v| v.as_str()))
                .unwrap_or("")
                .to_string();
            let artist = attrs
                .and_then(|a| a.get("artistName"))
                .and_then(|v| v.as_str())
                .or_else(|| o.get("artistName").and_then(|v| v.as_str()))
                .or_else(|| o.get("artist").and_then(|v| v.as_str()))
                .or_else(|| {
                    o.get("artists")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|x| x.get("name"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("")
                .to_string();
            let dur = attrs
                .and_then(|a| a.get("durationInMillis"))
                .and_then(|v| v.as_i64())
                .or_else(|| o.get("durationInMillis").and_then(|v| v.as_i64()))
                .or_else(|| o.get("duration_ms").and_then(|v| v.as_i64()))
                .or_else(|| {
                    o.get("duration")
                        .and_then(|v| v.as_f64())
                        .map(|v| (v * 1000.0) as i64)
                });
            out.push(PaxSenixCandidate {
                id: id.to_string(),
                title,
                artist,
                duration_ms: dur,
            });
        }
        out
    };
    let direct = parse_array(value);
    if !direct.is_empty() {
        return direct;
    }
    if let Some(o) = value.as_object() {
        for key in ["data", "results", "songs", "tracks", "items", "candidates"] {
            if let Some(v) = o.get(key) {
                let parsed = parse_array(v);
                if !parsed.is_empty() {
                    return parsed;
                }
                if v.is_object() {
                    let nested: Vec<PaxSenixCandidate> = v
                        .as_object()
                        .unwrap()
                        .values()
                        .flat_map(extract_paxsenix_candidates)
                        .collect();
                    if !nested.is_empty() {
                        return nested;
                    }
                }
            }
        }
    }
    Vec::new()
}

async fn fetch_paxsenix(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
    _api_key: Option<&str>,
) -> Option<Vec<LyricsLine>> {
    let token = fetch_paxsenix_catalog_token(client).await?;
    let q = format!(
        "term={}&types=songs&limit=10&l=en-US",
        url_encode(&format!("{} {}", ctx.title, ctx.artist))
    );
    let body = lyrics_get_authorized(
        client,
        &format!("{APPLE_CATALOG_SEARCH}?{q}"),
        &token,
        LYRICS_TIMEOUT_MS,
    )
    .await?;
    let root = safe_json_parse(&body)?;
    let candidates = extract_paxsenix_candidates(&root);
    let mut scored: Vec<(PaxSenixCandidate, i32)> = candidates
        .into_iter()
        .map(|c| {
            let score = score_paxsenix_candidate(&c, &ctx.title, &ctx.artist, ctx.duration_ms);
            (c, score)
        })
        .filter(|(_, score)| *score >= MINIMUM_PAXSENIX_MATCH_SCORE)
        .collect();
    scored.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let best = scored.first()?.0.clone();
    let url = format!(
        "{PAXSENIX_PUBLIC_PROXY}/apple-music/lyrics?id={}&ttml=true",
        url_encode(&best.id)
    );
    let lyrics_body = lyrics_get(client, &url, LYRICS_TIMEOUT_MS).await?;
    parse_paxsenix_response(&lyrics_body)
}

async fn fetch_paxsenix_generic_authenticated(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
    api_key: &str,
) -> Option<Vec<LyricsLine>> {
    let seconds = ctx.duration_ms / 1000;
    let mut q = format!(
        "title={}&artist={}",
        url_encode(&ctx.title),
        url_encode(&ctx.artist)
    );
    if seconds > 0 {
        q.push_str(&format!("&duration={seconds}"));
    }
    let body = lyrics_get_bearer(
        client,
        &format!("{PAXSENIX_API}/lyrics?{q}"),
        api_key,
        15_000,
    )
    .await?;
    parse_paxsenix_response(&body)
}

async fn fetch_paxsenix_spotify(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
    api_key: &str,
) -> Option<Vec<LyricsLine>> {
    fetch_paxsenix_generic_authenticated(client, ctx, api_key).await
}

async fn fetch_paxsenix_musixmatch(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
    api_key: &str,
) -> Option<Vec<LyricsLine>> {
    let seconds = ctx.duration_ms / 1000;
    let url = format!(
        "{PAXSENIX_API}/lyrics/musixmatch?t={}&a={}&d={seconds}",
        url_encode(&ctx.title),
        url_encode(&ctx.artist)
    );
    if let Some(body) = lyrics_get_bearer(client, &url, api_key, 15_000).await {
        if let Some(lines) = parse_paxsenix_response(&body) {
            return Some(lines);
        }
    }
    fetch_paxsenix_generic_authenticated(client, ctx, api_key).await
}

async fn fetch_unison(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let seconds = ctx.duration_ms / 1000;
    let mut q = format!(
        "song={}&artist={}",
        url_encode(&ctx.title),
        url_encode(&ctx.artist)
    );
    if let Some(album) = &ctx.album {
        if !album.trim().is_empty() {
            q.push_str(&format!("&album={}", url_encode(album)));
        }
    }
    if seconds > 0 {
        q.push_str(&format!("&duration={seconds}"));
    }
    let body = lyrics_get(client, &format!("{UNISON_BASE}?{q}"), LYRICS_TIMEOUT_MS).await?;
    let json = safe_json_parse(&body)?;
    parse_unison_response(&json)
}

async fn genius_get(client: &reqwest::Client, url: &str) -> Option<String> {
    let res = client
        .get(url)
        .header("User-Agent", GENIUS_USER_AGENT)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,application/json,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_millis(8000))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.text().await.ok()
}

fn genius_clean_query(text: &str) -> String {
    static DECORATIVE: OnceLock<Regex> = OnceLock::new();
    static NOISE: OnceLock<Regex> = OnceLock::new();
    static PRODUCER: OnceLock<Regex> = OnceLock::new();
    let decorative = DECORATIVE.get_or_init(|| Regex::new(r"[♪♫★☆【】《》「」~_]").unwrap());
    let noise = NOISE.get_or_init(|| {
        Regex::new(r"(?i)\s*[(\[]\s*(?:from|feat\.?|ft\.?|featuring|with|prod\.?|produced by|official|lyrical|video|audio|remix|music video|visualizer|mv|hd|4k|hq|full song)[^)\]]*[)\]]|\s*\b(?:official\s+(?:music\s+)?(?:video|audio)|lyrical(?:\s+video)?|full\s+song|4k\s+video|hd\s+video|music\s+video)\b").unwrap()
    });
    let producer =
        PRODUCER.get_or_init(|| Regex::new(r"(?i)\b(?:prod(?:uced)?\.?(?:\s+by)?)\s+.*$").unwrap());
    let mut cleaned = decorative.replace_all(text, " ").to_string();
    cleaned = noise.replace_all(&cleaned, " ").to_string();
    cleaned = producer.replace_all(&cleaned, " ").to_string();
    let first = cleaned.split(" | ").next().unwrap_or(&cleaned);
    let collapsed = first.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        text.trim().to_string()
    } else {
        collapsed
    }
}

async fn fetch_genius(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    let clean_title = genius_clean_query(&ctx.title);
    let clean_artist = genius_clean_query(&ctx.artist);
    static TITLE_SEP: OnceLock<Regex> = OnceLock::new();
    let title_sep = TITLE_SEP.get_or_init(|| Regex::new(r"\s*[-–—:]\s*").unwrap());
    let title_parts: Vec<&str> = title_sep.split(&clean_title).collect();
    let mut extracted_title = clean_title.clone();
    let mut extracted_artist = clean_artist.clone();
    if title_parts.len() >= 2 {
        let p0 = title_parts[0].trim();
        let p1 = title_parts[1].trim();
        if p0.eq_ignore_ascii_case(&clean_artist) {
            extracted_title = p1.to_string();
        } else if p1.eq_ignore_ascii_case(&clean_artist) {
            extracted_title = p0.to_string();
        } else if !p0.is_empty() && !p1.is_empty() {
            extracted_title = p1.to_string();
        }
        if p0.eq_ignore_ascii_case(&clean_artist) || p1.eq_ignore_ascii_case(&clean_artist) {
            extracted_artist = clean_artist.clone();
        } else if clean_artist.is_empty() {
            extracted_artist = p0.to_string();
        }
    }
    static BRACKETED: OnceLock<Regex> = OnceLock::new();
    let bracketed = BRACKETED.get_or_init(|| Regex::new(r"\s*[(\[].*?[)\]]").unwrap());
    let title_without_brackets = bracketed.replace_all(&extracted_title, " ").to_string();
    let title_without_brackets: String = title_without_brackets
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let mut attempts: Vec<(String, String, String)> = Vec::new();
    if !extracted_artist.is_empty() && !extracted_title.is_empty() {
        attempts.push((
            format!("{} {}", extracted_artist, extracted_title)
                .trim()
                .to_string(),
            extracted_title.clone(),
            extracted_artist.clone(),
        ));
    }
    if !extracted_artist.is_empty()
        && !title_without_brackets.is_empty()
        && title_without_brackets != extracted_title
    {
        attempts.push((
            format!("{} {}", extracted_artist, title_without_brackets)
                .trim()
                .to_string(),
            title_without_brackets.clone(),
            extracted_artist.clone(),
        ));
    }
    if clean_title != extracted_title {
        attempts.push((
            format!("{} {}", clean_artist, clean_title)
                .trim()
                .to_string(),
            clean_title.clone(),
            clean_artist.clone(),
        ));
        attempts.push((
            clean_title.clone(),
            extracted_title.clone(),
            extracted_artist.clone(),
        ));
    }
    if !title_without_brackets.is_empty() {
        attempts.push((
            title_without_brackets.clone(),
            title_without_brackets.clone(),
            extracted_artist.clone(),
        ));
    } else if !extracted_title.is_empty() {
        attempts.push((
            extracted_title.clone(),
            extracted_title.clone(),
            extracted_artist.clone(),
        ));
    }
    let mut seen: HashSet<String> = HashSet::new();
    attempts.retain(|(q, _, _)| seen.insert(q.clone()));

    let mut song_url: Option<String> = None;
    for (query, title, artist) in attempts {
        let search_body = genius_get(
            client,
            &format!(
                "https://genius.com/api/search/multi?q={}",
                url_encode(&query)
            ),
        )
        .await;
        if let Some(search_body) = search_body {
            if let Some(url) = parse_genius_search_url(&search_body, &title, &artist) {
                song_url = Some(url);
                break;
            }
        }
    }
    let song_url = song_url?;
    let html = genius_get(client, &song_url).await?;
    parse_genius_html(&html)
}

async fn fetch_youtube_transcript(
    _client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    static VIDEO_ID: OnceLock<Regex> = OnceLock::new();
    let valid = VIDEO_ID
        .get_or_init(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").unwrap())
        .is_match(&ctx.video_id);
    if !valid {
        return None;
    }
    let tmp = std::env::temp_dir().join(format!(
        "obsidian-subs-{}-{}",
        std::process::id(),
        crate::providers::now_millis()
    ));
    std::fs::create_dir_all(&tmp).ok()?;
    let ytdlp = std::env::var("OBSIDIAN_YTDLP_PATH").unwrap_or_else(|_| "yt-dlp".to_string());
    let output_template = tmp.join("%(id)s.%(ext)s");
    let status = tokio::process::Command::new(&ytdlp)
        .args([
            "--skip-download",
            "--no-warnings",
            "--write-subs",
            "--write-auto-subs",
            "--sub-format",
            "json3",
            "--sub-langs",
            "en.*,en",
            "-o",
        ])
        .arg(&output_template)
        .arg(format!("https://www.youtube.com/watch?v={}", ctx.video_id))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let result = match tokio::time::timeout(Duration::from_secs(10), status).await {
        Ok(Ok(s)) if s.success() => {
            let mut lines = None;
            if let Ok(entries) = std::fs::read_dir(&tmp) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("json3") {
                        if let Ok(body) = std::fs::read_to_string(&path) {
                            lines = parse_youtube_json3_captions(&body);
                            if lines.is_some() {
                                break;
                            }
                        }
                    }
                }
            }
            lines
        }
        _ => None,
    };
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

async fn fetch_youtube_music(
    client: &reqwest::Client,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    const INNERTUBE_KEY: &str = "AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8";
    let context = serde_json::json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": "1.20240101.01.00",
            "hl": "en",
            "gl": "US"
        }
    });
    let body = serde_json::json!({
        "context": context,
        "videoId": ctx.video_id,
    });
    let response = client
        .post(format!(
            "https://music.youtube.com/youtubei/v1/next?key={INNERTUBE_KEY}"
        ))
        .header("User-Agent", LYRICS_AGENT)
        .json(&body)
        .timeout(Duration::from_millis(LYRICS_TIMEOUT_MS))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let json: serde_json::Value = response.json().await.ok()?;
    fn find_shelf_text(value: &serde_json::Value) -> Option<String> {
        match value {
            serde_json::Value::Object(obj) => {
                if let Some(shelf) = obj.get("musicDescriptionShelfRenderer") {
                    if let Some(text) = shelf
                        .get("description")
                        .and_then(|d| d.get("runs"))
                        .and_then(|r| r.as_array())
                    {
                        let joined: String = text
                            .iter()
                            .filter_map(|run| run.get("text").and_then(|t| t.as_str()))
                            .collect();
                        if !joined.trim().is_empty() {
                            return Some(joined);
                        }
                    }
                }
                for v in obj.values() {
                    if let Some(found) = find_shelf_text(v) {
                        return Some(found);
                    }
                }
                None
            }
            serde_json::Value::Array(arr) => arr.iter().find_map(find_shelf_text),
            _ => None,
        }
    }
    if let Some(text) = find_shelf_text(&json) {
        let lines: Vec<LyricsLine> = text
            .split('\n')
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .map(|l| LyricsLine::new(0, l))
            .collect();
        if !lines.is_empty() {
            return Some(lines);
        }
    }
    // Look for a lyrics browse id and request it
    fn find_lyrics_browse_id(value: &serde_json::Value) -> Option<String> {
        match value {
            serde_json::Value::Object(obj) => {
                if let Some(browse_id) = obj.get("browseId").and_then(|v| v.as_str()) {
                    if browse_id.to_lowercase().contains("lyrics") {
                        return Some(browse_id.to_string());
                    }
                }
                if let Some(target) = obj.get("targetId").and_then(|v| v.as_str()) {
                    if target.to_lowercase().contains("lyrics") {
                        if let Some(browse_id) = obj.get("browseId").and_then(|v| v.as_str()) {
                            return Some(browse_id.to_string());
                        }
                    }
                }
                for v in obj.values() {
                    if let Some(found) = find_lyrics_browse_id(v) {
                        return Some(found);
                    }
                }
                None
            }
            serde_json::Value::Array(arr) => arr.iter().find_map(find_lyrics_browse_id),
            _ => None,
        }
    }
    let browse_id = find_lyrics_browse_id(&json)?;
    let browse_body = serde_json::json!({ "context": context, "browseId": browse_id });
    let browse_response = client
        .post(format!(
            "https://music.youtube.com/youtubei/v1/browse?key={INNERTUBE_KEY}"
        ))
        .header("User-Agent", LYRICS_AGENT)
        .json(&browse_body)
        .timeout(Duration::from_millis(LYRICS_TIMEOUT_MS))
        .send()
        .await
        .ok()?;
    if !browse_response.status().is_success() {
        return None;
    }
    let browse_json: serde_json::Value = browse_response.json().await.ok()?;
    let text = find_shelf_text(&browse_json)?;
    let lines: Vec<LyricsLine> = text
        .split('\n')
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| LyricsLine::new(0, l))
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

pub fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

async fn fetch_builtin(
    key: &str,
    client: &reqwest::Client,
    api_key: Option<&str>,
    ctx: &LyricsProviderContext,
) -> Option<Vec<LyricsLine>> {
    match key {
        "LRCLIB" => fetch_lrclib(client, ctx).await,
        "BETTER_LYRICS" => fetch_better_lyrics_endpoint(client, BETTER_LYRICS_BASE, ctx).await,
        "BETTER_LYRICS_PORTATO" => {
            fetch_better_lyrics_endpoint(client, BETTER_LYRICS_PORTATO, ctx).await
        }
        "BINI_LYRICS" => fetch_bini(client, ctx).await,
        "LYRICS_PLUS" => fetch_lyrics_plus(client, ctx).await,
        "LRC_RED" => fetch_lrc_red(client, ctx).await,
        "KUGOU" => fetch_kugou(client, ctx).await,
        "MEGALOBIZ" => fetch_megalobiz(client, ctx).await,
        "MUSIXMATCH" => fetch_musixmatch(client, ctx).await,
        "PAXSENIX" => fetch_paxsenix(client, ctx, api_key).await,
        "PAXSENIX_SPOTIFY" => match api_key {
            Some(k) if !k.is_empty() => fetch_paxsenix_spotify(client, ctx, k).await,
            _ => None,
        },
        "PAXSENIX_MUSIXMATCH" => match api_key {
            Some(k) if !k.is_empty() => fetch_paxsenix_musixmatch(client, ctx, k).await,
            _ => None,
        },
        "UNISON" => fetch_unison(client, ctx).await,
        "GENIUS" => fetch_genius(client, ctx).await,
        "YOUTUBE_TRANSCRIPT" => fetch_youtube_transcript(client, ctx).await,
        "YOUTUBE_MUSIC" => fetch_youtube_music(client, ctx).await,
        _ => None,
    }
}

/// A `LyricsProvider` backed by one of the 16 built-in provider keys.
pub struct BuiltinProvider {
    pub key: String,
    pub http: reqwest::Client,
    pub api_key: Option<String>,
}

impl BuiltinProvider {
    pub fn new(key: impl Into<String>, http: reqwest::Client, api_key: Option<String>) -> Self {
        Self {
            key: key.into(),
            http,
            api_key,
        }
    }
}

#[async_trait]
impl LyricsProvider for BuiltinProvider {
    fn key(&self) -> &str {
        &self.key
    }

    async fn fetch(&self, ctx: &LyricsProviderContext) -> Option<Vec<LyricsLine>> {
        fetch_builtin(&self.key, &self.http, self.api_key.as_deref(), ctx).await
    }
}

pub fn builtin_providers(api_key: Option<String>) -> Vec<std::sync::Arc<dyn LyricsProvider>> {
    let http = reqwest::Client::new();
    obsidian_core::LYRICS_SOURCES
        .iter()
        .map(|def| {
            std::sync::Arc::new(BuiltinProvider::new(def.key, http.clone(), api_key.clone()))
                as std::sync::Arc<dyn LyricsProvider>
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrclib_text_cleaning() {
        assert_eq!(clean_lrclib_text("Song (Official Video) | Album"), "Song");
        assert_eq!(clean_lrclib_text("Song (Remix)"), "Song");
        assert_eq!(clean_lrclib_text("Plain Song"), "Plain Song");
    }

    #[test]
    fn lyrics_plus_response_parses_words_and_lines() {
        let json: serde_json::Value = serde_json::json!({
            "type": "Line",
            "lyrics": [
                {
                    "time": 1000,
                    "duration": 2000,
                    "text": "fallback",
                    "syllabus": [
                        {"time": 1000, "duration": 300, "text": "Hello "},
                        {"time": 1300, "duration": 300, "text": "world"}
                    ]
                },
                {"time": 5000, "duration": 1000, "text": "Second line"}
            ]
        });
        let lines = parse_lyrics_plus_response(&json);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(lines[0].words[0].start_ms, 1000);
        assert_eq!(lines[0].words[0].end_ms, 1300);
        assert_eq!(lines[1].text, "Second line");
        assert_eq!(lines[1].sung_until_ms, Some(6000));
    }

    #[test]
    fn lrc_red_document_url_requires_valid_isrc() {
        assert_eq!(
            lrc_red_document_url(Some("USUG11904206")),
            Some("https://lrc.red/s/USUG11904206.ttml".to_string())
        );
        assert_eq!(
            lrc_red_document_url(Some("usug11904206")),
            Some("https://lrc.red/s/USUG11904206.ttml".to_string())
        );
        assert_eq!(lrc_red_document_url(Some("bad")), None);
        assert_eq!(lrc_red_document_url(None), None);
    }

    #[test]
    fn lrc_red_best_hit_matches_title_version_artist_and_duration() {
        let hits = vec![
            LrcRedHit {
                isrc: Some("USUG11904206".into()),
                title: Some("Blinding Lights".into()),
                artist: Some("The Weeknd".into()),
                duration: Some(200.0),
                ..Default::default()
            },
            LrcRedHit {
                isrc: Some("USUG11904207".into()),
                title: Some("Blinding Lights (Live)".into()),
                artist: Some("The Weeknd".into()),
                duration: Some(201.0),
                ..Default::default()
            },
            LrcRedHit {
                isrc: Some("USUG11904208".into()),
                title: Some("Blinding Lights".into()),
                artist: Some("Other Artist".into()),
                duration: Some(200.0),
                ..Default::default()
            },
        ];
        let best = best_lrc_red_hit(&hits, "Blinding Lights", "The Weeknd", 200_000).unwrap();
        assert_eq!(best.isrc.as_deref(), Some("USUG11904206"));
        // wrong version rejects the live hit
        let best_live =
            best_lrc_red_hit(&hits, "Blinding Lights (Live)", "The Weeknd", 201_000).unwrap();
        assert_eq!(best_live.isrc.as_deref(), Some("USUG11904207"));
        // duration far away rejected
        assert!(best_lrc_red_hit(&hits, "Blinding Lights", "The Weeknd", 230_000).is_none());
        // no artist match
        assert!(best_lrc_red_hit(&hits, "Blinding Lights", "Nobody", 200_000).is_none());
    }

    #[test]
    fn kugou_credit_stripping_and_keyword() {
        let mut lines: Vec<String> = Vec::new();
        lines.push("[00:00.00]作词: Someone".to_string());
        for i in 0..35 {
            lines.push(format!("[00:{:02}.00]Lyric line {i}", i + 1));
        }
        lines.push("[00:40.00]作曲: Someone".to_string());
        let lrc = lines.join("\n");
        let stripped = strip_kugou_credits(&lrc);
        assert!(stripped.starts_with("[00:01.00]Lyric line 0"));
        assert!(stripped.ends_with("[00:35.00]Lyric line 34"));
        assert!(!stripped.contains("作词"));
        assert!(!stripped.contains("作曲"));
        assert_eq!(
            kugou_keyword("Song (Live)", "Artist", Some("Album")),
            "Song - Artist Album"
        );
        assert_eq!(kugou_keyword("Song", "Artist", None), "Song - Artist");
        assert_eq!(kugou_keyword("Song", "Artist", Some("  ")), "Song - Artist");
        assert_eq!(strip_kugou_credits("no stamps"), "");
    }

    #[test]
    fn musixmatch_signing_matches_reference() {
        // Deterministic check of the HMAC-SHA1 signing helper.
        let signed = musixmatch_sign_url(
            "https://apic.musixmatch.com/ws/1.1/token.get",
            &[
                ("app_id".to_string(), "mobile-app-v1.0".to_string()),
                ("guid".to_string(), "1234".to_string()),
            ],
            "0123456789abcdef0123456789abcdef",
            Some("20240101"),
        );
        assert!(signed.contains("app_id=mobile-app-v1.0"));
        assert!(signed.contains("guid=1234"));
        assert!(signed.contains("signature_protocol=sha1"));
        assert!(signed.contains("signature="));
        // different date → different signature
        let signed2 = musixmatch_sign_url(
            "https://apic.musixmatch.com/ws/1.1/token.get",
            &[
                ("app_id".to_string(), "mobile-app-v1.0".to_string()),
                ("guid".to_string(), "1234".to_string()),
            ],
            "0123456789abcdef0123456789abcdef",
            Some("20240102"),
        );
        assert_ne!(signed, signed2);
    }

    #[test]
    fn musixmatch_candidate_scoring() {
        assert!(
            score_musixmatch_candidate(
                "Blinding Lights",
                "The Weeknd",
                Some(200.0),
                "Blinding Lights",
                "The Weeknd",
                200
            ) > score_musixmatch_candidate(
                "Other",
                "Someone",
                Some(10.0),
                "Blinding Lights",
                "The Weeknd",
                200
            )
        );
        assert_eq!(
            score_musixmatch_candidate(
                "Blinding Lights",
                "The Weeknd",
                Some(200.0),
                "Blinding Lights",
                "The Weeknd",
                200
            ),
            130
        );
        assert_eq!(
            score_musixmatch_candidate(
                "Blinding Lights",
                "The Weeknd",
                Some(205.0),
                "Blinding Lights",
                "The Weeknd",
                200
            ),
            120
        );
        assert_eq!(
            score_musixmatch_candidate(
                "Different",
                "Other",
                Some(10.0),
                "Blinding Lights",
                "The Weeknd",
                200
            ),
            -25
        );
    }

    #[test]
    fn paxsenix_api_key_normalization() {
        assert_eq!(normalize_paxsenix_api_key("Bearer abc"), "abc");
        assert_eq!(normalize_paxsenix_api_key("  abc  "), "abc");
        assert_eq!(normalize_paxsenix_api_key("bearer xyz"), "xyz");
        assert_eq!(normalize_paxsenix_api_key(""), "");
    }

    #[test]
    fn paxsenix_candidate_scoring() {
        let c = PaxSenixCandidate {
            id: "1".into(),
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            duration_ms: Some(200_000),
        };
        assert_eq!(
            score_paxsenix_candidate(&c, "Blinding Lights", "The Weeknd", 200_000),
            130
        );
        assert_eq!(
            score_paxsenix_candidate(&c, "Blinding Lights", "The Weeknd", 204_000),
            110
        );
        let wrong = PaxSenixCandidate {
            id: "2".into(),
            title: "Other".into(),
            artist: "Nobody".into(),
            duration_ms: Some(10_000),
        };
        assert_eq!(
            score_paxsenix_candidate(&wrong, "Blinding Lights", "The Weeknd", 200_000),
            -25
        );
    }

    #[test]
    fn unison_response_parses_ttml_lrc_and_plain() {
        let json = serde_json::json!({
            "success": true,
            "data": {"lyrics": "[00:01.00]Line one\n[00:02.00]Line two", "format": "lrc", "syncType": "line"}
        });
        let lines = parse_unison_response(&json).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Line one");
        let json = serde_json::json!({
            "success": true,
            "data": {"lyrics": "Plain one\nPlain two", "format": "txt", "syncType": "plain"}
        });
        let lines = parse_unison_response(&json).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 0);
        let json = serde_json::json!({
            "success": true,
            "data": {"lyrics": "<tt><body><div><p begin=\"00:01.000\" end=\"00:02.000\">Ttml line</p></div></body></tt>", "format": "ttml"}
        });
        assert_eq!(parse_unison_response(&json).unwrap()[0].text, "Ttml line");
        assert!(parse_unison_response(&serde_json::json!({"success": false})).is_none());
    }

    #[test]
    fn genius_parsing_strips_artifacts_and_extracts_lines() {
        assert_eq!(
            strip_genius_artifacts("Hello\nYou might also like\nWorld\nEmbed"),
            "Hello\n\nWorld"
        );
        let lines = genius_text_to_lyric_lines("Line 1\n\nLine 2\n\n\nLine 3");
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].text, "Line 1");
        assert_eq!(lines[1].text, "");
        assert_eq!(lines[2].text, "Line 2");
        let html = r#"<div data-lyrics-container="true">First<br/>Second</div>"#;
        let lines = parse_genius_html(html).unwrap();
        assert_eq!(lines[0].text, "First");
        assert_eq!(lines[1].text, "Second");
        assert!(parse_genius_html("<html></html>").is_none());
    }

    #[test]
    fn genius_search_url_picks_matching_result() {
        let body = serde_json::json!({
            "response": {"sections": [{
                "type": "song",
                "hits": [
                    {"result": {"title": "Blinding Lights", "artist_names": "The Weeknd", "path": "/The-weeknd-blinding-lights-lyrics", "url": "https://genius.com/The-weeknd-blinding-lights-lyrics"}},
                    {"result": {"title": "Blinding Lights (Translation)", "artist_names": "The Weeknd", "path": "/x-translation", "url": "https://genius.com/x-translation"}}
                ]
            }]}
        })
        .to_string();
        assert_eq!(
            parse_genius_search_url(&body, "Blinding Lights", "The Weeknd").as_deref(),
            Some("https://genius.com/The-weeknd-blinding-lights-lyrics")
        );
        assert!(parse_genius_search_url("{}", "a", "b").is_none());
    }

    #[test]
    fn youtube_json3_captions_parse() {
        let body = r#"{"events":[
            {"tStartMs":1000,"dDurationMs":2000,"segs":[{"utf8":"Hello"},{"utf8":" world"}]},
            {"tStartMs":500,"dDurationMs":1000,"segs":[{"utf8":"First\nline"}]},
            {"tStartMs":900}
        ]}"#;
        let lines = parse_youtube_json3_captions(body).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 500);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[1].time_ms, 1000);
        assert_eq!(lines[1].text, "Hello world");
        assert_eq!(lines[1].sung_until_ms, Some(3000));
        assert!(parse_youtube_json3_captions("{}").is_none());
    }

    #[test]
    fn bini_identify_url_and_parse() {
        let url = build_bini_identify_url("Song", "Artist", 180_000, Some("Album"), None);
        assert!(url.starts_with("https://lyrics-api.binimum.org/?"));
        assert!(url.contains("track=Song"));
        assert!(url.contains("artist=Artist"));
        assert!(url.contains("album=Album"));
        assert!(url.contains("duration=180"));
        let url_isrc =
            build_bini_identify_url("Song", "Artist", 180_000, None, Some("USUG11904206"));
        assert_eq!(
            url_isrc,
            "https://lyrics-api.binimum.org/?isrc=USUG11904206"
        );
        let hit = parse_bini_identify(r#"{"results":[{"track_name":"Song","isrc":"USUG11904206","lyricsUrl":"https://x/ttml"}]}"#).unwrap();
        assert_eq!(hit.isrc.as_deref(), Some("USUG11904206"));
        assert_eq!(hit.lyrics_url.as_deref(), Some("https://x/ttml"));
        assert!(parse_bini_identify(r#"{"results":[]}"#).is_none());
    }
}
