use obsidian_core::Track;
use obsidian_tui::{progress_bar, render, App, Screen};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::path::Path;
use std::time::Duration;

fn render_to_string(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| render(frame, app)).unwrap();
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
    let mut track = Track::from_local_path(Path::new("/music/Tone One.mp3"));
    track.artist = "Artist".into();
    let mut app = App::new(Some(track));
    app.position = Duration::from_secs(83);
    app.duration = Some(Duration::from_secs(296));
    app
}

#[test]
fn renders_now_playing_bar() {
    let screen = render_to_string(&sample_app(), 120, 30);
    assert!(screen.contains("▶ Tone One — Artist"));
    assert!(screen.contains("1:23 / 4:56"));
    assert!(screen.contains("🔊 70%"));
    assert_eq!(screen.matches('●').count(), 1);
}

#[test]
fn shows_paused_icon() {
    let mut app = sample_app();
    app.paused = true;
    let screen = render_to_string(&app, 120, 30);
    assert!(screen.contains("⏸ Tone One — Artist"));
}

#[test]
fn shows_no_track_placeholder() {
    let app = App::new(None);
    let screen = render_to_string(&app, 80, 24);
    assert!(screen.contains("No track playing"));
}

#[test]
fn progress_bar_places_dot_by_fraction() {
    let bar = progress_bar(Duration::from_secs(83), Duration::from_secs(296), 20);
    assert_eq!(bar, format!("{}●{}", "━".repeat(6), "━".repeat(13)));
}

#[test]
fn help_overlay_lists_keys() {
    let mut app = App::new(None);
    app.screen = Screen::Help;
    let screen = render_to_string(&app, 100, 30);
    assert!(screen.contains("Help"));
    assert!(screen.contains("Play / pause"));
    assert!(screen.contains("Seek 30 s"));
    assert!(screen.contains("Quit"));
}

#[test]
fn small_terminal_shows_message() {
    let app = App::new(None);
    let screen = render_to_string(&app, 40, 10);
    assert!(screen.contains("Terminal too small"));
}

#[test]
fn progress_dot_at_left_before_duration_arrives() {
    // Position event arrives before Duration: dot must stay at the leftmost position (filled=0),
    // not jump to the far right because unwrap_or(position) would give fraction=1.
    let track = Track::from_local_path(Path::new("/music/song.mp3"));
    let mut app = App::new(Some(track));
    app.position = Duration::from_secs(5);
    app.duration = None;
    // The bar should show time display as "--:--" and dot at left (filled=0)
    let screen = render_to_string(&app, 120, 30);
    // "--:--" pair for missing duration
    assert!(screen.contains("--:--"));
    // Dot must be the first character of the progress bar (filled=0 → ●━━...━)
    assert!(
        screen.contains("●━"),
        "dot should be at leftmost position when duration unknown"
    );
}
