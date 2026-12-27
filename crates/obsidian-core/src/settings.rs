use crate::dsp::{default_peq_bands, normalize_peq_bands, PeqBand, EQ_BAND_COUNT};
use serde_json::{json, Map, Value};

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum SettingsError {
    #[error("Unknown setting: {0}")]
    UnknownKey(String),
    #[error("Invalid value for {key}: {message}")]
    InvalidValue { key: String, message: String },
    #[error("Invalid settings JSON: {0}")]
    Json(String),
}

pub const LINUX_SETTING_KEYS: [&str; 7] = [
    "mpv_path",
    "ytdlp_path",
    "ffmpeg_path",
    "mpris_enabled",
    "notifications_enabled",
    "terminal_artwork_mode",
    "single_instance",
];

pub fn default_settings_map() -> Map<String, Value> {
    let mut map = json!({
        // Appearance
        "appearance_theme_mode": "dark",
        "reduced_effects": false,
        "classic_mini_player_dock": false,
        "sidebar_collapsed": false,
        "show_canvas": false,
        "show_canvas_in_lyrics": true,
        "spotify_canvas_auto_hide": false,
        "prioritize_spotify_canvas": true,
        "canvas_over_cellular": false,
        "live_background_enabled": true,
        "immersive_mode_enabled": true,
        "progress_bar_style": "Linear",
        "track_change_transition": "SKETCH",

        // Playback
        "audio_quality_wifi": "LOSSLESS",
        "audio_quality_cellular": "LOSSLESS",
        "dolby_atmos": true,
        "bit_perfect_mode": true,
        "output_pcm_mode": "PCM_16",
        "skip_silence_enabled": false,
        "playback_shuffle_enabled": false,
        "playback_speed": 1.0,
        "crossfade_enabled": true,
        "crossfade_duration": 5,
        "automix_enabled": false,
        "automix_performance_mode": "BALANCED",
        "automix_analysis_enabled": true,
        "automix_transition_time": 8,
        "spatial_audio_enabled": false,
        "audio_8d_enabled": false,
        "audio_8d_speed_hz": 0.125,
        "audio_8d_depth": 0.88,
        "audio_reverb_enabled": false,
        "audio_reverb_preset": "ROOM",
        "audio_reverb_room": 0.56,
        "audio_reverb_damping": 0.48,
        "audio_reverb_mix": 0.25,

        // Lyrics
        "synced_lyrics": true,
        "lyrics_blur": true,
        "prioritize_syllable_sync": true,
        "lyrics_sources": null,
        "lyrics_source_order": null,
        "translation_language": "",
        "lyrics_style": "Dynamic",

        // Downloads
        "download_quality": "LOSSLESS",
        "download_wifi_only": true,
        "download_directory": "",

        // Sources
        "jiosaavn_enabled": true,
        "addon_sources_json": "[]",
        "monochrome_focus_quality": "HI_RES_LOSSLESS",
        "monochrome_session_token": "",
        "monochrome_session_expires_sec": 0,
        "spotify_spdc_token": "",

        // Equalizer / DSP state
        "master_enabled": false,
        "band_gains": vec![0.0; EQ_BAND_COUNT],
        "selected_preset": "Flat",
        "saved_custom_presets": [],
        "analog_bass_enabled": false,
        "analog_bass_drive": 0.4,
        "analog_bass_warmth": 0.7,
        "analog_bass_drift": 0.2,
        "analog_bass_pultec_boost": 0.5,
        "analog_bass_pultec_cut": 0.3,
        "analog_bass_pultec_freq": 2,
        "tube_warmth_enabled": false,
        "tube_warmth_intensity": 0.5,
        "mobile_bass_enabled": false,
        "mobile_bass_intensity": 0.5,
        "harmonic_exciter_enabled": false,
        "harmonic_exciter_intensity": 0.5,
        "auto_device_profile": true,
        "device_type": "General",
        "device_quality_tier": 0.6,
        "crossfeed_enabled": false,
        "crossfeed_strength": 0.5,
        "sbc_mode_enabled": false,
        "loudness_enabled": false,
        "loudness_amount": 0.7,
        "loudness_reference_phon": 80,
        "peq_enabled": false,
        "peq_bands": [],
        "precise_gain_staging": true,
        "pre_gain": 0.0,
        "post_gain": 0.0,
        "hi_res_enabled": false,
        "hdr_dynamics_enabled": false,
        "dbfb_mode": "OFF",
        "hdr_mode": "OFF",
        "surround_mode": "OFF",

        // App state
        "close_to_tray": true,
        "show_os_notifications": true,
        "launch_at_login": false,
        "onboarding_complete": false,
        "bootstrap_version": 0,
        "last_youtube_sync_at": 0,
        "local_folders": [],
        "window_bounds": null,
        "last_playlist_sort": {},

        // Linux / TUI-specific keys (spec §13)
        "mpv_path": "mpv",
        "ytdlp_path": "yt-dlp",
        "ffmpeg_path": "ffmpeg",
        "mpris_enabled": true,
        "notifications_enabled": true,
        "terminal_artwork_mode": "none",
        "single_instance": true
    })
    .as_object()
    .cloned()
    .unwrap_or_default();
    map.insert(
        "peq_bands".to_string(),
        peq_bands_to_json(&default_peq_bands()),
    );
    map
}

pub fn peq_bands_to_json(bands: &[PeqBand]) -> Value {
    Value::Array(
        bands
            .iter()
            .map(|b| {
                json!({
                    "enabled": b.enabled,
                    "frequencyHz": b.frequency_hz,
                    "gainDb": b.gain_db,
                    "q": b.q
                })
            })
            .collect(),
    )
}

pub fn known_setting_keys() -> Vec<String> {
    default_settings_map().keys().cloned().collect()
}

pub fn is_known_setting(key: &str) -> bool {
    default_settings_map().contains_key(key)
}

fn is_number_array(value: &Value) -> bool {
    value
        .as_array()
        .map(|a| a.iter().all(|v| v.is_number()))
        .unwrap_or(false)
}

fn is_string_array(value: &Value) -> bool {
    value
        .as_array()
        .map(|a| a.iter().all(|v| v.is_string()))
        .unwrap_or(false)
}

fn validate_known_enum(key: &str, value: &str) -> Result<(), SettingsError> {
    let allowed: &[&str] = match key {
        "appearance_theme_mode" => &["dark", "light", "system"],
        "audio_quality_wifi" | "audio_quality_cellular" => {
            &["LOW", "MEDIUM", "HIGH", "LOSSLESS", "MONOCHROME_LOSSLESS"]
        }
        "output_pcm_mode" => &["PCM_16", "FLOAT_32"],
        "download_quality" => &["STANDARD", "HIGH", "LOSSLESS", "MONOCHROME_LOSSLESS"],
        "audio_reverb_preset" => &["STUDIO", "ROOM", "HALL", "ARENA", "CHURCH", "CUSTOM"],
        "automix_performance_mode" => &["EFFICIENT", "BALANCED", "PERFORMANCE"],
        "surround_mode" => &["OFF", "Traditional", "Front", "Wide"],
        "dbfb_mode" => &["OFF", "Normal", "High"],
        "terminal_artwork_mode" => &["none", "chafa", "kitty", "sixel"],
        _ => return Ok(()),
    };
    if allowed.iter().any(|v| v.eq_ignore_ascii_case(value)) {
        Ok(())
    } else {
        Err(SettingsError::InvalidValue {
            key: key.to_string(),
            message: format!("expected one of {}", allowed.join(", ")),
        })
    }
}

fn validate_range(key: &str, value: f64) -> Result<(), SettingsError> {
    let (min, max) = match key {
        "playback_speed" => (0.5, 2.0),
        "crossfade_duration" => (1.0, 12.0),
        "automix_transition_time" => (1.0, 15.0),
        "audio_8d_speed_hz" => (0.05, 0.35),
        "audio_8d_depth" => (0.2, 1.0),
        "audio_reverb_room" => (0.1, 0.98),
        "audio_reverb_damping" => (0.05, 0.95),
        "audio_reverb_mix" => (0.0, 0.75),
        "pre_gain" | "post_gain" => (-12.0, 12.0),
        "crossfeed_strength" => (0.0, 1.0),
        "analog_bass_drive"
        | "analog_bass_warmth"
        | "analog_bass_drift"
        | "analog_bass_pultec_boost"
        | "analog_bass_pultec_cut"
        | "tube_warmth_intensity"
        | "mobile_bass_intensity"
        | "harmonic_exciter_intensity"
        | "device_quality_tier"
        | "loudness_amount" => (0.0, 1.0),
        "loudness_reference_phon" => (20.0, 90.0),
        "analog_bass_pultec_freq" => (0.0, 3.0),
        "monochrome_session_expires_sec"
        | "last_youtube_sync_at"
        | "bootstrap_version"
        | "playlist_count" => (0.0, 9_007_199_254_740_991.0),
        _ => return Ok(()),
    };
    if value.is_finite() && value >= min && value <= max {
        Ok(())
    } else {
        Err(SettingsError::InvalidValue {
            key: key.to_string(),
            message: format!("must be between {min} and {max}"),
        })
    }
}

pub fn validate_setting(key: &str, value: &Value) -> Result<(), SettingsError> {
    let defaults = default_settings_map();
    let Some(default) = defaults.get(key) else {
        return Err(SettingsError::UnknownKey(key.to_string()));
    };
    match default {
        Value::Null => {
            let ok = match key {
                "window_bounds" => value.is_null() || value.is_object(),
                "lyrics_sources" | "lyrics_source_order" => {
                    value.is_null() || is_string_array(value)
                }
                _ => value.is_null(),
            };
            if !ok {
                return Err(SettingsError::InvalidValue {
                    key: key.to_string(),
                    message: match key {
                        "window_bounds" => "expected null or an object".to_string(),
                        _ => "expected null or an array of strings".to_string(),
                    },
                });
            }
        }
        Value::Bool(_) => {
            if !value.is_boolean() {
                return Err(SettingsError::InvalidValue {
                    key: key.to_string(),
                    message: "expected a boolean".to_string(),
                });
            }
        }
        Value::Number(_) => {
            let Some(n) = value.as_f64() else {
                return Err(SettingsError::InvalidValue {
                    key: key.to_string(),
                    message: "expected a number".to_string(),
                });
            };
            validate_range(key, n)?;
        }
        Value::String(_) => {
            let Some(s) = value.as_str() else {
                return Err(SettingsError::InvalidValue {
                    key: key.to_string(),
                    message: "expected a string".to_string(),
                });
            };
            validate_known_enum(key, s)?;
        }
        Value::Array(_) => {
            if key == "band_gains" {
                let Some(items) = value.as_array() else {
                    return Err(SettingsError::InvalidValue {
                        key: key.to_string(),
                        message: "expected an array of numbers".to_string(),
                    });
                };
                if items.len() != EQ_BAND_COUNT {
                    return Err(SettingsError::InvalidValue {
                        key: key.to_string(),
                        message: format!("expected {EQ_BAND_COUNT} gains"),
                    });
                }
                for item in items {
                    let Some(n) = item.as_f64() else {
                        return Err(SettingsError::InvalidValue {
                            key: key.to_string(),
                            message: "expected an array of numbers".to_string(),
                        });
                    };
                    if !(-12.0..=12.0).contains(&n) {
                        return Err(SettingsError::InvalidValue {
                            key: key.to_string(),
                            message: "band gains must be between -12 and 12 dB".to_string(),
                        });
                    }
                }
            } else if key == "peq_bands" || key == "saved_custom_presets" {
                if !value.is_array() {
                    return Err(SettingsError::InvalidValue {
                        key: key.to_string(),
                        message: "expected an array".to_string(),
                    });
                }
            } else if !is_string_array(value) && !is_number_array(value) {
                return Err(SettingsError::InvalidValue {
                    key: key.to_string(),
                    message: "expected an array".to_string(),
                });
            }
        }
        Value::Object(_) => {
            if !value.is_object() {
                return Err(SettingsError::InvalidValue {
                    key: key.to_string(),
                    message: "expected an object".to_string(),
                });
            }
        }
    }
    Ok(())
}

fn clamp_f64(value: &mut Value, min: f64, max: f64) {
    if let Some(n) = value.as_f64() {
        let clamped = n.max(min).min(max);
        if (clamped - n).abs() > 1e-9 {
            *value = json!(clamped);
        }
    }
}

fn normalize_field(key: &str, value: &mut Value, default: &Value) {
    match default {
        Value::Bool(_) => {
            if !value.is_boolean() {
                *value = default.clone();
            }
        }
        Value::Number(_) => {
            if value.as_f64().is_none() {
                *value = default.clone();
            } else {
                match key {
                    "playback_speed" => clamp_f64(value, 0.5, 2.0),
                    "crossfade_duration" => clamp_f64(value, 1.0, 12.0),
                    "automix_transition_time" => clamp_f64(value, 1.0, 15.0),
                    "audio_8d_speed_hz" => clamp_f64(value, 0.05, 0.35),
                    "audio_8d_depth" => clamp_f64(value, 0.2, 1.0),
                    "audio_reverb_room" => clamp_f64(value, 0.1, 0.98),
                    "audio_reverb_damping" => clamp_f64(value, 0.05, 0.95),
                    "audio_reverb_mix" => clamp_f64(value, 0.0, 0.75),
                    "pre_gain" | "post_gain" => clamp_f64(value, -12.0, 12.0),
                    "crossfeed_strength" => clamp_f64(value, 0.0, 1.0),
                    "analog_bass_drive"
                    | "analog_bass_warmth"
                    | "analog_bass_drift"
                    | "analog_bass_pultec_boost"
                    | "analog_bass_pultec_cut"
                    | "tube_warmth_intensity"
                    | "mobile_bass_intensity"
                    | "harmonic_exciter_intensity"
                    | "device_quality_tier"
                    | "loudness_amount" => clamp_f64(value, 0.0, 1.0),
                    "loudness_reference_phon" => clamp_f64(value, 20.0, 90.0),
                    "analog_bass_pultec_freq" => clamp_f64(value, 0.0, 3.0),
                    _ => {}
                }
            }
        }
        Value::String(_) => {
            match value.as_str() {
                Some(s) => {
                    if validate_known_enum(key, s).is_err() {
                        *value = default.clone();
                    }
                }
                None => *value = default.clone(),
            };
        }
        Value::Null => {
            // lyrics_sources / lyrics_source_order / window_bounds keep null
            match key {
                "window_bounds" => {
                    if !value.is_null() && !value.is_object() {
                        *value = Value::Null;
                    }
                }
                "lyrics_sources" | "lyrics_source_order" => {
                    if !value.is_null() && !is_string_array(value) {
                        *value = Value::Null;
                    }
                }
                _ => {
                    if value.is_null() {
                        *value = default.clone();
                    }
                }
            }
        }
        Value::Array(_) => {
            if !value.is_array() {
                *value = default.clone();
            }
        }
        Value::Object(_) => {
            if !value.is_object() {
                *value = default.clone();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    values: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            values: default_settings_map(),
        }
    }
}

impl Settings {
    pub fn defaults() -> Self {
        Self::default()
    }

    pub fn from_value(raw: Value) -> Result<Self, SettingsError> {
        let Some(obj) = raw.as_object() else {
            return Err(SettingsError::Json(
                "settings must be a JSON object".to_string(),
            ));
        };
        let defaults = default_settings_map();
        let mut values = Map::new();
        for (key, default) in &defaults {
            let mut value = obj.get(key).cloned().unwrap_or_else(|| default.clone());
            normalize_field(key, &mut value, default);
            values.insert(key.clone(), value);
        }
        // Preserve unknown keys so a migrated/forward-compatible settings file round-trips.
        for (key, value) in obj {
            if !values.contains_key(key) {
                values.insert(key.clone(), value.clone());
            }
        }
        let mut settings = Self { values };
        settings.sanitize_composites();
        Ok(settings)
    }

    pub fn from_json_str(json: &str) -> Result<Self, SettingsError> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| SettingsError::Json(e.to_string()))?;
        Self::from_value(value)
    }

    fn sanitize_composites(&mut self) {
        // band_gains must have exactly 15 finite values in [-12, 12]
        let gains_ok = self
            .values
            .get("band_gains")
            .and_then(|v| v.as_array())
            .map(|a| a.len() == EQ_BAND_COUNT && a.iter().all(|v| v.is_number()))
            .unwrap_or(false);
        if !gains_ok {
            self.values
                .insert("band_gains".to_string(), json!(vec![0.0; EQ_BAND_COUNT]));
        } else if let Some(items) = self
            .values
            .get_mut("band_gains")
            .and_then(|v| v.as_array_mut())
        {
            for item in items.iter_mut() {
                let n = item.as_f64().unwrap_or(0.0).clamp(-12.0, 12.0);
                *item = json!((n * 100.0).round() / 100.0);
            }
        }
        let normalized_peq = normalize_peq_bands(self.values.get("peq_bands"));
        self.values
            .insert("peq_bands".to_string(), peq_bands_to_json(&normalized_peq));
        if self.str("appearance_theme_mode").is_empty() {
            self.values
                .insert("appearance_theme_mode".to_string(), json!("dark"));
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub fn bool(&self, key: &str) -> bool {
        self.values
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn str(&self, key: &str) -> &str {
        self.values.get(key).and_then(|v| v.as_str()).unwrap_or("")
    }

    pub fn i64(&self, key: &str) -> i64 {
        self.values
            .get(key)
            .and_then(|v| v.as_i64())
            .or_else(|| {
                self.values
                    .get(key)
                    .and_then(|v| v.as_f64())
                    .map(|f| f as i64)
            })
            .unwrap_or(0)
    }

    pub fn f64(&self, key: &str) -> f64 {
        self.values.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
    }

    pub fn string_list(&self, key: &str) -> Vec<String> {
        self.values
            .get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn optional_string_list(&self, key: &str) -> Option<Vec<String>> {
        match self.values.get(key) {
            Some(Value::Array(a)) => Some(
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect(),
            ),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, value: Value) -> Result<(), SettingsError> {
        validate_setting(key, &value)?;
        let mut normalized = value;
        if let Some(default) = default_settings_map().get(key) {
            if key == "band_gains" {
                if let Some(items) = normalized.as_array_mut() {
                    for item in items.iter_mut() {
                        if let Some(n) = item.as_f64() {
                            *item = json!(n.clamp(-12.0, 12.0));
                        }
                    }
                }
            }
            normalize_field(key, &mut normalized, default);
        }
        self.values.insert(key.to_string(), normalized);
        if key == "peq_bands" || key == "band_gains" {
            self.sanitize_composites();
        }
        Ok(())
    }

    pub fn set_bool(&mut self, key: &str, value: bool) -> Result<(), SettingsError> {
        self.set(key, json!(value))
    }

    pub fn set_str(&mut self, key: &str, value: &str) -> Result<(), SettingsError> {
        self.set(key, json!(value))
    }

    pub fn set_i64(&mut self, key: &str, value: i64) -> Result<(), SettingsError> {
        self.set(key, json!(value))
    }

    pub fn set_f64(&mut self, key: &str, value: f64) -> Result<(), SettingsError> {
        self.set(key, json!(value))
    }

    pub fn set_many(&mut self, entries: &[(String, Value)]) -> Result<(), SettingsError> {
        for (key, value) in entries {
            validate_setting(key, value)?;
        }
        for (key, value) in entries {
            self.set(key, value.clone())?;
        }
        Ok(())
    }

    pub fn reset(&mut self) {
        self.values = default_settings_map();
    }

    pub fn as_map(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn to_value(&self) -> Value {
        Value::Object(self.values.clone())
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(&self.to_value()).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn band_gains(&self) -> [f64; EQ_BAND_COUNT] {
        let mut out = [0.0; EQ_BAND_COUNT];
        if let Some(items) = self.values.get("band_gains").and_then(|v| v.as_array()) {
            for (i, item) in items.iter().take(EQ_BAND_COUNT).enumerate() {
                out[i] = item.as_f64().unwrap_or(0.0);
            }
        }
        out
    }

    pub fn set_band_gain(&mut self, index: usize, gain_db: f64) -> Result<(), SettingsError> {
        if index >= EQ_BAND_COUNT {
            return Err(SettingsError::InvalidValue {
                key: "band_gains".to_string(),
                message: format!("band index {index} out of range"),
            });
        }
        let mut gains = self.band_gains();
        gains[index] = gain_db.clamp(-12.0, 12.0);
        self.set("band_gains", json!(gains.to_vec()))
    }

    pub fn apply_eq_preset(&mut self, name: &str) -> Result<(), SettingsError> {
        let Some(gains) = crate::dsp::preset_gains_by_name(name) else {
            return Err(SettingsError::InvalidValue {
                key: "selected_preset".to_string(),
                message: format!("unknown preset: {name}"),
            });
        };
        self.set("band_gains", json!(gains.to_vec()))?;
        self.set("selected_preset", json!(name))?;
        Ok(())
    }

    pub fn peq_bands(&self) -> Vec<PeqBand> {
        normalize_peq_bands(self.values.get("peq_bands"))
    }

    pub fn local_folders(&self) -> Vec<String> {
        self.string_list("local_folders")
    }

    pub fn lyrics_sources(&self) -> Option<Vec<String>> {
        self.optional_string_list("lyrics_sources")
    }

    pub fn lyrics_source_order(&self) -> Option<Vec<String>> {
        self.optional_string_list("lyrics_source_order")
    }

    pub fn mpv_path(&self) -> String {
        let value = self.str("mpv_path");
        if value.trim().is_empty() {
            "mpv".to_string()
        } else {
            value.to_string()
        }
    }

    pub fn ytdlp_path(&self) -> String {
        let value = self.str("ytdlp_path");
        if value.trim().is_empty() {
            "yt-dlp".to_string()
        } else {
            value.to_string()
        }
    }

    pub fn ffmpeg_path(&self) -> String {
        let value = self.str("ffmpeg_path");
        if value.trim().is_empty() {
            "ffmpeg".to_string()
        } else {
            value.to_string()
        }
    }

    pub fn download_directory(&self) -> Option<String> {
        let value = self.str("download_directory");
        if value.trim().is_empty() {
            None
        } else {
            Some(value.to_string())
        }
    }

    pub fn crossfade_duration_secs(&self) -> f64 {
        self.f64("crossfade_duration").clamp(1.0, 12.0)
    }

    pub fn playback_speed(&self) -> f64 {
        self.f64("playback_speed").clamp(0.5, 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::EQ_BAND_COUNT;

    #[test]
    fn defaults_round_trip_through_json() {
        let settings = Settings::default();
        let json = settings.to_json_pretty();
        let parsed = Settings::from_json_str(&json).unwrap();
        assert_eq!(settings, parsed);
        assert_eq!(settings.str("audio_quality_wifi"), "LOSSLESS");
        assert!(settings.bool("jiosaavn_enabled"));
        assert_eq!(settings.i64("crossfade_duration"), 5);
        assert_eq!(settings.peq_bands().len(), 16);
    }

    #[test]
    fn partial_android_settings_are_merged_with_defaults_and_nullable_keys_kept() {
        let raw = r#"{
            "audio_quality_wifi": "HIGH",
            "bit_perfect_mode": false,
            "lyrics_sources": ["LRCLIB"],
            "lyrics_source_order": null,
            "window_bounds": {"width": 800, "height": 600, "maximized": false},
            "unknown_future_key": 42
        }"#;
        let settings = Settings::from_json_str(raw).unwrap();
        assert_eq!(settings.str("audio_quality_wifi"), "HIGH");
        assert!(!settings.bool("bit_perfect_mode"));
        assert_eq!(settings.lyrics_sources(), Some(vec!["LRCLIB".to_string()]));
        assert_eq!(settings.lyrics_source_order(), None);
        assert_eq!(settings.i64("crossfade_duration"), 5);
        assert_eq!(settings.get("unknown_future_key"), Some(&json!(42)));
    }

    #[test]
    fn normalize_clamps_ranges_and_repairs_bad_arrays() {
        let raw = json!({
            "playback_speed": 9.0,
            "crossfade_duration": 0,
            "band_gains": [1, 2, 3],
            "appearance_theme_mode": "neon",
            "peq_bands": [{"enabled": true, "frequencyHz": 5, "gainDb": 99, "q": 100}]
        });
        let settings = Settings::from_value(raw).unwrap();
        assert_eq!(settings.f64("playback_speed"), 2.0);
        assert_eq!(settings.i64("crossfade_duration"), 1);
        assert_eq!(settings.band_gains(), [0.0; EQ_BAND_COUNT]);
        assert_eq!(settings.str("appearance_theme_mode"), "dark");
        let peq = settings.peq_bands();
        assert!(peq[0].enabled);
        assert_eq!(peq[0].frequency_hz, 20.0);
        assert_eq!(peq[0].gain_db, 15.0);
        assert_eq!(peq[0].q, 18.0);
        assert!(!peq[1].enabled);
        assert_eq!(peq[1].frequency_hz, 40.0);
    }

    #[test]
    fn set_rejects_unknown_keys_and_out_of_range_values() {
        let mut settings = Settings::default();
        assert_eq!(
            settings.set("not_a_setting", json!(true)),
            Err(SettingsError::UnknownKey("not_a_setting".into()))
        );
        assert!(matches!(
            settings.set("playback_speed", json!(4.0)),
            Err(SettingsError::InvalidValue { .. })
        ));
        assert!(matches!(
            settings.set("band_gains", json!([1.0, 2.0])),
            Err(SettingsError::InvalidValue { .. })
        ));
        assert!(settings.set("volume", json!(1)).is_err());
        assert!(settings.set("playback_speed", json!(1.5)).is_ok());
        assert_eq!(settings.f64("playback_speed"), 1.5);
    }

    #[test]
    fn set_many_is_atomic_on_validation_failure() {
        let mut settings = Settings::default();
        let entries = vec![
            ("playback_speed".to_string(), json!(1.25)),
            ("crossfade_duration".to_string(), json!(99)),
        ];
        assert!(settings.set_many(&entries).is_err());
        assert_eq!(settings.f64("playback_speed"), 1.0);
    }

    #[test]
    fn eq_preset_updates_gains_and_selected_preset() {
        let mut settings = Settings::default();
        settings.apply_eq_preset("Bass Boost").unwrap();
        assert_eq!(settings.str("selected_preset"), "Bass Boost");
        assert_eq!(settings.band_gains()[0], 5.5);
        assert!(settings.apply_eq_preset("Nope").is_err());
    }

    #[test]
    fn linux_specific_keys_have_defaults() {
        let settings = Settings::default();
        for key in LINUX_SETTING_KEYS {
            assert!(settings.get(key).is_some(), "missing {key}");
        }
        assert_eq!(settings.mpv_path(), "mpv");
        assert!(settings.bool("mpris_enabled"));
        assert_eq!(settings.str("terminal_artwork_mode"), "none");
    }
}
