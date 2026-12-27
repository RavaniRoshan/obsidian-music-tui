use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use obsidian_audio::AudioEvent;
use obsidian_tui::{Action, App, Screen};
use std::time::Duration;

fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

#[test]
fn space_returns_toggle_pause() {
    let mut app = App::new(None);
    assert_eq!(
        app.handle_key(key(KeyCode::Char(' '), KeyModifiers::NONE)),
        Action::TogglePause
    );
}

#[test]
fn arrow_keys_seek_five_and_shift_arrows_seek_thirty() {
    let mut app = App::new(None);
    assert_eq!(
        app.handle_key(key(KeyCode::Left, KeyModifiers::NONE)),
        Action::SeekBy(-5.0)
    );
    assert_eq!(
        app.handle_key(key(KeyCode::Right, KeyModifiers::NONE)),
        Action::SeekBy(5.0)
    );
    assert_eq!(
        app.handle_key(key(KeyCode::Left, KeyModifiers::SHIFT)),
        Action::SeekBy(-30.0)
    );
    assert_eq!(
        app.handle_key(key(KeyCode::Right, KeyModifiers::SHIFT)),
        Action::SeekBy(30.0)
    );
}

#[test]
fn volume_keys_adjust_by_five_and_clamp() {
    let mut app = App::new(None);
    assert_eq!(app.volume, 70);
    assert_eq!(
        app.handle_key(key(KeyCode::Up, KeyModifiers::NONE)),
        Action::SetVolume(75)
    );
    assert_eq!(app.volume, 75);
    app.volume = 98;
    assert_eq!(
        app.handle_key(key(KeyCode::Up, KeyModifiers::NONE)),
        Action::SetVolume(100)
    );
    app.volume = 3;
    assert_eq!(
        app.handle_key(key(KeyCode::Down, KeyModifiers::NONE)),
        Action::SetVolume(0)
    );
}

#[test]
fn question_mark_toggles_help_and_esc_closes_it() {
    let mut app = App::new(None);
    app.handle_key(key(KeyCode::Char('?'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Help);
    app.handle_key(key(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Main);
    app.handle_key(key(KeyCode::Char('?'), KeyModifiers::NONE));
    app.handle_key(key(KeyCode::Char('?'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Main);
}

#[test]
fn q_returns_quit() {
    let mut app = App::new(None);
    assert_eq!(
        app.handle_key(key(KeyCode::Char('q'), KeyModifiers::NONE)),
        Action::Quit
    );
}

#[test]
fn audio_events_update_playback_state() {
    let mut app = App::new(None);
    app.apply_audio_event(AudioEvent::Position(Duration::from_secs(83)));
    assert_eq!(app.position, Duration::from_secs(83));
    app.apply_audio_event(AudioEvent::Duration(Duration::from_secs(296)));
    assert_eq!(app.duration, Some(Duration::from_secs(296)));
    app.apply_audio_event(AudioEvent::Paused(true));
    assert!(app.paused);
}

#[test]
fn exited_event_sets_status() {
    let mut app = App::new(None);
    app.apply_audio_event(AudioEvent::Exited);
    assert_eq!(app.status.as_deref(), Some("mpv disconnected"));
}

#[test]
fn end_of_file_error_sets_status() {
    let mut app = App::new(None);
    app.apply_audio_event(AudioEvent::EndOfFile {
        error: Some("unrecognized file format".into()),
    });
    assert_eq!(app.status.as_deref(), Some("unrecognized file format"));
}
