use crate::MpvHandle;
use obsidian_core::{
    bit_perfect_volume, build_mpv_audio_filters, dsp_config_from_settings, Settings,
};

/// Applies the DSP chain, playback speed and volume derived from settings to a running mpv.
/// Returns the filter chain that was sent (`None` means all filters cleared).
pub fn apply_dsp(handle: &MpvHandle, settings: &Settings) -> Option<String> {
    let filters = build_mpv_audio_filters(settings);
    handle.set_audio_filters(filters.clone());
    handle.set_speed(settings.playback_speed());
    filters
}

/// Applies the effective volume, pinning to unity (`100`) in bit-perfect mode.
pub fn apply_volume(handle: &MpvHandle, settings: &Settings, volume: u8) -> u8 {
    let effective = bit_perfect_volume(settings, volume);
    handle.set_volume(effective);
    effective
}

/// Convenience: applies both DSP filters and volume in one call.
pub fn apply_audio_settings(
    handle: &MpvHandle,
    settings: &Settings,
    volume: u8,
) -> (Option<String>, u8) {
    let filters = apply_dsp(handle, settings);
    let effective_volume = apply_volume(handle, settings, volume);
    (filters, effective_volume)
}

/// Returns the filter chain that would be sent for the given settings.
pub fn filters_for_settings(settings: &Settings) -> Option<String> {
    build_mpv_audio_filters(settings)
}

/// Returns the effective DSP configuration (including bit-perfect state).
pub fn dsp_config(settings: &Settings) -> obsidian_core::DspConfig {
    dsp_config_from_settings(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_for_settings_respects_bit_perfect_mode() {
        let settings = Settings::default();
        assert!(settings.bool("bit_perfect_mode"));
        assert_eq!(filters_for_settings(&settings), None);
        let mut s = settings.clone();
        s.set_bool("bit_perfect_mode", false).unwrap();
        s.set_bool("master_enabled", true).unwrap();
        s.set_band_gain(0, 6.0).unwrap();
        let filters = filters_for_settings(&s).unwrap();
        assert!(filters.contains("equalizer=f=25:t=q:w=1.4:g=6"));
        assert_eq!(bit_perfect_volume(&s, 30), 30);
        assert_eq!(bit_perfect_volume(&settings, 30), 100);
    }
}
