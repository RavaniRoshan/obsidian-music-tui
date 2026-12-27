#![recursion_limit = "512"]

pub mod dsp;
pub mod lyrics;
pub mod models;
pub mod queue;
pub mod settings;
pub mod time;
pub mod track;

pub use dsp::{
    bit_perfect_volume, build_mpv_audio_filters, default_peq_bands, dsp_config_from_settings,
    DspConfig, EqPreset, PeqBand, BUILT_IN_EQ_PRESETS, EQ_BAND_COUNT, EQ_BAND_FREQUENCIES,
};
pub use lyrics::{
    active_line_index, default_lyrics_order, lyrics_source_label, revealed_chars,
    with_background_vocals, with_instrumental_gaps, words_from_runs, LyricsFetchResponse,
    LyricsLine, LyricsResult, LyricsSourceDef, LyricsSourceState, LyricsSourceStateKind,
    LyricsWord, LYRICS_SOURCES, MIN_GAP_MS, OFFERED_LYRICS_SOURCES,
};
pub use models::{
    DbStats, DownloadQuality, DownloadRecord, DownloadStatus, HistoryRecord, HomeShelf, HomeTrack,
    LocalFolder, LocalTrack, Playlist, PlaylistTrack, Quality, SearchFilter, SearchHistoryRecord,
};
pub use queue::{
    build_shuffled_queue, can_continue_with_radio, ensure_different_order, hash_string,
    is_bounded_source_type, parse_checkpoint, session_seed, shuffle_order, starting_at,
    QueueCheckpoint, QueueSourceType, QueueState, QueueStep, RepeatMode, SeededRandom,
};
pub use settings::{
    default_settings_map, known_setting_keys, validate_setting, Settings, SettingsError,
    LINUX_SETTING_KEYS,
};
pub use time::format_duration;
pub use track::{SourceKind, Track, TrackId};
