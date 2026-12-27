pub mod backup;
pub mod db;
pub mod paths;
pub mod scanner;
pub mod settings_store;

pub use backup::{
    export_backup_json, export_backup_value, import_backup_json, import_backup_value,
    is_local_video_id, BackupError, BackupImportSummary, BACKUP_VERSION,
};
pub use db::{now_ms, require_playlist, Library, TrackInput, SCHEMA_SQL, SCHEMA_VERSION};
pub use paths::{
    default_downloads_dir_for_home, detect_wsl_from_proc_version, is_wsl, wsl_music_candidate,
    Paths,
};
pub use scanner::{
    absolute_normalized, collect_audio_files, is_audio_extension, local_track_id, scan_all_folders,
    scan_file, ScanFileOutcome, ScanProgress, ScanResult, AUDIO_EXTENSIONS,
};
pub use settings_store::{SettingsStore, SettingsStoreError};
