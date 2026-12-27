pub mod parsers;
pub mod providers;
pub mod repository;
pub mod translation;

pub use parsers::{
    artist_for_lyrics_search, decode_entities, for_lyrics_search, looks_like_karaoke,
    parse_enhanced_lrc, parse_karaoke, parse_lrc, parse_provider_lyrics, parse_ttml,
    parse_words_from_body, stamp_to_ms, ttml_time, unwrap_provider_payload, ENHANCED_TAIL_MS,
};
pub use providers::{
    best_lrc_red_hit, build_bini_identify_url, builtin_providers, clean_lrclib_text, kugou_keyword,
    lrc_red_document_url, musixmatch_sign_url, normalize_paxsenix_api_key, parse_bini_identify,
    parse_genius_html, parse_genius_search_url, parse_lyrics_plus_response,
    parse_paxsenix_response, parse_unison_response, parse_youtube_json3_captions,
    score_musixmatch_candidate, score_paxsenix_candidate, strip_genius_artifacts,
    strip_kugou_credits, BuiltinProvider, LyricsProvider, LyricsProviderContext,
};
pub use repository::{
    lyrics_order_from_settings, read_sidecar_lyrics, LyricsQuery, LyricsRepository,
};
pub use translation::{
    create_translation_batches, request_translation_batch, request_translation_batch_at,
    translate_lyrics, translate_lyrics_at, BatchAnswer, LineSlot, LyricsTranslationOutcome,
    TranslationBatch, MAX_BATCH_CHARS, MAX_PARALLEL_REQUESTS, TRANSLATE_ENDPOINT,
};
