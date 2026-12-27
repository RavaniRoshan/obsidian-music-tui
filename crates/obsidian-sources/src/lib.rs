pub mod addon;
pub mod des;
pub mod flac;
pub mod jiosaavn;
pub mod local;
pub mod matcher;
pub mod monochrome;
pub mod normalizer;
pub mod quality;
pub mod registry;
pub mod resolver;
pub mod types;
pub mod util;
pub mod youtube;

pub use addon::{
    addon_manifest_from_json, addon_stream_format, addon_stream_from_json,
    addon_stream_from_response, addon_track_from_json, addon_track_is_hi_res,
    addon_track_is_lossless, detect_addon_format, extract_addon_error_message,
    extract_addon_track_array, identify_addon_source, is_manifest_url, manifest_display_name,
    manifest_is_playable, manifest_supports_dolby_atmos, manifest_supports_hi_res,
    manifest_supports_lossless, match_tier, normalize_base, normalize_stored_url,
    parse_addon_configs, serialize_addon_configs, stream_bits, stream_is_dolby_atmos,
    stream_is_lossless, stream_kbps, stream_resolved_url, stream_sample_rate_hz, AddonClient,
    AddonManifest, AddonProtocol, AddonSetting, AddonSource, AddonStream, AddonTrack, SourceConfig,
};
pub use des::{des_ecb_decrypt, des_ecb_encrypt, des_key_schedule};
pub use flac::{build_flac_head, parse_flac_stream_info, FlacStreamInfo};
pub use jiosaavn::{
    decrypt_saavn_url, parse_search_response, parse_stream_response, select_best_saavn_stream,
    JioSaavnClient, JioSaavnSource, SaavnSongItem, SaavnStream, BASE_URL as JIOSAAVN_BASE_URL,
    JIOSAAVN_USER_AGENT,
};
pub use local::{format_for_local_file, local_stream_for_file, local_stream_for_track};
pub use matcher::{
    best, clean_title, extract_altered_versions, extract_versions, is_distributor_label,
    is_preview_snippet, is_preview_url, is_severe_mismatch, is_title_similar, parse_title,
    primary_artist, queries, ranked, same_recording_as, score_candidate, seconds_of, shares_artist,
    TrackTarget,
};
pub use monochrome::{
    build_default_track_url, build_listen_url, exchange_challenge_token, fallback_chain,
    has_valid_monochrome_session, is_monochrome_session_near_expiry, is_numeric_snowflake_id,
    monochrome_quality_from_name, normalize_session_expiry_epoch_sec, normalize_track_id,
    parse_catalog_search_response, parse_stream_format, MonochromeFocusQuality, MonochromeSession,
    MonochromeSource, MONOCHROME_API_V2_CATALOG_BASE, MONOCHROME_API_V2_DEFAULT_BASE,
    MONOCHROME_API_V2_LISTEN_BASE, MONOCHROME_CHALLENGE_URL, MONOCHROME_SESSION_ENDPOINT,
    MONOCHROME_USER_AGENT,
};
pub use normalizer::{
    create_track_key, format_views, is_metadata_noise_token, normalize_artist, normalize_title,
    parse_subtitle_artist_and_views,
};
pub use quality::{
    format_quality_label, format_summary, is_better_quality, is_lossless_codec,
    parse_stream_format_from_mime, quality_tier_of, request_for_settings,
    should_attempt_substitution, wants_lossless, AudioQualityTier,
};
pub use registry::{
    active_download_kinds, active_playback_kinds, build_all_configs,
    is_monochrome_selected_anywhere, SourceDescriptor, SourceRegistry, SOURCE_RANK,
};
pub use resolver::{
    match_and_stream, resolve_from_sources, target_for_track, validate_candidate_stream,
    ResolveOptions, ResolvedSourceStream, SourceResolver, HIGHER_RANK_GRACE_MS,
    SUBSTITUTION_SOURCE_BUDGET_MS,
};
pub use types::{
    source_rank, MusicSource, SourceCandidate, SourceHealthResult, SourceStream, StreamFormat,
    StreamRequest,
};
pub use youtube::{
    build_search_args, build_up_next_args, build_ytdlp_args, is_stream_url_stale,
    parse_total_bytes_from_content_range, parse_ytdlp_info, parse_ytdlp_stderr, probe_full_range,
    run_ytdlp, YouTubeClient, YouTubeSource, YouTubeStreamResult, BROWSER_USER_AGENT,
    YTDLP_TIMEOUT_MS,
};
