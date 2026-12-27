use obsidian_audio::AudioEvent;
use obsidian_core::{
    DownloadRecord, HistoryRecord, LyricsResult, Playlist, PlaylistTrack, QueueState, SearchFilter,
    Settings, SourceKind, Track, EQ_BAND_COUNT,
};
use obsidian_downloads::DownloadProgressEvent;
use obsidian_sources::{SourceDescriptor, SourceHealthResult};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    Main,
    Search,
    Library,
    Playlist,
    NowPlaying,
    Queue,
    Lyrics,
    Equalizer,
    Sources,
    Settings,
    Help,
}

impl Screen {
    pub const NAV_ORDER: [Screen; 9] = [
        Screen::Main,
        Screen::Search,
        Screen::Library,
        Screen::Queue,
        Screen::NowPlaying,
        Screen::Lyrics,
        Screen::Equalizer,
        Screen::Sources,
        Screen::Settings,
    ];

    pub fn title(&self) -> &'static str {
        match self {
            Screen::Main => "Home",
            Screen::Search => "Search",
            Screen::Library => "Library",
            Screen::Playlist => "Playlists",
            Screen::NowPlaying => "Now Playing",
            Screen::Queue => "Queue",
            Screen::Lyrics => "Lyrics",
            Screen::Equalizer => "Equalizer",
            Screen::Sources => "Sources",
            Screen::Settings => "Settings",
            Screen::Help => "Help",
        }
    }

    pub fn next_nav(&self) -> Screen {
        let idx = Self::NAV_ORDER.iter().position(|s| s == self).unwrap_or(0);
        Self::NAV_ORDER[(idx + 1) % Self::NAV_ORDER.len()]
    }

    pub fn prev_nav(&self) -> Screen {
        let idx = Self::NAV_ORDER.iter().position(|s| s == self).unwrap_or(0);
        Self::NAV_ORDER[(idx + Self::NAV_ORDER.len() - 1) % Self::NAV_ORDER.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryTab {
    Playlists,
    Liked,
    Local,
    Downloads,
    History,
}

impl LibraryTab {
    pub const ALL: [LibraryTab; 5] = [
        LibraryTab::Playlists,
        LibraryTab::Liked,
        LibraryTab::Local,
        LibraryTab::Downloads,
        LibraryTab::History,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            LibraryTab::Playlists => "Playlists",
            LibraryTab::Liked => "Liked",
            LibraryTab::Local => "Local",
            LibraryTab::Downloads => "Downloads",
            LibraryTab::History => "History",
        }
    }

    pub fn next(&self) -> LibraryTab {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(&self) -> LibraryTab {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputPurpose {
    Search,
    NewPlaylist,
    RenamePlaylist(i64),
    EditSetting(String),
    AddToPlaylist,
    Import,
    AddAddon,
    AddLocalFolder,
    MonochromeToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputState {
    pub purpose: InputPurpose,
    pub prompt: String,
    pub buffer: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    None,
    Quit,
    TogglePause,
    SeekBy(f64),
    SetVolume(u8),
    NextTrack,
    PreviousTrack,
    ToggleShuffle,
    CycleRepeat,
    ToggleLike,
    ToggleFullPlayer,
    ToggleLyrics,
    SetSpeed(f64),
    SetSleepTimer(u64),
    SetSleepTimerEndOfTrack,
    PlayTrack(Track),
    PlayPlaylist(i64),
    OpenPlaylist(i64),
    Search(String),
    ScanLibrary,
    DownloadTrack(Track),
    DownloadPlaylist(i64),
    AddSelectedToQueue,
    PlayNextSelected,
    AddToPlaylist {
        track: Track,
        playlist_name: String,
    },
    RemoveQueueAt(usize),
    MoveQueueItem {
        from: usize,
        to: usize,
    },
    JumpToQueue(usize),
    ClearQueue,
    CreatePlaylist(String),
    RenamePlaylist {
        id: i64,
        name: String,
    },
    DeletePlaylist(i64),
    RemoveTrackFromPlaylist {
        playlist_id: i64,
        track_id: i64,
    },
    MovePlaylistTrack {
        playlist_id: i64,
        track_id: i64,
        delta: i32,
    },
    ImportInput(String),
    ExportBackup,
    ScanFolders,
    SetSetting {
        key: String,
        value: Value,
    },
    ApplyEqPreset(String),
    AddAddon(String),
    ToggleAddon(String),
    RefreshSourceHealth(String),
    PasteMonochromeToken(String),
    OpenMonochromeChallenge,
    AnswerInput(InputPurpose, String),
    CancelInput,
    Navigate(Screen),
}

impl Action {
    /// Extracts the selected track for tests and the runtime.
    pub fn play_track(&self) -> Option<&Track> {
        match self {
            Action::PlayTrack(t) => Some(t),
            _ => None,
        }
    }
}

pub const SETTINGS_ROWS: [&str; 26] = [
    "bit_perfect_mode",
    "dolby_atmos",
    "audio_quality_wifi",
    "audio_quality_cellular",
    "download_quality",
    "download_directory",
    "crossfade_enabled",
    "crossfade_duration",
    "automix_enabled",
    "skip_silence_enabled",
    "master_enabled",
    "selected_preset",
    "peq_enabled",
    "audio_8d_enabled",
    "audio_reverb_enabled",
    "spatial_audio_enabled",
    "crossfeed_enabled",
    "harmonic_exciter_enabled",
    "tube_warmth_enabled",
    "synced_lyrics",
    "translation_language",
    "prioritize_syllable_sync",
    "mpris_enabled",
    "notifications_enabled",
    "terminal_artwork_mode",
    "single_instance",
];

pub const AUDIO_QUALITY_CYCLE: [&str; 5] =
    ["LOW", "MEDIUM", "HIGH", "LOSSLESS", "MONOCHROME_LOSSLESS"];
pub const DOWNLOAD_QUALITY_CYCLE: [&str; 4] =
    ["STANDARD", "HIGH", "LOSSLESS", "MONOCHROME_LOSSLESS"];
pub const ARTWORK_MODE_CYCLE: [&str; 4] = ["none", "chafa", "kitty", "sixel"];

fn parse_setting_input(current: Option<&Value>, text: &str) -> Value {
    match current {
        Some(Value::Bool(_)) => match text.trim().to_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Value::Bool(true),
            "false" | "0" | "no" | "off" => Value::Bool(false),
            _ => Value::String(text.trim().to_string()),
        },
        Some(Value::Number(n)) => {
            let trimmed = text.trim();
            if n.is_i64() && !trimmed.contains('.') {
                trimmed
                    .parse::<i64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| Value::String(trimmed.to_string()))
            } else {
                trimmed
                    .parse::<f64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| Value::String(trimmed.to_string()))
            }
        }
        _ => Value::String(text.to_string()),
    }
}

pub struct App {
    // M0 fields (public API preserved)
    pub track: Option<Track>,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
    pub volume: u8,
    pub screen: Screen,
    pub status: Option<String>,

    // Navigation / input
    pub help_return_screen: Screen,
    pub input: Option<InputState>,
    pub list_cursor: usize,

    // Playback / queue
    pub queue: QueueState,
    pub queue_cursor: usize,
    pub speed: f64,
    pub buffering: Option<u8>,
    pub bitrate_label: Option<String>,
    pub sleep_timer_remaining_secs: Option<u64>,
    pub sleep_timer_end_of_track: bool,
    pub history_recorded: bool,

    // Data views
    pub local_tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub library_tab: LibraryTab,
    pub selected_playlist: Option<i64>,
    pub playlist_tracks: Vec<PlaylistTrack>,
    pub liked_tracks: Vec<PlaylistTrack>,
    pub search_results: Vec<Track>,
    pub search_query: String,
    pub search_filter: SearchFilter,
    pub downloads: Vec<DownloadRecord>,
    pub download_events: Vec<DownloadProgressEvent>,
    pub history: Vec<HistoryRecord>,
    pub liked_ids: HashSet<String>,
    pub lyrics: Option<LyricsResult>,
    pub lyrics_active_index: isize,
    pub lyrics_translation: bool,
    pub lyrics_loading: bool,
    pub settings: Settings,
    pub sources: Vec<SourceDescriptor>,
    pub source_health: HashMap<String, SourceHealthResult>,
    pub eq_cursor: usize,
    pub settings_cursor: usize,
    pub scan_progress: Option<String>,
    pub downloads_modal: bool,
    pub pending_track: Option<Track>,
}

impl App {
    pub fn new(track: Option<Track>) -> Self {
        Self {
            track: track.clone(),
            position: Duration::ZERO,
            duration: track.as_ref().and_then(|t| t.duration),
            paused: false,
            volume: 70,
            screen: Screen::Main,
            status: None,
            help_return_screen: Screen::Main,
            input: None,
            list_cursor: 0,
            queue: QueueState::new(),
            queue_cursor: 0,
            speed: 1.0,
            buffering: None,
            bitrate_label: None,
            sleep_timer_remaining_secs: None,
            sleep_timer_end_of_track: false,
            history_recorded: false,
            local_tracks: Vec::new(),
            playlists: Vec::new(),
            library_tab: LibraryTab::Playlists,
            selected_playlist: None,
            playlist_tracks: Vec::new(),
            liked_tracks: Vec::new(),
            search_results: Vec::new(),
            search_query: String::new(),
            search_filter: SearchFilter::All,
            downloads: Vec::new(),
            download_events: Vec::new(),
            history: Vec::new(),
            liked_ids: HashSet::new(),
            lyrics: None,
            lyrics_active_index: -1,
            lyrics_translation: false,
            lyrics_loading: false,
            settings: Settings::default(),
            sources: Vec::new(),
            source_health: HashMap::new(),
            eq_cursor: 0,
            settings_cursor: 0,
            scan_progress: None,
            downloads_modal: false,
            pending_track: None,
        }
    }

    // ── Data setters used by the runtime ─────────────────────────────────

    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    pub fn set_playlists(&mut self, playlists: Vec<Playlist>) {
        self.playlists = playlists;
        self.clamp_cursor();
    }

    pub fn set_playlist_tracks(&mut self, playlist_id: Option<i64>, tracks: Vec<PlaylistTrack>) {
        self.selected_playlist = playlist_id;
        self.playlist_tracks = tracks;
        self.clamp_cursor();
    }

    pub fn set_liked_tracks(&mut self, tracks: Vec<PlaylistTrack>) {
        self.liked_tracks = tracks;
        self.clamp_cursor();
    }

    pub fn set_liked_ids(&mut self, ids: HashSet<String>) {
        self.liked_ids = ids;
    }

    pub fn set_local_tracks(&mut self, tracks: Vec<Track>) {
        self.local_tracks = tracks;
        self.clamp_cursor();
    }

    pub fn set_search_results(&mut self, results: Vec<Track>) {
        self.search_results = results;
        self.list_cursor = 0;
    }

    pub fn set_downloads(&mut self, downloads: Vec<DownloadRecord>) {
        self.downloads = downloads;
        self.clamp_cursor();
    }

    pub fn set_history(&mut self, history: Vec<HistoryRecord>) {
        self.history = history;
        self.clamp_cursor();
    }

    pub fn set_lyrics(&mut self, lyrics: Option<LyricsResult>) {
        self.lyrics = lyrics;
        self.lyrics_loading = false;
        self.lyrics_active_index = -1;
    }

    pub fn set_sources(&mut self, sources: Vec<SourceDescriptor>) {
        self.sources = sources;
        self.clamp_cursor();
    }

    pub fn set_source_health(&mut self, id: &str, health: SourceHealthResult) {
        self.source_health.insert(id.to_string(), health);
    }

    pub fn apply_download_event(&mut self, event: DownloadProgressEvent) {
        self.download_events.push(event.clone());
        if self.download_events.len() > 50 {
            self.download_events.remove(0);
        }
    }

    pub fn clear_status(&mut self) {
        self.status = None;
    }

    fn current_list_len(&self) -> usize {
        match self.screen {
            Screen::Main => self.local_tracks.len(),
            Screen::Search => self.search_results.len(),
            Screen::Library => match self.library_tab {
                LibraryTab::Playlists => self.playlists.len(),
                LibraryTab::Liked => self.liked_tracks.len(),
                LibraryTab::Local => self.local_tracks.len(),
                LibraryTab::Downloads => self.downloads.len(),
                LibraryTab::History => self.history.len(),
            },
            Screen::Playlist => self.playlist_tracks.len(),
            Screen::Queue => self.queue.queue.len(),
            Screen::Settings => SETTINGS_ROWS.len(),
            Screen::Equalizer => EQ_BAND_COUNT,
            Screen::Sources => self.sources.len(),
            _ => 0,
        }
    }

    fn clamp_cursor(&mut self) {
        let len = self.current_list_len();
        if len == 0 {
            self.list_cursor = 0;
        } else if self.list_cursor >= len {
            self.list_cursor = len - 1;
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        let len = self.current_list_len();
        if len == 0 {
            self.list_cursor = 0;
            return;
        }
        let next = self.list_cursor as isize + delta;
        self.list_cursor = next.clamp(0, len as isize - 1) as usize;
        if self.screen == Screen::Settings {
            self.settings_cursor = self.list_cursor;
        }
        if self.screen == Screen::Equalizer {
            self.eq_cursor = self.list_cursor;
        }
        if self.screen == Screen::Queue {
            self.queue_cursor = self.list_cursor;
        }
    }

    /// The track the current selection would play, if any.
    pub fn selected_track(&self) -> Option<Track> {
        match self.screen {
            Screen::Main => self.local_tracks.get(self.list_cursor).cloned(),
            Screen::Search => self.search_results.get(self.list_cursor).cloned(),
            Screen::Library => match self.library_tab {
                LibraryTab::Local => self.local_tracks.get(self.list_cursor).cloned(),
                LibraryTab::Liked => self
                    .liked_tracks
                    .get(self.list_cursor)
                    .map(|t| t.to_track()),
                LibraryTab::Downloads => self.downloads.get(self.list_cursor).and_then(|d| {
                    let path = d.local_file_path.clone()?;
                    let mut t = Track::from_local_path(std::path::Path::new(&path));
                    t.title = d.title.clone();
                    t.artist = d.artist.clone();
                    Some(t)
                }),
                LibraryTab::History => self
                    .history
                    .get(self.list_cursor)
                    .map(|h| Track::new(SourceKind::YouTube, &h.video_id, &h.title, &h.uploader)),
                LibraryTab::Playlists => None,
            },
            Screen::Playlist => self
                .playlist_tracks
                .get(self.list_cursor)
                .map(|t| t.to_track()),
            Screen::Queue => self.queue.queue.get(self.queue_cursor).cloned(),
            _ => None,
        }
    }

    pub fn current_playlist(&self) -> Option<&Playlist> {
        let selected_id = match self.screen {
            Screen::Library if self.library_tab == LibraryTab::Playlists => {
                self.playlists.get(self.list_cursor).map(|p| p.id)
            }
            Screen::Playlist => self.selected_playlist,
            _ => None,
        }?;
        self.playlists.iter().find(|p| p.id == selected_id)
    }

    pub fn selected_setting_key(&self) -> Option<&'static str> {
        SETTINGS_ROWS
            .get(self.settings_cursor.min(SETTINGS_ROWS.len() - 1))
            .copied()
    }

    fn open_input(&mut self, purpose: InputPurpose, prompt: &str, initial: &str) {
        self.input = Some(InputState {
            purpose,
            prompt: prompt.to_string(),
            buffer: initial.to_string(),
        });
    }

    fn toggle_setting_value(&mut self, key: &str) -> Action {
        let current = self.settings.get(key).cloned();
        let next: Value = match (key, current) {
            (_, Some(Value::Bool(b))) => Value::Bool(!b),
            ("audio_quality_wifi" | "audio_quality_cellular", Some(Value::String(s))) => {
                let idx = AUDIO_QUALITY_CYCLE
                    .iter()
                    .position(|v| *v == s)
                    .unwrap_or(0);
                Value::String(
                    AUDIO_QUALITY_CYCLE[(idx + 1) % AUDIO_QUALITY_CYCLE.len()].to_string(),
                )
            }
            ("download_quality", Some(Value::String(s))) => {
                let idx = DOWNLOAD_QUALITY_CYCLE
                    .iter()
                    .position(|v| *v == s)
                    .unwrap_or(0);
                Value::String(
                    DOWNLOAD_QUALITY_CYCLE[(idx + 1) % DOWNLOAD_QUALITY_CYCLE.len()].to_string(),
                )
            }
            ("terminal_artwork_mode", Some(Value::String(s))) => {
                let idx = ARTWORK_MODE_CYCLE.iter().position(|v| *v == s).unwrap_or(0);
                Value::String(ARTWORK_MODE_CYCLE[(idx + 1) % ARTWORK_MODE_CYCLE.len()].to_string())
            }
            ("appearance_theme_mode", Some(Value::String(s))) => {
                let cycle = ["dark", "light", "system"];
                let idx = cycle.iter().position(|v| *v == s).unwrap_or(0);
                Value::String(cycle[(idx + 1) % cycle.len()].to_string())
            }
            ("output_pcm_mode", Some(Value::String(s))) => {
                let cycle = ["PCM_16", "FLOAT_32"];
                let idx = cycle.iter().position(|v| *v == s).unwrap_or(0);
                Value::String(cycle[(idx + 1) % cycle.len()].to_string())
            }
            ("surround_mode", Some(Value::String(s))) => {
                let cycle = ["OFF", "Traditional", "Front", "Wide"];
                let idx = cycle.iter().position(|v| *v == s).unwrap_or(0);
                Value::String(cycle[(idx + 1) % cycle.len()].to_string())
            }
            ("dbfb_mode", Some(Value::String(s))) => {
                let cycle = ["OFF", "Normal", "High"];
                let idx = cycle.iter().position(|v| *v == s).unwrap_or(0);
                Value::String(cycle[(idx + 1) % cycle.len()].to_string())
            }
            ("crossfade_duration", Some(v)) => {
                let n = v.as_i64().unwrap_or(5);
                let next = if n >= 12 { 1 } else { n + 1 };
                Value::from(next)
            }
            ("selected_preset", _) => {
                let presets = obsidian_core::BUILT_IN_EQ_PRESETS;
                let idx = presets
                    .iter()
                    .position(|p| p.name == self.settings.str("selected_preset"))
                    .unwrap_or(0);
                let next = presets[(idx + 1) % presets.len()].name;
                let _ = self.settings.apply_eq_preset(next);
                return Action::ApplyEqPreset(next.to_string());
            }
            _ => {
                if let Some(Value::Number(n)) = self.settings.get(key) {
                    Value::from(n.as_f64().unwrap_or(n.as_i64().unwrap_or(0) as f64) + 1.0)
                } else {
                    Value::Bool(true)
                }
            }
        };
        if let Ok(()) = self.settings.set(key, next.clone()) {
            Action::SetSetting {
                key: key.to_string(),
                value: next,
            }
        } else {
            Action::None
        }
    }

    fn handle_list_action(&mut self) -> Action {
        if self.screen == Screen::Search
            && self.search_results.is_empty()
            && !self.search_query.trim().is_empty()
        {
            return Action::Search(self.search_query.clone());
        }
        match self.screen {
            Screen::Main | Screen::Search | Screen::Playlist | Screen::Library => {
                if self.screen == Screen::Library && self.library_tab == LibraryTab::Playlists {
                    if let Some(pl) = self.playlists.get(self.list_cursor).cloned() {
                        self.selected_playlist = Some(pl.id);
                        self.screen = Screen::Playlist;
                        self.list_cursor = 0;
                        return Action::OpenPlaylist(pl.id);
                    }
                    return Action::None;
                }
                if let Some(track) = self.selected_track() {
                    return Action::PlayTrack(track);
                }
                Action::None
            }
            Screen::Queue => {
                if self.list_cursor < self.queue.queue.len() {
                    self.queue_cursor = self.list_cursor;
                    self.queue.index = self.list_cursor as isize;
                    return Action::JumpToQueue(self.list_cursor);
                }
                Action::None
            }
            Screen::Settings => {
                if let Some(key) = self.selected_setting_key() {
                    return self.toggle_setting_value(key);
                }
                Action::None
            }
            Screen::Equalizer => self.toggle_setting_value("master_enabled"),
            Screen::Sources => {
                if let Some(src) = self.sources.get(self.list_cursor).cloned() {
                    return Action::RefreshSourceHealth(src.id);
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    pub fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> Action {
        use crossterm::event::{KeyCode, KeyModifiers};
        if key.kind != crossterm::event::KeyEventKind::Press {
            return Action::None;
        }

        // Input modal captures all typing.
        if let Some(mut input) = self.input.take() {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => {
                    self.pending_track = None;
                    return Action::CancelInput;
                }
                (KeyCode::Enter, _) | (KeyCode::Char('s'), KeyModifiers::CONTROL) => {
                    let purpose = input.purpose.clone();
                    let text = input.buffer.clone();
                    if purpose == InputPurpose::Search {
                        self.search_query = text.clone();
                    }
                    if let InputPurpose::EditSetting(key) = &purpose {
                        let value = parse_setting_input(self.settings.get(key), &text);
                        if let Err(err) = self.settings.set(key, value.clone()) {
                            self.status = Some(err.to_string());
                            return Action::None;
                        }
                        return Action::SetSetting {
                            key: key.clone(),
                            value,
                        };
                    }
                    if purpose == InputPurpose::AddToPlaylist {
                        let Some(track) = self.pending_track.take() else {
                            return Action::None;
                        };
                        if text.trim().is_empty() {
                            self.status = Some("Playlist name cannot be empty".into());
                            return Action::None;
                        }
                        return Action::AddToPlaylist {
                            track,
                            playlist_name: text,
                        };
                    }
                    return Action::AnswerInput(purpose, text);
                }
                (KeyCode::Backspace, _) => {
                    input.buffer.pop();
                    self.input = Some(input);
                    return Action::None;
                }
                (KeyCode::Char(c), m)
                    if !m.contains(KeyModifiers::CONTROL) && !m.contains(KeyModifiers::ALT) =>
                {
                    input.buffer.push(c);
                    self.input = Some(input);
                    return Action::None;
                }
                _ => {
                    self.input = Some(input);
                    return Action::None;
                }
            }
        }

        match (key.code, key.modifiers) {
            // ── Global transport ───────────────────────────────────────────
            (KeyCode::Char(' '), _) => Action::TogglePause,
            (KeyCode::Left, KeyModifiers::SHIFT) => Action::SeekBy(-30.0),
            (KeyCode::Right, KeyModifiers::SHIFT) => Action::SeekBy(30.0),
            (KeyCode::Left, KeyModifiers::NONE) => {
                if self.screen == Screen::Equalizer {
                    self.adjust_eq_band(-0.5)
                } else {
                    Action::SeekBy(-5.0)
                }
            }
            (KeyCode::Right, KeyModifiers::NONE) => {
                if self.screen == Screen::Equalizer {
                    self.adjust_eq_band(0.5)
                } else {
                    Action::SeekBy(5.0)
                }
            }
            (KeyCode::Up, _) => {
                self.volume = self.volume.saturating_add(5).min(100);
                Action::SetVolume(self.volume)
            }
            (KeyCode::Down, _) => {
                self.volume = self.volume.saturating_sub(5);
                Action::SetVolume(self.volume)
            }
            (KeyCode::Char('?'), _) => {
                if self.screen == Screen::Help {
                    self.screen = self.help_return_screen;
                } else {
                    self.help_return_screen = self.screen;
                    self.screen = Screen::Help;
                }
                Action::None
            }
            (KeyCode::Esc, _) => {
                if self.downloads_modal {
                    self.downloads_modal = false;
                    return Action::None;
                }
                self.screen = match self.screen {
                    Screen::Help => self.help_return_screen,
                    Screen::Playlist => Screen::Library,
                    _ => Screen::Main,
                };
                Action::None
            }
            (KeyCode::Char('q'), _) => Action::Quit,

            // ── Global playback controls ─────────────────────────────────
            (KeyCode::Char('f'), _) => {
                if self.screen == Screen::NowPlaying {
                    self.screen = Screen::Main;
                } else {
                    self.help_return_screen = self.screen;
                    self.screen = Screen::NowPlaying;
                }
                Action::ToggleFullPlayer
            }
            (KeyCode::Char('l'), _) => Action::ToggleLike,
            (KeyCode::Char('r'), _) => {
                self.queue.repeat = self.queue.repeat.cycle();
                Action::CycleRepeat
            }
            (KeyCode::Char('s'), _) => {
                self.queue.toggle_shuffle();
                Action::ToggleShuffle
            }
            (KeyCode::Char('y'), _) => {
                if self.screen == Screen::Lyrics {
                    self.screen = Screen::NowPlaying;
                } else {
                    self.screen = Screen::Lyrics;
                }
                Action::ToggleLyrics
            }
            (KeyCode::Char('['), _) => {
                if self.screen == Screen::Library {
                    self.library_tab = self.library_tab.prev();
                    self.list_cursor = 0;
                    Action::None
                } else {
                    let speed = ((self.speed - 0.05) * 100.0).round() / 100.0;
                    self.speed = speed.clamp(0.5, 2.0);
                    Action::SetSpeed(self.speed)
                }
            }
            (KeyCode::Char(']'), _) => {
                if self.screen == Screen::Library {
                    self.library_tab = self.library_tab.next();
                    self.list_cursor = 0;
                    Action::None
                } else {
                    let speed = ((self.speed + 0.05) * 100.0).round() / 100.0;
                    self.speed = speed.clamp(0.5, 2.0);
                    Action::SetSpeed(self.speed)
                }
            }

            // ── Navigation ────────────────────────────────────────────────
            (KeyCode::Tab, _) => {
                if self.screen == Screen::Search {
                    self.search_filter = self.search_filter.cycle();
                    return Action::None;
                }
                if self.screen == Screen::Library {
                    self.library_tab = self.library_tab.next();
                    self.list_cursor = 0;
                    return Action::None;
                }
                self.screen = self.screen.next_nav();
                self.list_cursor = 0;
                self.sync_cursors();
                Action::Navigate(self.screen)
            }
            (KeyCode::BackTab, _) => {
                if self.screen == Screen::Search {
                    self.search_filter = self.search_filter.cycle();
                    return Action::None;
                }
                if self.screen == Screen::Library {
                    self.library_tab = self.library_tab.prev();
                    self.list_cursor = 0;
                    return Action::None;
                }
                self.screen = self.screen.prev_nav();
                self.list_cursor = 0;
                self.sync_cursors();
                Action::Navigate(self.screen)
            }
            (KeyCode::Char(c), _) if ('1'..='9').contains(&c) => {
                let idx = (c as u8 - b'1') as usize;
                if let Some(screen) = Screen::NAV_ORDER.get(idx) {
                    self.screen = *screen;
                    self.list_cursor = 0;
                    self.sync_cursors();
                    return Action::Navigate(*screen);
                }
                Action::None
            }
            (KeyCode::Char('/'), _) => {
                self.screen = Screen::Search;
                self.open_input(InputPurpose::Search, "Search YouTube Music: ", "");
                Action::None
            }
            (KeyCode::Char('i'), _) => {
                self.open_input(
                    InputPurpose::Import,
                    "Import URL / folder / backup JSON: ",
                    "",
                );
                Action::None
            }
            (KeyCode::Char('E'), _) => Action::ExportBackup,
            (KeyCode::Char('S'), _) => Action::ScanLibrary,

            // ── List movement ────────────────────────────────────────────
            (KeyCode::Char('j'), _) => {
                self.move_cursor(1);
                Action::None
            }
            (KeyCode::Char('k'), _) => {
                self.move_cursor(-1);
                Action::None
            }
            (KeyCode::Enter, _) => self.handle_list_action(),
            (KeyCode::Char('a'), _) => {
                if self.screen == Screen::Sources {
                    self.open_input(InputPurpose::AddAddon, "Addon URL: ", "");
                    return Action::None;
                }
                if let Some(track) = self.selected_track() {
                    self.queue.add_to_queue(track.clone());
                    return Action::AddSelectedToQueue;
                }
                Action::None
            }
            (KeyCode::Char('A'), _) => {
                if let Some(track) = self.selected_track() {
                    self.pending_track = Some(track);
                    self.open_input(InputPurpose::AddToPlaylist, "Add to playlist: ", "");
                }
                Action::None
            }
            (KeyCode::Char('P'), _) => {
                if let Some(track) = self.selected_track() {
                    self.queue.play_next(track);
                    return Action::PlayNextSelected;
                }
                Action::None
            }

            // ── Contextual keys ──────────────────────────────────────────
            (KeyCode::Char('n'), _) => {
                if self.screen == Screen::Library {
                    self.open_input(InputPurpose::NewPlaylist, "New playlist name: ", "");
                    Action::None
                } else {
                    Action::NextTrack
                }
            }
            (KeyCode::Char('p'), _) => {
                if self.screen == Screen::Equalizer {
                    self.toggle_setting_value("selected_preset")
                } else {
                    Action::PreviousTrack
                }
            }
            (KeyCode::Char('t'), _) => match self.screen {
                Screen::Library => {
                    self.library_tab = self.library_tab.next();
                    self.list_cursor = 0;
                    Action::None
                }
                Screen::Sources => {
                    if let Some(src) = self.sources.get(self.list_cursor) {
                        if src.kind == SourceKind::Addon {
                            return Action::ToggleAddon(src.id.clone());
                        }
                    }
                    Action::None
                }
                Screen::Search => {
                    self.search_filter = self.search_filter.cycle();
                    Action::None
                }
                _ => {
                    self.lyrics_translation = !self.lyrics_translation;
                    Action::None
                }
            },
            (KeyCode::Char('m'), _) => {
                if self.screen == Screen::Sources {
                    self.open_input(
                        InputPurpose::MonochromeToken,
                        "Monochrome session token: ",
                        "",
                    );
                    return Action::OpenMonochromeChallenge;
                }
                Action::None
            }
            (KeyCode::Char('d'), _) => match self.screen {
                Screen::Playlist => match self.selected_playlist {
                    Some(id) => Action::DeletePlaylist(id),
                    None => Action::None,
                },
                _ => {
                    if let Some(track) = self.selected_track() {
                        Action::DownloadTrack(track)
                    } else {
                        Action::None
                    }
                }
            },
            (KeyCode::Char('D'), _) => match self.screen {
                Screen::Playlist => match self.selected_playlist {
                    Some(id) => Action::DownloadPlaylist(id),
                    None => Action::None,
                },
                _ => self
                    .selected_track()
                    .map(Action::DownloadTrack)
                    .unwrap_or(Action::None),
            },
            (KeyCode::Char('e'), _) => {
                if self.screen == Screen::Playlist {
                    if let Some(id) = self.selected_playlist {
                        let current = self
                            .current_playlist()
                            .map(|p| p.name.clone())
                            .unwrap_or_default();
                        self.open_input(
                            InputPurpose::RenamePlaylist(id),
                            "Rename playlist: ",
                            &current,
                        );
                    }
                } else if self.screen == Screen::Settings {
                    if let Some(key) = self.selected_setting_key() {
                        let current = self
                            .settings
                            .get(key)
                            .map(|v| match v {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            })
                            .unwrap_or_default();
                        self.open_input(
                            InputPurpose::EditSetting(key.to_string()),
                            &format!("Edit {key}: "),
                            &current,
                        );
                    }
                }
                Action::None
            }
            (KeyCode::Char('x'), _) => match self.screen {
                Screen::Queue => {
                    let idx = self.list_cursor;
                    if self.queue.remove_at(idx) {
                        self.clamp_cursor();
                        Action::RemoveQueueAt(idx)
                    } else {
                        Action::None
                    }
                }
                Screen::Playlist => {
                    if let (Some(id), Some(track)) = (
                        self.selected_playlist,
                        self.playlist_tracks.get(self.list_cursor),
                    ) {
                        return Action::RemoveTrackFromPlaylist {
                            playlist_id: id,
                            track_id: track.id,
                        };
                    }
                    Action::None
                }
                _ => Action::None,
            },
            (KeyCode::Char('J'), _) => self.move_item_action(1),
            (KeyCode::Char('K'), _) => self.move_item_action(-1),
            (KeyCode::Char('w'), _) => {
                self.downloads_modal = !self.downloads_modal;
                Action::None
            }
            (KeyCode::Char('b'), _) => self.toggle_setting_value("bit_perfect_mode"),
            (KeyCode::Char('z'), _) => {
                let next = match self.sleep_timer_remaining_secs {
                    None => 15,
                    Some(15) => 30,
                    Some(30) => 60,
                    _ => 0,
                };
                self.sleep_timer_remaining_secs = if next == 0 { None } else { Some(next) };
                Action::SetSleepTimer(next)
            }
            (KeyCode::Char('Z'), _) => {
                self.sleep_timer_end_of_track = !self.sleep_timer_end_of_track;
                Action::SetSleepTimerEndOfTrack
            }
            _ => Action::None,
        }
    }

    fn sync_cursors(&mut self) {
        if self.screen == Screen::Settings {
            self.list_cursor = self.settings_cursor;
        } else if self.screen == Screen::Equalizer {
            self.list_cursor = self.eq_cursor;
        } else if self.screen == Screen::Queue {
            self.list_cursor = self.queue_cursor;
        }
    }

    fn adjust_eq_band(&mut self, delta: f64) -> Action {
        let idx = self.eq_cursor.min(EQ_BAND_COUNT - 1);
        let mut gains = self.settings.band_gains();
        gains[idx] = (gains[idx] + delta).clamp(-12.0, 12.0);
        let value = serde_json::json!(gains.to_vec());
        let _ = self.settings.set("band_gains", value.clone());
        Action::SetSetting {
            key: "band_gains".to_string(),
            value,
        }
    }

    fn move_item_action(&mut self, delta: i32) -> Action {
        let cursor = self.list_cursor;
        match self.screen {
            Screen::Queue => {
                let from = cursor as isize;
                let to = from + delta as isize;
                if from < 0
                    || to < 0
                    || from >= self.queue.queue.len() as isize
                    || to >= self.queue.queue.len() as isize
                {
                    return Action::None;
                }
                let from_u = from as usize;
                let to_u = to as usize;
                if self.queue.move_item(from_u, to_u) {
                    self.list_cursor = to_u;
                    self.queue_cursor = to_u;
                    return Action::MoveQueueItem {
                        from: from_u,
                        to: to_u,
                    };
                }
                Action::None
            }
            Screen::Playlist => {
                if let (Some(playlist_id), Some(track)) =
                    (self.selected_playlist, self.playlist_tracks.get(cursor))
                {
                    return Action::MovePlaylistTrack {
                        playlist_id,
                        track_id: track.id,
                        delta,
                    };
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    pub fn apply_audio_event(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Position(d) => self.position = d,
            AudioEvent::Duration(d) => self.duration = Some(d),
            AudioEvent::Paused(b) => self.paused = b,
            AudioEvent::Buffering(n) => self.buffering = Some(n),
            AudioEvent::EndOfFile { error: Some(m) } => self.status = Some(m),
            AudioEvent::EndOfFile { error: None } => {}
            AudioEvent::Stopped => {}
            AudioEvent::Exited => self.status = Some("mpv disconnected".into()),
        }
    }

    /// Recomputes the active lyric line for the current playback position.
    pub fn active_lyric_index(&self) -> isize {
        match &self.lyrics {
            Some(result) => {
                obsidian_core::active_line_index(&result.lines, self.position.as_millis() as u64)
            }
            None => -1,
        }
    }

    pub fn is_liked_current(&self) -> bool {
        match &self.track {
            Some(track) => self.liked_ids.contains(&track.source_id),
            None => false,
        }
    }
}
