pub mod folder;
pub mod spotify;
pub mod youtube;

pub use folder::{import_folder_to_playlist, FolderImportResult};
pub use spotify::{
    extract_access_token_regex, extract_next_data_json, extract_session_token, import_spotify_link,
    import_spotify_link_at, is_spotify_input, match_spotify_track_to_youtube,
    parse_spotify_next_data, parse_spotify_row, parse_spotify_target, resolve_spotify_target_http,
    scrape_spotify, scrape_spotify_at, ScrapedSpotifyResult, ScrapedTrack, SpotifyEntityType,
    SpotifyImportResult, SpotifyTarget, DEFAULT_SPOTIFY_WEB_BASE, PLAYLIST_QUERY_HASH,
    SPOTIFY_USER_AGENT,
};
pub use youtube::{
    import_youtube_link, parse_youtube_input, YouTubeImportResult, YouTubeInputTarget,
    YouTubeTargetKind,
};

// Backup v1 export/import lives in obsidian-library (shared with the SQLite repositories).
pub use obsidian_library::backup::{
    export_backup_json, export_backup_value, import_backup_json, import_backup_value,
    is_local_video_id as is_local_video_id_in_backup, BackupError, BackupImportSummary,
    BACKUP_VERSION,
};
