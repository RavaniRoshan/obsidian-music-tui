use crate::settings::Settings;
use serde::{Deserialize, Serialize};

pub const EQ_BAND_COUNT: usize = 15;
pub const EQ_BAND_FREQUENCIES: [f64; EQ_BAND_COUNT] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0,
    10000.0, 16000.0,
];
pub const EQ_BAND_LABELS: [&str; EQ_BAND_COUNT] = [
    "25", "40", "63", "100", "160", "250", "400", "630", "1k", "1.6k", "2.5k", "4k", "6.3k", "10k",
    "16k",
];
pub const EQ_MIN_DB: f64 = -12.0;
pub const EQ_MAX_DB: f64 = 12.0;
pub const EQ_BAND_Q: f64 = 1.4;

pub const PEQ_BAND_COUNT: usize = 16;
pub const PEQ_MIN_FREQUENCY_HZ: f64 = 20.0;
pub const PEQ_MAX_FREQUENCY_HZ: f64 = 20_000.0;
pub const PEQ_MIN_GAIN_DB: f64 = -15.0;
pub const PEQ_MAX_GAIN_DB: f64 = 15.0;
pub const PEQ_MIN_Q: f64 = 0.1;
pub const PEQ_MAX_Q: f64 = 18.0;
pub const PEQ_DEFAULT_Q: f64 = 1.0;
pub const PEQ_DEFAULT_FREQUENCIES: [f64; PEQ_BAND_COUNT] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0,
    10000.0, 16000.0, 20000.0,
];

pub const PULTEC_FREQUENCIES: [f64; 4] = [20.0, 30.0, 60.0, 100.0];
pub const PULTEC_MAX_BOOST_DB: f64 = 8.0;
pub const PULTEC_MAX_CUT_DB: f64 = 4.0;
pub const HI_RES_HIGH_SHELF_DB: f64 = 2.5;
pub const LOUDNESS_MIN_PHON: f64 = 20.0;
pub const LOUDNESS_MAX_PHON: f64 = 90.0;
pub const LOUDNESS_DEFAULT_REFERENCE_PHON: f64 = 80.0;
pub const LOUDNESS_MAX_BOOST_DB: f64 = 12.0;

pub const SBC_CONDITIONING_CURVE_DB: [f64; EQ_BAND_COUNT] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.4, -0.8, 0.5, 2.0, -6.5,
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeqBand {
    pub enabled: bool,
    pub frequency_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

pub fn default_peq_bands() -> Vec<PeqBand> {
    (0..PEQ_BAND_COUNT)
        .map(|i| PeqBand {
            enabled: false,
            frequency_hz: PEQ_DEFAULT_FREQUENCIES[i],
            gain_db: 0.0,
            q: PEQ_DEFAULT_Q,
        })
        .collect()
}

fn clamp_number(value: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if !value.is_finite() {
        return fallback;
    }
    value.max(min).min(max)
}

pub fn normalize_peq_bands(raw: Option<&serde_json::Value>) -> Vec<PeqBand> {
    let defaults = default_peq_bands();
    let Some(items) = raw.and_then(|v| v.as_array()) else {
        return defaults;
    };
    defaults
        .into_iter()
        .enumerate()
        .map(|(i, def)| {
            let Some(src) = items.get(i).and_then(|v| v.as_object()) else {
                return def;
            };
            let enabled = src
                .get("enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let frequency_hz = clamp_number(
                src.get("frequencyHz")
                    .or_else(|| src.get("frequency_hz"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(def.frequency_hz),
                PEQ_MIN_FREQUENCY_HZ,
                PEQ_MAX_FREQUENCY_HZ,
                def.frequency_hz,
            );
            let gain_db = clamp_number(
                src.get("gainDb")
                    .or_else(|| src.get("gain_db"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0),
                PEQ_MIN_GAIN_DB,
                PEQ_MAX_GAIN_DB,
                0.0,
            );
            let q = clamp_number(
                src.get("q")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(PEQ_DEFAULT_Q),
                PEQ_MIN_Q,
                PEQ_MAX_Q,
                PEQ_DEFAULT_Q,
            );
            PeqBand {
                enabled,
                frequency_hz,
                gain_db,
                q,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct EqPreset {
    pub name: &'static str,
    pub gains: [f64; EQ_BAND_COUNT],
}

pub const BUILT_IN_EQ_PRESETS: [EqPreset; 8] = [
    EqPreset {
        name: "Flat",
        gains: [0.0; EQ_BAND_COUNT],
    },
    EqPreset {
        name: "Bass Boost",
        gains: [
            5.5, 5.0, 4.0, 3.0, 1.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
    },
    EqPreset {
        name: "Treble Boost",
        gains: [
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 4.5, 5.0, 5.5,
        ],
    },
    EqPreset {
        name: "Rock",
        gains: [
            4.5, 3.5, 2.5, 1.0, -0.5, -1.0, 0.5, 1.5, 2.5, 3.0, 3.5, 4.0, 4.0, 4.5, 5.0,
        ],
    },
    EqPreset {
        name: "Electronic",
        gains: [
            5.0, 4.5, 3.5, 1.5, 0.0, -1.0, 0.5, 1.0, 1.5, 2.5, 3.5, 4.0, 4.5, 5.0, 5.0,
        ],
    },
    EqPreset {
        name: "Vocal",
        gains: [
            -1.5, -1.0, -0.5, 0.0, 1.0, 2.0, 2.5, 3.0, 2.5, 1.5, 1.0, 0.0, -0.5, -1.0, -1.5,
        ],
    },
    EqPreset {
        name: "Classical",
        gains: [
            3.0, 2.5, 2.0, 1.5, 1.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0,
        ],
    },
    EqPreset {
        name: "Pop",
        gains: [
            1.5, 2.0, 3.0, 3.5, 2.0, 0.5, 0.0, 0.5, 1.0, 2.0, 3.0, 3.5, 3.0, 2.5, 2.0,
        ],
    },
];

pub fn preset_gains_by_name(name: &str) -> Option<[f64; EQ_BAND_COUNT]> {
    BUILT_IN_EQ_PRESETS
        .iter()
        .find(|p| p.name == name)
        .map(|p| {
            let mut gains = p.gains;
            for g in gains.iter_mut() {
                *g = g.clamp(EQ_MIN_DB, EQ_MAX_DB);
            }
            gains
        })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbPresetDef {
    pub key: &'static str,
    pub label: &'static str,
    pub room_size: f64,
    pub damping: f64,
    pub mix: f64,
}

pub const REVERB_PRESETS: [ReverbPresetDef; 6] = [
    ReverbPresetDef {
        key: "STUDIO",
        label: "Studio",
        room_size: 0.34,
        damping: 0.62,
        mix: 0.16,
    },
    ReverbPresetDef {
        key: "ROOM",
        label: "Room",
        room_size: 0.56,
        damping: 0.48,
        mix: 0.25,
    },
    ReverbPresetDef {
        key: "HALL",
        label: "Hall",
        room_size: 0.78,
        damping: 0.38,
        mix: 0.36,
    },
    ReverbPresetDef {
        key: "ARENA",
        label: "Arena",
        room_size: 0.90,
        damping: 0.30,
        mix: 0.44,
    },
    ReverbPresetDef {
        key: "CHURCH",
        label: "Church",
        room_size: 0.95,
        damping: 0.24,
        mix: 0.50,
    },
    ReverbPresetDef {
        key: "CUSTOM",
        label: "Custom",
        room_size: 0.62,
        damping: 0.45,
        mix: 0.28,
    },
];

pub fn reverb_preset(key: &str) -> ReverbPresetDef {
    REVERB_PRESETS
        .iter()
        .find(|p| p.key.eq_ignore_ascii_case(key))
        .copied()
        .unwrap_or(REVERB_PRESETS[1])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceProfileDef {
    pub key: &'static str,
    pub label: &'static str,
    pub bass_range: (f64, f64),
    pub treble_range: (f64, f64),
}

pub const DEVICE_PROFILES: [DeviceProfileDef; 6] = [
    DeviceProfileDef {
        key: "General",
        label: "General",
        bass_range: (1.0, 1.0),
        treble_range: (1.0, 1.0),
    },
    DeviceProfileDef {
        key: "Iem",
        label: "In-Ear Monitor",
        bass_range: (0.6, 0.95),
        treble_range: (0.35, 0.9),
    },
    DeviceProfileDef {
        key: "OnEar",
        label: "On-Ear Headphones",
        bass_range: (0.4, 0.7),
        treble_range: (0.4, 0.75),
    },
    DeviceProfileDef {
        key: "OverEar",
        label: "Over-Ear Headphones",
        bass_range: (0.5, 0.9),
        treble_range: (0.45, 0.9),
    },
    DeviceProfileDef {
        key: "CompactSpeaker",
        label: "Compact Speaker",
        bass_range: (0.2, 0.55),
        treble_range: (0.5, 0.8),
    },
    DeviceProfileDef {
        key: "HomeSpeaker",
        label: "Home Speaker",
        bass_range: (0.6, 1.0),
        treble_range: (0.6, 0.95),
    },
];

pub fn normalize_device_type(raw: &str) -> &'static str {
    let value = raw.trim().to_lowercase();
    DEVICE_PROFILES
        .iter()
        .find(|d| d.key.to_lowercase() == value || d.label.to_lowercase() == value)
        .map(|d| d.key)
        .unwrap_or("General")
}

fn lerp(range: (f64, f64), t: f64) -> f64 {
    let clamped = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    range.0 + (range.1 - range.0) * clamped
}

pub fn device_extensions(device_type: &str, quality_tier: f64) -> (f64, f64) {
    let key = normalize_device_type(device_type);
    let def = DEVICE_PROFILES
        .iter()
        .find(|d| d.key == key)
        .unwrap_or(&DEVICE_PROFILES[0]);
    (
        lerp(def.bass_range, quality_tier),
        lerp(def.treble_range, quality_tier),
    )
}

pub fn dbfb_gain_db(mode: &str) -> f64 {
    match mode.trim().to_lowercase().as_str() {
        "normal" => 3.0,
        "high" => 6.0,
        _ => 0.0,
    }
}

pub fn surround_width(mode: &str) -> f64 {
    match mode.trim().to_lowercase().as_str() {
        "traditional" => 1.3,
        "front" => 1.5,
        "wide" => 1.8,
        _ => 1.0,
    }
}

pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct DspConfig {
    pub bit_perfect: bool,
    pub pcm_mode: String,
    pub eq_enabled: bool,
    pub band_gains: [f64; EQ_BAND_COUNT],
    pub preamp_db: f64,
    pub post_gain_db: f64,
    pub analog_bass_enabled: bool,
    pub analog_bass_boost_db: f64,
    pub analog_bass_cut_db: f64,
    pub analog_bass_frequency_hz: f64,
    pub dbfb_mode: String,
    pub dbfb_gain_db: f64,
    pub hi_res: bool,
    pub peq_enabled: bool,
    pub peq_bands: Vec<PeqBand>,
    pub device_type: String,
    pub device_quality_tier: f64,
    pub device_bass_extension: f64,
    pub device_treble_extension: f64,
    pub spatial_delay_ms: f64,
    pub panning_8d_enabled: bool,
    pub panning_8d_speed_hz: f64,
    pub panning_8d_depth: f64,
    pub reverb_enabled: bool,
    pub reverb_preset: String,
    pub reverb_room: f64,
    pub reverb_damping: f64,
    pub reverb_mix: f64,
    pub exciter_enabled: bool,
    pub exciter_intensity: f64,
    pub tube_warmth_enabled: bool,
    pub tube_warmth_intensity: f64,
    pub mobile_bass_enabled: bool,
    pub mobile_bass_intensity: f64,
    pub skip_silence: bool,
    pub crossfeed_enabled: bool,
    pub crossfeed_strength: f64,
    pub surround_mode: String,
    pub surround_width: f64,
    pub loudness_enabled: bool,
    pub loudness_amount: f64,
    pub hdr_dynamics_enabled: bool,
    pub hdr_mode: String,
    pub sbc_mode_enabled: bool,
    pub master_enabled: bool,
}

pub fn dsp_config_from_settings(settings: &Settings) -> DspConfig {
    let gains = settings.band_gains();
    let device_type = settings.str("device_type").to_string();
    let tier = settings.f64("device_quality_tier");
    let (bass_ext, treble_ext) = device_extensions(&device_type, tier);
    let pultec_index = settings.i64("analog_bass_pultec_freq").clamp(0, 3) as usize;
    let reverb_preset_key = settings.str("audio_reverb_preset").to_string();
    let preset = reverb_preset(&reverb_preset_key);
    let reverb_room = if reverb_preset_key.eq_ignore_ascii_case("CUSTOM") {
        settings.f64("audio_reverb_room")
    } else {
        preset.room_size
    };
    let reverb_damping = if reverb_preset_key.eq_ignore_ascii_case("CUSTOM") {
        settings.f64("audio_reverb_damping")
    } else {
        preset.damping
    };
    let reverb_mix = if reverb_preset_key.eq_ignore_ascii_case("CUSTOM") {
        settings.f64("audio_reverb_mix")
    } else {
        preset.mix
    };
    DspConfig {
        bit_perfect: settings.bool("bit_perfect_mode"),
        pcm_mode: settings.str("output_pcm_mode").to_string(),
        eq_enabled: settings.bool("master_enabled"),
        band_gains: gains,
        preamp_db: settings.f64("pre_gain"),
        post_gain_db: settings.f64("post_gain"),
        analog_bass_enabled: settings.bool("analog_bass_enabled"),
        analog_bass_boost_db: settings.f64("analog_bass_pultec_boost") * PULTEC_MAX_BOOST_DB,
        analog_bass_cut_db: settings.f64("analog_bass_pultec_cut") * PULTEC_MAX_CUT_DB,
        analog_bass_frequency_hz: PULTEC_FREQUENCIES[pultec_index],
        dbfb_mode: settings.str("dbfb_mode").to_string(),
        dbfb_gain_db: dbfb_gain_db(settings.str("dbfb_mode")),
        hi_res: settings.bool("hi_res_enabled"),
        peq_enabled: settings.bool("peq_enabled"),
        peq_bands: settings.peq_bands(),
        device_type,
        device_quality_tier: tier,
        device_bass_extension: bass_ext,
        device_treble_extension: treble_ext,
        spatial_delay_ms: 8.0 + 8.0 * tier,
        panning_8d_enabled: settings.bool("audio_8d_enabled"),
        panning_8d_speed_hz: settings.f64("audio_8d_speed_hz"),
        panning_8d_depth: settings.f64("audio_8d_depth"),
        reverb_enabled: settings.bool("audio_reverb_enabled"),
        reverb_preset: reverb_preset_key,
        reverb_room,
        reverb_damping,
        reverb_mix,
        exciter_enabled: settings.bool("harmonic_exciter_enabled"),
        exciter_intensity: settings.f64("harmonic_exciter_intensity"),
        tube_warmth_enabled: settings.bool("tube_warmth_enabled"),
        tube_warmth_intensity: settings.f64("tube_warmth_intensity"),
        mobile_bass_enabled: settings.bool("mobile_bass_enabled"),
        mobile_bass_intensity: settings.f64("mobile_bass_intensity"),
        skip_silence: settings.bool("skip_silence_enabled"),
        crossfeed_enabled: settings.bool("crossfeed_enabled"),
        crossfeed_strength: settings.f64("crossfeed_strength"),
        surround_mode: settings.str("surround_mode").to_string(),
        surround_width: surround_width(settings.str("surround_mode")),
        loudness_enabled: settings.bool("loudness_enabled"),
        loudness_amount: settings.f64("loudness_amount"),
        hdr_dynamics_enabled: settings.bool("hdr_dynamics_enabled"),
        hdr_mode: settings.str("hdr_mode").to_string(),
        sbc_mode_enabled: settings.bool("sbc_mode_enabled"),
        master_enabled: settings.bool("master_enabled"),
    }
}

fn fmt_num(value: f64) -> String {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if (rounded - rounded.round()).abs() < f64::EPSILON {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{:.4}", rounded);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Builds the mpv `af` filter chain from the persisted settings. Returns `None` when the
/// chain is empty (for example in bit-perfect mode).
pub fn build_mpv_audio_filters(settings: &Settings) -> Option<String> {
    let config = dsp_config_from_settings(settings);
    build_mpv_audio_filters_from_config(&config)
}

pub fn build_mpv_audio_filters_from_config(config: &DspConfig) -> Option<String> {
    if config.bit_perfect {
        return None;
    }
    let mut filters: Vec<String> = Vec::new();

    if config.eq_enabled {
        for (i, gain) in config.band_gains.iter().enumerate() {
            if gain.abs() < 1e-6 {
                continue;
            }
            filters.push(format!(
                "equalizer=f={}:t=q:w={}:g={}",
                fmt_num(EQ_BAND_FREQUENCIES[i]),
                fmt_num(EQ_BAND_Q),
                fmt_num(*gain)
            ));
        }
    }

    if config.peq_enabled {
        for band in &config.peq_bands {
            if !band.enabled || band.gain_db.abs() < 1e-6 {
                continue;
            }
            filters.push(format!(
                "equalizer=f={}:t=q:w={}:g={}",
                fmt_num(band.frequency_hz),
                fmt_num(band.q),
                fmt_num(band.gain_db)
            ));
        }
    }

    if config.sbc_mode_enabled {
        for (i, gain) in SBC_CONDITIONING_CURVE_DB.iter().enumerate() {
            if gain.abs() < 1e-6 {
                continue;
            }
            filters.push(format!(
                "equalizer=f={}:t=q:w={}:g={}",
                fmt_num(EQ_BAND_FREQUENCIES[i]),
                fmt_num(EQ_BAND_Q),
                fmt_num(*gain)
            ));
        }
    }

    if config.analog_bass_enabled {
        if config.analog_bass_boost_db.abs() > 1e-6 {
            filters.push(format!(
                "bass=g={}:f={}:t=q:w=0.7",
                fmt_num(config.analog_bass_boost_db),
                fmt_num(config.analog_bass_frequency_hz)
            ));
        }
        if config.analog_bass_cut_db.abs() > 1e-6 {
            filters.push(format!(
                "equalizer=f={}:t=q:w=1:g={}",
                fmt_num(config.analog_bass_frequency_hz),
                fmt_num(-config.analog_bass_cut_db)
            ));
        }
    }

    if config.dbfb_gain_db.abs() > 1e-6 {
        filters.push(format!(
            "bass=g={}:f=80:t=q:w=0.7",
            fmt_num(config.dbfb_gain_db)
        ));
    }

    if config.hi_res {
        filters.push(format!(
            "highshelf=f=12000:t=q:w=0.7:g={}",
            fmt_num(HI_RES_HIGH_SHELF_DB)
        ));
    }

    if config.master_enabled && (config.device_bass_extension - 1.0).abs() > 1e-6 {
        let gain = (config.device_bass_extension - 1.0) * 6.0;
        filters.push(format!("bass=g={}:f=90:t=q:w=0.7", fmt_num(gain)));
    }

    if config.master_enabled && (config.device_treble_extension - 1.0).abs() > 1e-6 {
        let gain = (config.device_treble_extension - 1.0) * 4.0;
        filters.push(format!("highshelf=f=8000:t=q:w=0.7:g={}", fmt_num(gain)));
    }

    if config.mobile_bass_enabled && config.mobile_bass_intensity > 0.0 {
        let gain = 2.0 + 4.0 * config.mobile_bass_intensity;
        filters.push(format!("bass=g={}:f=75:t=q:w=0.7", fmt_num(gain)));
    }

    if config.preamp_db.abs() > 1e-6 {
        filters.push(format!("volume={}dB", fmt_num(config.preamp_db)));
    }

    if config.spatial_delay_ms > 0.0 {
        filters.push(format!(
            "stereotools=delay={}:mlev=0.9",
            fmt_num(config.spatial_delay_ms)
        ));
    }

    if config.panning_8d_enabled {
        filters.push(format!(
            "apulsator=hz={}:amount={}:timing=hz",
            fmt_num(config.panning_8d_speed_hz),
            fmt_num(config.panning_8d_depth)
        ));
    }

    if config.reverb_enabled {
        let delay_ms = (50.0 + 400.0 * config.reverb_room).round();
        let decay = (0.2 + 0.65 * (1.0 - config.reverb_damping)).clamp(0.05, 0.95);
        filters.push(format!(
            "aecho=0.8:{}:{}:{}",
            fmt_num(0.9 * config.reverb_mix + 0.5),
            delay_ms.round() as i64,
            fmt_num(decay)
        ));
    }

    if config.crossfeed_enabled {
        filters.push(format!(
            "crossfeed=strength={}:range=0.5:level_in=1:level_out=1",
            fmt_num(config.crossfeed_strength)
        ));
    }

    if config.surround_width > 1.001 {
        filters.push(format!("extrastereo=m={}", fmt_num(config.surround_width)));
    }

    if config.loudness_enabled {
        let boost = 3.0 + 9.0 * config.loudness_amount;
        filters.push(format!("bass=g={}:f=120:t=q:w=0.7", fmt_num(boost)));
        filters.push(format!(
            "treble=g={}:f=4000:t=q:w=0.7",
            fmt_num(-boost * 0.35)
        ));
    }

    if config.exciter_enabled {
        let threshold = (1.0 - 0.8 * config.exciter_intensity).clamp(0.01, 1.0);
        filters.push(format!(
            "asoftclip=type=atan:threshold={}:output=1",
            fmt_num(threshold)
        ));
    }

    if config.tube_warmth_enabled {
        let threshold = (1.0 - 0.6 * config.tube_warmth_intensity).clamp(0.01, 1.0);
        filters.push(format!(
            "asoftclip=type=tanh:threshold={}:output=1",
            fmt_num(threshold)
        ));
    }

    if config.hdr_dynamics_enabled {
        filters
            .push("acompressor=threshold=-18dB:ratio=2:attack=20:release=250:makeup=1".to_string());
    }

    if config.skip_silence {
        filters.push(
            "silenceremove=start_periods=1:start_threshold=-50dB:stop_periods=-1:stop_threshold=-50dB:stop_duration=0.5"
                .to_string(),
        );
    }

    if config.post_gain_db.abs() > 1e-6 {
        filters.push(format!("volume={}dB", fmt_num(config.post_gain_db)));
    }

    let needs_limiter = config.eq_enabled
        || config.peq_enabled
        || config.analog_bass_enabled
        || config.dbfb_gain_db.abs() > 1e-6
        || config.hi_res
        || config.sbc_mode_enabled
        || config.loudness_enabled
        || config.hdr_dynamics_enabled
        || (config.master_enabled
            && ((config.device_bass_extension - 1.0).abs() > 1e-6
                || (config.device_treble_extension - 1.0).abs() > 1e-6));
    if needs_limiter {
        filters.push("alimiter=limit=0.95:level=false".to_string());
    }

    if filters.is_empty() {
        None
    } else {
        Some(filters.join(","))
    }
}

/// Bit-perfect mode bypasses all filters and pins the output to unity volume.
pub fn bit_perfect_volume(settings: &Settings, volume: u8) -> u8 {
    if settings.bool("bit_perfect_mode") {
        100
    } else {
        volume.min(100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dsp_settings() -> Settings {
        let mut settings = Settings::default();
        settings.set_bool("bit_perfect_mode", false).unwrap();
        settings
    }

    #[test]
    fn eq_constants_match_windows_app() {
        assert_eq!(EQ_BAND_COUNT, 15);
        assert_eq!(EQ_BAND_FREQUENCIES[0], 25.0);
        assert_eq!(EQ_BAND_FREQUENCIES[14], 16000.0);
        assert_eq!(EQ_BAND_LABELS[8], "1k");
        assert_eq!(BUILT_IN_EQ_PRESETS.len(), 8);
        assert_eq!(BUILT_IN_EQ_PRESETS[0].name, "Flat");
        assert_eq!(preset_gains_by_name("Bass Boost").unwrap()[0], 5.5);
        assert_eq!(preset_gains_by_name("Vocal").unwrap()[0], -1.5);
        assert!(preset_gains_by_name("Nope").is_none());
    }

    #[test]
    fn bit_perfect_mode_has_no_filters_and_unity_volume() {
        let settings = Settings::default();
        assert!(settings.bool("bit_perfect_mode"));
        assert_eq!(build_mpv_audio_filters(&settings), None);
        assert_eq!(bit_perfect_volume(&settings, 35), 100);
    }

    #[test]
    fn eq_produces_equalizer_filters_for_nonzero_bands_and_limiter() {
        let mut settings = dsp_settings();
        settings.set_bool("master_enabled", true).unwrap();
        settings.set_band_gain(0, 5.5).unwrap();
        settings.set_band_gain(8, -2.0).unwrap();
        let chain = build_mpv_audio_filters(&settings).unwrap();
        assert!(chain.contains("equalizer=f=25:t=q:w=1.4:g=5.5"));
        assert!(chain.contains("equalizer=f=1000:t=q:w=1.4:g=-2"));
        assert!(chain.contains("alimiter=limit=0.95:level=false"));
        assert_eq!(chain.matches("equalizer=").count(), 2);
    }

    #[test]
    fn peq_uses_enabled_bands_only() {
        let mut settings = dsp_settings();
        settings.set_bool("peq_enabled", true).unwrap();
        let mut bands = default_peq_bands();
        bands[0].enabled = true;
        bands[0].gain_db = 4.0;
        bands[1].enabled = false;
        bands[1].gain_db = 6.0;
        settings
            .set(
                "peq_bands",
                serde_json::json!(bands
                    .iter()
                    .map(|b| serde_json::json!({
                        "enabled": b.enabled,
                        "frequencyHz": b.frequency_hz,
                        "gainDb": b.gain_db,
                        "q": b.q
                    }))
                    .collect::<Vec<_>>()),
            )
            .unwrap();
        let chain = build_mpv_audio_filters(&settings).unwrap();
        assert_eq!(chain.matches("equalizer=").count(), 1);
        assert!(chain.contains("equalizer=f=25:t=q:w=1:g=4"));
    }

    #[test]
    fn effects_emit_expected_filter_names() {
        let mut settings = dsp_settings();
        settings.set_bool("audio_8d_enabled", true).unwrap();
        settings.set_bool("audio_reverb_enabled", true).unwrap();
        settings.set_bool("crossfeed_enabled", true).unwrap();
        settings.set_str("surround_mode", "Wide").unwrap();
        settings.set_bool("harmonic_exciter_enabled", true).unwrap();
        settings.set_bool("tube_warmth_enabled", true).unwrap();
        settings.set_bool("hdr_dynamics_enabled", true).unwrap();
        settings.set_bool("skip_silence_enabled", true).unwrap();
        settings.set_bool("analog_bass_enabled", true).unwrap();
        settings.set_bool("hi_res_enabled", true).unwrap();
        settings.set_str("dbfb_mode", "High").unwrap();
        settings.set_f64("pre_gain", -3.0).unwrap();
        settings.set_f64("post_gain", 2.0).unwrap();
        let chain = build_mpv_audio_filters(&settings).unwrap();
        assert!(chain.contains("apulsator=hz=0.125:amount=0.88"));
        assert!(chain.contains("aecho="));
        assert!(chain.contains("crossfeed=strength=0.5"));
        assert!(chain.contains("extrastereo=m=1.8"));
        assert!(chain.contains("asoftclip=type=atan"));
        assert!(chain.contains("asoftclip=type=tanh"));
        assert!(chain.contains("acompressor="));
        assert!(chain.contains("silenceremove="));
        assert!(chain.contains("bass=g="));
        assert!(chain.contains("highshelf=f=12000"));
        assert!(chain.contains("volume=-3dB"));
        assert!(chain.contains("volume=2dB"));
        assert!(chain.contains("alimiter="));
        // determinism
        assert_eq!(chain, build_mpv_audio_filters(&settings).unwrap());
    }

    #[test]
    fn device_profiles_match_windows_app() {
        assert_eq!(normalize_device_type("Iem"), "Iem");
        assert_eq!(normalize_device_type("in-ear monitor"), "Iem");
        assert_eq!(normalize_device_type("unknown"), "General");
        let (bass, treble) = device_extensions("Iem", 1.0);
        assert!((bass - 0.95).abs() < 1e-9);
        assert!((treble - 0.9).abs() < 1e-9);
        let (bass0, _) = device_extensions("Iem", 0.0);
        assert!((bass0 - 0.6).abs() < 1e-9);
    }

    #[test]
    fn reverb_presets_have_documented_values() {
        assert_eq!(REVERB_PRESETS.len(), 6);
        let room = reverb_preset("ROOM");
        assert_eq!(room.label, "Room");
        assert_eq!(room.room_size, 0.56);
        assert_eq!(room.damping, 0.48);
        assert_eq!(room.mix, 0.25);
        let fallback = reverb_preset("unknown");
        assert_eq!(fallback.key, "ROOM");
    }

    #[test]
    fn peq_normalization_clamps_values() {
        let raw =
            serde_json::json!([{"enabled": true, "frequencyHz": 999999, "gainDb": -99, "q": 0}]);
        let bands = normalize_peq_bands(Some(&raw));
        assert_eq!(bands.len(), 16);
        assert_eq!(bands[0].frequency_hz, 20000.0);
        assert_eq!(bands[0].gain_db, -15.0);
        assert_eq!(bands[0].q, 0.1);
        assert_eq!(bands[15].frequency_hz, 20000.0);
    }

    #[test]
    fn surround_and_dbfb_mappings() {
        assert_eq!(surround_width("OFF"), 1.0);
        assert_eq!(surround_width("Traditional"), 1.3);
        assert_eq!(surround_width("Front"), 1.5);
        assert_eq!(surround_width("Wide"), 1.8);
        assert_eq!(dbfb_gain_db("Normal"), 3.0);
        assert_eq!(dbfb_gain_db("High"), 6.0);
        assert_eq!(dbfb_gain_db("OFF"), 0.0);
    }
}
