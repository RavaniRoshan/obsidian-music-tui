use crate::parsers::{artist_for_lyrics_search, for_lyrics_search, parse_enhanced_lrc, parse_lrc};
use crate::providers::{
    builtin_providers, identify_bini_lyrics, LyricsProvider, LyricsProviderContext,
};
use obsidian_core::{
    default_lyrics_order, lyrics_source_label, with_background_vocals, LyricsFetchResponse,
    LyricsLine, LyricsResult, LyricsSourceState, LyricsSourceStateKind, OFFERED_LYRICS_SOURCES,
};
use obsidian_library::Library;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const IDENTIFY_TIMEOUT_MS: u64 = 2500;
const PROVIDER_TIMEOUT_MS: u64 = 12_000;
const MAX_MEMORY_CACHE: usize = 48;

#[derive(Debug, Clone, Default)]
pub struct LyricsQuery {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub album: Option<String>,
    pub isrc: Option<String>,
    /// Enabled provider keys; `None` = all offered providers.
    pub sources: Option<Vec<String>>,
    /// Priority order; `None` = the app's default order.
    pub order: Option<Vec<String>>,
    pub prioritize_syllable_sync: bool,
    /// For local files: path of the audio file (used to find a sidecar .lrc).
    pub local_path: Option<String>,
    /// Fetch from one specific provider on demand.
    pub force_source: Option<String>,
    /// Bypass caches (used when retrying a provider).
    pub bypass_cache: bool,
}

impl LyricsQuery {
    pub fn new(
        video_id: impl Into<String>,
        title: impl Into<String>,
        artist: impl Into<String>,
        duration_ms: u64,
    ) -> Self {
        Self {
            video_id: video_id.into(),
            title: title.into(),
            artist: artist.into(),
            duration_ms,
            prioritize_syllable_sync: true,
            ..Default::default()
        }
    }
}

/// Reads a sidecar `.lrc` next to a local audio file, if present.
pub fn read_sidecar_lyrics(local_path: Option<&str>) -> Option<Vec<LyricsLine>> {
    let local_path = local_path?;
    let path = Path::new(local_path);
    let base = path.with_extension("");
    for ext in ["lrc", "LRC"] {
        let candidate: PathBuf = base.with_extension(ext);
        if candidate.exists() {
            if let Ok(raw) = std::fs::read_to_string(&candidate) {
                let enhanced = parse_enhanced_lrc(&raw);
                let lines = if !enhanced.is_empty() {
                    enhanced
                } else {
                    parse_lrc(&raw)
                };
                if lines.iter().any(|l| !l.text.trim().is_empty()) {
                    return Some(lines);
                }
            }
        }
    }
    None
}

/// Resolves provider keys enabled by settings in priority order.
pub fn lyrics_order_from_settings(
    sources: Option<&[String]>,
    order: Option<&[String]>,
) -> Vec<String> {
    let offered: Vec<&str> = OFFERED_LYRICS_SOURCES.iter().map(|s| s.key).collect();
    let enabled: Vec<String> = match sources {
        None => offered.iter().map(|s| s.to_string()).collect(),
        Some(list) => list
            .iter()
            .filter(|s| offered.contains(&s.as_str()))
            .cloned()
            .collect(),
    };
    let base: Vec<String> = match order {
        Some(o) if !o.is_empty() => o.to_vec(),
        _ => default_lyrics_order(),
    };
    let mut ordered: Vec<String> = base.into_iter().filter(|k| enabled.contains(k)).collect();
    for k in default_lyrics_order() {
        if enabled.contains(&k) && !ordered.contains(&k) {
            ordered.push(k);
        }
    }
    let mut unique: Vec<String> = Vec::new();
    for k in ordered {
        if !unique.contains(&k) {
            unique.push(k);
        }
    }
    unique
}

fn lines_have_time(lines: &[LyricsLine]) -> bool {
    lines.iter().any(|l| l.time_ms > 0)
}

fn lines_have_words(lines: &[LyricsLine]) -> bool {
    lines.iter().any(|l| !l.words.is_empty())
}

fn cache_key_for(params: &LyricsQuery) -> String {
    format!("lyrics:v1:{}", params.video_id)
}

/// Runs enabled lyrics providers concurrently and returns the best result following the user's
/// provider order and word-sync preference, with in-memory + SQLite caching.
pub struct LyricsRepository {
    library: Option<Library>,
    providers: BTreeMap<String, Arc<dyn LyricsProvider>>,
    http: reqwest::Client,
    memory_cache: Mutex<Vec<(String, LyricsResult)>>,
    isrc_memory: Mutex<HashMap<String, String>>,
}

impl LyricsRepository {
    pub fn new(library: Option<Library>) -> Self {
        let api_key = std::env::var("PAXSENIX_API_KEY").ok();
        let providers = builtin_providers(api_key);
        Self::with_providers(library, providers)
    }

    pub fn with_providers(
        library: Option<Library>,
        providers: Vec<Arc<dyn LyricsProvider>>,
    ) -> Self {
        let mut map: BTreeMap<String, Arc<dyn LyricsProvider>> = BTreeMap::new();
        for p in providers {
            map.insert(p.key().to_string(), p);
        }
        Self {
            library,
            providers: map,
            http: reqwest::Client::new(),
            memory_cache: Mutex::new(Vec::new()),
            isrc_memory: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_provider(&mut self, provider: Arc<dyn LyricsProvider>) {
        self.providers.insert(provider.key().to_string(), provider);
    }

    pub fn provider_keys(&self) -> Vec<String> {
        self.providers.keys().cloned().collect()
    }

    pub fn clear_caches(&self) {
        self.memory_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.isrc_memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn memory_get(&self, key: &str) -> Option<LyricsResult> {
        let mut cache = self.memory_cache.lock().unwrap_or_else(|e| e.into_inner());
        let pos = cache.iter().position(|(k, _)| k == key)?;
        let entry = cache.remove(pos);
        let value = entry.1.clone();
        cache.push(entry);
        Some(value)
    }

    fn memory_put(&self, key: &str, value: LyricsResult) {
        let mut cache = self.memory_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|(k, _)| k != key);
        cache.push((key.to_string(), value));
        while cache.len() > MAX_MEMORY_CACHE {
            cache.remove(0);
        }
    }

    fn read_persisted_cache(&self, params: &LyricsQuery) -> Option<LyricsResult> {
        let library = self.library.as_ref()?;
        let raw = library.lyrics_cache_get(&cache_key_for(params)).ok()??;
        let parsed: LyricsResult = serde_json::from_str(&raw).ok()?;
        if parsed.lines.is_empty() {
            return None;
        }
        Some(parsed)
    }

    fn persist_cache(&self, params: &LyricsQuery, result: &LyricsResult) {
        if let Some(library) = &self.library {
            if let Ok(payload) = serde_json::to_string(result) {
                let _ = library.lyrics_cache_set(&cache_key_for(params), &result.source, &payload);
            }
        }
    }

    fn build_context(&self, params: &LyricsQuery, isrc: Option<String>) -> LyricsProviderContext {
        LyricsProviderContext {
            video_id: params.video_id.clone(),
            title: params.title.clone(),
            artist: params.artist.clone(),
            duration_ms: params.duration_ms,
            album: params.album.clone(),
            isrc: isrc.or_else(|| params.isrc.clone()),
        }
    }

    async fn identify_isrc(&self, params: &LyricsQuery, sequence: &[String]) -> Option<String> {
        if let Some(isrc) = params.isrc.as_deref().filter(|s| !s.trim().is_empty()) {
            return Some(isrc.trim().to_string());
        }
        if let Some(isrc) = self
            .isrc_memory
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&params.video_id)
            .cloned()
        {
            return Some(isrc);
        }
        let needs_isrc = sequence
            .iter()
            .any(|s| matches!(s.as_str(), "BINI_LYRICS" | "LRC_RED" | "LYRICS_PLUS"));
        if !needs_isrc {
            return None;
        }
        let ctx = LyricsProviderContext {
            video_id: params.video_id.clone(),
            title: for_lyrics_search(&params.title),
            artist: artist_for_lyrics_search(&params.artist),
            duration_ms: params.duration_ms,
            album: params.album.clone(),
            isrc: None,
        };
        let hit = tokio::time::timeout(
            Duration::from_millis(IDENTIFY_TIMEOUT_MS),
            identify_bini_lyrics(&self.http, &ctx),
        )
        .await
        .ok()
        .flatten()?;
        let isrc = hit.isrc.filter(|s| !s.trim().is_empty())?;
        let mut mem = self.isrc_memory.lock().unwrap_or_else(|e| e.into_inner());
        if mem.len() > 100 {
            if let Some(first) = mem.keys().next().cloned() {
                mem.remove(&first);
            }
        }
        mem.insert(params.video_id.clone(), isrc.clone());
        Some(isrc)
    }

    async fn fetch_from_provider(
        &self,
        source: &str,
        ctx: &LyricsProviderContext,
    ) -> Option<Vec<LyricsLine>> {
        let provider = self.providers.get(source)?.clone();
        let ctx = ctx.clone();
        let outcome =
            tokio::time::timeout(Duration::from_millis(PROVIDER_TIMEOUT_MS), async move {
                provider.fetch(&ctx).await
            })
            .await
            .ok()
            .flatten()?;
        if outcome.iter().any(|l| !l.text.trim().is_empty()) {
            Some(outcome)
        } else {
            None
        }
    }

    /// Fetches lyrics for one specific provider (used by the provider picker / retry UI).
    pub async fn fetch_lyrics_from_source(
        &self,
        source: &str,
        params: &LyricsQuery,
    ) -> Option<LyricsResult> {
        let known = self.identify_isrc(params, &[source.to_string()]).await;
        let ctx = self.build_context(params, known);
        let lines = self.fetch_from_provider(source, &ctx).await?;
        Some(LyricsResult {
            source: source.to_string(),
            source_label: lyrics_source_label(source).to_string(),
            lines: with_background_vocals(&lines),
            from_cache: false,
        })
    }

    /// Main lyrics entry point.
    pub async fn fetch_lyrics(&self, params: &LyricsQuery) -> LyricsFetchResponse {
        // 1) Local sidecar .lrc wins for local files
        if let Some(local_lines) = read_sidecar_lyrics(params.local_path.as_deref()) {
            return LyricsFetchResponse {
                result: Some(LyricsResult {
                    source: "LOCAL".to_string(),
                    source_label: "Local .lrc file".to_string(),
                    lines: local_lines,
                    from_cache: false,
                }),
                provider_states: Vec::new(),
                error: None,
            };
        }
        // 2) Cache (skip when a specific provider or cache bypass was requested)
        if params.force_source.is_none() && !params.bypass_cache {
            let key = cache_key_for(params);
            if let Some(mem) = self.memory_get(&key) {
                let mut result = mem;
                result.from_cache = true;
                return LyricsFetchResponse {
                    result: Some(result),
                    provider_states: Vec::new(),
                    error: None,
                };
            }
            if let Some(persisted) = self.read_persisted_cache(params) {
                self.memory_put(&key, persisted.clone());
                let mut result = persisted;
                result.from_cache = true;
                return LyricsFetchResponse {
                    result: Some(result),
                    provider_states: Vec::new(),
                    error: None,
                };
            }
        }
        // 3) Specific provider on demand
        if let Some(source) = params.force_source.clone() {
            let key = cache_key_for(params);
            match self.fetch_lyrics_from_source(&source, params).await {
                Some(result) => {
                    self.memory_put(&key, result.clone());
                    self.persist_cache(params, &result);
                    return LyricsFetchResponse {
                        result: Some(result),
                        provider_states: vec![LyricsSourceState {
                            source: source.clone(),
                            state: LyricsSourceStateKind::Found,
                        }],
                        error: None,
                    };
                }
                None => {
                    return LyricsFetchResponse {
                        result: None,
                        provider_states: vec![LyricsSourceState {
                            source: source.clone(),
                            state: LyricsSourceStateKind::Empty,
                        }],
                        error: None,
                    }
                }
            }
        }

        let sequence =
            lyrics_order_from_settings(params.sources.as_deref(), params.order.as_deref());
        if sequence.is_empty() {
            return LyricsFetchResponse {
                result: None,
                provider_states: Vec::new(),
                error: Some("No lyrics providers are enabled".to_string()),
            };
        }

        let isrc = self.identify_isrc(params, &sequence).await;
        let ctx = self.build_context(params, isrc);

        // 4) Start every provider concurrently
        let mut states: BTreeMap<String, LyricsSourceStateKind> = BTreeMap::new();
        for source in &sequence {
            states.insert(source.clone(), LyricsSourceStateKind::Pending);
        }
        type ProviderHandle = (
            String,
            Option<tokio::task::JoinHandle<Option<Vec<LyricsLine>>>>,
        );
        let mut handles: Vec<ProviderHandle> = Vec::new();
        for source in &sequence {
            match self.providers.get(source).cloned() {
                Some(provider) => {
                    let ctx = ctx.clone();
                    let handle = tokio::spawn(async move {
                        let outcome = tokio::time::timeout(
                            Duration::from_millis(PROVIDER_TIMEOUT_MS),
                            async move { provider.fetch(&ctx).await },
                        )
                        .await
                        .ok()
                        .flatten()?;
                        if outcome.iter().any(|l| !l.text.trim().is_empty()) {
                            Some(outcome)
                        } else {
                            None
                        }
                    });
                    handles.push((source.clone(), Some(handle)));
                }
                None => handles.push((source.clone(), None)),
            }
        }

        let prioritize_words = params.prioritize_syllable_sync;
        let mut line_synced: Option<LyricsResult> = None;
        let mut winner: Option<LyricsResult> = None;

        for (idx, (source, handle)) in handles.iter_mut().enumerate() {
            let lines = match handle.take() {
                Some(h) => h.await.ok().flatten(),
                None => None,
            };
            match lines {
                None => {
                    states.insert(source.clone(), LyricsSourceStateKind::Empty);
                }
                Some(lines) => {
                    states.insert(source.clone(), LyricsSourceStateKind::Found);
                    let lines = with_background_vocals(&lines);
                    let result = LyricsResult {
                        source: source.clone(),
                        source_label: lyrics_source_label(source).to_string(),
                        lines,
                        from_cache: false,
                    };
                    if lines_have_words(&result.lines) {
                        winner = Some(result);
                        // abort any still-running lower-priority providers
                        for (_, rest) in handles.iter_mut().skip(idx + 1) {
                            if let Some(h) = rest.take() {
                                h.abort();
                            }
                        }
                        break;
                    }
                    if !prioritize_words && lines_have_time(&result.lines) {
                        winner = Some(result);
                        for (_, rest) in handles.iter_mut().skip(idx + 1) {
                            if let Some(h) = rest.take() {
                                h.abort();
                            }
                        }
                        break;
                    }
                    if line_synced.is_none() {
                        line_synced = Some(result);
                    }
                }
            }
        }
        let winner = winner.or(line_synced);
        if let Some(w) = &winner {
            let key = cache_key_for(params);
            self.memory_put(&key, w.clone());
            self.persist_cache(params, w);
        }
        let provider_states: Vec<LyricsSourceState> = sequence
            .iter()
            .map(|source| LyricsSourceState {
                source: source.clone(),
                state: match states.get(source) {
                    Some(LyricsSourceStateKind::Pending) => LyricsSourceStateKind::Cancelled,
                    Some(st) => st.clone(),
                    None => LyricsSourceStateKind::Cancelled,
                },
            })
            .collect();
        LyricsFetchResponse {
            result: winner,
            provider_states,
            error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::LyricsProvider;
    use async_trait::async_trait;
    use obsidian_core::lyrics::LyricsWord;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeProvider {
        key: String,
        lines: Option<Vec<LyricsLine>>,
        calls: AtomicUsize,
        delay_ms: u64,
    }

    impl FakeProvider {
        fn new(key: &str, lines: Option<Vec<LyricsLine>>) -> Arc<Self> {
            Arc::new(Self {
                key: key.to_string(),
                lines,
                calls: AtomicUsize::new(0),
                delay_ms: 0,
            })
        }
        fn delayed(key: &str, lines: Option<Vec<LyricsLine>>, ms: u64) -> Arc<Self> {
            Arc::new(Self {
                key: key.to_string(),
                lines,
                calls: AtomicUsize::new(0),
                delay_ms: ms,
            })
        }
    }

    #[async_trait]
    impl LyricsProvider for FakeProvider {
        fn key(&self) -> &str {
            &self.key
        }
        async fn fetch(&self, _ctx: &LyricsProviderContext) -> Option<Vec<LyricsLine>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
            }
            self.lines.clone()
        }
    }

    fn line_synced() -> Vec<LyricsLine> {
        let mut l = LyricsLine::new(1000, "line synced");
        l.sung_until_ms = Some(2000);
        vec![l]
    }

    fn word_synced() -> Vec<LyricsLine> {
        vec![LyricsLine {
            time_ms: 1000,
            text: "word synced".into(),
            words: vec![LyricsWord {
                start_ms: 1000,
                end_ms: 1200,
                text: "word".into(),
            }],
            sung_until_ms: None,
            translated_text: None,
            is_background: false,
        }]
    }

    fn base_query() -> LyricsQuery {
        let mut q = LyricsQuery::new("test_vid", "Test Song", "Test Artist", 180_000);
        q.isrc = Some("USUG11904206".into());
        q.sources = Some(vec![
            "LRC_RED".into(),
            "BETTER_LYRICS".into(),
            "LRCLIB".into(),
        ]);
        q.order = Some(vec![
            "LRC_RED".into(),
            "BETTER_LYRICS".into(),
            "LRCLIB".into(),
        ]);
        q
    }

    fn repo_with(
        library: Option<Library>,
        providers: Vec<Arc<dyn LyricsProvider>>,
    ) -> LyricsRepository {
        LyricsRepository::with_providers(library, providers)
    }

    #[tokio::test]
    async fn prefers_word_synced_lower_priority_provider_when_prioritize_on() {
        let lrc_red = FakeProvider::new("LRC_RED", Some(line_synced()));
        let better = FakeProvider::new("BETTER_LYRICS", Some(word_synced()));
        let lrclib = FakeProvider::new("LRCLIB", None);
        let repo = repo_with(None, vec![lrc_red.clone(), better.clone(), lrclib.clone()]);
        let q = base_query();
        let res = repo.fetch_lyrics(&q).await;
        let result = res.result.unwrap();
        assert_eq!(result.source, "BETTER_LYRICS");
        assert_eq!(result.source_label, "BetterLyrics");
        assert_eq!(lrc_red.calls.load(Ordering::SeqCst), 1);
        let lrclib_state = res
            .provider_states
            .iter()
            .find(|s| s.source == "LRCLIB")
            .unwrap();
        assert!(matches!(
            lrclib_state.state,
            LyricsSourceStateKind::Empty | LyricsSourceStateKind::Cancelled
        ));
    }

    #[tokio::test]
    async fn returns_first_timed_result_when_prioritize_off() {
        let lrc_red = FakeProvider::new("LRC_RED", Some(line_synced()));
        let better = FakeProvider::new("BETTER_LYRICS", Some(word_synced()));
        let lrclib = FakeProvider::new("LRCLIB", None);
        let repo = repo_with(None, vec![lrc_red, better, lrclib]);
        let mut q = base_query();
        q.prioritize_syllable_sync = false;
        let res = repo.fetch_lyrics(&q).await;
        assert_eq!(res.result.unwrap().source, "LRC_RED");
    }

    #[tokio::test]
    async fn falls_back_to_first_line_synced_when_no_words_exist() {
        let lrc_red = FakeProvider::new("LRC_RED", None);
        let better = FakeProvider::new("BETTER_LYRICS", None);
        let lrclib = FakeProvider::new("LRCLIB", Some(line_synced()));
        let repo = repo_with(None, vec![lrc_red, better, lrclib]);
        let res = repo.fetch_lyrics(&base_query()).await;
        assert_eq!(res.result.unwrap().source, "LRCLIB");
    }

    #[tokio::test]
    async fn caches_result_per_video_id_and_serves_from_cache() {
        let library = Library::open_in_memory().unwrap();
        let lrc_red = FakeProvider::new("LRC_RED", None);
        let better = FakeProvider::new("BETTER_LYRICS", None);
        let lrclib = FakeProvider::new("LRCLIB", Some(line_synced()));
        let repo = repo_with(Some(library), vec![lrc_red, better, lrclib.clone()]);
        let mut q = base_query();
        q.prioritize_syllable_sync = false;
        let first = repo.fetch_lyrics(&q).await;
        let first_result = first.result.unwrap();
        assert_eq!(first_result.source, "LRCLIB");
        assert!(!first_result.from_cache);
        assert_eq!(lrclib.calls.load(Ordering::SeqCst), 1);
        let second = repo.fetch_lyrics(&q).await;
        let result = second.result.unwrap();
        assert!(result.from_cache);
        assert_eq!(result.source, "LRCLIB");
        assert_eq!(lrclib.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn persisted_cache_survives_a_new_repository() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("obsidian.db");
        {
            let library = Library::open(&db_path).unwrap();
            let lrclib = FakeProvider::new("LRCLIB", Some(line_synced()));
            let repo = repo_with(Some(library), vec![lrclib]);
            let mut q = base_query();
            q.sources = Some(vec!["LRCLIB".into()]);
            q.order = Some(vec!["LRCLIB".into()]);
            q.prioritize_syllable_sync = false;
            let res = repo.fetch_lyrics(&q).await;
            assert_eq!(res.result.unwrap().source, "LRCLIB");
        }
        let library = Library::open(&db_path).unwrap();
        let lrclib = FakeProvider::new("LRCLIB", Some(line_synced()));
        let repo = repo_with(Some(library), vec![lrclib.clone()]);
        let mut q = base_query();
        q.sources = Some(vec!["LRCLIB".into()]);
        q.order = Some(vec!["LRCLIB".into()]);
        let res = repo.fetch_lyrics(&q).await;
        let result = res.result.unwrap();
        assert!(result.from_cache);
        assert_eq!(result.source, "LRCLIB");
        assert_eq!(lrclib.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn force_source_skips_cache_and_calls_only_that_provider() {
        let lrc_red = FakeProvider::new("LRC_RED", Some(line_synced()));
        let lrclib = FakeProvider::new("LRCLIB", Some(line_synced()));
        let repo = repo_with(None, vec![lrc_red.clone(), lrclib.clone()]);
        let mut q = base_query();
        q.prioritize_syllable_sync = false;
        let first = repo.fetch_lyrics(&q).await;
        assert_eq!(first.result.unwrap().source, "LRC_RED");
        assert_eq!(lrc_red.calls.load(Ordering::SeqCst), 1);
        let before = lrclib.calls.load(Ordering::SeqCst);
        let mut forced_q = q.clone();
        forced_q.force_source = Some("LRCLIB".into());
        let forced = repo.fetch_lyrics(&forced_q).await;
        assert_eq!(forced.result.unwrap().source, "LRCLIB");
        assert_eq!(lrclib.calls.load(Ordering::SeqCst), before + 1);
        assert_eq!(lrc_red.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn reads_sidecar_lrc_for_local_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("song.mp3");
        std::fs::write(&audio, b"x").unwrap();
        std::fs::write(
            dir.path().join("song.lrc"),
            "[00:01.00]Sidecar line\n[00:05.00]Second sidecar",
        )
        .unwrap();
        let sidecar = read_sidecar_lyrics(Some(audio.to_string_lossy().as_ref())).unwrap();
        assert_eq!(
            sidecar.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            vec!["Sidecar line", "Second sidecar"]
        );
        let repo = repo_with(None, vec![]);
        let mut q = base_query();
        q.video_id = "local:abc".into();
        q.local_path = Some(audio.to_string_lossy().to_string());
        let res = repo.fetch_lyrics(&q).await;
        let result = res.result.unwrap();
        assert_eq!(result.source, "LOCAL");
        assert_eq!(result.source_label, "Local .lrc file");
        assert_eq!(result.lines[0].text, "Sidecar line");
    }

    #[tokio::test]
    async fn returns_error_when_no_provider_enabled() {
        let repo = repo_with(None, vec![]);
        let mut q = base_query();
        q.sources = Some(vec![]);
        let res = repo.fetch_lyrics(&q).await;
        assert!(res.result.is_none());
        assert_eq!(
            res.error.as_deref(),
            Some("No lyrics providers are enabled")
        );
    }

    #[tokio::test]
    async fn provider_delay_does_not_block_winner_selection() {
        let slow_red: Arc<dyn LyricsProvider> =
            FakeProvider::delayed("LRC_RED", Some(line_synced()), 50);
        let faster: Arc<dyn LyricsProvider> =
            FakeProvider::new("BETTER_LYRICS", Some(word_synced()));
        let repo = repo_with(None, vec![slow_red, faster]);
        let res = repo.fetch_lyrics(&base_query()).await;
        assert_eq!(res.result.unwrap().source, "BETTER_LYRICS");
    }

    #[test]
    fn order_from_settings_merges_sources_and_order() {
        let order = lyrics_order_from_settings(
            Some(&["LRCLIB".to_string(), "LRC_RED".to_string()]),
            Some(&["LRC_RED".to_string(), "LRCLIB".to_string()]),
        );
        assert_eq!(order, vec!["LRC_RED".to_string(), "LRCLIB".to_string()]);
        let default_order = lyrics_order_from_settings(None, None);
        assert_eq!(default_order.len(), 15);
        assert!(!default_order.contains(&"MEGALOBIZ".to_string()));
        let offered_only = lyrics_order_from_settings(Some(&["MEGALOBIZ".to_string()]), None);
        assert!(offered_only.is_empty());
        let with_extra = lyrics_order_from_settings(
            Some(&["LRCLIB".to_string(), "LRC_RED".to_string()]),
            Some(&["LRCLIB".to_string()]),
        );
        assert_eq!(
            with_extra,
            vec!["LRCLIB".to_string(), "LRC_RED".to_string()]
        );
    }
}
