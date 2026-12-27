pub mod crossfade;
pub mod dsp;
pub mod mpv;

pub use crossfade::{
    crossfade_gains, crossfade_plan, crossfade_volume_steps, run_crossfade, CrossfadePlan,
    DualPlayer,
};
pub use dsp::{apply_audio_settings, apply_dsp, apply_volume, dsp_config, filters_for_settings};
pub use mpv::{
    clamp_volume, parse_event_line, spawn_mpv, spawn_mpv_with_args, spawn_mpv_with_socket_path,
    spawn_mpv_with_socket_path_and_args, AudioError, AudioEvent, MpvHandle, MpvOptions,
};
