use crate::types::{
    MusicSource, SourceCandidate, SourceHealthResult, SourceStream, StreamFormat, StreamRequest,
};
use crate::util::{encode_uri_component, now_ms};
use async_trait::async_trait;
use base64::Engine;
use obsidian_core::{Settings, SourceKind};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const TIER_LOSSLESS: &str = "lossless";
pub const TIER_HIGH: &str = "high";
pub const TIER_LOW: &str = "low";
pub const QUALITY_KEY: &str = "quality";
pub const ATMOS_KEY: &str = "atmos";
const ADDON_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const ADDON_IDENTIFY_UA: &str = "Obsidian/1.0";

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AddonProtocol {
    #[serde(rename = "REST")]
    #[default]
    Rest,
    #[serde(rename = "OPENSUBSONIC")]
    OpenSubsonic,
    #[serde(rename = "JELLYFIN")]
    Jellyfin,
}

impl AddonProtocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            AddonProtocol::Rest => "REST",
            AddonProtocol::OpenSubsonic => "OPENSUBSONIC",
            AddonProtocol::Jellyfin => "JELLYFIN",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AddonSetting {
    pub key: String,
    #[serde(default)]
    pub default_value: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AddonManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default)]
    pub settings: Vec<AddonSetting>,
    #[serde(default)]
    pub downloads_allowed: bool,
    #[serde(default)]
    pub requires_lossless_output: bool,
    #[serde(default)]
    pub protocol: AddonProtocol,
    #[serde(default)]
    pub capabilities_lossless: bool,
    #[serde(default)]
    pub capabilities_hi_res: bool,
    #[serde(default)]
    pub capabilities_dolby_atmos: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceConfig {
    pub id: String,
    #[serde(skip, default = "default_addon_kind")]
    pub kind: SourceKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub allow_downloads: bool,
    #[serde(default)]
    pub check_valid_lossless: bool,
    #[serde(default)]
    pub supports_lossless: bool,
    #[serde(default)]
    pub supports_hi_res: bool,
    #[serde(default)]
    pub supports_dolby_atmos: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_headers: BTreeMap<String, String>,
}

fn default_addon_kind() -> SourceKind {
    SourceKind::Addon
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: SourceKind::Addon,
            label: String::new(),
            base_url: String::new(),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: false,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            custom_headers: BTreeMap::new(),
        }
    }
}

fn generate_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    format!(
        "addon-{}-{}",
        now_ms(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

pub fn parse_addon_configs(settings: &Settings) -> Vec<SourceConfig> {
    let raw = settings.str("addon_sources_json");
    let Ok(value) = serde_json::from_str::<Value>(if raw.trim().is_empty() { "[]" } else { raw })
    else {
        return Vec::new();
    };
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let headers: BTreeMap<String, String> = obj
            .get("customHeaders")
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| {
                        let key = k.trim();
                        let val = v.as_str().unwrap_or("").trim();
                        if key.is_empty() || val.is_empty() {
                            None
                        } else {
                            Some((key.to_string(), val.to_string()))
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(generate_id);
        let enabled = obj
            .get("enabled")
            .map(|v| v.as_bool().unwrap_or(true))
            .unwrap_or(true);
        let allow_downloads = obj
            .get("allowDownloads")
            .map(|v| v.as_bool().unwrap_or(true))
            .unwrap_or(true);
        let check_valid_lossless = obj
            .get("checkValidLossless")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let supports_lossless = obj
            .get("supportsLossless")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let supports_hi_res = obj
            .get("supportsHiRes")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let supports_dolby_atmos = obj
            .get("supportsDolbyAtmos")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        out.push(SourceConfig {
            id,
            kind: SourceKind::Addon,
            label: obj
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            base_url: obj
                .get("baseUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            enabled,
            allow_downloads,
            check_valid_lossless,
            supports_lossless,
            supports_hi_res,
            supports_dolby_atmos,
            custom_headers: headers,
        });
    }
    out
}

pub fn serialize_addon_configs(configs: &[SourceConfig]) -> String {
    serde_json::to_string(configs).unwrap_or_else(|_| "[]".to_string())
}

pub fn normalize_base(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let no_query = trimmed.split('?').next().unwrap_or(trimmed);
    let no_slash = no_query.trim_end_matches('/');
    let re = Regex::new(r"(?i)/manifest\.json$").expect("valid regex");
    re.replace(no_slash, "").trim_end_matches('/').to_string()
}

pub fn normalize_stored_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let clean_base = normalize_base(trimmed);
    let query = trimmed.split_once('?').map(|(_, q)| q.trim()).unwrap_or("");
    if !query.is_empty() && !clean_base.is_empty() {
        format!("{clean_base}?{query}")
    } else {
        clean_base
    }
}

pub fn manifest_url(base: &str) -> String {
    format!("{base}/manifest.json")
}

pub fn is_manifest_url(url: Option<&str>) -> bool {
    let Some(url) = url else { return false };
    let lower = url.to_lowercase();
    lower.starts_with("data:application/dash")
        || lower.starts_with("data:application/vnd.apple.mpegurl")
        || Regex::new(r"\.m3u8(\?|$)").unwrap().is_match(&lower)
        || Regex::new(r"\.mpd(\?|$)").unwrap().is_match(&lower)
}

pub fn extract_addon_error_message(json: &Value) -> Option<String> {
    if let Some(err) = json.get("error") {
        if let Some(s) = err.as_str() {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        } else if let Some(obj) = err.as_object() {
            let msg = obj
                .get("message")
                .or_else(|| obj.get("msg"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if !msg.is_empty() {
                return Some(msg.to_string());
            }
        }
    }
    let status_error = json
        .get("status")
        .and_then(|v| v.as_str())
        .map(|s| s.eq_ignore_ascii_case("error"))
        .unwrap_or(false)
        || json.get("success").and_then(|v| v.as_bool()) == Some(false);
    if status_error {
        let msg = json
            .get("message")
            .or_else(|| json.get("reason"))
            .or_else(|| json.get("detail"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !msg.is_empty() {
            return Some(msg.to_string());
        }
        return Some("The addon reported an error".to_string());
    }
    None
}

fn opt_flexible_bool(json: &Value, key: &str, default: bool) -> bool {
    match json.get(key) {
        None | Some(Value::Null) => default,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default,
        },
        _ => default,
    }
}

pub fn manifest_display_name(m: Option<&AddonManifest>) -> String {
    match m {
        None => String::new(),
        Some(m) => {
            let name = m.name.trim();
            if name.is_empty() {
                m.id.clone()
            } else {
                name.to_string()
            }
        }
    }
}

pub fn manifest_is_playable(m: Option<&AddonManifest>) -> bool {
    let Some(m) = m else { return true };
    m.resources.is_empty() || m.resources.iter().any(|r| r.eq_ignore_ascii_case("search"))
}

fn addon_atmos_hint() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)atmos|dolby|eac3[_-]?joc|e-?ac-?3|ec-?3|ac-?4|ac4|joc|dd\+|ddp|true-?hd|360\s*ra|spatial").unwrap()
    })
}

fn addon_lossless_quality_hint() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)hi[_-]?res|hires|24[_-]?bit|lossless|studio[_\s-]?master|master[_\s-]?quality",
        )
        .unwrap()
    })
}

fn addon_hi_res_quality_hint() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)hi[_-]?res|hires|24[_-]?bit|studio[_\s-]?master|master[_\s-]?quality")
            .unwrap()
    })
}

pub fn manifest_supports_dolby_atmos(m: &AddonManifest) -> bool {
    if m.capabilities_dolby_atmos {
        return true;
    }
    if let Some(atmos_setting) = m
        .settings
        .iter()
        .find(|s| s.key.eq_ignore_ascii_case("atmos"))
    {
        let disabled = ["off", "false", "0", "no", "none", "never", "disabled"];
        let has_active_opt = atmos_setting
            .options
            .iter()
            .any(|o| !disabled.contains(&o.trim().to_lowercase().as_str()));
        let default_active = atmos_setting
            .default_value
            .as_ref()
            .map(|v| !disabled.contains(&v.trim().to_lowercase().as_str()))
            .unwrap_or(false);
        if has_active_opt || default_active || atmos_setting.options.is_empty() {
            return true;
        }
    }
    if let Some(quality_setting) = m
        .settings
        .iter()
        .find(|s| s.key.eq_ignore_ascii_case("quality"))
    {
        let mut all: Vec<String> = quality_setting.options.clone();
        if let Some(def) = &quality_setting.default_value {
            if !def.is_empty() {
                all.push(def.clone());
            }
        }
        if all.iter().any(|opt| addon_atmos_hint().is_match(opt)) {
            return true;
        }
    }
    false
}

pub fn manifest_supports_hi_res(m: &AddonManifest) -> bool {
    if m.capabilities_hi_res {
        return true;
    }
    let Some(quality_setting) = m
        .settings
        .iter()
        .find(|s| s.key.eq_ignore_ascii_case("quality"))
    else {
        return false;
    };
    let mut all: Vec<String> = quality_setting.options.clone();
    if let Some(def) = &quality_setting.default_value {
        all.push(def.clone());
    }
    all.iter().any(|opt| {
        let trimmed = opt.trim();
        addon_hi_res_quality_hint().is_match(trimmed)
            || trimmed.eq_ignore_ascii_case("max")
            || trimmed.eq_ignore_ascii_case("master")
    })
}

pub fn manifest_supports_lossless(m: &AddonManifest) -> bool {
    if m.capabilities_lossless || m.requires_lossless_output || manifest_supports_hi_res(m) {
        return true;
    }
    if matches!(
        m.protocol,
        AddonProtocol::OpenSubsonic | AddonProtocol::Jellyfin
    ) {
        return true;
    }
    let Some(quality_setting) = m
        .settings
        .iter()
        .find(|s| s.key.eq_ignore_ascii_case("quality"))
    else {
        return false;
    };
    let mut all: Vec<String> = quality_setting.options.clone();
    if let Some(def) = &quality_setting.default_value {
        all.push(def.clone());
    }
    let lossless_re = Regex::new(r"(?i)flac|alac|wav|aiff|lossless").unwrap();
    all.iter()
        .any(|opt| addon_lossless_quality_hint().is_match(opt) || lossless_re.is_match(opt))
}

/// Port of `addonManifestFromJson`: handles REST manifests, OpenSubsonic pings and Jellyfin public info.
pub fn addon_manifest_from_json(json: &Value) -> AddonManifest {
    if let Some(subsonic) = json.get("subsonic-response").and_then(|v| v.as_object()) {
        let status = subsonic
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if status.eq_ignore_ascii_case("ok") {
            let server_type = subsonic
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("OpenSubsonic")
                .trim()
                .to_string();
            let server_type = if server_type.is_empty() {
                "OpenSubsonic".to_string()
            } else {
                server_type
            };
            let ver = subsonic
                .get("serverVersion")
                .or_else(|| subsonic.get("version"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            return AddonManifest {
                id: server_type.to_lowercase(),
                name: server_type,
                version: ver,
                resources: vec!["search".into(), "stream".into()],
                settings: Vec::new(),
                downloads_allowed: true,
                requires_lossless_output: false,
                protocol: AddonProtocol::OpenSubsonic,
                capabilities_lossless: false,
                capabilities_hi_res: false,
                capabilities_dolby_atmos: false,
            };
        }
    }
    if json.get("ServerName").is_some() && json.get("Id").is_some() && json.get("Version").is_some()
    {
        let name = json
            .get("ServerName")
            .and_then(|v| v.as_str())
            .unwrap_or("Jellyfin")
            .trim();
        let name = if name.is_empty() { "Jellyfin" } else { name };
        return AddonManifest {
            id: json
                .get("Id")
                .and_then(|v| v.as_str())
                .unwrap_or("jellyfin")
                .to_string(),
            name: name.to_string(),
            version: json
                .get("Version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            resources: vec!["search".into(), "stream".into()],
            settings: Vec::new(),
            downloads_allowed: true,
            requires_lossless_output: false,
            protocol: AddonProtocol::Jellyfin,
            capabilities_lossless: false,
            capabilities_hi_res: false,
            capabilities_dolby_atmos: false,
        };
    }

    let mut resources: Vec<String> = Vec::new();
    if let Some(arr) = json.get("resources").and_then(|v| v.as_array()) {
        for r in arr {
            resources.push(match r {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });
        }
    }
    if resources.is_empty() {
        if let Some(cap_obj) = json
            .get("capabilities")
            .and_then(|v| v.as_object())
            .or_else(|| json.get("endpoints").and_then(|v| v.as_object()))
        {
            if cap_obj
                .get("search")
                .map(|v| !v.is_null() && v != &Value::Bool(false))
                .unwrap_or(false)
            {
                resources.push("search".into());
            }
            if cap_obj
                .get("stream")
                .map(|v| !v.is_null() && v != &Value::Bool(false))
                .unwrap_or(false)
            {
                resources.push("stream".into());
            }
        }
    }

    let mut settings: Vec<AddonSetting> = Vec::new();
    if let Some(arr) = json.get("settings").and_then(|v| v.as_array()) {
        for s_obj in arr {
            let Some(obj) = s_obj.as_object() else {
                continue;
            };
            let key = obj
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if key.is_empty() {
                continue;
            }
            let default_value = obj
                .get("default")
                .and_then(|v| match v {
                    Value::Null => None,
                    Value::String(s) => Some(s.trim().to_string()),
                    other => Some(other.to_string()),
                })
                .filter(|s| !s.is_empty());
            let mut options = Vec::new();
            if let Some(opts) = obj.get("options").and_then(|v| v.as_array()) {
                for opt in opts {
                    let v = match opt {
                        Value::Object(o) => o
                            .get("value")
                            .map(|x| match x {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            })
                            .unwrap_or_default(),
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    if !v.trim().is_empty() {
                        options.push(v);
                    }
                }
            }
            settings.push(AddonSetting {
                key,
                default_value,
                options,
            });
        }
    }

    let cap_obj = json.get("capabilities").and_then(|v| v.as_object());
    let cap_downloads = if json
        .get("allowDownloads")
        .map(|v| !v.is_null())
        .unwrap_or(false)
    {
        opt_flexible_bool(json, "allowDownloads", true)
    } else if json.get("downloads").map(|v| !v.is_null()).unwrap_or(false) {
        opt_flexible_bool(json, "downloads", true)
    } else if cap_obj
        .map(|c| {
            c.get("allowDownloads")
                .map(|v| !v.is_null())
                .unwrap_or(false)
        })
        .unwrap_or(false)
    {
        opt_flexible_bool(json.get("capabilities").unwrap(), "allowDownloads", true)
    } else if cap_obj
        .map(|c| c.get("downloads").map(|v| !v.is_null()).unwrap_or(false))
        .unwrap_or(false)
    {
        opt_flexible_bool(json.get("capabilities").unwrap(), "downloads", true)
    } else {
        true
    };
    let cap_lossless = opt_flexible_bool(json, "lossless", false)
        || cap_obj
            .map(|_c| opt_flexible_bool(json.get("capabilities").unwrap(), "lossless", false))
            .unwrap_or(false);
    let cap_hi_res = opt_flexible_bool(json, "hiRes", false)
        || opt_flexible_bool(json, "hi_res", false)
        || cap_obj
            .map(|_c| {
                opt_flexible_bool(json.get("capabilities").unwrap(), "hiRes", false)
                    || opt_flexible_bool(json.get("capabilities").unwrap(), "hi_res", false)
            })
            .unwrap_or(false);
    let cap_atmos = opt_flexible_bool(json, "atmos", false)
        || opt_flexible_bool(json, "dolbyAtmos", false)
        || opt_flexible_bool(json, "dolby_atmos", false)
        || cap_obj
            .map(|_c| {
                opt_flexible_bool(json.get("capabilities").unwrap(), "atmos", false)
                    || opt_flexible_bool(json.get("capabilities").unwrap(), "dolbyAtmos", false)
                    || opt_flexible_bool(json.get("capabilities").unwrap(), "dolby_atmos", false)
            })
            .unwrap_or(false);

    AddonManifest {
        id: json
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        name: json
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        version: json
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        resources,
        settings,
        downloads_allowed: cap_downloads,
        requires_lossless_output: opt_flexible_bool(json, "checkValidLossless", false),
        protocol: AddonProtocol::Rest,
        capabilities_lossless: cap_lossless,
        capabilities_hi_res: cap_hi_res,
        capabilities_dolby_atmos: cap_atmos,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AddonTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: Option<f64>,
    pub artwork_url: Option<String>,
    pub format: String,
    pub audio_quality: String,
    pub stream_url: Option<String>,
    pub is_dolby_atmos: bool,
    pub isrc: Option<String>,
}

fn opt_non_blank_string(json: &Value, keys: &[&str]) -> String {
    for key in keys {
        let Some(value) = json.get(key) else { continue };
        match value {
            Value::Null => {}
            Value::String(s) => {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
            Value::Number(n) => return n.to_string(),
            _ => {}
        }
    }
    String::new()
}

fn extract_name_field(json: &Value, keys: &[&str]) -> String {
    for key in keys {
        let Some(raw) = json.get(key) else { continue };
        match raw {
            Value::Null => {}
            Value::String(s) => {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
            Value::Array(arr) => {
                let mut names = Vec::new();
                for el in arr {
                    match el {
                        Value::String(s) => {
                            if !s.trim().is_empty() {
                                names.push(s.trim().to_string());
                            }
                        }
                        Value::Object(_) => {
                            let n = opt_non_blank_string(el, &["name", "title", "Name"]);
                            if !n.is_empty() {
                                names.push(n);
                            }
                        }
                        _ => {}
                    }
                }
                if !names.is_empty() {
                    return names.join(", ");
                }
            }
            Value::Object(_) => {
                let n = opt_non_blank_string(raw, &["name", "title", "artistName", "Name"]);
                if !n.is_empty() {
                    return n;
                }
            }
            _ => {}
        }
    }
    String::new()
}

pub fn addon_track_is_hi_res(t: &AddonTrack) -> bool {
    if t.is_dolby_atmos {
        return false;
    }
    let hay = format!("{} {}", t.format, t.audio_quality);
    let q = t.audio_quality.trim().to_lowercase();
    addon_hi_res_quality_hint().is_match(&hay) || q == "max" || q == "master"
}

pub fn addon_track_is_lossless(t: &AddonTrack) -> bool {
    if t.is_dolby_atmos {
        return false;
    }
    if addon_track_is_hi_res(t) {
        return true;
    }
    let re = Regex::new(r"(?i)flac|alac|wav|aiff|pcm|lpcm|lossless").unwrap();
    re.is_match(&t.format)
        || re.is_match(&t.audio_quality)
        || addon_lossless_quality_hint().is_match(&format!("{} {}", t.format, t.audio_quality))
}

pub fn addon_track_from_json(json: &Value) -> AddonTrack {
    let num = |key: &str| -> f64 {
        json.get(key)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0)
    };
    let dur_ms = num("durationMs").max(num("duration_ms"));
    let run_time_ticks = num("RunTimeTicks");
    let dur_sec_field = num("duration")
        .max(num("durationSec"))
        .max(num("duration_sec"))
        .max(num("length"));
    let duration_sec = if dur_ms > 0.0 {
        Some((dur_ms / 1000.0).floor().max(1.0))
    } else if run_time_ticks > 0.0 {
        Some((run_time_ticks / 10_000_000.0).floor().max(1.0))
    } else if dur_sec_field > 0.0 {
        Some(dur_sec_field.floor().max(1.0))
    } else {
        None
    };

    let fmt = opt_non_blank_string(
        json,
        &["format", "suffix", "codec", "container", "Container"],
    );
    let quality = opt_non_blank_string(json, &["audioQuality", "quality", "bitRate", "bitrate"]);
    let audio_mode = opt_non_blank_string(json, &["audioMode", "channelLayout"]);
    let mut tag_hints: Vec<String> = Vec::new();
    if let Some(arr) = json
        .pointer("/mediaMetadata/tags")
        .and_then(|v| v.as_array())
    {
        for t in arr {
            let s = t.as_str().unwrap_or("").trim();
            if !s.is_empty() {
                tag_hints.push(s.to_string());
            }
        }
    }
    if let Some(arr) = json.get("tags").and_then(|v| v.as_array()) {
        for t in arr {
            let s = t.as_str().unwrap_or("").trim();
            if !s.is_empty() {
                tag_hints.push(s.to_string());
            }
        }
    }
    let tag_hint_str = tag_hints.join(" ");
    let atmos = json.get("atmos").and_then(|v| v.as_bool()) == Some(true)
        || json.get("isDolbyAtmos").and_then(|v| v.as_bool()) == Some(true)
        || addon_atmos_hint().is_match(&format!("{fmt} {quality} {audio_mode} {tag_hint_str}"));

    AddonTrack {
        id: opt_non_blank_string(
            json,
            &[
                "id", "trackId", "track_id", "songId", "song_id", "videoId", "Id",
            ],
        ),
        title: opt_non_blank_string(json, &["title", "name", "trackName", "Name"]),
        artist: extract_name_field(
            json,
            &[
                "artist",
                "artistName",
                "artists",
                "Artists",
                "albumArtist",
                "uploader",
                "author",
            ],
        ),
        album: extract_name_field(json, &["album", "albumName", "albumTitle", "Album"]),
        duration_sec,
        artwork_url: {
            let a = opt_non_blank_string(
                json,
                &[
                    "artworkURL",
                    "artworkUrl",
                    "albumArtworkURL",
                    "coverArt",
                    "cover",
                    "thumbnail",
                    "thumbnailUrl",
                    "image",
                ],
            );
            if a.is_empty() {
                None
            } else {
                Some(a)
            }
        },
        format: fmt,
        audio_quality: quality,
        stream_url: {
            let s = opt_non_blank_string(json, &["streamURL", "streamUrl", "url"]);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        },
        is_dolby_atmos: atmos,
        isrc: {
            let s = opt_non_blank_string(json, &["isrc", "ISRC"]);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        },
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AddonStream {
    pub url: String,
    pub format: String,
    pub quality: String,
    pub stream_quality: String,
    pub audio_quality: String,
    pub codec: Option<String>,
    pub file_codec: Option<String>,
    pub container: Option<String>,
    pub container_format: Option<String>,
    pub manifest: Option<String>,
    pub manifest_mime_type: Option<String>,
    pub media_type: Option<String>,
    pub mime_type: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub bitrate: Option<u32>,
    pub audio_mode: Option<String>,
    pub is_encrypted: bool,
    pub error: Option<String>,
    pub headers: HashMap<String, String>,
}

pub fn stream_stated_codec(s: &AddonStream) -> Option<String> {
    let c = s
        .codec
        .as_deref()
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .or_else(|| {
            s.file_codec
                .as_deref()
                .map(|x| x.trim())
                .filter(|x| !x.is_empty())
        });
    c.map(|x| x.to_lowercase())
}

pub fn stream_stated_container(s: &AddonStream) -> Option<String> {
    let c = s
        .container
        .as_deref()
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .or_else(|| {
            s.container_format
                .as_deref()
                .map(|x| x.trim())
                .filter(|x| !x.is_empty())
        });
    c.map(|x| x.to_lowercase())
}

pub fn stream_quality_text(s: &AddonStream) -> String {
    format!(
        "{} {} {} {}",
        s.quality, s.stream_quality, s.audio_quality, s.format
    )
}

pub fn stream_sample_rate_hz(s: &AddonStream) -> Option<u32> {
    if let Some(sr) = s.sample_rate {
        if sr > 0 {
            return Some(if sr < 1000 { sr * 1000 } else { sr });
        }
    }
    let re = Regex::new(r"(?i)([\d.]+)\s*kHz").unwrap();
    re.captures(&stream_quality_text(s))
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| (v * 1000.0).round() as u32)
}

pub fn stream_bits(s: &AddonStream) -> Option<u32> {
    if let Some(bd) = s.bit_depth {
        if bd > 0 {
            return Some(bd);
        }
    }
    let re = Regex::new(r"(?i)(\d{1,2})\s*-?\s*bit").unwrap();
    re.captures(&stream_quality_text(s))
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .filter(|v| (8..=32).contains(v))
}

pub fn stream_kbps(s: &AddonStream) -> Option<u32> {
    if let Some(br) = s.bitrate {
        if br > 0 {
            return Some(if br > 3000 {
                (br as f64 / 1000.0).round() as u32
            } else {
                br
            });
        }
    }
    let re = Regex::new(r"(?i)(\d{2,4})\s*kbps").unwrap();
    re.captures(&stream_quality_text(s))
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
}

pub fn stream_is_dolby_atmos(s: &AddonStream) -> bool {
    addon_atmos_hint().is_match(&format!(
        "{} {} {} {} {}",
        s.format,
        stream_quality_text(s),
        s.audio_mode.as_deref().unwrap_or(""),
        stream_stated_codec(s).unwrap_or_default(),
        s.mime_type.as_deref().unwrap_or("")
    ))
}

pub fn stream_is_lossless(s: &AddonStream) -> bool {
    if stream_is_dolby_atmos(s) {
        return false;
    }
    let hay = format!("{} {}", s.format, stream_quality_text(s));
    let lossless_re = Regex::new(r"(?i)flac|alac|wav|aiff|pcm|lpcm|lossless").unwrap();
    lossless_re.is_match(&s.format)
        || lossless_re.is_match(&stream_stated_codec(s).unwrap_or_default())
        || lossless_re.is_match(&stream_stated_container(s).unwrap_or_default())
        || lossless_re.is_match(&stream_quality_text(s))
        || addon_lossless_quality_hint().is_match(&hay)
        || (stream_bits(s).unwrap_or(0) >= 16 && stream_sample_rate_hz(s).unwrap_or(0) >= 44100)
}

pub fn stream_resolved_url(s: &AddonStream) -> Option<String> {
    let direct = s.url.trim();
    if !direct.is_empty() {
        return Some(direct.to_string());
    }
    let raw_manifest = s.manifest.as_deref().unwrap_or("").trim();
    if raw_manifest.is_empty() {
        return None;
    }
    if raw_manifest.to_lowercase().starts_with("data:")
        || raw_manifest.to_lowercase().starts_with("http://")
        || raw_manifest.to_lowercase().starts_with("https://")
    {
        return Some(raw_manifest.to_string());
    }
    let declared_mime = [
        s.manifest_mime_type.as_deref(),
        s.mime_type.as_deref(),
        s.media_type.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(|x| x.trim().to_lowercase())
    .find(|x| {
        x.contains("dash") || x.contains("mpd") || x.contains("mpegurl") || x.contains("hls")
    });
    if raw_manifest.starts_with('<') || raw_manifest.to_lowercase().starts_with("#extm3u") {
        let mime = declared_mime.unwrap_or_else(|| {
            if raw_manifest.to_lowercase().starts_with("#extm3u") {
                "application/vnd.apple.mpegurl".to_string()
            } else {
                "application/dash+xml".to_string()
            }
        });
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw_manifest.as_bytes());
        return Some(format!("data:{mime};base64,{b64}"));
    }
    if let Ok(decoded_bytes) = base64::engine::general_purpose::STANDARD.decode(raw_manifest) {
        let decoded = String::from_utf8_lossy(&decoded_bytes);
        let trimmed = decoded.trim_start();
        if trimmed.starts_with('<')
            || trimmed.to_lowercase().starts_with("#extm3u")
            || declared_mime.is_some()
        {
            let mime = match declared_mime {
                Some(d) if d.contains("mpegurl") || d.contains("hls") => {
                    "application/vnd.apple.mpegurl".to_string()
                }
                Some(d) if d.contains("dash") || d.contains("mpd") => {
                    "application/dash+xml".to_string()
                }
                _ => {
                    if trimmed.to_lowercase().starts_with("#extm3u") {
                        "application/vnd.apple.mpegurl".to_string()
                    } else {
                        "application/dash+xml".to_string()
                    }
                }
            };
            return Some(format!("data:{mime};base64,{raw_manifest}"));
        }
    }
    None
}

fn stream_score(candidate: &AddonStream, tier: &str, wants_dolby_atmos: bool) -> i64 {
    if candidate.is_encrypted
        || candidate
            .error
            .as_deref()
            .map(|e| !e.trim().is_empty())
            .unwrap_or(false)
    {
        return i64::MIN / 4;
    }
    let resolved = stream_resolved_url(candidate).unwrap_or_default();
    if resolved.trim().is_empty() {
        return i64::MIN / 4;
    }
    if wants_dolby_atmos && stream_is_dolby_atmos(candidate) {
        return 100_000 + stream_kbps(candidate).unwrap_or(768) as i64;
    }
    if tier.eq_ignore_ascii_case(TIER_LOW) {
        let bw = stream_kbps(candidate).unwrap_or(if stream_is_lossless(candidate) {
            900
        } else {
            160
        }) as i64;
        return 10_000 - bw;
    }
    if stream_is_lossless(candidate) {
        let depth = stream_bits(candidate).unwrap_or(16) as i64;
        let rate = stream_sample_rate_hz(candidate).unwrap_or(44_100) as i64;
        return 50_000 + depth * 100 + rate / 1000;
    }
    20_000 + stream_kbps(candidate).unwrap_or(192) as i64
}

pub fn addon_stream_from_json(json: &Value) -> AddonStream {
    let is_encrypted = match json.get("encrypted") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            let t = s.trim();
            !t.is_empty() && !t.eq_ignore_ascii_case("false") && !t.eq_ignore_ascii_case("none")
        }
        _ => false,
    };
    let resolved_url = opt_non_blank_string(
        json,
        &[
            "url",
            "streamUrl",
            "streamURL",
            "stream_url",
            "link",
            "src",
            "manifestUrl",
            "mpdUrl",
            "hlsUrl",
        ],
    );
    let mut headers: HashMap<String, String> = HashMap::new();
    let headers_obj = json
        .get("headers")
        .or_else(|| json.get("requestHeaders"))
        .or_else(|| json.get("httpHeaders"))
        .and_then(|v| v.as_object());
    if let Some(obj) = headers_obj {
        for (k, v) in obj {
            let key = k.trim();
            let val = v.as_str().unwrap_or("").trim();
            if !key.is_empty() && !val.is_empty() {
                headers.insert(key.to_string(), val.to_string());
            }
        }
    }
    let num_field = |keys: &[&str]| -> Option<u32> {
        for key in keys {
            if let Some(n) = json.get(key).and_then(|v| v.as_f64()) {
                if n.is_finite() && n > 0.0 {
                    return Some(n as u32);
                }
            }
        }
        None
    };
    let sample_rate = num_field(&["sampleRate", "sampleRateHz", "sample_rate"]);
    let bit_depth = num_field(&["bitDepth", "bit_depth", "bitsPerSample"]);
    let mut bitrate = num_field(&["bitrate", "kbps"]);
    if let Some(br) = bitrate {
        if br >= 20_000 {
            bitrate = Some(((br as f64) / 1000.0).round() as u32);
        }
    }
    let str_field = |keys: &[&str]| -> Option<String> {
        for key in keys {
            if let Some(s) = json.get(key).and_then(|v| v.as_str()) {
                if !s.trim().is_empty() {
                    return Some(s.trim().to_string());
                }
            }
        }
        None
    };
    AddonStream {
        url: resolved_url,
        format: json
            .get("format")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        quality: json
            .get("quality")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        stream_quality: json
            .get("streamQuality")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        audio_quality: json
            .get("audioQuality")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        codec: str_field(&["codec"]),
        file_codec: str_field(&["fileCodec"]),
        container: str_field(&["container"]),
        container_format: str_field(&["containerFormat"]),
        manifest: str_field(&["manifest"]),
        manifest_mime_type: str_field(&["manifestMimeType", "manifest_mime_type"]),
        media_type: str_field(&["mediaType"]),
        mime_type: str_field(&["mimeType"]),
        sample_rate,
        bit_depth,
        bitrate,
        audio_mode: str_field(&["audioMode"]),
        is_encrypted,
        error: str_field(&["error"]),
        headers,
    }
}

pub fn addon_stream_from_response(
    json: &Value,
    tier: &str,
    wants_dolby_atmos: bool,
) -> AddonStream {
    let stream_url_keys = [
        "url",
        "streamUrl",
        "streamURL",
        "stream_url",
        "link",
        "src",
        "manifest",
        "streams",
        "sources",
        "urls",
        "formats",
        "qualities",
    ];
    let has_direct = stream_url_keys
        .iter()
        .any(|k| json.get(k).map(|v| !v.is_null()).unwrap_or(false));
    let unwrapped = if has_direct {
        json
    } else if json.get("data").map(|v| v.is_object()).unwrap_or(false) {
        json.get("data").unwrap()
    } else if json.get("result").map(|v| v.is_object()).unwrap_or(false) {
        json.get("result").unwrap()
    } else {
        json
    };
    let array_keys = ["streams", "sources", "urls", "formats", "qualities"];
    for key in array_keys {
        if let Some(arr) = unwrapped.get(key).and_then(|v| v.as_array()) {
            if !arr.is_empty() {
                let parsed: Vec<AddonStream> = arr
                    .iter()
                    .filter_map(|entry| match entry {
                        Value::Object(_) => Some(addon_stream_from_json(entry)),
                        Value::String(s) if !s.trim().is_empty() => Some(addon_stream_from_json(
                            &serde_json::json!({"url": s.trim()}),
                        )),
                        _ => None,
                    })
                    .collect();
                if !parsed.is_empty() {
                    let mut best = parsed[0].clone();
                    let mut best_score = stream_score(&best, tier, wants_dolby_atmos);
                    for cand in parsed.iter().skip(1) {
                        let score = stream_score(cand, tier, wants_dolby_atmos);
                        if score > best_score {
                            best = cand.clone();
                            best_score = score;
                        }
                    }
                    return best;
                }
            }
        }
    }
    addon_stream_from_json(unwrapped)
}

/// Port of `AddonClient.matchTier`.
pub fn match_tier(wanted: &str, options: &[String], wants_dolby_atmos: bool) -> Option<String> {
    if options.is_empty() {
        return None;
    }
    let has = |opt: &str, needle: &str| opt.to_lowercase().contains(needle);
    if wants_dolby_atmos && wanted == TIER_LOSSLESS {
        if let Some(atmos_opt) = options
            .iter()
            .find(|opt| has(opt, "atmos") || has(opt, "dolby"))
        {
            return Some(atmos_opt.clone());
        }
    }
    if wanted == TIER_LOSSLESS {
        if let Some(hi) = options.iter().find(|opt| {
            has(opt, "hi-res")
                || has(opt, "hi_res")
                || has(opt, "hires")
                || has(opt, "24-bit")
                || has(opt, "24bit")
                || has(opt, "max")
                || has(opt, "master")
                || has(opt, "studio")
                || has(opt, "ultra")
        }) {
            return Some(hi.clone());
        }
        if let Some(lossless) = options.iter().find(|opt| {
            has(opt, "lossless")
                || has(opt, "flac")
                || has(opt, "alac")
                || has(opt, "wav")
                || has(opt, "aiff")
                || has(opt, "cd")
        }) {
            return Some(lossless.clone());
        }
    }
    if wanted == TIER_HIGH {
        if let Some(high) = options
            .iter()
            .find(|opt| has(opt, "high") || has(opt, "320"))
        {
            return Some(high.clone());
        }
    }
    if wanted == TIER_LOW {
        if let Some(low) = options
            .iter()
            .find(|opt| has(opt, "low") || has(opt, "128"))
        {
            return Some(low.clone());
        }
    }
    options
        .iter()
        .find(|opt| opt.to_lowercase() == wanted.to_lowercase())
        .cloned()
}

pub fn parse_json_object_safe(body: &str) -> Result<Value, String> {
    let trimmed = body.trim_start();
    if !trimmed.starts_with('{') {
        let preview: String = trimmed
            .chars()
            .take(40)
            .collect::<String>()
            .replace('\n', " ");
        return Err(format!("Addon returned non-JSON payload ({preview})"));
    }
    serde_json::from_str(trimmed).map_err(|_| "Addon returned invalid JSON".to_string())
}

fn parse_track_array(arr: &[Value]) -> Vec<AddonTrack> {
    arr.iter()
        .filter(|obj| obj.is_object())
        .map(addon_track_from_json)
        .collect()
}

pub fn extract_addon_track_array(raw_body: &str) -> Result<Vec<AddonTrack>, String> {
    let trimmed = raw_body.trim_start();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        return match serde_json::from_str::<Value>(trimmed) {
            Ok(Value::Array(arr)) => Ok(parse_track_array(&arr)),
            _ => Ok(Vec::new()),
        };
    }
    let json = parse_json_object_safe(trimmed)?;
    if let Some(err_msg) = extract_addon_error_message(&json) {
        return Err(err_msg);
    }
    if let Some(subsonic) = json.get("subsonic-response") {
        if let Some(search_res) = subsonic
            .get("searchResult3")
            .or_else(|| subsonic.get("searchResult2"))
        {
            match search_res.get("song") {
                Some(Value::Array(song_arr)) => return Ok(parse_track_array(song_arr)),
                Some(song_obj @ Value::Object(_)) => {
                    return Ok(vec![addon_track_from_json(song_obj)])
                }
                _ => return Ok(Vec::new()),
            }
        } else {
            return Ok(Vec::new());
        }
    }
    if let Some(items) = json.get("Items").and_then(|v| v.as_array()) {
        return Ok(parse_track_array(items));
    }
    let top_keys = [
        "tracks", "items", "results", "songs", "records", "entries", "list",
    ];
    for key in top_keys {
        if let Some(arr) = json.get(key).and_then(|v| v.as_array()) {
            return Ok(parse_track_array(arr));
        }
    }
    for wrapper in ["data", "result", "payload", "response"] {
        match json.get(wrapper) {
            Some(Value::Array(arr)) => return Ok(parse_track_array(arr)),
            Some(nested @ Value::Object(_)) => {
                for key in top_keys {
                    if let Some(arr) = nested.get(key).and_then(|v| v.as_array()) {
                        return Ok(parse_track_array(arr));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(Vec::new())
}

fn manifest_from_json_for_client(json: &Value) -> AddonManifest {
    addon_manifest_from_json(json)
}

pub fn detect_addon_format(body: &str, base_url: &str) -> Result<AddonManifest, String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err("Empty response from server".to_string());
    }
    if trimmed.starts_with('[') {
        return Err("That JSON is a list, but an addon manifest must be a JSON object".to_string());
    }
    if !trimmed.starts_with('{') {
        return Err("Address did not return valid JSON".to_string());
    }
    let json: Value =
        serde_json::from_str(trimmed).map_err(|_| "Invalid JSON structure".to_string())?;
    if let Some(err_msg) = extract_addon_error_message(&json) {
        return Err(err_msg);
    }
    let looks_like_manifest = json.get("resources").is_some()
        || json.get("subsonic-response").is_some()
        || (json.get("ServerName").is_some()
            && json.get("Id").is_some()
            && json.get("Version").is_some())
        || json.get("endpoints").is_some()
        || json.get("capabilities").is_some()
        || (json.get("id").is_some()
            && (json.get("name").is_some() || json.get("version").is_some()));
    if !looks_like_manifest {
        return Err("Unrecognized JSON object — not an addon manifest".to_string());
    }
    let manifest = manifest_from_json_for_client(&json);
    if !manifest.resources.is_empty() && !manifest_is_playable(Some(&manifest)) {
        return Err(format!(
            "Addon declares [{}] — Obsidian requires search capability",
            manifest.resources.join(", ")
        ));
    }
    let _ = base_url;
    Ok(manifest)
}

async fn fetch_text_client(
    http: &reqwest::Client,
    url: &str,
    accept: &str,
    ua: &str,
    timeout_ms: u64,
) -> Result<String, (Option<u16>, String)> {
    let response = http
        .get(url)
        .header("Accept", accept)
        .header("User-Agent", ua)
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .map_err(|e| (None, e.to_string()))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| (Some(status.as_u16()), e.to_string()))?;
    if !status.is_success() {
        return Err((
            Some(status.as_u16()),
            format!("HTTP {} fetching {}", status.as_u16(), url),
        ));
    }
    if body.trim().is_empty() {
        return Err((Some(status.as_u16()), "Empty response body".to_string()));
    }
    Ok(body)
}

/// Identifies an addon source from a pasted URL, probing manifest.json, base, /info, /health,
/// OpenSubsonic ping, Jellyfin System/Info/Public and finally /search.
pub async fn identify_addon_source(raw_url: &str) -> Result<(AddonManifest, String), String> {
    let http = reqwest::Client::new();
    identify_addon_source_with_client(&http, raw_url).await
}

pub async fn identify_addon_source_with_client(
    http: &reqwest::Client,
    raw_url: &str,
) -> Result<(AddonManifest, String), String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty".to_string());
    }
    let url = if trimmed.to_lowercase().starts_with("http://")
        || trimmed.to_lowercase().starts_with("https://")
    {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&url).map_err(|_| format!("Invalid web address: {url}"))?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("HTTPS required".to_string());
    }
    let base = normalize_base(&url);
    let query = parsed.query().unwrap_or("").to_string();
    let append_query = |candidate: String| -> String {
        if query.is_empty() || candidate.contains('?') {
            candidate
        } else {
            format!("{candidate}?{query}")
        }
    };
    let is_document = url
        .split('?')
        .next()
        .unwrap_or(&url)
        .to_lowercase()
        .ends_with(".json");

    if is_document {
        let body = fetch_text_client(http, &url, "application/json", ADDON_IDENTIFY_UA, 9000)
            .await
            .map_err(|(_, msg)| msg)?;
        let manifest = detect_addon_format(&body, &base)?;
        let resolved_base = if !query.is_empty() && !base.contains('?') {
            format!("{base}?{query}")
        } else {
            base
        };
        return Ok((manifest, resolved_base));
    }

    let subsonic_base = if base.to_lowercase().ends_with("/rest") {
        base.clone()
    } else {
        format!("{base}/rest")
    };
    let subsonic_url = if query.is_empty() {
        format!("{subsonic_base}/ping.view?f=json&v=1.16.1&c=Obsidian")
    } else if query.contains("f=") {
        format!("{subsonic_base}/ping.view?{query}")
    } else {
        format!("{subsonic_base}/ping.view?{query}&f=json")
    };
    let mut attempts: Vec<String> = vec![
        append_query(manifest_url(&base)),
        base.clone(),
        append_query(format!("{base}/info")),
        append_query(format!("{base}/health")),
        subsonic_url,
        append_query(format!("{base}/System/Info/Public")),
    ];
    let mut seen = std::collections::HashSet::new();
    attempts.retain(|a| seen.insert(a.clone()));

    let mut primary_failure: Option<String> = None;
    let mut last_failure: Option<String> = None;
    let mut first_unsupported: Option<String> = None;

    for (i, attempt) in attempts.iter().enumerate() {
        match fetch_text_client(http, attempt, "application/json", ADDON_IDENTIFY_UA, 9000).await {
            Ok(body) => match detect_addon_format(&body, &base) {
                Ok(manifest) => {
                    let resolved_base = if !query.is_empty() && !base.contains('?') {
                        format!("{base}?{query}")
                    } else {
                        base.clone()
                    };
                    return Ok((manifest, resolved_base));
                }
                Err(reason) => {
                    if first_unsupported.is_none() {
                        first_unsupported = Some(reason);
                    }
                }
            },
            Err((status, msg)) => {
                if i == 0 {
                    primary_failure = Some(msg.clone());
                }
                if status == Some(401) || status == Some(403) {
                    return Err(msg);
                }
                last_failure = Some(msg);
            }
        }
    }

    // Fallback: probe /search directly
    let probe_url = append_query(format!("{base}/search?q=test"));
    if let Ok(res) = http
        .get(&probe_url)
        .header("Accept", "application/json")
        .header("User-Agent", ADDON_IDENTIFY_UA)
        .timeout(Duration::from_secs(8))
        .send()
        .await
    {
        if res.status().is_success() {
            let host = parsed.host_str().unwrap_or(&base).to_string();
            let manifest = AddonManifest {
                id: base.clone(),
                name: host,
                version: String::new(),
                resources: vec!["search".into(), "stream".into()],
                settings: Vec::new(),
                downloads_allowed: true,
                requires_lossless_output: false,
                protocol: AddonProtocol::Rest,
                capabilities_lossless: false,
                capabilities_hi_res: false,
                capabilities_dolby_atmos: false,
            };
            return Ok((manifest, base));
        }
    }

    if let Some(reason) = first_unsupported {
        return Err(reason);
    }
    Err(primary_failure
        .or(last_failure)
        .unwrap_or_else(|| format!("Could not connect to server at {base}")))
}

#[derive(Debug, Default)]
pub struct AddonClientState {
    pub cooldown_until_ms: i64,
    pub consecutive_failures: u32,
    pub auth_failures: u32,
    pub last_error_reason: Option<String>,
    pub cached_manifest: Option<AddonManifest>,
}

pub struct AddonClient {
    pub base_url: String,
    pub custom_headers: BTreeMap<String, String>,
    pub http: reqwest::Client,
    pub state: Arc<Mutex<AddonClientState>>,
}

impl AddonClient {
    pub fn new(base_url: &str, custom_headers: BTreeMap<String, String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(25))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            base_url: normalize_base(base_url),
            custom_headers,
            http,
            state: Arc::new(Mutex::new(AddonClientState::default())),
        }
    }

    pub fn latest_manifest(&self) -> Option<AddonManifest> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cached_manifest
            .clone()
    }

    pub fn last_error(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_error_reason
            .clone()
    }

    pub fn is_cooling_down(&self, now_ms: i64) -> bool {
        now_ms
            < self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cooldown_until_ms
    }

    fn record_success(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.consecutive_failures = 0;
        st.auth_failures = 0;
        st.cooldown_until_ms = 0;
    }

    fn record_failure(&self, status: Option<u16>, message: &str) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.last_error_reason = Some(message.to_string());
        let now = now_ms();
        if matches!(status, Some(401) | Some(403)) {
            st.auth_failures += 1;
            st.cooldown_until_ms = now + 5 * 60_000 * st.auth_failures.min(4) as i64;
            return;
        }
        if status == Some(429) {
            st.cooldown_until_ms = now + 60_000;
            return;
        }
        if status == Some(503) {
            st.cooldown_until_ms = now + 60_000;
            return;
        }
        st.consecutive_failures += 1;
        if st.consecutive_failures >= 3 {
            st.consecutive_failures = 0;
            st.cooldown_until_ms = now + 45_000;
        }
    }

    fn apply_headers(&self, target: &url::Url) -> reqwest::header::HeaderMap {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::USER_AGENT,
            reqwest::header::HeaderValue::from_static(ADDON_UA),
        );
        headers.insert(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static("application/json"),
        );
        let same_host = url::Url::parse(&self.base_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
            .map(|h| target.host_str().map(|t| t.to_lowercase()) == Some(h))
            .unwrap_or(false);
        if same_host {
            for (k, v) in &self.custom_headers {
                if !k.trim().is_empty() && !v.trim().is_empty() {
                    if let (Ok(name), Ok(value)) = (
                        reqwest::header::HeaderName::from_bytes(k.trim().as_bytes()),
                        reqwest::header::HeaderValue::from_str(v),
                    ) {
                        headers.insert(name, value);
                    }
                }
            }
        }
        headers
    }

    async fn fetch_text(
        &self,
        url: &str,
        extra_accept: Option<&str>,
    ) -> Result<(u16, String), (Option<u16>, String)> {
        let target = url::Url::parse(url).map_err(|e| (None, e.to_string()))?;
        let mut headers = self.apply_headers(&target);
        if let Some(acc) = extra_accept {
            headers.insert(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_str(acc).unwrap_or_else(|_| {
                    reqwest::header::HeaderValue::from_static("application/json")
                }),
            );
        }
        let response = self
            .http
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| (None, e.to_string()))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| (Some(status.as_u16()), e.to_string()))?;
        Ok((status.as_u16(), body))
    }

    pub async fn manifest(&self, force_refresh: bool) -> Result<AddonManifest, String> {
        if !force_refresh {
            if let Some(m) = self.latest_manifest() {
                return Ok(m);
            }
        } else {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cooldown_until_ms = 0;
        }
        if self.is_cooling_down(now_ms()) {
            return Err(self.last_error().unwrap_or_else(|| {
                "Addon temporarily in cooldown after recent error".to_string()
            }));
        }
        let base = self.base_url.clone();
        let try_fetch = |url: String| {
            let this = self;
            async move {
                let (status, body) = this.fetch_text(&url, Some("application/json")).await?;
                if !(200..300).contains(&status) {
                    return Err((Some(status), format!("HTTP {status} fetching manifest")));
                }
                let json = parse_json_object_safe(&body).map_err(|e| (Some(status), e))?;
                if let Some(err_msg) = extract_addon_error_message(&json) {
                    return Err((Some(status), err_msg));
                }
                Ok(addon_manifest_from_json(&json))
            }
        };
        let result: Result<AddonManifest, (Option<u16>, String)> = async {
            match try_fetch(format!("{base}/manifest.json")).await {
                Ok(m) => Ok(m),
                Err((status, primary_err)) => {
                    if matches!(status, Some(401) | Some(403)) {
                        return Err((status, primary_err));
                    }
                    let subsonic_base = if base.to_lowercase().ends_with("/rest") {
                        base.clone()
                    } else {
                        format!("{base}/rest")
                    };
                    let query = base.split_once('?').map(|(_, q)| q).unwrap_or("");
                    let clean_subsonic = subsonic_base.split('?').next().unwrap_or(&subsonic_base);
                    let ping_url = if query.is_empty() {
                        format!("{clean_subsonic}/ping.view?f=json&v=1.16.1&c=Obsidian")
                    } else if query.contains("f=") {
                        format!("{clean_subsonic}/ping.view?{query}")
                    } else {
                        format!("{clean_subsonic}/ping.view?{query}&f=json")
                    };
                    let mut subsonic_error: Option<(Option<u16>, String)> = None;
                    match try_fetch(ping_url).await {
                        Ok(m) if m.protocol == AddonProtocol::OpenSubsonic => return Ok(m),
                        Ok(_) => {}
                        Err(e) => subsonic_error = Some(e),
                    }
                    let jf_url = format!(
                        "{}/System/Info/Public",
                        base.split('?').next().unwrap_or(&base)
                    );
                    if let Ok(m) = try_fetch(jf_url).await {
                        if m.protocol == AddonProtocol::Jellyfin {
                            return Ok(m);
                        }
                    }
                    Err(subsonic_error.unwrap_or((status, primary_err)))
                }
            }
        }
        .await;
        match result {
            Ok(manifest) => {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.cached_manifest = Some(manifest.clone());
                drop(st);
                self.record_success();
                Ok(manifest)
            }
            Err((status, msg)) => {
                self.record_failure(status, &msg);
                Err(msg)
            }
        }
    }

    pub fn settings_for(
        &self,
        manifest: Option<&AddonManifest>,
        tier: &str,
        wants_dolby_atmos: bool,
    ) -> BTreeMap<String, String> {
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        let declared = manifest.map(|m| m.settings.as_slice()).unwrap_or(&[]);
        for setting in declared {
            if setting.key.trim().is_empty() {
                continue;
            }
            if let Some(def) = &setting.default_value {
                params.insert(setting.key.clone(), def.clone());
            }
        }
        if !tier.is_empty() {
            let quality_options: Vec<String> = declared
                .iter()
                .find(|s| s.key == QUALITY_KEY)
                .map(|s| s.options.clone())
                .unwrap_or_default();
            let matched = match_tier(tier, &quality_options, wants_dolby_atmos)
                .unwrap_or_else(|| tier.to_string());
            params.insert(QUALITY_KEY.to_string(), matched);
        }
        if wants_dolby_atmos {
            let atmos_options: Vec<String> = declared
                .iter()
                .find(|s| s.key == ATMOS_KEY)
                .map(|s| s.options.clone())
                .unwrap_or_default();
            let active = atmos_options
                .iter()
                .find(|o| ["always", "true", "on"].contains(&o.to_lowercase().as_str()))
                .cloned()
                .unwrap_or_else(|| "always".to_string());
            params.insert(ATMOS_KEY.to_string(), active);
        } else if !params.contains_key(ATMOS_KEY) {
            params.insert(ATMOS_KEY.to_string(), "auto".to_string());
        }
        params
    }

    pub async fn search(
        &self,
        query: &str,
        tier: &str,
        wants_dolby_atmos: bool,
    ) -> Result<Vec<AddonTrack>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        if self.is_cooling_down(now_ms()) {
            return Err(self.last_error().unwrap_or_else(|| {
                "Addon temporarily in cooldown after recent error".to_string()
            }));
        }
        let manifest = self.manifest(false).await.ok();
        let protocol = manifest
            .as_ref()
            .map(|m| m.protocol)
            .unwrap_or(AddonProtocol::Rest);
        let (base_clean, base_query) = match self.base_url.split_once('?') {
            Some((b, q)) => (b.to_string(), q.to_string()),
            None => (self.base_url.clone(), String::new()),
        };
        let mut query_params: BTreeMap<String, String> = BTreeMap::new();
        for pair in base_query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                query_params.insert(k.to_string(), v.to_string());
            }
        }
        let url = match protocol {
            AddonProtocol::OpenSubsonic => {
                let subsonic_base = if base_clean.to_lowercase().ends_with("/rest") {
                    base_clean.clone()
                } else {
                    format!("{base_clean}/rest")
                };
                if !query_params.contains_key("f") {
                    query_params.insert("f".into(), "json".into());
                }
                if !query_params.contains_key("v") {
                    query_params.insert("v".into(), "1.16.1".into());
                }
                if !query_params.contains_key("c") {
                    query_params.insert("c".into(), "Obsidian".into());
                }
                query_params.insert("query".into(), trimmed.to_string());
                query_params.insert("songCount".into(), "20".into());
                format!(
                    "{subsonic_base}/search3.view?{}",
                    encode_query_params(&query_params)
                )
            }
            AddonProtocol::Jellyfin => {
                query_params.insert("searchTerm".into(), trimmed.to_string());
                query_params.insert("IncludeItemTypes".into(), "Audio".into());
                query_params.insert("Recursive".into(), "true".into());
                query_params.insert("Limit".into(), "20".into());
                query_params.insert("Fields".into(), "MediaSources".into());
                format!("{base_clean}/Items?{}", encode_query_params(&query_params))
            }
            AddonProtocol::Rest => {
                for (k, v) in self.settings_for(manifest.as_ref(), tier, wants_dolby_atmos) {
                    query_params.insert(k, v);
                }
                query_params.insert("q".into(), trimmed.to_string());
                format!("{base_clean}/search?{}", encode_query_params(&query_params))
            }
        };
        match self.fetch_text(&url, Some("application/json")).await {
            Ok((status, body)) => {
                if !(200..300).contains(&status) {
                    let msg = format!("HTTP {status} searching addon");
                    self.record_failure(Some(status), &msg);
                    return Err(msg);
                }
                match extract_addon_track_array(&body) {
                    Ok(tracks) => {
                        self.record_success();
                        Ok(tracks)
                    }
                    Err(msg) => {
                        self.record_failure(Some(status), &msg);
                        Err(msg)
                    }
                }
            }
            Err((status, msg)) => {
                self.record_failure(status, &msg);
                Err(msg)
            }
        }
    }

    async fn fetch_stream_json(&self, url: &str) -> Result<Value, (Option<u16>, String)> {
        let mut last_error = (None, "stream failed".to_string());
        for attempt in 0..3 {
            match self.fetch_text(url, Some("application/json")).await {
                Ok((status, body)) if (200..300).contains(&status) => {
                    return parse_json_object_safe(&body).map_err(|e| (Some(status), e));
                }
                Ok((status, _body)) => {
                    last_error = (Some(status), format!("HTTP {status} fetching stream"));
                    let retryable = matches!(status, 502..=504);
                    if !retryable {
                        break;
                    }
                    if attempt == 0 || (attempt == 1 && status == 503) {
                        let delay = if status == 503 { 3000 } else { 350 };
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        continue;
                    }
                    break;
                }
                Err(e) => {
                    last_error = e;
                    break;
                }
            }
        }
        Err(last_error)
    }

    pub async fn stream(
        &self,
        track_id: &str,
        tier: &str,
        wants_dolby_atmos: bool,
    ) -> Result<AddonStream, String> {
        if self.is_cooling_down(now_ms()) {
            return Err(self.last_error().unwrap_or_else(|| {
                "Addon temporarily in cooldown after recent error".to_string()
            }));
        }
        let manifest = self.manifest(false).await.ok();
        let protocol = manifest
            .as_ref()
            .map(|m| m.protocol)
            .unwrap_or(AddonProtocol::Rest);
        let (base_clean, base_query) = match self.base_url.split_once('?') {
            Some((b, q)) => (b.to_string(), q.to_string()),
            None => (self.base_url.clone(), String::new()),
        };
        match protocol {
            AddonProtocol::OpenSubsonic => {
                let subsonic_base = if base_clean.to_lowercase().ends_with("/rest") {
                    base_clean.clone()
                } else {
                    format!("{base_clean}/rest")
                };
                let mut q: BTreeMap<String, String> = parse_query_map(&base_query);
                q.entry("v".into()).or_insert_with(|| "1.16.1".into());
                q.entry("c".into()).or_insert_with(|| "Obsidian".into());
                q.insert("id".into(), track_id.to_string());
                if tier == TIER_LOSSLESS {
                    q.insert("format".into(), "raw".into());
                } else if tier == TIER_LOW {
                    q.insert("maxBitRate".into(), "128".into());
                }
                let quality = if tier == TIER_LOSSLESS {
                    "LOSSLESS"
                } else {
                    &tier.to_uppercase()
                };
                self.record_success();
                return Ok(addon_stream_from_json(&serde_json::json!({
                    "url": format!("{subsonic_base}/stream.view?{}", encode_query_params(&q)),
                    "quality": quality
                })));
            }
            AddonProtocol::Jellyfin => {
                let mut q = parse_query_map(&base_query);
                q.insert("static".into(), "true".into());
                let encoded_id = encode_uri_component(track_id);
                let quality = if tier == TIER_LOSSLESS {
                    "LOSSLESS"
                } else {
                    &tier.to_uppercase()
                };
                self.record_success();
                return Ok(addon_stream_from_json(&serde_json::json!({
                    "url": format!("{base_clean}/Audio/{encoded_id}/stream?{}", encode_query_params(&q)),
                    "quality": quality
                })));
            }
            AddonProtocol::Rest => {}
        }
        let params = self.settings_for(manifest.as_ref(), tier, wants_dolby_atmos);
        let encoded_id = encode_uri_component(track_id);
        let build_rest_url = |path: &str, extra: &[(&str, String)]| -> String {
            let mut q: BTreeMap<String, String> = parse_query_map(&base_query);
            for (k, v) in &params {
                q.insert(k.clone(), v.clone());
            }
            for (k, v) in extra {
                q.insert((*k).to_string(), v.clone());
            }
            let qs = encode_query_params(&q);
            if qs.is_empty() {
                format!("{base_clean}{path}")
            } else {
                format!("{base_clean}{path}?{qs}")
            }
        };
        let path_url = build_rest_url(&format!("/stream/{encoded_id}"), &[]);
        let query_fallback_url = build_rest_url("/stream", &[("id", track_id.to_string())]);
        let json = match self.fetch_stream_json(&path_url).await {
            Ok(json) => json,
            Err((Some(404), _)) | Err((Some(405), _)) => {
                match self.fetch_stream_json(&query_fallback_url).await {
                    Ok(json) => json,
                    Err((status, msg)) => {
                        self.record_failure(status, &msg);
                        return Err(msg);
                    }
                }
            }
            Err((status, msg)) => {
                self.record_failure(status, &msg);
                return Err(msg);
            }
        };
        self.record_success();
        Ok(addon_stream_from_response(&json, tier, wants_dolby_atmos))
    }
}

fn encode_query_params(params: &BTreeMap<String, String>) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{}={}", encode_uri_component(k), encode_uri_component(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn parse_query_map(query: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        match pair.split_once('=') {
            Some((k, v)) => {
                map.insert(k.to_string(), v.to_string());
            }
            None => {
                map.insert(pair.to_string(), String::new());
            }
        }
    }
    map
}

/// Port of `AddonSource` (`MusicSource` implementation).
pub struct AddonSource {
    pub config: SourceConfig,
    pub client: Arc<AddonClient>,
    display_name: String,
}

impl AddonSource {
    pub fn new(config: SourceConfig) -> Self {
        let label = config.label.trim().to_string();
        let display_name = if !label.is_empty() {
            label
        } else {
            url::Url::parse(&config.base_url)
                .ok()
                .and_then(|u| {
                    u.host_str()
                        .map(|h| h.trim_start_matches("www.").to_string())
                })
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| "Addon".to_string())
        };
        let client = Arc::new(AddonClient::new(
            &config.base_url,
            config.custom_headers.clone(),
        ));
        Self {
            config,
            client,
            display_name,
        }
    }

    pub fn capabilities(&self) -> (bool, bool, bool, bool, bool) {
        match self.client.latest_manifest() {
            None => (false, false, false, self.config.allow_downloads, false),
            Some(m) => (
                manifest_supports_lossless(&m),
                manifest_supports_hi_res(&m),
                manifest_supports_dolby_atmos(&m),
                self.config.allow_downloads && m.downloads_allowed,
                true,
            ),
        }
    }
}

pub fn addon_stream_format(ans: &AddonStream) -> StreamFormat {
    let hay = format!(
        "{} {} {} {} {} {}",
        ans.format,
        ans.quality,
        ans.stream_quality,
        ans.audio_quality,
        ans.codec.as_deref().unwrap_or(""),
        ans.container.as_deref().unwrap_or("")
    );
    let is_atmos = stream_is_dolby_atmos(ans);
    let is_lossless = stream_is_lossless(ans);
    let mut codec = stream_stated_codec(ans).or_else(|| stream_stated_container(ans));
    if codec.is_none() {
        let lower = hay.to_lowercase();
        codec = Some(if lower.contains("flac") {
            "flac".to_string()
        } else if lower.contains("alac") {
            "alac".to_string()
        } else if lower.contains("wav") {
            "wav".to_string()
        } else if lower.contains("aiff") {
            "aiff".to_string()
        } else if lower.contains("opus") {
            "opus".to_string()
        } else if lower.contains("vorbis") || lower.contains("ogg") {
            "ogg".to_string()
        } else if lower.contains("mp3") || lower.contains("mpeg") {
            "mp3".to_string()
        } else if lower.contains("webm") {
            "opus".to_string()
        } else if is_atmos {
            "eac3-joc".to_string()
        } else if is_lossless {
            "flac".to_string()
        } else {
            "aac".to_string()
        });
    }
    StreamFormat {
        codec,
        kbps: stream_kbps(ans),
        sample_rate_hz: stream_sample_rate_hz(ans),
        bit_depth: stream_bits(ans).or(if is_lossless && !is_atmos {
            Some(16)
        } else {
            None
        }),
        channels: Some(if is_atmos { 6 } else { 2 }),
        is_lossless,
        is_dolby_atmos: is_atmos,
    }
}

#[async_trait]
impl MusicSource for AddonSource {
    fn config_id(&self) -> &str {
        &self.config.id
    }

    fn kind(&self) -> SourceKind {
        SourceKind::Addon
    }

    fn display_name(&self) -> &str {
        &self.display_name
    }

    async fn health(&self) -> SourceHealthResult {
        match self.client.manifest(false).await {
            Ok(manifest) => {
                let (lossless, _, _, _, _) = self.capabilities();
                SourceHealthResult::ok(format!(
                    "{} {} · {}{}",
                    manifest_display_name(Some(&manifest)),
                    manifest.version,
                    manifest.protocol.as_str(),
                    if lossless { " · Lossless" } else { "" }
                ))
            }
            Err(err) => SourceHealthResult::fail(err),
        }
    }

    async fn search(
        &self,
        query: &str,
        limit: usize,
        request: &StreamRequest,
    ) -> anyhow::Result<Vec<SourceCandidate>> {
        let tier = request.tier_str();
        let wants_dolby = request.wants_dolby_atmos();
        let tracks = self
            .client
            .search(query, tier, wants_dolby)
            .await
            .map_err(anyhow::Error::msg)?;
        Ok(tracks
            .into_iter()
            .take(limit)
            .map(|t| {
                let lossless = addon_track_is_lossless(&t);
                let hires = addon_track_is_hi_res(&t);
                SourceCandidate {
                    track_id: t.id.clone(),
                    title: t.title.clone(),
                    artist: t.artist.clone(),
                    album: if t.album.is_empty() {
                        None
                    } else {
                        Some(t.album.clone())
                    },
                    duration_sec: t.duration_sec,
                    duration_text: None,
                    thumbnail_url: t.artwork_url.clone(),
                    format: if t.format.is_empty() {
                        None
                    } else {
                        Some(t.format.clone())
                    },
                    is_lossless: lossless,
                    is_dolby_atmos: t.is_dolby_atmos,
                    is_explicit: None,
                    source_quality: Some(if !t.audio_quality.is_empty() {
                        t.audio_quality.clone()
                    } else if hires {
                        "HI_RES_LOSSLESS".to_string()
                    } else if lossless {
                        "LOSSLESS".to_string()
                    } else {
                        "HIGH".to_string()
                    }),
                    isrc: t.isrc.clone(),
                }
            })
            .collect())
    }

    async fn stream(
        &self,
        track_id: &str,
        request: &StreamRequest,
    ) -> anyhow::Result<Option<SourceStream>> {
        let tier = request.tier_str();
        let ans = match self
            .client
            .stream(track_id, tier, request.wants_dolby_atmos())
            .await
        {
            Ok(ans) => ans,
            Err(_) => return Ok(None),
        };
        let Some(url) = stream_resolved_url(&ans) else {
            return Ok(None);
        };
        let format = addon_stream_format(&ans);
        let below_request = if request.is_lossless() {
            !format.is_lossless && !format.is_dolby_atmos
        } else {
            false
        };
        let mut headers = ans.headers.clone();
        headers.entry("User-Agent".to_string()).or_insert_with(|| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ObsidianMusic/3.6.0".to_string()
        });
        Ok(Some(SourceStream {
            url,
            format,
            headers,
            below_request,
            duration_sec: None,
            source_config_id: Some(self.config.id.clone()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obsidian_core::Settings;

    #[test]
    fn parses_and_serializes_addon_configs() {
        let configs = vec![SourceConfig {
            id: "a1".into(),
            kind: SourceKind::Addon,
            label: "Home addon".into(),
            base_url: "https://addon.example".into(),
            enabled: true,
            allow_downloads: false,
            check_valid_lossless: true,
            supports_lossless: true,
            supports_hi_res: true,
            supports_dolby_atmos: true,
            custom_headers: BTreeMap::from([("Authorization".to_string(), "Bearer x".to_string())]),
        }];
        let serialized = serialize_addon_configs(&configs);
        let mut settings = Settings::default();
        settings.set_str("addon_sources_json", &serialized).unwrap();
        let parsed = parse_addon_configs(&settings);
        assert_eq!(parsed, configs);
        settings.set_str("addon_sources_json", "garbage").unwrap();
        assert!(parse_addon_configs(&settings).is_empty());
    }

    #[test]
    fn normalizes_base_and_stored_urls() {
        assert_eq!(
            normalize_base("https://a.example/manifest.json"),
            "https://a.example"
        );
        assert_eq!(
            normalize_base("https://a.example///?x=1"),
            "https://a.example"
        );
        assert_eq!(
            normalize_stored_url("https://a.example/manifest.json?token=1"),
            "https://a.example?token=1"
        );
        assert_eq!(
            manifest_url("https://a.example"),
            "https://a.example/manifest.json"
        );
        assert!(is_manifest_url(Some("https://cdn/x.m3u8")));
        assert!(is_manifest_url(Some("https://cdn/x.mpd?token=1")));
        assert!(!is_manifest_url(Some("https://cdn/x.flac")));
        assert!(!is_manifest_url(None));
    }

    #[test]
    fn parses_rest_manifest() {
        let json = serde_json::json!({
            "id": "my-addon",
            "name": "My Addon",
            "version": "1.2.3",
            "resources": ["search", "stream"],
            "settings": [
                {"key": "quality", "default": "high", "options": [{"value": "lossless"}, {"value": "high"}, "low"]},
                {"key": "atmos", "default": "auto", "options": ["auto", "always"]}
            ],
            "allowDownloads": false,
            "capabilities": {"lossless": true, "hiRes": true, "dolbyAtmos": true}
        });
        let m = addon_manifest_from_json(&json);
        assert_eq!(m.id, "my-addon");
        assert_eq!(m.name, "My Addon");
        assert_eq!(m.version, "1.2.3");
        assert_eq!(m.resources, vec!["search", "stream"]);
        assert_eq!(m.protocol, AddonProtocol::Rest);
        assert!(!m.downloads_allowed);
        assert!(m.capabilities_lossless);
        assert!(m.capabilities_hi_res);
        assert!(m.capabilities_dolby_atmos);
        assert_eq!(m.settings[0].options, vec!["lossless", "high", "low"]);
        assert_eq!(m.settings[0].default_value.as_deref(), Some("high"));
        assert!(manifest_is_playable(Some(&m)));
        assert!(manifest_supports_lossless(&m));
        assert!(manifest_supports_hi_res(&m));
        assert!(manifest_supports_dolby_atmos(&m));
    }

    #[test]
    fn parses_subsonic_and_jellyfin_envelopes() {
        let sub = serde_json::json!({
            "subsonic-response": {"status": "ok", "type": "Navic", "serverVersion": "0.52"}
        });
        let m = addon_manifest_from_json(&sub);
        assert_eq!(m.protocol, AddonProtocol::OpenSubsonic);
        assert_eq!(m.name, "Navic");
        assert_eq!(m.id, "navic");
        assert_eq!(m.version, "0.52");
        assert!(manifest_supports_lossless(&m));

        let jf = serde_json::json!({"ServerName": "Home Jellyfin", "Id": "abc", "Version": "10.9"});
        let m = addon_manifest_from_json(&jf);
        assert_eq!(m.protocol, AddonProtocol::Jellyfin);
        assert_eq!(m.name, "Home Jellyfin");
        assert_eq!(m.id, "abc");
        assert!(manifest_supports_lossless(&m));
    }

    #[test]
    fn manifest_capability_hints_from_settings() {
        let json = serde_json::json!({
            "id": "x", "name": "X", "resources": ["search"],
            "settings": [{"key": "quality", "options": ["hi-res", "lossless", "320"]}]
        });
        let m = addon_manifest_from_json(&json);
        assert!(manifest_supports_lossless(&m));
        assert!(manifest_supports_hi_res(&m));
        let json2 = serde_json::json!({
            "id": "x", "name": "X", "resources": ["search"],
            "settings": [{"key": "atmos", "options": ["off", "true"]}]
        });
        assert!(manifest_supports_dolby_atmos(&addon_manifest_from_json(
            &json2
        )));
    }

    #[test]
    fn rejects_manifest_without_search_resource() {
        let body = r#"{"id":"x","name":"X","resources":["stream"]}"#;
        let err = detect_addon_format(body, "https://x").unwrap_err();
        assert_eq!(
            err,
            "Addon declares [stream] — Obsidian requires search capability"
        );
        assert_eq!(
            detect_addon_format("", "https://x").unwrap_err(),
            "Empty response from server"
        );
        assert_eq!(
            detect_addon_format("[1]", "https://x").unwrap_err(),
            "That JSON is a list, but an addon manifest must be a JSON object"
        );
        assert_eq!(
            detect_addon_format("hello", "https://x").unwrap_err(),
            "Address did not return valid JSON"
        );
        assert_eq!(
            detect_addon_format("{bad", "https://x").unwrap_err(),
            "Invalid JSON structure"
        );
        assert_eq!(
            detect_addon_format(r#"{"hello":"world"}"#, "https://x").unwrap_err(),
            "Unrecognized JSON object — not an addon manifest"
        );
    }

    #[test]
    fn match_tier_prefers_atmos_hires_then_lossless() {
        let opts = vec![
            "low".to_string(),
            "high".to_string(),
            "lossless".to_string(),
            "hi-res".to_string(),
            "atmos".to_string(),
        ];
        assert_eq!(
            match_tier("lossless", &opts, true).as_deref(),
            Some("atmos")
        );
        assert_eq!(
            match_tier("lossless", &opts, false).as_deref(),
            Some("hi-res")
        );
        assert_eq!(match_tier("high", &opts, false).as_deref(), Some("high"));
        assert_eq!(match_tier("low", &opts, false).as_deref(), Some("low"));
        assert_eq!(match_tier("weird", &opts, false), None);
        assert_eq!(
            match_tier("lossless", &["cd".to_string()], false).as_deref(),
            Some("cd")
        );
    }

    #[test]
    fn extracts_track_arrays_from_many_envelopes() {
        let body = r#"{"data":{"tracks":[
            {"id":"1","title":"One","artist":"A","duration":200},
            {"id":"2","title":"Two","artists":[{"name":"B"}],"format":"flac","audioQuality":"Lossless"}
        ]}}"#;
        let tracks = extract_addon_track_array(body).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "One");
        assert_eq!(tracks[0].duration_sec, Some(200.0));
        assert!(addon_track_is_lossless(&tracks[1]));

        let arr = r#"[{"id":"x","title":"X"}]"#;
        assert_eq!(extract_addon_track_array(arr).unwrap().len(), 1);
        let subsonic = r#"{"subsonic-response":{"searchResult3":{"song":{"id":"s","title":"S"}}}}"#;
        assert_eq!(extract_addon_track_array(subsonic).unwrap()[0].id, "s");
        let jf = r#"{"Items":[{"Id":"j","Name":"J"}]}"#;
        assert_eq!(extract_addon_track_array(jf).unwrap()[0].title, "J");
        assert!(extract_addon_track_array("").unwrap().is_empty());
        assert_eq!(
            extract_addon_track_array(r#"{"error":"boom"}"#).unwrap_err(),
            "boom"
        );
    }

    #[test]
    fn stream_format_inference_from_addon_stream() {
        let s = addon_stream_from_json(&serde_json::json!({
            "url": "https://cdn/x",
            "format": "FLAC",
            "quality": "24-bit 96kHz",
            "bitDepth": 24,
            "sampleRate": 96000,
            "headers": {"Authorization": "Bearer abc"}
        }));
        let fmt = addon_stream_format(&s);
        assert_eq!(fmt.codec.as_deref(), Some("flac"));
        assert!(fmt.is_lossless);
        assert_eq!(fmt.bit_depth, Some(24));
        assert_eq!(fmt.sample_rate_hz, Some(96000));
        assert_eq!(
            s.headers.get("Authorization").map(|x| x.as_str()),
            Some("Bearer abc")
        );
        assert_eq!(stream_resolved_url(&s).as_deref(), Some("https://cdn/x"));

        let atmos = addon_stream_from_json(&serde_json::json!({
            "url": "https://cdn/y", "format": "eac3-joc", "quality": "dolby atmos", "bitrate": 448000
        }));
        let fmt = addon_stream_format(&atmos);
        assert!(fmt.is_dolby_atmos);
        assert_eq!(fmt.channels, Some(6));
        assert_eq!(fmt.kbps, Some(448));
    }

    #[test]
    fn resolves_manifest_streams_and_array_selection() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"#EXTM3U\n#EXT-X-VERSION:3\n");
        let s = addon_stream_from_json(&serde_json::json!({
            "manifestMimeType": "application/vnd.apple.mpegurl",
            "manifest": b64
        }));
        let url = stream_resolved_url(&s).unwrap();
        assert!(url.starts_with("data:application/vnd.apple.mpegurl;base64,"));
        let raw = addon_stream_from_json(&serde_json::json!({
            "manifest": "#EXTM3U\n"
        }));
        assert!(stream_resolved_url(&raw)
            .unwrap()
            .starts_with("data:application/vnd.apple.mpegurl;base64,"));

        let resp = serde_json::json!({
            "streams": [
                {"url": "https://cdn/aac", "quality": "320 kbps", "format": "aac"},
                {"url": "https://cdn/lossless", "quality": "lossless", "format": "flac", "bitDepth": 16, "sampleRate": 44100},
                {"url": "https://cdn/atmos", "quality": "dolby atmos", "format": "eac3-joc", "bitrate": 768000}
            ]
        });
        let lossless = addon_stream_from_response(&resp, "lossless", false);
        assert_eq!(lossless.url, "https://cdn/lossless");
        let atmos = addon_stream_from_response(&resp, "lossless", true);
        assert_eq!(atmos.url, "https://cdn/atmos");
        let low = addon_stream_from_response(&resp, "low", false);
        assert_eq!(low.url, "https://cdn/aac");
    }

    #[test]
    fn settings_for_maps_quality_and_atmos() {
        let client = AddonClient::new("https://a.example", BTreeMap::new());
        let manifest = addon_manifest_from_json(&serde_json::json!({
            "id":"x","name":"X","resources":["search"],
            "settings":[{"key":"quality","options":["lossless","high","low"]},{"key":"atmos","options":["auto","always"]}]
        }));
        let params = client.settings_for(Some(&manifest), "lossless", true);
        assert_eq!(params.get("quality").map(|s| s.as_str()), Some("lossless"));
        assert_eq!(params.get("atmos").map(|s| s.as_str()), Some("always"));
        let params = client.settings_for(Some(&manifest), "high", false);
        assert_eq!(params.get("quality").map(|s| s.as_str()), Some("high"));
        assert_eq!(params.get("atmos").map(|s| s.as_str()), Some("auto"));
    }

    #[tokio::test]
    async fn identify_and_query_mock_rest_addon() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..4 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.contains("/manifest.json") {
                    r#"{"id":"mock","name":"Mock Addon","version":"1.0","resources":["search","stream"],"settings":[{"key":"quality","options":["lossless","high"]}]}"#.to_string()
                } else if req.contains("/search") {
                    r#"{"tracks":[{"id":"t1","title":"Mock Song","artist":"Mock Artist","duration":200}]}"#.to_string()
                } else if req.contains("/stream/") {
                    r#"{"url":"https://cdn.mock/t1.flac","format":"flac","quality":"lossless"}"#
                        .to_string()
                } else {
                    "{}".to_string()
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        let base = format!("http://{addr}");
        let (manifest, base_url) = identify_addon_source(&base).await.unwrap();
        assert_eq!(manifest.name, "Mock Addon");
        assert_eq!(base_url, base);

        let config = SourceConfig {
            id: "mock".into(),
            kind: SourceKind::Addon,
            label: "Mock Addon".into(),
            base_url: base_url.clone(),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: true,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            custom_headers: BTreeMap::new(),
        };
        let source = AddonSource::new(config);
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: false,
        };
        let candidates = source.search("mock", 10, &request).await.unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].title, "Mock Song");
        assert_eq!(candidates[0].artist, "Mock Artist");
        let stream = source.stream("t1", &request).await.unwrap().unwrap();
        assert_eq!(stream.url, "https://cdn.mock/t1.flac");
        assert!(stream.format.is_lossless);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn identify_falls_back_to_search_probe() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..7 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, body) = if req.contains("/search") {
                    ("200 OK", r#"{"tracks":[]}"#)
                } else {
                    ("404 Not Found", "not found")
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        let base = format!("http://{addr}");
        let (manifest, base_url) = identify_addon_source(&base).await.unwrap();
        assert_eq!(manifest.protocol, AddonProtocol::Rest);
        assert_eq!(manifest.resources, vec!["search", "stream"]);
        assert_eq!(base_url, base);
        server.await.unwrap();
    }
}
