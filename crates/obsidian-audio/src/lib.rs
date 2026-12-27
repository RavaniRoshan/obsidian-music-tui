pub mod mpv;
pub use mpv::{
    clamp_volume, parse_event_line, spawn_mpv, spawn_mpv_with_socket_path, AudioError, AudioEvent,
    MpvHandle, MpvOptions,
};
