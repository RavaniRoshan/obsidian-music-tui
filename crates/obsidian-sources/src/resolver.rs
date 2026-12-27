use crate::addon::is_manifest_url;
use crate::local::{local_stream_for_file, local_stream_for_track};
use crate::matcher::{is_preview_url, queries, ranked, TrackTarget, MIN_FULL_TRACK_SEC};
use crate::quality::is_better_quality;
use crate::registry::SourceRegistry;
use crate::types::{MusicSource, SourceCandidate, SourceStream, StreamRequest};
use crate::youtube::YouTubeClient;
use obsidian_core::{Settings, SourceKind, Track};
use obsidian_library::Library;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;

pub const HIGHER_RANK_GRACE_MS: u64 = 1500;
pub const SUBSTITUTION_SOURCE_BUDGET_MS: u64 = 10_000;

#[derive(Debug, Clone)]
pub struct ResolvedSourceStream {
    pub stream: SourceStream,
    pub source_kind: SourceKind,
    pub source_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct ResolveOptions {
    /// Use the download-eligible source list and a download-quality request.
    pub for_download: bool,
    /// Explicit quality request overriding the playback settings.
    pub request: Option<StreamRequest>,
}

pub fn target_for_track(track: &Track) -> TrackTarget {
    TrackTarget {
        title: track.title.clone(),
        artist: track.artist.clone(),
        duration_sec: track.duration.map(|d| d.as_secs_f64()),
        album: track.album.clone(),
        ..Default::default()
    }
}

/// Validates a stream candidate: not a preview, not a manifest (unless allowed), long enough,
/// and good quality.
pub async fn validate_candidate_stream(
    source: &dyn MusicSource,
    candidate: &SourceCandidate,
    target: &TrackTarget,
    request: StreamRequest,
    allow_manifests: bool,
) -> Option<SourceStream> {
    let stream = source.stream(&candidate.track_id, &request).await.ok()??;
    if is_preview_url(Some(&stream.url)) {
        return None;
    }
    if is_manifest_url(Some(&stream.url)) && !allow_manifests {
        return None;
    }
    let stream_duration = stream.duration_sec.or(candidate.duration_sec);
    if let Some(duration) = stream_duration {
        if duration <= MIN_FULL_TRACK_SEC
            && (target.duration_sec.is_none()
                || target.duration_sec.unwrap_or(0.0) > MIN_FULL_TRACK_SEC)
        {
            return None;
        }
    }
    if request.is_lossless()
        && !(stream.format.is_lossless || stream.format.is_dolby_atmos)
        && stream.format.kbps.unwrap_or(0) < 256
    {
        return None;
    }
    Some(stream)
}

fn pick_better(
    current: Option<SourceStream>,
    candidate: SourceStream,
    request: StreamRequest,
) -> SourceStream {
    match current {
        None => candidate,
        Some(cur) => {
            if is_better_quality(
                &candidate.format,
                Some(&cur.format),
                request.wants_dolby_atmos(),
                request.is_lossless(),
            ) {
                candidate
            } else {
                cur
            }
        }
    }
}

/// Searches a source and resolves its best matching candidate stream.
pub async fn match_and_stream(
    source: &dyn MusicSource,
    target: &TrackTarget,
    request: StreamRequest,
    max_candidates: usize,
    allow_manifests: bool,
) -> Option<SourceStream> {
    let query_list = queries(target);
    let mut tried: std::collections::HashSet<String> = std::collections::HashSet::new();
    for q in query_list {
        if q.trim().is_empty() {
            continue;
        }
        let results = match source.search(&q, 10, &request).await {
            Ok(r) => r,
            Err(_) => continue,
        };
        let cands: Vec<SourceCandidate> = ranked(&results, target, request.wants_dolby_atmos())
            .into_iter()
            .take(max_candidates)
            .filter(|c| !tried.contains(&c.track_id))
            .collect();
        if cands.is_empty() {
            continue;
        }
        for c in &cands {
            tried.insert(c.track_id.clone());
        }
        let futures = cands
            .iter()
            .map(|c| validate_candidate_stream(source, c, target, request, allow_manifests));
        let streams = futures_util::future::join_all(futures).await;
        let mut best: Option<SourceStream> = None;
        for stream in streams.into_iter().flatten() {
            best = Some(pick_better(best, stream, request));
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

/// Resolves a track from several sources in parallel while preferring higher-ranked sources:
/// the first successful result waits up to `grace_ms` for any higher-ranked source still in flight.
pub async fn resolve_from_sources(
    sources: &[Arc<dyn MusicSource>],
    target: &TrackTarget,
    request: StreamRequest,
    grace_ms: u64,
    per_source_budget_ms: u64,
    allow_manifests: bool,
) -> Option<ResolvedSourceStream> {
    if sources.is_empty() {
        return None;
    }
    let mut set: JoinSet<(usize, Option<SourceStream>)> = JoinSet::new();
    for (index, source) in sources.iter().cloned().enumerate() {
        let target = target.clone();
        set.spawn(async move {
            let fut = match_and_stream(source.as_ref(), &target, request, 3, allow_manifests);
            match tokio::time::timeout(Duration::from_millis(per_source_budget_ms), fut).await {
                Ok(stream) => (index, stream),
                Err(_) => (index, None),
            }
        });
    }
    let mut results: Vec<Option<ResolvedSourceStream>> = vec![None; sources.len()];
    let mut done: Vec<bool> = vec![false; sources.len()];
    let mut grace_deadline: Option<tokio::time::Instant> = None;

    loop {
        let best_index = results.iter().position(|r| r.is_some());
        if let Some(bi) = best_index {
            let higher_pending = done[..bi].iter().any(|d| !d);
            if !higher_pending {
                break;
            }
            if grace_deadline.is_none() {
                grace_deadline =
                    Some(tokio::time::Instant::now() + Duration::from_millis(grace_ms));
            }
        } else if done.iter().all(|d| *d) {
            break;
        }

        if let Some(deadline) = grace_deadline {
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::select! {
                joined = set.join_next() => {
                    match joined {
                        Some(Ok((i, maybe_stream))) => {
                            done[i] = true;
                            if let Some(stream) = maybe_stream {
                                results[i] = Some(ResolvedSourceStream {
                                    stream,
                                    source_kind: sources[i].kind(),
                                    source_name: sources[i].display_name().to_string(),
                                });
                            }
                        }
                        Some(Err(_)) => {}
                        None => break,
                    }
                }
                _ = tokio::time::sleep_until(deadline) => {
                    break;
                }
            }
        } else {
            match set.join_next().await {
                Some(Ok((i, maybe_stream))) => {
                    done[i] = true;
                    if let Some(stream) = maybe_stream {
                        results[i] = Some(ResolvedSourceStream {
                            stream,
                            source_kind: sources[i].kind(),
                            source_name: sources[i].display_name().to_string(),
                        });
                    }
                }
                Some(Err(_)) => {}
                None => break,
            }
        }
    }
    set.abort_all();
    results.into_iter().flatten().next()
}

#[derive(Clone)]
pub struct SourceResolver {
    pub settings: Settings,
    pub registry: SourceRegistry,
}

impl SourceResolver {
    pub fn new(settings: Settings) -> Self {
        let registry = SourceRegistry::new(&settings);
        Self { settings, registry }
    }

    pub fn with_registry(settings: Settings, registry: SourceRegistry) -> Self {
        Self { settings, registry }
    }

    pub fn youtube(&self) -> Arc<YouTubeClient> {
        self.registry.youtube.clone()
    }

    pub fn request_for_settings(&self) -> StreamRequest {
        StreamRequest::for_settings(&self.settings)
    }

    /// Resolves the best playable stream for a track: local/downloaded file first, then ranked
    /// non-YouTube sources when lossless/Dolby is wanted, then YouTube via yt-dlp.
    pub async fn resolve_best_stream(
        &self,
        track: &Track,
        library: Option<&Library>,
        options: &ResolveOptions,
    ) -> Result<ResolvedSourceStream, String> {
        // 1. Local / downloaded files need no network.
        if let Some(stream) = local_stream_for_track(track) {
            return Ok(ResolvedSourceStream {
                stream,
                source_kind: track.source,
                source_name: match track.source {
                    SourceKind::Downloaded => "Downloads",
                    _ => "Local",
                }
                .to_string(),
            });
        }
        if let Some(library) = library {
            if let Ok(Some(path)) = library.completed_download_file(&track.source_id) {
                if path.is_file() {
                    let stream = local_stream_for_file(
                        &path,
                        track.duration.map(|d| d.as_secs_f64()),
                        false,
                    );
                    return Ok(ResolvedSourceStream {
                        stream,
                        source_kind: SourceKind::Downloaded,
                        source_name: "Downloads".to_string(),
                    });
                }
            }
        }

        let request = options.request.unwrap_or_else(|| {
            if options.for_download {
                StreamRequest::for_download_settings(&self.settings)
            } else {
                StreamRequest::for_settings(&self.settings)
            }
        });
        let target = target_for_track(track);

        // 2. Non-YouTube substitution when lossless/Dolby is wanted and a source is active.
        let active = if options.for_download {
            self.registry.active_for_downloads(&self.settings)
        } else {
            self.registry.active_for_playback(&self.settings)
        };
        let non_youtube: Vec<Arc<dyn MusicSource>> = active
            .into_iter()
            .filter(|s| s.kind() != SourceKind::YouTube)
            .collect();
        if crate::quality::should_attempt_substitution(&self.settings, non_youtube.len()) {
            if let Some(found) = resolve_from_sources(
                &non_youtube,
                &target,
                request,
                HIGHER_RANK_GRACE_MS,
                SUBSTITUTION_SOURCE_BUDGET_MS,
                !options.for_download,
            )
            .await
            {
                return Ok(found);
            }
        }

        // 3. YouTube fallback.
        let yt = self
            .registry
            .youtube
            .resolve_stream(&track.source_id, false, false)
            .await?;
        let below_request = request.is_lossless() && !yt.format.is_lossless;
        let duration_sec = track.duration.map(|d| d.as_secs_f64()).or(yt.duration_sec);
        Ok(ResolvedSourceStream {
            stream: SourceStream {
                url: yt.url,
                format: yt.format,
                headers: yt.headers,
                below_request,
                duration_sec,
                source_config_id: Some("youtube".to_string()),
            },
            source_kind: SourceKind::YouTube,
            source_name: "YouTube Music".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{SourceHealthResult, StreamFormat};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeSource {
        kind: SourceKind,
        delay_ms: u64,
        stream: Option<SourceStream>,
        search_throws: bool,
        calls: AtomicUsize,
    }

    impl FakeSource {
        fn new(kind: SourceKind, delay_ms: u64) -> Self {
            Self {
                kind,
                delay_ms,
                stream: Some(SourceStream {
                    url: "https://cdn.example/audio.flac".into(),
                    format: StreamFormat::lossless("flac", 44_100, 16, 2),
                    headers: Default::default(),
                    below_request: false,
                    duration_sec: Some(200.0),
                    source_config_id: None,
                }),
                search_throws: false,
                calls: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl MusicSource for FakeSource {
        fn config_id(&self) -> &str {
            "fake"
        }
        fn kind(&self) -> SourceKind {
            self.kind
        }
        fn display_name(&self) -> &str {
            "fake"
        }
        async fn health(&self) -> SourceHealthResult {
            SourceHealthResult::ok("ok")
        }
        async fn search(
            &self,
            _query: &str,
            _limit: usize,
            _request: &StreamRequest,
        ) -> anyhow::Result<Vec<SourceCandidate>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
            }
            if self.search_throws {
                anyhow::bail!("search failed");
            }
            Ok(vec![SourceCandidate {
                track_id: "cand-1".into(),
                title: "Blinding Lights".into(),
                artist: "The Weeknd".into(),
                duration_sec: Some(200.0),
                is_lossless: true,
                ..Default::default()
            }])
        }
        async fn stream(
            &self,
            _track_id: &str,
            _request: &StreamRequest,
        ) -> anyhow::Result<Option<SourceStream>> {
            Ok(self.stream.clone())
        }
    }

    fn target() -> TrackTarget {
        TrackTarget {
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            duration_sec: Some(200.0),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn validate_candidate_accepts_lossless_and_rejects_bad_streams() {
        let src = FakeSource::new(SourceKind::Monochrome, 0);
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: true,
        };
        let cand = SourceCandidate {
            track_id: "cand-1".into(),
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            duration_sec: Some(200.0),
            ..Default::default()
        };
        let target = target();
        assert!(
            validate_candidate_stream(&src, &cand, &target, request, true)
                .await
                .is_some()
        );

        let mut preview = FakeSource::new(SourceKind::Monochrome, 0);
        preview.stream = Some(match preview.stream.clone() {
            Some(mut s) => {
                s.url = "https://p.scdn.co/mp3-preview/abc".into();
                s
            }
            None => unreachable!(),
        });
        assert!(
            validate_candidate_stream(&preview, &cand, &target, request, true)
                .await
                .is_none()
        );

        let mut manifest = FakeSource::new(SourceKind::Addon, 0);
        manifest.stream = Some(match manifest.stream.clone() {
            Some(mut s) => {
                s.url = "https://cdn.example/master.m3u8".into();
                s
            }
            None => unreachable!(),
        });
        assert!(
            validate_candidate_stream(&manifest, &cand, &target, request, false)
                .await
                .is_none()
        );
        assert!(
            validate_candidate_stream(&manifest, &cand, &target, request, true)
                .await
                .is_some()
        );

        let mut short = FakeSource::new(SourceKind::Monochrome, 0);
        short.stream = Some(match short.stream.clone() {
            Some(mut s) => {
                s.duration_sec = Some(30.0);
                s
            }
            None => unreachable!(),
        });
        assert!(
            validate_candidate_stream(&short, &cand, &target, request, true)
                .await
                .is_none()
        );

        let mut low = FakeSource::new(SourceKind::Monochrome, 0);
        low.stream = Some(match low.stream.clone() {
            Some(mut s) => {
                s.format = StreamFormat::lossy("aac", 96);
                s
            }
            None => unreachable!(),
        });
        assert!(
            validate_candidate_stream(&low, &cand, &target, request, true)
                .await
                .is_none()
        );

        let mut high = FakeSource::new(SourceKind::JioSaavn, 0);
        high.stream = Some(match high.stream.clone() {
            Some(mut s) => {
                s.format = StreamFormat::lossy("aac", 320);
                s
            }
            None => unreachable!(),
        });
        assert!(
            validate_candidate_stream(&high, &cand, &target, request, true)
                .await
                .is_some()
        );

        let mut none = FakeSource::new(SourceKind::Monochrome, 0);
        none.stream = None;
        assert!(
            validate_candidate_stream(&none, &cand, &target, request, true)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn resolve_prefers_higher_rank_within_grace_window() {
        let low = Arc::new(FakeSource::new(SourceKind::JioSaavn, 5));
        let high = Arc::new(FakeSource::new(SourceKind::Monochrome, 60));
        let sources: Vec<Arc<dyn MusicSource>> = vec![high, low];
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: false,
        };
        let res = resolve_from_sources(&sources, &target(), request, 300, 10_000, true)
            .await
            .unwrap();
        assert_eq!(res.source_kind, SourceKind::Monochrome);
        assert_eq!(res.source_name, "fake");
    }

    #[tokio::test]
    async fn resolve_falls_back_to_lower_rank_after_grace_expires() {
        let low = Arc::new(FakeSource::new(SourceKind::JioSaavn, 5));
        let high = Arc::new(FakeSource::new(SourceKind::Monochrome, 800));
        let sources: Vec<Arc<dyn MusicSource>> = vec![high, low];
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: false,
        };
        let started = tokio::time::Instant::now();
        let res = resolve_from_sources(&sources, &target(), request, 80, 10_000, true)
            .await
            .unwrap();
        assert_eq!(res.source_kind, SourceKind::JioSaavn);
        assert!(started.elapsed() < Duration::from_millis(700));
    }

    #[tokio::test]
    async fn resolve_returns_none_when_all_fail_or_empty() {
        let mut failing = FakeSource::new(SourceKind::Monochrome, 0);
        failing.search_throws = true;
        let mut empty = FakeSource::new(SourceKind::JioSaavn, 0);
        empty.stream = None;
        let sources: Vec<Arc<dyn MusicSource>> = vec![Arc::new(failing), Arc::new(empty)];
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: false,
        };
        assert!(
            resolve_from_sources(&sources, &target(), request, 50, 10_000, true)
                .await
                .is_none()
        );
        assert!(
            resolve_from_sources(&[], &target(), request, 50, 10_000, true)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn resolve_waits_for_top_rank_within_grace() {
        let mid = Arc::new(FakeSource::new(SourceKind::JioSaavn, 5));
        let top = Arc::new(FakeSource::new(SourceKind::Addon, 100));
        let bottom = Arc::new(FakeSource::new(SourceKind::YouTube, 5));
        let sources: Vec<Arc<dyn MusicSource>> = vec![top, mid, bottom];
        let request = StreamRequest::Lossless {
            wants_dolby_atmos: false,
        };
        let res = resolve_from_sources(&sources, &target(), request, 400, 10_000, true)
            .await
            .unwrap();
        assert_eq!(res.source_kind, SourceKind::Addon);
    }

    #[tokio::test]
    async fn local_track_resolves_without_network() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tone.flac");
        std::fs::write(&file, b"fLaC").unwrap();
        let track = Track::from_local_path(&file);
        let resolver = SourceResolver::new(Settings::default());
        let resolved = resolver
            .resolve_best_stream(&track, None, &ResolveOptions::default())
            .await
            .unwrap();
        assert_eq!(resolved.source_kind, SourceKind::Local);
        assert_eq!(resolved.stream.url, file.to_string_lossy());
        assert!(resolved.stream.format.is_lossless);
    }

    #[tokio::test]
    async fn completed_download_takes_priority_over_online_sources() {
        use obsidian_core::DownloadRecord;
        use obsidian_core::DownloadStatus;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("downloaded.mp3");
        std::fs::write(&file, b"ID3").unwrap();
        let library = Library::open_in_memory().unwrap();
        library
            .upsert_download(&DownloadRecord {
                video_id: "vid1".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                thumbnail_url: "".into(),
                local_artwork_path: None,
                local_file_path: Some(file.to_string_lossy().to_string()),
                progress: 1.0,
                status: DownloadStatus::Completed,
                added_at: 1,
            })
            .unwrap();
        let track = Track::new(SourceKind::YouTube, "vid1", "Song", "Artist");
        let resolver = SourceResolver::new(Settings::default());
        let resolved = resolver
            .resolve_best_stream(&track, Some(&library), &ResolveOptions::default())
            .await
            .unwrap();
        assert_eq!(resolved.source_kind, SourceKind::Downloaded);
        assert_eq!(resolved.stream.url, file.to_string_lossy());
    }

    #[tokio::test]
    async fn youtube_fallback_uses_ytdlp() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ytdlp");
        std::fs::write(
            &script,
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "2026.12.12"; exit 0; fi
case "$*" in
  *ytsearch*) echo '{"entries":[{"id":"v1","title":"Song One","uploader":"Artist","duration":200,"thumbnails":[{"url":"http://img"}]}]}' ;;
  *) echo '{"url":"https://cdn.example/audio.webm","acodec":"opus","abr":160,"duration":200,"format_id":"251"}' ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut settings = Settings::default();
        settings
            .set_str("ytdlp_path", &script.to_string_lossy())
            .unwrap();
        settings.set_bool("jiosaavn_enabled", false).unwrap();
        let resolver = SourceResolver::new(settings);
        let registry = &resolver.registry;

        let yt_source = Arc::new(crate::youtube::YouTubeSource::new(registry.youtube.clone()));
        let candidates = yt_source
            .search("Song", 5, &StreamRequest::for_settings(&resolver.settings))
            .await
            .unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].track_id, "v1");
        assert_eq!(candidates[0].artist, "Artist");

        let stream = registry
            .youtube
            .resolve_stream("v1", false, true)
            .await
            .unwrap();
        assert_eq!(stream.url, "https://cdn.example/audio.webm");
        assert_eq!(stream.format.codec.as_deref(), Some("opus"));
    }
}
