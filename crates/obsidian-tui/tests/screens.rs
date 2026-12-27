use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use obsidian_core::{
    DownloadRecord, DownloadStatus, HistoryRecord, LyricsLine, LyricsResult, Playlist,
    PlaylistTrack, QueueSourceType, SourceKind, Track,
};
use obsidian_sources::SourceDescriptor;
use obsidian_tui::{Action, App, InputPurpose, LibraryTab, Screen};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::path::Path;
use std::time::Duration;

fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

fn ch(c: char) -> KeyEvent {
    key(KeyCode::Char(c), KeyModifiers::NONE)
}

fn render_to_string(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| obsidian_tui::render(frame, app))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

fn sample_app() -> App {
    let mut app = App::new(None);
    let mut track = Track::from_local_path(Path::new("/music/Dreaming of Noise.flac"));
    track.title = "Dreaming of Noise".into();
    track.artist = "Loscil".into();
    track.album = Some("Submers".into());
    track.duration = Some(Duration::from_secs(296));
    app.track = Some(track.clone());
    app.duration = Some(Duration::from_secs(296));
    app.position = Duration::from_secs(83);

    app.set_local_tracks(vec![
        Track::from_local_path(Path::new("/music/one.mp3")),
        Track::from_local_path(Path::new("/music/two.flac")),
        Track::from_local_path(Path::new("/music/three.ogg")),
    ]);
    app.set_playlists(vec![
        Playlist {
            id: 1,
            name: "Liked Songs".into(),
            is_liked_songs: true,
            is_download_folder: false,
            cover_art_url: None,
            track_count: 2,
            spotify_playlist_id: None,
            sync_state: "IDLE".into(),
            sync_progress: 0,
            sync_total: 0,
            last_played_timestamp: 0,
            custom_cover_uri: None,
        },
        Playlist {
            id: 10,
            name: "Road Trip".into(),
            is_liked_songs: false,
            is_download_folder: false,
            cover_art_url: None,
            track_count: 2,
            spotify_playlist_id: None,
            sync_state: "IDLE".into(),
            sync_progress: 0,
            sync_total: 0,
            last_played_timestamp: 0,
            custom_cover_uri: None,
        },
    ]);
    app.set_playlist_tracks(
        Some(10),
        vec![
            PlaylistTrack {
                id: 101,
                playlist_id: 10,
                video_id: "vid1".into(),
                title: "Song One".into(),
                artist: "Artist One".into(),
                thumbnail_url: String::new(),
                timestamp: 0,
                occurrence: 0,
                source_position: 0,
                recording_language: None,
                duration_sec: Some(200.0),
            },
            PlaylistTrack {
                id: 102,
                playlist_id: 10,
                video_id: "vid2".into(),
                title: "Song Two".into(),
                artist: "Artist Two".into(),
                thumbnail_url: String::new(),
                timestamp: 0,
                occurrence: 0,
                source_position: 1,
                recording_language: None,
                duration_sec: Some(180.0),
            },
        ],
    );
    let mut search_track = Track::new(SourceKind::YouTube, "abc", "Search Hit", "Search Artist");
    search_track.duration = Some(Duration::from_secs(210));
    app.set_search_results(vec![
        search_track,
        Track::new(SourceKind::YouTube, "def", "Second Hit", "Other Artist"),
    ]);
    app.set_downloads(vec![DownloadRecord {
        video_id: "vid1".into(),
        title: "Downloaded Song".into(),
        artist: "Artist One".into(),
        thumbnail_url: String::new(),
        local_artwork_path: None,
        local_file_path: Some("/music/Downloaded Song.flac".into()),
        progress: 1.0,
        status: DownloadStatus::Completed,
        added_at: 1,
    }]);
    app.set_history(vec![HistoryRecord {
        video_id: "vid1".into(),
        title: "History Song".into(),
        uploader: "Artist One".into(),
        thumbnail_url: String::new(),
        timestamp_ms: 1,
        timestamp_str: "2026-12-27 00:00:00".into(),
        play_count: 3,
        last_source: "player".into(),
    }]);
    app.set_sources(vec![
        SourceDescriptor {
            id: "a1".into(),
            kind: SourceKind::Addon,
            label: "Home Addon".into(),
            base_url: "https://addon.example".into(),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: true,
            supports_hi_res: true,
            supports_dolby_atmos: false,
            protocol: None,
        },
        SourceDescriptor {
            id: "monochrome".into(),
            kind: SourceKind::Monochrome,
            label: "Native Lossless".into(),
            base_url: String::new(),
            enabled: false,
            allow_downloads: false,
            check_valid_lossless: true,
            supports_lossless: true,
            supports_hi_res: true,
            supports_dolby_atmos: true,
            protocol: None,
        },
        SourceDescriptor {
            id: "jiosaavn".into(),
            kind: SourceKind::JioSaavn,
            label: "JioSaavn".into(),
            base_url: String::new(),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: false,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            protocol: None,
        },
        SourceDescriptor {
            id: "youtube".into(),
            kind: SourceKind::YouTube,
            label: "YouTube Music".into(),
            base_url: String::new(),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: false,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            protocol: None,
        },
    ]);
    app.set_lyrics(Some(LyricsResult {
        source: "LRCLIB".into(),
        source_label: "LRCLIB".into(),
        from_cache: false,
        lines: vec![
            LyricsLine::new(0, "First lyric line"),
            LyricsLine::new(2000, "Second lyric line"),
            LyricsLine::new(4000, "Third lyric line"),
        ],
    }));
    app.queue.set_queue(
        vec![
            Track::new(SourceKind::YouTube, "q1", "Queue One", "Artist"),
            Track::new(SourceKind::YouTube, "q2", "Queue Two", "Artist"),
            Track::new(SourceKind::YouTube, "q3", "Queue Three", "Artist"),
        ],
        0,
        QueueSourceType::Playlist,
        Some("10".into()),
        false,
        1,
    );
    app
}

#[test]
fn renders_every_screen_at_80x24_without_panicking_and_keeps_now_playing_bar() {
    let mut app = sample_app();
    for screen in [
        Screen::Main,
        Screen::Search,
        Screen::Library,
        Screen::Playlist,
        Screen::Queue,
        Screen::NowPlaying,
        Screen::Lyrics,
        Screen::Equalizer,
        Screen::Sources,
        Screen::Settings,
        Screen::Help,
    ] {
        app.screen = screen;
        let out = render_to_string(&app, 80, 24);
        assert!(
            out.contains("Dreaming of Noise — Loscil"),
            "now-playing bar missing on {:?}: {out}",
            screen
        );
        assert!(
            out.contains("obsidian-music-tui"),
            "header missing on {:?}",
            screen
        );
    }
}

#[test]
fn renders_home_and_local_tracks() {
    let mut app = sample_app();
    app.screen = Screen::Main;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Obsidian Music"));
    assert!(out.contains("Local tracks: 3"));
    assert!(out.contains("one — "));
    assert!(out.contains("1:23 / 4:56"));
    assert!(out.contains("🔊 70%"));
}

#[test]
fn renders_search_results_and_filter() {
    let app = sample_app();
    let mut app = app;
    app.screen = Screen::Search;
    app.search_query = "weeknd".into();
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Search: weeknd"));
    assert!(out.contains("[All]"));
    assert!(out.contains("Filter:"));
    assert!(out.contains("Search Hit — Search Artist"));
    assert!(out.contains("Second Hit — Other Artist"));
}

#[test]
fn renders_library_tabs_and_contents() {
    let mut app = sample_app();
    app.screen = Screen::Library;
    app.library_tab = LibraryTab::Playlists;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("[Playlists]"));
    assert!(out.contains("Road Trip (2)"));
    assert!(out.contains("Liked Songs (2) [Liked]"));

    app.library_tab = LibraryTab::Liked;
    app.set_liked_tracks(app.playlist_tracks.clone());
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Song One — Artist One"));

    app.library_tab = LibraryTab::Local;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("one — "));

    app.library_tab = LibraryTab::Downloads;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("[COMPLETED] Downloaded Song — Artist One"));

    app.library_tab = LibraryTab::History;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("History Song — Artist One  ×3"));
}

#[test]
fn renders_playlist_queue_now_playing_and_lyrics() {
    let mut app = sample_app();
    app.screen = Screen::Playlist;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Playlist: Road Trip (2 tracks)"));
    assert!(out.contains("Song One — Artist One"));

    app.screen = Screen::Queue;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Queue (3 tracks)"));
    assert!(out.contains("Queue One — Artist"));
    assert!(out.contains("▶"));
    assert!(out.contains("Queue Three — Artist"));

    app.screen = Screen::NowPlaying;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Dreaming of Noise"));
    assert!(out.contains("Loscil"));
    assert!(out.contains("Submers"));
    assert!(out.contains("Up next: Queue Two — Artist"));

    app.screen = Screen::Lyrics;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Lyrics  [LRCLIB]"));
    assert!(out.contains("First lyric line"));
    assert!(out.contains("Second lyric line"));
    assert!(out.contains("Third lyric line"));
}

#[test]
fn renders_equalizer_sources_and_settings() {
    let mut app = sample_app();
    app.screen = Screen::Equalizer;
    app.eq_cursor = 0;
    app.list_cursor = 0;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("15-band Equalizer"));
    assert!(out.contains("25 Hz"));
    assert!(out.contains("Flat"));

    app.screen = Screen::Sources;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Sources (rank order: Addon > Monochrome > JioSaavn > YouTube)"));
    assert!(out.contains("Home Addon [addon] enabled"));
    assert!(out.contains("https://addon.example"));
    assert!(out.contains("monochrome.st/challenge"));

    app.screen = Screen::Settings;
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Settings"));
    assert!(out.contains("bit_perfect_mode"));
    assert!(out.contains("mpris_enabled"));
    assert!(out.contains("terminal_artwork_mode"));
}

#[test]
fn renders_help_with_existing_and_new_keys() {
    let mut app = sample_app();
    app.screen = Screen::Help;
    let out = render_to_string(&app, 100, 30);
    assert!(out.contains("Help"));
    assert!(out.contains("Play / pause"));
    assert!(out.contains("Seek 30 s"));
    assert!(out.contains("Quit"));
    assert!(out.contains("Next screen"));
    assert!(out.contains("paste Monochrome token"));
}

#[test]
fn tab_and_backtab_cycle_top_level_screens_and_contextual_tabs() {
    let mut app = App::new(None);
    assert_eq!(
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE)),
        Action::Navigate(Screen::Search)
    );
    assert_eq!(app.screen, Screen::Search);
    // Tab on Search cycles the filter instead of changing screens.
    assert_eq!(
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE)),
        Action::None
    );
    assert_eq!(app.screen, Screen::Search);
    assert_eq!(app.search_filter, obsidian_core::SearchFilter::Songs);
    // Number keys jump directly to screens.
    assert_eq!(app.handle_key(ch('3')), Action::Navigate(Screen::Library));
    assert_eq!(app.screen, Screen::Library);
    // Tab on Library switches library tabs.
    app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.library_tab, LibraryTab::Liked);
    app.handle_key(key(KeyCode::BackTab, KeyModifiers::SHIFT));
    assert_eq!(app.library_tab, LibraryTab::Playlists);
    app.handle_key(ch('4'));
    assert_eq!(app.screen, Screen::Queue);
    app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::NowPlaying);
    app.handle_key(key(KeyCode::BackTab, KeyModifiers::SHIFT));
    assert_eq!(app.screen, Screen::Queue);
}

#[test]
fn slash_opens_search_input_and_enter_emits_search_action() {
    let mut app = sample_app();
    assert_eq!(app.handle_key(ch('/')), Action::None);
    assert_eq!(app.screen, Screen::Search);
    assert_eq!(app.input.as_ref().unwrap().purpose, InputPurpose::Search);
    for c in "blinding lights".chars() {
        assert_eq!(app.handle_key(ch(c)), Action::None);
    }
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::AnswerInput(InputPurpose::Search, "blinding lights".into())
    );
    assert_eq!(app.search_query, "blinding lights");
    assert!(app.input.is_none());
}

#[test]
fn search_input_esc_cancels_and_does_not_quit() {
    let mut app = sample_app();
    app.handle_key(ch('/'));
    app.handle_key(ch('x'));
    let action = app.handle_key(key(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(action, Action::CancelInput);
    assert!(app.input.is_none());
    assert_eq!(app.screen, Screen::Search);
}

#[test]
fn question_mark_help_returns_to_previous_screen() {
    let mut app = sample_app();
    app.screen = Screen::Search;
    app.handle_key(ch('?'));
    assert_eq!(app.screen, Screen::Help);
    app.handle_key(key(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Search);
}

#[test]
fn search_filter_cycles_with_t() {
    let mut app = sample_app();
    app.screen = Screen::Search;
    app.handle_key(ch('t'));
    assert_eq!(app.search_filter, obsidian_core::SearchFilter::Songs);
    app.handle_key(ch('t'));
    assert_eq!(app.search_filter, obsidian_core::SearchFilter::Albums);
}

#[test]
fn j_and_k_move_selection_and_enter_plays_selected_track() {
    let mut app = sample_app();
    app.screen = Screen::Search;
    app.list_cursor = 0;
    app.handle_key(ch('j'));
    assert_eq!(app.list_cursor, 1);
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    match action {
        Action::PlayTrack(t) => assert_eq!(t.title, "Second Hit"),
        other => panic!("unexpected {other:?}"),
    }
    app.handle_key(ch('k'));
    assert_eq!(app.list_cursor, 0);
}

#[test]
fn library_playlist_selection_opens_playlist_and_playlist_keys_work() {
    let mut app = sample_app();
    app.screen = Screen::Library;
    app.library_tab = LibraryTab::Playlists;
    app.list_cursor = 1; // Road Trip
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(action, Action::OpenPlaylist(10));
    assert_eq!(app.screen, Screen::Playlist);

    app.list_cursor = 0;
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    match action {
        Action::PlayTrack(t) => assert_eq!(t.title, "Song One"),
        other => panic!("unexpected {other:?}"),
    }

    app.handle_key(ch('x'));
    let action = app.handle_key(ch('e'));
    assert_eq!(action, Action::None);
    assert_eq!(
        app.input.as_ref().unwrap().purpose,
        InputPurpose::RenamePlaylist(10)
    );
    assert_eq!(app.input.as_ref().unwrap().buffer, "Road Trip");
    for _ in 0.."Road Trip".len() {
        app.handle_key(key(KeyCode::Backspace, KeyModifiers::NONE));
    }
    for c in "Renamed".chars() {
        app.handle_key(ch(c));
    }
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::AnswerInput(InputPurpose::RenamePlaylist(10), "Renamed".into())
    );

    assert_eq!(app.handle_key(ch('d')), Action::DeletePlaylist(10));
    assert_eq!(app.handle_key(ch('D')), Action::DownloadPlaylist(10));
}

#[test]
fn library_new_playlist_prompt() {
    let mut app = sample_app();
    app.screen = Screen::Library;
    app.library_tab = LibraryTab::Playlists;
    app.handle_key(ch('n'));
    assert_eq!(
        app.input.as_ref().unwrap().purpose,
        InputPurpose::NewPlaylist
    );
    for c in "New Mix".chars() {
        app.handle_key(ch(c));
    }
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::AnswerInput(InputPurpose::NewPlaylist, "New Mix".into())
    );
}

#[test]
fn add_to_queue_key_uses_selected_track() {
    let mut app = sample_app();
    app.screen = Screen::Search;
    app.list_cursor = 1;
    let action = app.handle_key(ch('a'));
    assert_eq!(action, Action::AddSelectedToQueue);
    let last = app.queue.queue.last().unwrap();
    assert_eq!(last.title, "Second Hit");
}

#[test]
fn queue_screen_handles_jump_move_and_remove() {
    let mut app = sample_app();
    app.screen = Screen::Queue;
    app.list_cursor = 0;
    app.queue_cursor = 0;
    app.handle_key(ch('j'));
    assert_eq!(app.list_cursor, 1);
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(action, Action::JumpToQueue(1));
    assert_eq!(app.queue.index, 1);

    let action = app.handle_key(ch('K'));
    assert_eq!(action, Action::MoveQueueItem { from: 1, to: 0 });
    assert_eq!(app.queue.queue[0].source_id, "q2");

    let action = app.handle_key(ch('x'));
    assert_eq!(action, Action::RemoveQueueAt(0));
    assert_eq!(app.queue.queue.len(), 2);
}

#[test]
fn settings_enter_toggles_boolean_and_cycles_values() {
    let mut app = sample_app();
    app.screen = Screen::Settings;
    app.settings_cursor = 0;
    app.list_cursor = 0;
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::SetSetting {
            key: "bit_perfect_mode".into(),
            value: serde_json::json!(false)
        }
    );
    assert!(!app.settings.bool("bit_perfect_mode"));
    app.handle_key(ch('b'));
    assert!(app.settings.bool("bit_perfect_mode"));

    // audio_quality_wifi default is LOSSLESS, so it cycles to MONOCHROME_LOSSLESS.
    let idx = obsidian_tui::app::SETTINGS_ROWS
        .iter()
        .position(|k| *k == "audio_quality_wifi")
        .unwrap();
    app.settings_cursor = idx;
    app.list_cursor = idx;
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::SetSetting {
            key: "audio_quality_wifi".into(),
            value: serde_json::json!("MONOCHROME_LOSSLESS")
        }
    );
}

#[test]
fn equalizer_arrow_keys_adjust_band_and_preset_cycles() {
    let mut app = sample_app();
    app.screen = Screen::Equalizer;
    app.eq_cursor = 0;
    app.list_cursor = 0;
    let action = app.handle_key(key(KeyCode::Right, KeyModifiers::NONE));
    match action {
        Action::SetSetting { key, value } => {
            assert_eq!(key, "band_gains");
            let gains = value.as_array().unwrap();
            assert_eq!(gains[0].as_f64(), Some(0.5));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(app.settings.band_gains()[0], 0.5);
    let action = app.handle_key(key(KeyCode::Left, KeyModifiers::NONE));
    match action {
        Action::SetSetting { value, .. } => {
            assert_eq!(value.as_array().unwrap()[0].as_f64(), Some(0.0))
        }
        other => panic!("unexpected {other:?}"),
    }
    // Left/Right on non-equalizer screens still seek
    app.screen = Screen::Main;
    assert_eq!(
        app.handle_key(key(KeyCode::Right, KeyModifiers::NONE)),
        Action::SeekBy(5.0)
    );
    // preset cycle
    app.screen = Screen::Equalizer;
    let action = app.handle_key(ch('p'));
    assert_eq!(action, Action::ApplyEqPreset("Bass Boost".into()));
    assert_eq!(app.settings.str("selected_preset"), "Bass Boost");
}

#[test]
fn sources_screen_actions() {
    let mut app = sample_app();
    app.screen = Screen::Sources;
    app.list_cursor = 0;
    assert_eq!(
        app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE)),
        Action::RefreshSourceHealth("a1".into())
    );
    assert_eq!(app.handle_key(ch('t')), Action::ToggleAddon("a1".into()));
    app.handle_key(ch('a'));
    assert_eq!(app.input.as_ref().unwrap().purpose, InputPurpose::AddAddon);
    app.handle_key(key(KeyCode::Esc, KeyModifiers::NONE));
    app.handle_key(ch('m'));
    assert_eq!(
        app.input.as_ref().unwrap().purpose,
        InputPurpose::MonochromeToken
    );
}

#[test]
fn import_and_export_keys() {
    let mut app = sample_app();
    assert_eq!(app.handle_key(ch('E')), Action::ExportBackup);
    assert_eq!(app.handle_key(ch('S')), Action::ScanLibrary);
    app.handle_key(ch('i'));
    assert_eq!(app.input.as_ref().unwrap().purpose, InputPurpose::Import);
    for c in "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M".chars() {
        app.handle_key(ch(c));
    }
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::AnswerInput(
            InputPurpose::Import,
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M".into()
        )
    );
}

#[test]
fn repeat_shuffle_next_previous_and_like_keys() {
    let mut app = sample_app();
    app.screen = Screen::Main;
    assert_eq!(app.handle_key(ch('r')), Action::CycleRepeat);
    assert_eq!(app.queue.repeat, obsidian_core::queue::RepeatMode::All);
    assert_eq!(app.handle_key(ch('s')), Action::ToggleShuffle);
    assert!(app.queue.shuffle);
    assert_eq!(app.handle_key(ch('n')), Action::NextTrack);
    assert_eq!(app.handle_key(ch('p')), Action::PreviousTrack);
    assert_eq!(app.handle_key(ch('l')), Action::ToggleLike);
}

#[test]
fn sleep_timer_key_cycles() {
    let mut app = sample_app();
    assert_eq!(app.handle_key(ch('z')), Action::SetSleepTimer(15));
    assert_eq!(app.sleep_timer_remaining_secs, Some(15));
    assert_eq!(app.handle_key(ch('z')), Action::SetSleepTimer(30));
    assert_eq!(app.handle_key(ch('z')), Action::SetSleepTimer(60));
    assert_eq!(app.handle_key(ch('z')), Action::SetSleepTimer(0));
    assert_eq!(app.sleep_timer_remaining_secs, None);
}

#[test]
fn lyrics_active_line_follows_position() {
    let mut app = sample_app();
    app.screen = Screen::Lyrics;
    app.position = Duration::from_millis(2500);
    assert_eq!(app.active_lyric_index(), 1);
    app.position = Duration::from_millis(100);
    assert_eq!(app.active_lyric_index(), 0);
    app.position = Duration::from_millis(9000);
    assert_eq!(app.active_lyric_index(), 2);
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("Third lyric line"));
}

#[test]
fn speed_keys_change_speed_outside_library() {
    let mut app = sample_app();
    app.screen = Screen::Main;
    assert_eq!(app.handle_key(ch(']')), Action::SetSpeed(1.05));
    assert_eq!(app.speed, 1.05);
    assert_eq!(app.handle_key(ch('[')), Action::SetSpeed(1.0));
    assert_eq!(app.speed, 1.0);
}

#[test]
fn library_bracket_keys_switch_tabs() {
    let mut app = sample_app();
    app.screen = Screen::Library;
    app.library_tab = LibraryTab::Playlists;
    app.handle_key(ch(']'));
    assert_eq!(app.library_tab, LibraryTab::Liked);
    app.handle_key(ch('['));
    assert_eq!(app.library_tab, LibraryTab::Playlists);
}

#[test]
fn empty_queue_screen_shows_hint_and_settings_help_available() {
    let mut app = App::new(None);
    app.screen = Screen::Queue;
    let out = render_to_string(&app, 80, 24);
    assert!(out.contains("Queue is empty"));
    assert!(out.contains("No track playing"));
}

#[test]
fn downloads_modal_toggles_and_renders_progress() {
    use obsidian_downloads::DownloadProgressEvent;
    let mut app = sample_app();
    assert!(!app.downloads_modal);
    assert_eq!(app.handle_key(ch('w')), Action::None);
    assert!(app.downloads_modal);
    app.apply_download_event(DownloadProgressEvent {
        video_id: "vid2".into(),
        status: DownloadStatus::Downloading,
        progress: 0.5,
        title: "In Progress".into(),
        error: None,
        local_file_path: None,
    });
    let out = render_to_string(&app, 100, 30);
    assert!(out.contains("Downloads"));
    assert!(out.contains("[COMPLETED] Downloaded Song — Artist One"));
    assert!(out.contains("[DOWNLOADING] In Progress"));
    assert!(out.contains("50%"));
    assert_eq!(
        app.handle_key(key(KeyCode::Esc, KeyModifiers::NONE)),
        Action::None
    );
    assert!(!app.downloads_modal);
}

#[test]
fn settings_edit_prompt_updates_string_and_numeric_values() {
    let mut app = sample_app();
    app.screen = Screen::Settings;
    let idx = obsidian_tui::app::SETTINGS_ROWS
        .iter()
        .position(|k| *k == "download_directory")
        .unwrap();
    app.settings_cursor = idx;
    app.list_cursor = idx;
    app.handle_key(ch('e'));
    assert_eq!(
        app.input.as_ref().unwrap().purpose,
        InputPurpose::EditSetting("download_directory".into())
    );
    for c in "/music/dl".chars() {
        app.handle_key(ch(c));
    }
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::SetSetting {
            key: "download_directory".into(),
            value: serde_json::json!("/music/dl")
        }
    );
    assert_eq!(app.settings.str("download_directory"), "/music/dl");

    // numeric setting
    let idx = obsidian_tui::app::SETTINGS_ROWS
        .iter()
        .position(|k| *k == "crossfade_duration")
        .unwrap();
    app.settings_cursor = idx;
    app.list_cursor = idx;
    app.handle_key(ch('e'));
    assert_eq!(app.input.as_ref().unwrap().buffer, "5");
    app.handle_key(key(KeyCode::Backspace, KeyModifiers::NONE));
    app.handle_key(ch('7'));
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        action,
        Action::SetSetting {
            key: "crossfade_duration".into(),
            value: serde_json::json!(7)
        }
    );
    assert_eq!(app.settings.i64("crossfade_duration"), 7);
}

#[test]
fn sources_monochrome_key_returns_open_challenge_action() {
    let mut app = sample_app();
    app.screen = Screen::Sources;
    let action = app.handle_key(ch('m'));
    assert_eq!(action, Action::OpenMonochromeChallenge);
    assert_eq!(
        app.input.as_ref().unwrap().purpose,
        InputPurpose::MonochromeToken
    );
}

#[test]
fn now_playing_renders_artwork_placeholder_when_enabled() {
    let mut app = sample_app();
    app.paused = false;
    app.screen = Screen::NowPlaying;
    app.settings
        .set_str("terminal_artwork_mode", "chafa")
        .unwrap();
    let out = render_to_string(&app, 120, 30);
    assert!(out.contains("♪"), "{out}");
    assert!(out.contains("Dreaming of Noise"));
    // disabled by default -> no placeholder
    let mut app2 = sample_app();
    app2.screen = Screen::NowPlaying;
    let out2 = render_to_string(&app2, 120, 30);
    assert!(!out2.contains("♪"), "{out2}");
}

#[test]
fn large_library_window_keeps_cursor_item_visible() {
    let mut app = App::new(None);
    let tracks: Vec<Track> = (0..200)
        .map(|i| {
            Track::new(
                SourceKind::Local,
                format!("/music/track-{i}.mp3"),
                format!("Track {i}"),
                "Artist",
            )
        })
        .collect();
    app.set_local_tracks(tracks);
    app.screen = Screen::Library;
    app.library_tab = LibraryTab::Local;
    app.list_cursor = 150;
    let out = render_to_string(&app, 80, 24);
    assert!(out.contains("Track 150"), "{out}");
    assert!(!out.contains("Track 0 —"), "{out}");
}

#[test]
fn add_to_playlist_flow_and_play_next_sleep_end_keys() {
    let mut app = sample_app();
    app.screen = Screen::Search;
    app.list_cursor = 0;
    // A opens the add-to-playlist prompt with the selected track pending
    assert_eq!(app.handle_key(ch('A')), Action::None);
    assert_eq!(
        app.input.as_ref().unwrap().purpose,
        InputPurpose::AddToPlaylist
    );
    for c in "Road Trip".chars() {
        app.handle_key(ch(c));
    }
    let action = app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
    match action {
        Action::AddToPlaylist {
            track,
            playlist_name,
        } => {
            assert_eq!(track.title, "Search Hit");
            assert_eq!(playlist_name, "Road Trip");
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(app.pending_track.is_none());

    // P inserts the selected track right after the current queue item
    app.screen = Screen::Search;
    app.list_cursor = 1;
    app.queue.index = 0;
    assert_eq!(app.handle_key(ch('P')), Action::PlayNextSelected);
    assert_eq!(app.queue.queue[1].title, "Second Hit");

    // Z toggles sleep-at-end-of-track
    assert_eq!(app.handle_key(ch('Z')), Action::SetSleepTimerEndOfTrack);
    assert!(app.sleep_timer_end_of_track);
    assert_eq!(app.handle_key(ch('Z')), Action::SetSleepTimerEndOfTrack);
    assert!(!app.sleep_timer_end_of_track);
}

#[test]
fn ctrl_s_submits_input() {
    let mut app = sample_app();
    app.handle_key(ch('/'));
    for c in "queen".chars() {
        app.handle_key(ch(c));
    }
    let action = app.handle_key(key(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert_eq!(
        action,
        Action::AnswerInput(InputPurpose::Search, "queen".into())
    );
}
