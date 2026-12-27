use obsidian_core::{SourceKind, Track};
use obsidian_library::{Library, TrackInput};
use obsidian_sources::{best, queries, TrackTarget, YouTubeClient};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

pub const SPOTIFY_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
pub const PLAYLIST_QUERY_HASH: &str =
    "91d4c2bc3e0cd1bc672281c4f1f59f43ff55ba726ca04a45810d99bd091f3f0e";
pub const DEFAULT_SPOTIFY_WEB_BASE: &str = "https://open.spotify.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpotifyEntityType {
    Playlist,
    Album,
    Track,
}

impl SpotifyEntityType {
    pub fn as_str(&self) -> &'static str {
        match self {
            SpotifyEntityType::Playlist => "playlist",
            SpotifyEntityType::Album => "album",
            SpotifyEntityType::Track => "track",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_lowercase().as_str() {
            "playlist" => Some(SpotifyEntityType::Playlist),
            "album" => Some(SpotifyEntityType::Album),
            "track" => Some(SpotifyEntityType::Track),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotifyTarget {
    pub entity_type: SpotifyEntityType,
    pub id: String,
    pub canonical_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScrapedTrack {
    pub title: String,
    pub artist: String,
    pub all_artists: String,
    pub album: String,
    pub duration_sec: u64,
    pub is_explicit: Option<bool>,
    pub cover_art_url: Option<String>,
    pub spotify_uri: String,
    pub order_index: usize,
    pub isrc: Option<String>,
    pub unavailable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScrapedSpotifyResult {
    pub title: String,
    pub author: Option<String>,
    pub cover_art_url: Option<String>,
    pub target: SpotifyTarget,
    pub tracks: Vec<ScrapedTrack>,
    pub verified_end: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpotifyImportResult {
    Track {
        track: Track,
    },
    Playlist {
        playlist_id: i64,
        name: String,
        total: usize,
        matched: usize,
        skipped: usize,
    },
}

/// Parses a Spotify URI or web URL (with optional intl prefix / embed). Returns `None` if not Spotify.
pub fn parse_spotify_target(raw_input: &str) -> Option<SpotifyTarget> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return None;
    }
    static URI_RE: OnceLock<Regex> = OnceLock::new();
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let uri_re = URI_RE.get_or_init(|| {
        Regex::new(r"(?i)^spotify:(playlist|album|track):([a-zA-Z0-9]{22})$").unwrap()
    });
    let url_re = URL_RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:https?://)?open\.spotify\.com/(?:[a-zA-Z]{2,5}-[a-zA-Z]{2,5}/)?(?:embed/)?(playlist|album|track)/([a-zA-Z0-9]{22})/?(?:[?#].*)?$").unwrap()
    });
    let caps = uri_re
        .captures(trimmed)
        .or_else(|| url_re.captures(trimmed))?;
    let entity_type = SpotifyEntityType::parse(caps.get(1)?.as_str())?;
    let id = caps.get(2)?.as_str().to_string();
    let canonical_url = format!("https://open.spotify.com/{}/{}", entity_type.as_str(), id);
    Some(SpotifyTarget {
        entity_type,
        id,
        canonical_url,
    })
}

pub fn is_spotify_input(raw: &str) -> bool {
    let t = raw.trim();
    static LINK_RE: OnceLock<Regex> = OnceLock::new();
    static ID_RE: OnceLock<Regex> = OnceLock::new();
    let link_re = LINK_RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:https?://)?(?:open\.spotify\.com|spotify\.(?:app\.)?link)/").unwrap()
    });
    let id_re = ID_RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9]+$").unwrap());
    link_re.is_match(t)
        || t.to_lowercase().starts_with("spotify:")
        || (t.chars().count() == 22 && id_re.is_match(t))
}

fn json_text(obj: Option<&Value>, key: &str) -> Option<String> {
    let value = obj?.get(key)?.as_str()?;
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "null" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn nb_space(s: &str) -> String {
    s.replace('\u{00A0}', " ").trim().to_string()
}

pub fn extract_next_data_json(html: &str) -> Option<Value> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?i)<script\b[^>]*\bid=["']__NEXT_DATA__["'][^>]*>([\s\S]*?)</script>"#)
            .unwrap()
    });
    let caps = re.captures(html)?;
    let json_str = caps.get(1)?.as_str().trim();
    if !json_str.starts_with('{') {
        return None;
    }
    serde_json::from_str(json_str).ok()
}

pub fn extract_access_token_regex(html: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#""accessToken"\s*:\s*"([^"]+)""#).unwrap());
    re.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

pub fn extract_session_token(next_data: Option<&Value>, html: &str) -> Option<String> {
    if let Some(token) = next_data
        .and_then(|v| v.pointer("/props/pageProps/state/settings/session/accessToken"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return Some(token);
    }
    extract_access_token_regex(html)
}

fn number_at(obj: Option<&Value>, key: &str) -> Option<f64> {
    obj?.get(key)?.as_f64()
}

/// Port of `parseSpotifyRow`.
pub fn parse_spotify_row(
    row: Option<&Value>,
    index: usize,
    cover: Option<&str>,
    album: Option<&str>,
    fallback_artist: Option<&str>,
) -> ScrapedTrack {
    let item = row;
    let uri = json_text(item, "uri").unwrap_or_default();
    let typ = json_text(item, "__typename").or_else(|| json_text(item, "type"));
    let raw_title = nb_space(
        &json_text(item, "name")
            .or_else(|| json_text(item, "title"))
            .unwrap_or_default(),
    );
    let unavailable = row.is_none()
        || typ
            .as_ref()
            .map(|t| t.to_lowercase() != "track")
            .unwrap_or(false)
        || (!uri.is_empty() && !uri.starts_with("spotify:track:"))
        || raw_title.is_empty();

    let artists_arr: Option<&Vec<Value>> = item.and_then(|i| i.get("artists")).and_then(|a| {
        if a.is_array() {
            a.as_array()
        } else {
            a.get("items").and_then(|x| x.as_array())
        }
    });
    let mut names: Vec<String> = Vec::new();
    if let Some(arr) = artists_arr {
        for a in arr {
            let mut name = json_text(Some(a), "name")
                .or_else(|| json_text(a.get("profile"), "name"))
                .unwrap_or_default();
            name = nb_space(&name);
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let credits = if !names.is_empty() {
        names.join(", ")
    } else {
        nb_space(
            &json_text(item, "subtitle")
                .or_else(|| fallback_artist.map(|s| s.to_string()))
                .unwrap_or_default(),
        )
    };

    let mut duration_ms: f64 = 0.0;
    if let Some(v) = item
        .and_then(|i| i.pointer("/trackDuration/totalMilliseconds"))
        .and_then(|v| v.as_f64())
    {
        duration_ms = v;
    } else if let Some(v) = number_at(item, "duration_ms") {
        duration_ms = v;
    } else if let Some(v) = number_at(item, "duration") {
        duration_ms = v;
    }

    let mut explicit: Option<bool> = None;
    if let Some(v) = item
        .and_then(|i| i.get("isExplicit"))
        .and_then(|v| v.as_bool())
    {
        explicit = Some(v);
    } else if let Some(v) = item
        .and_then(|i| i.get("explicit"))
        .and_then(|v| v.as_bool())
    {
        explicit = Some(v);
    } else if let Some(label) = item
        .and_then(|i| i.pointer("/contentRating/label"))
        .and_then(|v| v.as_str())
    {
        if label == "EXPLICIT" {
            explicit = Some(true);
        } else if label == "CLEAN" {
            explicit = Some(false);
        }
    }

    let disc = item.and_then(|i| i.get("albumOfTrack").or_else(|| i.get("album")));
    let cover_from_item = disc
        .and_then(|d| d.pointer("/coverArt/sources/0/url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            item.and_then(|i| i.pointer("/coverArt/sources/0/url"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        });
    let album_name = nb_space(
        &json_text(disc, "name")
            .or_else(|| album.map(|a| a.to_string()))
            .unwrap_or_default(),
    );
    let artist = names.first().cloned().unwrap_or_else(|| credits.clone());
    let isrc = json_text(item, "isrc").or_else(|| {
        item.and_then(|i| i.get("external_ids"))
            .and_then(|e| e.get("isrc"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });

    ScrapedTrack {
        title: raw_title,
        artist,
        all_artists: credits,
        album: album_name,
        duration_sec: (duration_ms / 1000.0).round() as u64,
        is_explicit: explicit,
        cover_art_url: cover_from_item.or_else(|| cover.map(|s| s.to_string())),
        spotify_uri: uri,
        order_index: index,
        isrc,
        unavailable,
    }
}

/// Port of `parseSpotifyNextData`.
pub fn parse_spotify_next_data(
    target: &SpotifyTarget,
    root: &Value,
) -> Result<ScrapedSpotifyResult, String> {
    let state = root.pointer("/props/pageProps/state");
    let data = state.and_then(|s| s.get("data"));
    let entity = data.and_then(|d| d.get("entity"));
    let raw_title = json_text(entity, "name")
        .or_else(|| json_text(entity, "title"))
        .unwrap_or_else(|| "Untitled".to_string());
    let author = json_text(entity, "subtitle");
    let mut cover_url: Option<String> = None;
    let images = entity
        .and_then(|e| {
            e.get("visualIdentity")
                .or_else(|| data.and_then(|d| d.get("visualIdentity")))
        })
        .and_then(|v| v.get("image"))
        .and_then(|v| v.as_array());
    if let Some(images) = images {
        if !images.is_empty() {
            cover_url = images
                .last()
                .and_then(|i| i.get("url"))
                .or_else(|| images.first().and_then(|i| i.get("url")))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
    }
    let expected_uri = format!("spotify:{}:{}", target.entity_type.as_str(), target.id);
    if let Some(uri) = json_text(entity, "uri") {
        if uri != expected_uri {
            return Err("Incorrect Spotify source.".to_string());
        }
    }
    if target.entity_type == SpotifyEntityType::Track {
        let mut track = parse_spotify_row(entity, 0, cover_url.as_deref(), None, author.as_deref());
        track.spotify_uri = expected_uri;
        return Ok(ScrapedSpotifyResult {
            title: raw_title,
            author,
            cover_art_url: cover_url,
            target: target.clone(),
            tracks: vec![track],
            verified_end: true,
        });
    }
    let alternate = entity.and_then(|e| e.get("tracks"));
    let raw_items: Option<&Vec<Value>> = entity
        .and_then(|e| e.get("trackList"))
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .or_else(|| {
            alternate
                .and_then(|a| a.get("items"))
                .and_then(|v| v.as_array())
        })
        .or_else(|| {
            entity
                .and_then(|e| e.get("trackList"))
                .and_then(|v| v.as_array())
        });
    let Some(raw_items) = raw_items else {
        return Err("Missing Spotify entries".to_string());
    };
    let tracks: Vec<ScrapedTrack> = raw_items
        .iter()
        .enumerate()
        .map(|(i, row_raw)| {
            let row = if row_raw.get("track").map(|v| !v.is_null()).unwrap_or(false) {
                row_raw.get("track")
            } else {
                Some(row_raw)
            };
            let is_album = target.entity_type == SpotifyEntityType::Album;
            parse_spotify_row(
                row,
                i,
                cover_url.as_deref(),
                if is_album {
                    Some(raw_title.as_str())
                } else {
                    None
                },
                if is_album { author.as_deref() } else { None },
            )
        })
        .collect();
    let total: f64 = [
        number_at(entity, "totalCount").unwrap_or(-1.0),
        number_at(entity, "trackCount").unwrap_or(-1.0),
        number_at(entity, "totalTracks").unwrap_or(-1.0),
        number_at(alternate, "total").unwrap_or(-1.0),
    ]
    .into_iter()
    .fold(f64::NEG_INFINITY, f64::max)
    .max(-1.0);
    if tracks.is_empty() && total != 0.0 {
        return Err("Empty Spotify preview".to_string());
    }
    let verified = total == tracks.len() as f64
        && entity
            .and_then(|e| e.get("hasNextPage"))
            .and_then(|v| v.as_bool())
            != Some(true)
        && json_text(alternate, "next").is_none();
    Ok(ScrapedSpotifyResult {
        title: raw_title,
        author,
        cover_art_url: cover_url,
        target: target.clone(),
        tracks,
        verified_end: verified,
    })
}

async fn fetch_html(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let res = client
        .get(url)
        .header("User-Agent", SPOTIFY_USER_AGENT)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    if status == 404 {
        let last = url.split('/').next_back().unwrap_or("");
        return Err(format!("Spotify {last} was not found or is private."));
    }
    if !status.is_success() {
        return Err(format!(
            "Failed to connect to Spotify (HTTP {}).",
            status.as_u16()
        ));
    }
    res.text().await.map_err(|e| e.to_string())
}

async fn fetch_anonymous_embed_token(client: &reqwest::Client, web_base: &str) -> Option<String> {
    let url = format!("{web_base}/get_access_token?reason=transport&productType=embed");
    let res = client
        .get(url)
        .header("User-Agent", SPOTIFY_USER_AGENT)
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .ok()?;
    if res.status().as_u16() != 200 {
        return None;
    }
    let body = res.text().await.ok()?;
    if !body.trim_start().starts_with('{') {
        return None;
    }
    let json: Value = serde_json::from_str(&body).ok()?;
    json.get("accessToken")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn resolve_spotify_target_http(
    client: &reqwest::Client,
    raw_input: &str,
) -> Option<SpotifyTarget> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(direct) = parse_spotify_target(trimmed) {
        return Some(direct);
    }
    static SHORT_RE: OnceLock<Regex> = OnceLock::new();
    let short_re = SHORT_RE.get_or_init(|| Regex::new(r"(?i)spotify\.(?:app\.)?link/").unwrap());
    if !short_re.is_match(trimmed) {
        return None;
    }
    let mut current = if trimmed.to_lowercase().starts_with("http://")
        || trimmed.to_lowercase().starts_with("https://")
    {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .ok()?;
    for _ in 0..5 {
        let parsed = url::Url::parse(&current).ok()?;
        if parsed.scheme() != "https"
            || !matches!(
                parsed.host_str(),
                Some("spotify.link") | Some("spotify.app.link")
            )
            || parsed.port().is_some()
        {
            return None;
        }
        let res = http
            .get(&current)
            .header("User-Agent", SPOTIFY_USER_AGENT)
            .send()
            .await
            .ok()?;
        let status = res.status().as_u16();
        if (300..400).contains(&status) {
            if let Some(loc) = res.headers().get("location").and_then(|v| v.to_str().ok()) {
                let next = parsed.join(loc).ok()?;
                current = next.to_string();
                if let Some(target) = parse_spotify_target(&current) {
                    return Some(target);
                }
                continue;
            }
        }
        return None;
    }
    let _ = client;
    None
}

async fn fetch_playlist_via_graphql(
    client: &reqwest::Client,
    target: &SpotifyTarget,
    token: &str,
    fallback_title: Option<&str>,
    fallback_cover: Option<&str>,
    embed_url: &str,
    web_base: &str,
) -> Result<ScrapedSpotifyResult, String> {
    let mut playlist_title = fallback_title.unwrap_or("Spotify Playlist").to_string();
    let mut cover_url = fallback_cover.map(|s| s.to_string());
    let mut access_token = token.to_string();
    let mut refreshed = false;
    let mut revision: Option<String> = None;
    let mut tracks: Vec<ScrapedTrack> = Vec::new();
    let mut expected: Option<f64> = None;
    let mut seen_entries: std::collections::HashSet<String> = std::collections::HashSet::new();

    loop {
        let offset = tracks.len();
        let variables = serde_json::json!({
            "uri": format!("spotify:playlist:{}", target.id),
            "offset": offset,
            "limit": 100
        })
        .to_string();
        let extensions = serde_json::json!({
            "persistedQuery": {"version": 1, "sha256Hash": PLAYLIST_QUERY_HASH}
        })
        .to_string();
        let query_url = format!(
            "https://api-partner.spotify.com/pathfinder/v1/query?operationName=fetchPlaylist&variables={}&extensions={}",
            url::form_urlencoded::byte_serialize(variables.as_bytes()).collect::<String>(),
            url::form_urlencoded::byte_serialize(extensions.as_bytes()).collect::<String>()
        );
        let mut parsed: Option<Value> = None;
        for attempt in 0..=2 {
            let res = client
                .get(&query_url)
                .header("Authorization", format!("Bearer {access_token}"))
                .header("User-Agent", SPOTIFY_USER_AGENT)
                .timeout(std::time::Duration::from_secs(20))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let code = res.status().as_u16();
            if code == 200 {
                parsed = res.json::<Value>().await.ok();
                break;
            }
            if attempt == 2 {
                break;
            }
            if code == 401 && !refreshed {
                refreshed = true;
                let fresh = match fetch_html(client, embed_url).await {
                    Ok(html) => {
                        let next = extract_next_data_json(&html);
                        extract_session_token(next.as_ref(), &html)
                    }
                    Err(_) => None,
                }
                .or(fetch_anonymous_embed_token(client, web_base).await);
                match fresh {
                    Some(f) if f != access_token => {
                        access_token = f;
                        continue;
                    }
                    _ => break,
                }
            } else if code == 429 || (500..=599).contains(&code) {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                continue;
            } else {
                return Err(format!("Spotify playlist request failed (HTTP {code})."));
            }
        }
        let Some(parsed) = parsed else {
            return Err(format!(
                "Unable to fetch Spotify page at entry {}.",
                offset + 1
            ));
        };
        let playlist = parsed.pointer("/data/playlistV2").cloned();
        let Some(playlist) = playlist else {
            return Err(format!(
                "Unable to fetch Spotify page at entry {}.",
                offset + 1
            ));
        };
        if parsed
            .get("errors")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false)
        {
            return Err("Spotify playlist response was incomplete.".to_string());
        }
        if let Some(uri) = json_text(Some(&playlist), "uri") {
            if uri != format!("spotify:playlist:{}", target.id) {
                return Err("Spotify playlist response was incomplete.".to_string());
            }
        }
        let version = json_text(Some(&playlist), "revisionId");
        if revision.is_some() && revision != version {
            return Err("Playlist changed while importing.".to_string());
        }
        revision = version;
        if let Some(name) = json_text(Some(&playlist), "name") {
            playlist_title = name;
        }
        if let Some(img) = playlist
            .pointer("/images/items/0/sources/0/url")
            .and_then(|v| v.as_str())
        {
            if !img.is_empty() {
                cover_url = Some(img.to_string());
            }
        }
        let Some(content) = playlist.get("content") else {
            return Err("Missing Spotify playlist contents.".to_string());
        };
        let total = content
            .get("totalCount")
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);
        let Some(items) = content.get("items").and_then(|v| v.as_array()) else {
            return Err("Missing Spotify page".to_string());
        };
        let page_offset = content
            .get("offset")
            .and_then(|v| v.as_f64())
            .unwrap_or(offset as f64);
        if page_offset != offset as f64
            || total < 0.0
            || expected.map(|e| e != total).unwrap_or(false)
            || items.len() > (total - offset as f64).max(0.0) as usize
            || (items.is_empty() && (offset as f64) < total)
        {
            return Err("Incomplete or changed Spotify playlist. Try syncing again.".to_string());
        }
        expected = Some(total);
        for (i, row) in items.iter().enumerate() {
            if let Some(uid) = json_text(Some(row), "uid") {
                if !seen_entries.insert(uid) {
                    return Err("Repeated Spotify page".to_string());
                }
            }
            let track = row.pointer("/itemV2/data");
            tracks.push(parse_spotify_row(track, offset + i, None, None, None));
        }
        if tracks.len() as f64 >= total {
            break;
        }
    }
    Ok(ScrapedSpotifyResult {
        title: playlist_title,
        author: Some("Spotify".to_string()),
        cover_art_url: cover_url,
        target: target.clone(),
        tracks,
        verified_end: true,
    })
}

/// Scrapes public metadata + tracks from Spotify anonymously using the given web base URL.
pub async fn scrape_spotify_at(
    client: &reqwest::Client,
    target: &SpotifyTarget,
    web_base: &str,
) -> Result<ScrapedSpotifyResult, String> {
    let embed_url = format!(
        "{web_base}/embed/{}/{}",
        target.entity_type.as_str(),
        target.id
    );
    let html = fetch_html(client, &embed_url).await?;
    let next_data = extract_next_data_json(&html);
    if let Some(next_data) = &next_data {
        match parse_spotify_next_data(target, next_data) {
            Ok(preview) => {
                if preview.verified_end || target.entity_type != SpotifyEntityType::Playlist {
                    return Ok(preview);
                }
                let token = match extract_session_token(Some(next_data), &html) {
                    Some(t) => Some(t),
                    None => fetch_anonymous_embed_token(client, web_base).await,
                };
                let Some(token) = token else {
                    return Ok(preview);
                };
                match fetch_playlist_via_graphql(
                    client,
                    target,
                    &token,
                    Some(&preview.title),
                    preview.cover_art_url.as_deref(),
                    &embed_url,
                    web_base,
                )
                .await
                {
                    Ok(full) => return Ok(full),
                    Err(err) => {
                        if preview.tracks.is_empty() {
                            return Err(err);
                        }
                        return Ok(preview);
                    }
                }
            }
            Err(err) => {
                if target.entity_type == SpotifyEntityType::Track {
                    return Err(err);
                }
            }
        }
    }
    if target.entity_type == SpotifyEntityType::Playlist {
        if let Some(token) = extract_access_token_regex(&html)
            .or(fetch_anonymous_embed_token(client, web_base).await)
        {
            let title =
                Regex::new(r#"(?i)<meta\s+property=["']og:title["']\s+content=["']([^"']+)["']"#)
                    .unwrap()
                    .captures(&html)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().trim().to_string());
            let cover =
                Regex::new(r#"(?i)<meta\s+property=["']og:image["']\s+content=["']([^"']+)["']"#)
                    .unwrap()
                    .captures(&html)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().trim().to_string());
            return fetch_playlist_via_graphql(
                client,
                target,
                &token,
                title.as_deref(),
                cover.as_deref(),
                &embed_url,
                web_base,
            )
            .await;
        }
    }
    Err(format!(
        "Could not retrieve tracks from this Spotify {}. Ensure the link is public and active.",
        target.entity_type.as_str()
    ))
}

/// Scrapes public metadata + tracks from Spotify anonymously.
pub async fn scrape_spotify(
    client: &reqwest::Client,
    target: &SpotifyTarget,
) -> Result<ScrapedSpotifyResult, String> {
    scrape_spotify_at(client, target, DEFAULT_SPOTIFY_WEB_BASE).await
}

/// Finds the best YouTube match for a scraped Spotify track.
pub async fn match_spotify_track_to_youtube(yt: &YouTubeClient, t: &ScrapedTrack) -> Option<Track> {
    let artist = if t.all_artists.trim().is_empty() {
        t.artist.clone()
    } else {
        t.all_artists.clone()
    };
    let target = TrackTarget {
        title: t.title.clone(),
        artist: artist.clone(),
        duration_sec: if t.duration_sec > 0 {
            Some(t.duration_sec as f64)
        } else {
            None
        },
        album: if t.album.is_empty() {
            None
        } else {
            Some(t.album.clone())
        },
        ..Default::default()
    };
    let qs = queries(&target);
    let primary_query = qs
        .first()
        .cloned()
        .unwrap_or_else(|| format!("{} {}", t.title, t.artist).trim().to_string());
    let results = yt.search(&primary_query, 10).await.ok()?;
    if results.is_empty() {
        return None;
    }
    let candidates: Vec<obsidian_sources::SourceCandidate> = results
        .iter()
        .map(|s| obsidian_sources::SourceCandidate {
            track_id: s.track_id.clone(),
            title: s.title.clone(),
            artist: s.artist.clone(),
            album: s.album.clone(),
            duration_sec: s.duration_sec,
            thumbnail_url: s.thumbnail_url.clone(),
            ..Default::default()
        })
        .collect();
    let best_match = best(&candidates, &target, false)?;
    let found = results
        .into_iter()
        .find(|r| r.track_id == best_match.track_id)?;
    let mut track = Track::new(
        SourceKind::YouTube,
        &found.track_id,
        &found.title,
        &found.artist,
    );
    track.album = found.album.or_else(|| {
        if t.album.is_empty() {
            None
        } else {
            Some(t.album.clone())
        }
    });
    track.duration = found
        .duration_sec
        .filter(|d| *d > 0.0)
        .map(std::time::Duration::from_secs_f64);
    track.thumbnail_url = found.thumbnail_url;
    Some(track)
}

/// Imports a Spotify playlist / album (matched to YouTube Music) or resolves a single track.
pub async fn import_spotify_link_at(
    library: &Library,
    yt: &YouTubeClient,
    http: &reqwest::Client,
    raw_input: &str,
    web_base: &str,
) -> Result<SpotifyImportResult, String> {
    let mut target = resolve_spotify_target_http(http, raw_input).await;
    if target.is_none() && raw_input.trim().chars().count() == 22 {
        target = Some(SpotifyTarget {
            entity_type: SpotifyEntityType::Playlist,
            id: raw_input.trim().to_string(),
            canonical_url: format!("https://open.spotify.com/playlist/{}", raw_input.trim()),
        });
    }
    let Some(target) = target else {
        return Err("Could not extract a valid Spotify Playlist, Album, or Track link".to_string());
    };
    let scraped = scrape_spotify_at(http, &target, web_base).await?;
    let playable: Vec<&ScrapedTrack> = scraped.tracks.iter().filter(|t| !t.unavailable).collect();
    if playable.is_empty() {
        return Err("No playable tracks found in that Spotify link".to_string());
    }
    if target.entity_type == SpotifyEntityType::Track {
        let matched = match_spotify_track_to_youtube(yt, playable[0]).await;
        return match matched {
            Some(track) => Ok(SpotifyImportResult::Track { track }),
            None => Err("Could not find this track on YouTube Music".to_string()),
        };
    }
    let mut matched: Vec<Option<Track>> = Vec::with_capacity(playable.len());
    for t in &playable {
        matched.push(match_spotify_track_to_youtube(yt, t).await);
    }
    let ordered: Vec<Track> = matched.into_iter().flatten().collect();
    let skipped = playable.len() - ordered.len();
    if ordered.is_empty() {
        return Err("Could not match any of the Spotify tracks on YouTube Music".to_string());
    }
    let title = if scraped.title.trim().is_empty() {
        "Spotify Playlist".to_string()
    } else {
        scraped.title.clone()
    };
    let tag = format!("spotify:{}:{}", target.entity_type.as_str(), target.id);
    let playlist_id = library
        .create_playlist_full(
            &title,
            false,
            false,
            Some(&tag),
            scraped.cover_art_url.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    let inputs: Vec<TrackInput> = ordered
        .iter()
        .map(|t| TrackInput {
            video_id: t.source_id.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            thumbnail_url: t.thumbnail_url.clone().unwrap_or_default(),
            duration_sec: t.duration.map(|d| d.as_secs_f64()),
            ..Default::default()
        })
        .collect();
    library
        .add_tracks(playlist_id, &inputs)
        .map_err(|e| e.to_string())?;
    Ok(SpotifyImportResult::Playlist {
        playlist_id,
        name: title,
        total: playable.len(),
        matched: ordered.len(),
        skipped,
    })
}

pub async fn import_spotify_link(
    library: &Library,
    yt: &YouTubeClient,
    http: &reqwest::Client,
    raw_input: &str,
) -> Result<SpotifyImportResult, String> {
    import_spotify_link_at(library, yt, http, raw_input, DEFAULT_SPOTIFY_WEB_BASE).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn parses_spotify_uris() {
        assert_eq!(
            parse_spotify_target("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"),
            Some(SpotifyTarget {
                entity_type: SpotifyEntityType::Playlist,
                id: "37i9dQZF1DXcBWIGoYBM5M".into(),
                canonical_url: "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M".into(),
            })
        );
        assert_eq!(
            parse_spotify_target("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
                .unwrap()
                .entity_type,
            SpotifyEntityType::Track
        );
    }

    #[test]
    fn parses_spotify_urls_with_intl_and_embed() {
        assert_eq!(
            parse_spotify_target("https://open.spotify.com/album/6JWc4iAiJ9FjyK0B59ABb4")
                .unwrap()
                .entity_type,
            SpotifyEntityType::Album
        );
        assert_eq!(
            parse_spotify_target(
                "https://open.spotify.com/intl-de/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc"
            )
            .unwrap()
            .id,
            "37i9dQZF1DXcBWIGoYBM5M"
        );
        assert_eq!(
            parse_spotify_target("open.spotify.com/embed/track/4cOdK2wGLETKBW3PvgPWqT")
                .unwrap()
                .entity_type,
            SpotifyEntityType::Track
        );
    }

    #[test]
    fn rejects_invalid_spotify_inputs() {
        assert!(parse_spotify_target("").is_none());
        assert!(
            parse_spotify_target("https://open.spotify.com/artist/0TnOYISbd1XYRBk9myaseg")
                .is_none()
        );
        assert!(
            parse_spotify_target("https://example.com/playlist/37i9dQZF1DXcBWIGoYBM5M").is_none()
        );
        assert!(parse_spotify_target("spotify:playlist:short").is_none());
    }

    #[test]
    fn detects_spotify_input() {
        assert!(is_spotify_input(
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"
        ));
        assert!(is_spotify_input("spotify:album:6JWc4iAiJ9FjyK0B59ABb4"));
        assert!(is_spotify_input("https://spotify.link/abc"));
        assert!(is_spotify_input("37i9dQZF1DXcBWIGoYBM5M"));
        assert!(!is_spotify_input("https://youtube.com/playlist?list=PL123"));
    }

    const HTML_FIXTURE: &str = r#"<html><head><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"uri":"spotify:playlist:37i9dQZF1DXcBWIGoYBM5M","name":"My Spotify Playlist","trackList":[{"track":{"uri":"spotify:track:4cOdK2wGLETKBW3PvgPWqT","name":"Blinding Lights","artists":[{"name":"The Weeknd"}],"duration_ms":200040,"albumOfTrack":{"name":"After Hours"}}}]}}}}}}</script></head></html>"#;

    #[test]
    fn extracts_next_data_json() {
        let json = extract_next_data_json(HTML_FIXTURE).unwrap();
        assert_eq!(
            json.pointer("/props/pageProps/state/data/entity/name")
                .and_then(|v| v.as_str()),
            Some("My Spotify Playlist")
        );
        assert!(extract_next_data_json("<html>no next data</html>").is_none());
        assert!(extract_next_data_json(r#"<script id="__NEXT_DATA__">[]</script>"#).is_none());
    }

    #[test]
    fn parses_playlist_entity_from_next_data() {
        let target = parse_spotify_target("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M").unwrap();
        let root = extract_next_data_json(HTML_FIXTURE).unwrap();
        let parsed = parse_spotify_next_data(&target, &root).unwrap();
        assert_eq!(parsed.title, "My Spotify Playlist");
        assert_eq!(parsed.tracks.len(), 1);
        assert_eq!(parsed.tracks[0].title, "Blinding Lights");
        assert_eq!(parsed.tracks[0].artist, "The Weeknd");
        assert_eq!(parsed.tracks[0].album, "After Hours");
        assert_eq!(parsed.tracks[0].duration_sec, 200);
        assert!(!parsed.tracks[0].unavailable);
    }

    #[test]
    fn parses_track_entity_with_artist_fallback() {
        let target = parse_spotify_target("spotify:track:4cOdK2wGLETKBW3PvgPWqT").unwrap();
        let root: Value = serde_json::json!({
            "props": {"pageProps": {"state": {"data": {"entity": {
                "uri": "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
                "name": "Blinding Lights",
                "subtitle": "The Weeknd",
                "duration_ms": 200040
            }}}}}
        });
        let parsed = parse_spotify_next_data(&target, &root).unwrap();
        assert_eq!(parsed.title, "Blinding Lights");
        assert_eq!(parsed.tracks.len(), 1);
        assert_eq!(parsed.tracks[0].artist, "The Weeknd");
        assert_eq!(parsed.tracks[0].duration_sec, 200);
    }

    #[test]
    fn parse_spotify_row_handles_objects_arrays_explicit_and_unavailable() {
        let row_json = serde_json::json!({
            "uri": "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
            "__typename": "Track",
            "name": "Song",
            "artists": {"items": [{"profile": {"name": "Artist A"}}, {"name": "Artist B"}]},
            "trackDuration": {"totalMilliseconds": 185000},
            "contentRating": {"label": "EXPLICIT"},
            "albumOfTrack": {"name": "Album", "coverArt": {"sources": [{"url": "https://img/cover.jpg"}]}}
        });
        let row = parse_spotify_row(Some(&row_json), 0, None, None, None);
        assert_eq!(row.title, "Song");
        assert_eq!(row.artist, "Artist A");
        assert_eq!(row.all_artists, "Artist A, Artist B");
        assert_eq!(row.album, "Album");
        assert_eq!(row.duration_sec, 185);
        assert_eq!(row.is_explicit, Some(true));
        assert_eq!(row.cover_art_url.as_deref(), Some("https://img/cover.jpg"));
        assert!(!row.unavailable);
        let bad_json = serde_json::json!({"__typename": "Episodes", "uri": "spotify:episode:1", "name": "Episode"});
        assert!(parse_spotify_row(Some(&bad_json), 0, None, None, None).unavailable);
        assert!(parse_spotify_row(None, 0, None, None, None).unavailable);
    }

    #[test]
    fn extracts_tokens_from_next_data_or_html() {
        assert_eq!(
            extract_access_token_regex(r#"..."accessToken":"abc123"..."#).as_deref(),
            Some("abc123")
        );
        let next: Value = serde_json::json!({
            "props": {"pageProps": {"state": {"settings": {"session": {"accessToken": "tok"}}}}}
        });
        assert_eq!(
            extract_session_token(Some(&next), "").as_deref(),
            Some("tok")
        );
        assert_eq!(
            extract_session_token(None, r#""accessToken":"fromHtml""#).as_deref(),
            Some("fromHtml")
        );
        assert!(extract_session_token(None, "nothing").is_none());
    }

    #[test]
    fn keeps_android_constants() {
        assert_eq!(
            PLAYLIST_QUERY_HASH,
            "91d4c2bc3e0cd1bc672281c4f1f59f43ff55ba726ca04a45810d99bd091f3f0e"
        );
        assert!(SPOTIFY_USER_AGENT.contains("Mozilla/5.0"));
    }

    #[tokio::test]
    async fn scrapes_and_imports_spotify_playlist_with_mock_server() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let html = r#"<html><head><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"uri":"spotify:playlist:37i9dQZF1DXcBWIGoYBM5M","name":"Mock Spotify Playlist","totalCount":1,"trackList":[{"track":{"uri":"spotify:track:4cOdK2wGLETKBW3PvgPWqT","name":"Blinding Lights","artists":[{"name":"The Weeknd"}],"duration_ms":200040,"albumOfTrack":{"name":"After Hours"}}}]}}}}}}</script></head></html>"#.to_string();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let html = html.clone();
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = [0u8; 4096];
                    let _ = socket.read(&mut buf).await;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(), html
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ytdlp");
        std::fs::write(
            &script,
            r#"#!/bin/sh
echo '{"entries":[{"id":"dQw4w9WgXcQ","title":"Blinding Lights","uploader":"The Weeknd","duration":200}]}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let library = Library::open_in_memory().unwrap();
        let yt = YouTubeClient::new(script.to_string_lossy().to_string());
        let http = reqwest::Client::new();
        let web_base = format!("http://{addr}");
        let target =
            parse_spotify_target("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M")
                .unwrap();
        let scraped = scrape_spotify_at(&http, &target, &web_base).await.unwrap();
        assert_eq!(scraped.title, "Mock Spotify Playlist");
        assert_eq!(scraped.tracks.len(), 1);
        assert!(scraped.verified_end);

        let result = import_spotify_link_at(
            &library,
            &yt,
            &http,
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            &web_base,
        )
        .await
        .unwrap();
        server.abort();
        match result {
            SpotifyImportResult::Playlist {
                playlist_id,
                name,
                total,
                matched,
                skipped,
            } => {
                assert_eq!(name, "Mock Spotify Playlist");
                assert_eq!(total, 1);
                assert_eq!(matched, 1);
                assert_eq!(skipped, 0);
                let playlist = library.get_playlist(playlist_id).unwrap().unwrap();
                assert_eq!(
                    playlist.spotify_playlist_id.as_deref(),
                    Some("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M")
                );
                let tracks = library.list_tracks(playlist_id).unwrap();
                assert_eq!(tracks[0].video_id, "dQw4w9WgXcQ");
                assert_eq!(tracks[0].title, "Blinding Lights");
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
