pub mod manager;
pub mod tagger;

pub use manager::{
    build_output_file_name, clean_artist_for_display, request_for_download_quality,
    resolve_download_extension, sanitize_file_component, DownloadManager, DownloadProgressEvent,
    DownloadRequest, DownloadResult, PlaylistDownloadSummary, MAX_CONCURRENT,
};
pub use tagger::{
    build_ffmpeg_tag_args, embed_tags, embed_tags_with, get_ffmpeg_path, muxer_for_extension,
    parse_ffmpeg_input_output, probe_with_ffmpeg, probe_with_ffmpeg_at, run_ffmpeg, TagEmbedResult,
    TagMetadata,
};
