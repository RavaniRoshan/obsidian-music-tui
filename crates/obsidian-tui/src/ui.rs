use crate::app::{App, LibraryTab, Screen, SETTINGS_ROWS};
use crate::artwork::{render_artwork, ArtworkMode};
use obsidian_core::{format_duration, revealed_chars, LyricsLine};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use std::time::Duration;

pub fn progress_bar(position: Duration, duration: Duration, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let fraction = if duration.as_secs_f64() > 0.0 {
        (position.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut filled = (fraction * width as f64).round() as usize;
    filled = filled.min(width - 1);
    format!(
        "{}{}{}",
        "━".repeat(filled),
        "●",
        "━".repeat(width - filled - 1)
    )
}

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    if area.width < 80 || area.height < 24 {
        let block = Block::default();
        frame.render_widget(block, area);
        let text = "Terminal too small (need at least 80×24)";
        let paragraph = Paragraph::new(text).alignment(Alignment::Center);
        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .split(area);
        let horizontal = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Fill(1),
                Constraint::Length(text.chars().count() as u16),
                Constraint::Fill(1),
            ])
            .split(vertical[1]);
        frame.render_widget(paragraph, horizontal[1]);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);
    let header_area = chunks[0];
    let body_area = chunks[1];
    let status_area = chunks[2];
    let bar_area = chunks[3];

    render_header(frame, header_area, app);
    if app.downloads_modal {
        render_downloads_modal(frame, body_area, app);
    } else if app.screen == Screen::Help {
        render_help(frame, body_area);
    } else {
        match app.screen {
            Screen::Main => render_home(frame, body_area, app),
            Screen::Search => render_search(frame, body_area, app),
            Screen::Library => render_library(frame, body_area, app),
            Screen::Playlist => render_playlist(frame, body_area, app),
            Screen::NowPlaying => render_now_playing(frame, body_area, app),
            Screen::Queue => render_queue(frame, body_area, app),
            Screen::Lyrics => render_lyrics(frame, body_area, app),
            Screen::Equalizer => render_equalizer(frame, body_area, app),
            Screen::Sources => render_sources(frame, body_area, app),
            Screen::Settings => render_settings(frame, body_area, app),
            Screen::Help => {}
        }
    }
    render_status_line(frame, status_area, app);
    render_now_playing_bar(frame, bar_area, app);
}

fn render_header(frame: &mut Frame, area: Rect, app: &App) {
    let mut spans: Vec<Span> = Vec::new();
    spans.push(Span::styled(
        "obsidian-music-tui",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::raw("  "));
    for screen in Screen::NAV_ORDER {
        let active =
            screen == app.screen || (app.screen == Screen::Playlist && screen == Screen::Library);
        let label = screen.title();
        if active {
            spans.push(Span::styled(
                format!("[{label}]"),
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(
                format!(" {label} "),
                Style::default().fg(Color::DarkGray),
            ));
        }
        spans.push(Span::raw(" "));
    }
    let line = Line::from(spans);
    frame.render_widget(Paragraph::new(line), area);
}

fn truncate_chars(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    text.chars().take(max).collect()
}

fn render_status_line(frame: &mut Frame, area: Rect, app: &App) {
    let text = if let Some(input) = &app.input {
        format!("{} {}{}", input.prompt, input.buffer, "_")
    } else if let Some(scan) = &app.scan_progress {
        scan.clone()
    } else if let Some(status) = &app.status {
        status.clone()
    } else {
        String::new()
    };
    let line = truncate_chars(&text, area.width as usize);
    let style = if app.input.is_some() {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else if app.status.is_some() {
        Style::default().fg(Color::Red)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    frame.render_widget(Paragraph::new(Line::from(Span::styled(line, style))), area);
}

fn window_range(len: usize, cursor: usize, visible: usize) -> (usize, usize) {
    if visible == 0 || len == 0 {
        return (0, 0);
    }
    if len <= visible {
        return (0, len);
    }
    let start = cursor.saturating_sub(visible / 2).min(len - visible);
    (start, start + visible)
}

fn render_downloads_modal(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        "Downloads",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "Esc / w close   d download selected   D download playlist",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));
    if app.downloads.is_empty() && app.download_events.is_empty() {
        lines.push(Line::from("No downloads yet."));
    }
    for d in &app.downloads {
        let bar = progress_bar(
            Duration::from_secs_f64(d.progress.max(0.0)),
            Duration::from_secs(1),
            20,
        );
        lines.push(Line::from(format!(
            "[{}] {} — {}  {bar} {:>3.0}%  {}",
            d.status.as_str(),
            d.title,
            d.artist,
            d.progress * 100.0,
            d.local_file_path.as_deref().unwrap_or("")
        )));
    }
    if !app.download_events.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Recent events",
            Style::default().add_modifier(Modifier::BOLD),
        )));
        for event in app.download_events.iter().rev().take(5) {
            lines.push(Line::from(format!(
                "[{}] {}  {:>3.0}%  {} {}",
                event.status.as_str(),
                event.title,
                event.progress * 100.0,
                event.error.clone().unwrap_or_default(),
                event.local_file_path.clone().unwrap_or_default()
            )));
        }
    }
    let _ = area;
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_home(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        "Obsidian Music — keyboard-driven terminal player",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(format!(
        "Local tracks: {}  Playlists: {}  Downloads: {}  History: {}",
        app.local_tracks.len(),
        app.playlists.len(),
        app.downloads.len(),
        app.history.len()
    )));
    lines.push(Line::from(format!(
        "Queue: {} track(s)  shuffle: {}  repeat: {}  liked: {}",
        app.queue.len(),
        if app.queue.shuffle { "on" } else { "off" },
        app.queue.repeat.as_str(),
        if app.is_liked_current() { "yes" } else { "no" }
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Local library",
        Style::default().add_modifier(Modifier::BOLD),
    )));
    if app.local_tracks.is_empty() {
        lines.push(Line::from(
            "  No local tracks yet. Press S to scan your music folders, or pass an audio file.",
        ));
    } else {
        let visible = area.height.saturating_sub(8).max(1) as usize;
        let (start, end) = window_range(app.local_tracks.len(), app.list_cursor, visible);
        for (i, track) in app
            .local_tracks
            .iter()
            .enumerate()
            .skip(start)
            .take(end - start)
        {
            let marker = if i == app.list_cursor { "›" } else { " " };
            let dur = track
                .duration
                .map(format_duration)
                .unwrap_or_else(|| "--:--".to_string());
            let style = if i == app.list_cursor {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(
                format!("{marker} {} — {}  [{dur}]", track.title, track.artist),
                style,
            )));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Tab next screen   / search   i import   S scan   E export backup   ? help",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_search(frame: &mut Frame, area: Rect, app: &App) {
    let query = if app.search_query.is_empty() {
        "(press / to type a query)"
    } else {
        app.search_query.as_str()
    };
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("Search: ", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(query),
    ]));
    let filters: Vec<String> = obsidian_core::SearchFilter::ALL
        .iter()
        .map(|f| {
            if *f == app.search_filter {
                format!("[{}]", f.label())
            } else {
                f.label().to_string()
            }
        })
        .collect();
    lines.push(Line::from(format!(
        "Filter: {}   (t cycles filter)",
        filters.join("  ")
    )));
    lines.push(Line::from(""));
    if app.search_results.is_empty() {
        let msg = if app.search_query.is_empty() {
            "No results. Press / and search YouTube Music."
        } else {
            "No results. Press Enter after typing a query."
        };
        lines.push(Line::from(msg));
    } else {
        let visible = area.height.saturating_sub(6).max(1) as usize;
        let (start, end) = window_range(app.search_results.len(), app.list_cursor, visible);
        for (i, track) in app
            .search_results
            .iter()
            .enumerate()
            .skip(start)
            .take(end - start)
        {
            let marker = if i == app.list_cursor { "›" } else { " " };
            let dur = track
                .duration
                .map(format_duration)
                .unwrap_or_else(|| "--:--".to_string());
            let style = if i == app.list_cursor {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(
                format!(
                    "{marker} {:>2}. {} — {}  [{dur}]",
                    i + 1,
                    track.title,
                    track.artist
                ),
                style,
            )));
        }
    }
    lines.push(Line::from(Span::styled(
        "j/k move   Enter play   a add to queue   d download   / new search",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_library(frame: &mut Frame, area: Rect, app: &App) {
    let tabs: Vec<String> = LibraryTab::ALL
        .iter()
        .map(|t| {
            if *t == app.library_tab {
                format!("[{}]", t.label())
            } else {
                t.label().to_string()
            }
        })
        .collect();
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("Library  {}", tabs.join("  ")),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "t/[ ] next tab   n new playlist   i import   E export   S scan",
        Style::default().fg(Color::DarkGray),
    )));
    match app.library_tab {
        LibraryTab::Playlists => {
            if app.playlists.is_empty() {
                lines.push(Line::from("No playlists yet. Press n to create one."));
            }
            let visible = area.height.saturating_sub(6).max(1) as usize;
            let (start, end) = window_range(app.playlists.len(), app.list_cursor, visible);
            for (i, pl) in app
                .playlists
                .iter()
                .enumerate()
                .skip(start)
                .take(end - start)
            {
                let marker = if i == app.list_cursor { "›" } else { " " };
                let style = if i == app.list_cursor {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                let badge = if pl.is_liked_songs { " [Liked]" } else { "" };
                lines.push(Line::from(Span::styled(
                    format!("{marker} {} ({}){}", pl.name, pl.track_count, badge),
                    style,
                )));
            }
        }
        LibraryTab::Liked => {
            render_playlist_track_lines(
                &mut lines,
                &app.liked_tracks,
                app.list_cursor,
                area.height.saturating_sub(4).max(1) as usize,
            );
        }
        LibraryTab::Local => {
            if app.local_tracks.is_empty() {
                lines.push(Line::from("No local tracks. Press S to scan."));
            }
            let visible = area.height.saturating_sub(6).max(1) as usize;
            let (start, end) = window_range(app.local_tracks.len(), app.list_cursor, visible);
            for (i, track) in app
                .local_tracks
                .iter()
                .enumerate()
                .skip(start)
                .take(end - start)
            {
                let marker = if i == app.list_cursor { "›" } else { " " };
                let style = if i == app.list_cursor {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                lines.push(Line::from(Span::styled(
                    format!("{marker} {} — {}", track.title, track.artist),
                    style,
                )));
            }
        }
        LibraryTab::Downloads => {
            if app.downloads.is_empty() {
                lines.push(Line::from("No downloads yet. Select a track and press d."));
            }
            let visible = area.height.saturating_sub(6).max(1) as usize;
            let (start, end) = window_range(app.downloads.len(), app.list_cursor, visible);
            for (i, d) in app
                .downloads
                .iter()
                .enumerate()
                .skip(start)
                .take(end - start)
            {
                let marker = if i == app.list_cursor { "›" } else { " " };
                let style = if i == app.list_cursor {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                lines.push(Line::from(Span::styled(
                    format!(
                        "{marker} [{}] {} — {}  {:.0}%  {}",
                        d.status.as_str(),
                        d.title,
                        d.artist,
                        d.progress * 100.0,
                        d.local_file_path.as_deref().unwrap_or("")
                    ),
                    style,
                )));
            }
        }
        LibraryTab::History => {
            if app.history.is_empty() {
                lines.push(Line::from("No listening history yet."));
            }
            let visible = area.height.saturating_sub(6).max(1) as usize;
            let (start, end) = window_range(app.history.len(), app.list_cursor, visible);
            for (i, h) in app.history.iter().enumerate().skip(start).take(end - start) {
                let marker = if i == app.list_cursor { "›" } else { " " };
                let style = if i == app.list_cursor {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                lines.push(Line::from(Span::styled(
                    format!("{marker} {} — {}  ×{}", h.title, h.uploader, h.play_count),
                    style,
                )));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_playlist_track_lines(
    lines: &mut Vec<Line>,
    tracks: &[obsidian_core::PlaylistTrack],
    cursor: usize,
    visible: usize,
) {
    if tracks.is_empty() {
        lines.push(Line::from("No tracks in this list."));
        return;
    }
    let (start, end) = window_range(tracks.len(), cursor, visible.max(1));
    for (i, t) in tracks.iter().enumerate().skip(start).take(end - start) {
        let marker = if i == cursor { "›" } else { " " };
        let dur = t
            .duration_sec
            .map(|d| format_duration(Duration::from_secs_f64(d.max(0.0))))
            .unwrap_or_else(|| "--:--".to_string());
        let style = if i == cursor {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!("{marker} {:>2}. {} — {}  [{dur}]", i + 1, t.title, t.artist),
            style,
        )));
    }
}

fn render_queue(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "Queue ({} tracks)  shuffle: {}  repeat: {}",
            app.queue.queue.len(),
            if app.queue.shuffle { "on" } else { "off" },
            app.queue.repeat.as_str()
        ),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "j/k select   Enter jump   J/K reorder   x remove   a add selected   Space play/pause",
        Style::default().fg(Color::DarkGray),
    )));
    if app.queue.queue.is_empty() {
        lines.push(Line::from(
            "Queue is empty. Press Enter on a track to play it.",
        ));
    } else {
        let visible = area.height.saturating_sub(6).max(1) as usize;
        let (start, end) = window_range(app.queue.queue.len(), app.list_cursor, visible);
        for (i, track) in app
            .queue
            .queue
            .iter()
            .enumerate()
            .skip(start)
            .take(end - start)
        {
            let is_current = i as isize == app.queue.index;
            let marker = if i == app.list_cursor { "›" } else { " " };
            let playing = if is_current { "▶" } else { " " };
            let dur = track
                .duration
                .map(format_duration)
                .unwrap_or_else(|| "--:--".to_string());
            let style = if i == app.list_cursor {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else if is_current {
                Style::default().fg(Color::Green)
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(
                format!(
                    "{marker} {playing} {:>2}. {} — {}  [{dur}]",
                    i + 1,
                    track.title,
                    track.artist
                ),
                style,
            )));
        }
    }
    let _ = area;
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_playlist(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    let title = app
        .current_playlist()
        .map(|p| p.name.clone())
        .or_else(|| {
            app.selected_playlist.and_then(|id| {
                app.playlists
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
            })
        })
        .unwrap_or_else(|| "Playlist".to_string());
    lines.push(Line::from(Span::styled(
        format!("Playlist: {} ({} tracks)", title, app.playlist_tracks.len()),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "j/k move   Enter play   a queue   x remove   J/K reorder   e rename   d delete   D download all",
        Style::default().fg(Color::DarkGray),
    )));
    render_playlist_track_lines(
        &mut lines,
        &app.playlist_tracks,
        app.list_cursor,
        area.height.saturating_sub(4).max(1) as usize,
    );
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_now_playing(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    let (title, artist, album, source) = match &app.track {
        Some(t) => (
            t.title.clone(),
            if t.artist.is_empty() {
                "Unknown Artist".to_string()
            } else {
                t.artist.clone()
            },
            t.album.clone().unwrap_or_default(),
            t.source.as_str().to_string(),
        ),
        None => (
            "No track playing".to_string(),
            String::new(),
            String::new(),
            String::new(),
        ),
    };
    lines.push(Line::from(""));
    let artwork_mode = ArtworkMode::parse(app.settings.str("terminal_artwork_mode"));
    if artwork_mode != ArtworkMode::None {
        let art_path = app.track.as_ref().and_then(|t| t.artwork.as_deref());
        let artwork_lines = render_artwork(
            artwork_mode,
            art_path,
            &title,
            &artist,
            area.width.min(60) as usize,
            10,
        );
        for art_line in artwork_lines {
            lines.push(Line::from(art_line));
        }
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        title,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    if !artist.is_empty() {
        lines.push(Line::from(Span::styled(
            artist,
            Style::default().add_modifier(Modifier::BOLD),
        )));
    }
    if !album.is_empty() {
        lines.push(Line::from(Span::styled(
            album,
            Style::default().fg(Color::DarkGray),
        )));
    }
    if !source.is_empty() {
        lines.push(Line::from(format!("Source: {source}")));
    }
    lines.push(Line::from(""));
    let width = (area.width as usize).saturating_sub(24).clamp(10, 60);
    let bar = progress_bar(app.position, app.duration.unwrap_or(Duration::ZERO), width);
    let pos_text = app
        .duration
        .map(|_| format_duration(app.position))
        .unwrap_or_else(|| "--:--".to_string());
    let dur_text = app
        .duration
        .map(format_duration)
        .unwrap_or_else(|| "--:--".to_string());
    lines.push(Line::from(format!("{bar}  {pos_text} / {dur_text}")));
    lines.push(Line::from(format!(
        "{}   Volume: {}%   Speed: {:.2}×   {}",
        if app.paused { "Paused" } else { "Playing" },
        app.volume,
        app.speed,
        app.bitrate_label.clone().unwrap_or_default()
    )));
    if let Some(next) = app.queue.queue.get(app.queue.index.max(0) as usize + 1) {
        lines.push(Line::from(format!(
            "Up next: {} — {}",
            next.title, next.artist
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "f / Esc back   Space play/pause   ←/→ ±5s   Shift+←/→ ±30s   y lyrics",
        Style::default().fg(Color::DarkGray),
    )));
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(lines.len() as u16),
            Constraint::Fill(1),
        ])
        .split(area);
    let paragraph = Paragraph::new(lines).alignment(Alignment::Center);
    frame.render_widget(paragraph, vertical[1]);
}

fn lyrics_styled_line(line: &LyricsLine, position_ms: u64, is_active: bool) -> Line<'static> {
    let translated = line.translated_text.clone();
    let mut spans: Vec<Span<'static>> = Vec::new();
    if line.is_background {
        spans.push(Span::styled(
            line.text.clone(),
            Style::default()
                .fg(Color::DarkGray)
                .add_modifier(Modifier::ITALIC),
        ));
    } else if is_active {
        let revealed = revealed_chars(line, position_ms);
        let chars: Vec<char> = line.text.chars().collect();
        let sung: String = chars.iter().take(revealed).collect();
        let unsung: String = chars.iter().skip(revealed).collect();
        spans.push(Span::styled(
            sung,
            Style::default()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            unsung,
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        spans.push(Span::styled(line.text.clone(), Style::default()));
    }
    let _ = translated;
    Line::from(spans)
}

fn render_lyrics(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    let header = match &app.lyrics {
        Some(result) => format!(
            "Lyrics  [{}]  translation: {}",
            result.source_label,
            if app.lyrics_translation { "on" } else { "off" }
        ),
        None => "Lyrics".to_string(),
    };
    lines.push(Line::from(Span::styled(
        header,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    match &app.lyrics {
        None => {
            if app.lyrics_loading {
                lines.push(Line::from("Loading lyrics…"));
            } else {
                lines.push(Line::from(
                    "No lyrics loaded. Press Enter on a track to fetch lyrics.",
                ));
            }
        }
        Some(result) => {
            let active = app.active_lyric_index();
            let pos_ms = app.position.as_millis() as u64;
            let visible_rows = area.height.saturating_sub(4) as usize;
            let start = if active > 1 {
                (active as usize).saturating_sub(2)
            } else {
                0
            };
            let mut rendered = 0usize;
            for (i, line) in result.lines.iter().enumerate().skip(start) {
                if rendered >= visible_rows {
                    break;
                }
                let is_active = i as isize == active;
                lines.push(lyrics_styled_line(line, pos_ms, is_active));
                rendered += 1;
                if is_active && app.lyrics_translation {
                    if let Some(tr) = &line.translated_text {
                        lines.push(Line::from(Span::styled(
                            format!("    {tr}"),
                            Style::default().fg(Color::Magenta),
                        )));
                        rendered += 1;
                    }
                }
            }
            if result.lines.is_empty() {
                lines.push(Line::from("No lyrics lines."));
            }
        }
    }
    lines.push(Line::from(Span::styled(
        "t toggle translation   y / Esc back   Space play/pause",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_equalizer(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    let gains = app.settings.band_gains();
    lines.push(Line::from(Span::styled(
        format!(
            "15-band Equalizer   Master: {}   Bit-perfect: {}   Preset: {}",
            if app.settings.bool("master_enabled") {
                "ON"
            } else {
                "OFF"
            },
            if app.settings.bool("bit_perfect_mode") {
                "ON (bypass)"
            } else {
                "OFF"
            },
            app.settings.str("selected_preset")
        ),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "j/k band   ←/→ ±0.5 dB   p cycle preset   Enter toggle master   b toggle bit-perfect",
        Style::default().fg(Color::DarkGray),
    )));
    for (i, gain) in gains.iter().enumerate() {
        let gain = *gain;
        let marker = if i == app.eq_cursor { "›" } else { " " };
        let bar_width = 21usize;
        let center = bar_width / 2;
        let offset = ((gain / 12.0) * center as f64).round() as isize;
        let marker_pos = (center as isize + offset).clamp(0, bar_width as isize - 1) as usize;
        let mut bar = String::new();
        for pos in 0..bar_width {
            if pos == marker_pos {
                bar.push('●');
            } else if pos == center {
                bar.push('┃');
            } else {
                bar.push('─');
            }
        }
        let label = obsidian_core::dsp::EQ_BAND_LABELS[i];
        let style = if i == app.eq_cursor {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!("{marker} {:>5} Hz  {bar}  {gain:+5.1} dB", label),
            style,
        )));
    }
    let _ = area;
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_sources(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        "Sources (rank order: Addon > Monochrome > JioSaavn > YouTube)",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "j/k move   Enter health check   t toggle addon   a add addon URL   m paste Monochrome token",
        Style::default().fg(Color::DarkGray),
    )));
    if app.sources.is_empty() {
        lines.push(Line::from("No sources configured."));
    }
    for (i, src) in app.sources.iter().enumerate() {
        let marker = if i == app.list_cursor { "›" } else { " " };
        let health = match app.source_health.get(&src.id) {
            Some(h) => format!(" {} {}", if h.ok { "ok" } else { "fail" }, h.detail),
            None => String::new(),
        };
        let style = if i == app.list_cursor {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!(
                "{marker} {}. {} [{}] {} {}{}",
                i + 1,
                src.label,
                src.kind.as_str(),
                if src.enabled { "enabled" } else { "disabled" },
                src.base_url,
                health
            ),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from("Monochrome: open https://monochrome.st/challenge in your browser, then press m to paste the session token."));
    let _ = area;
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_settings(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        "Settings",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "j/k move   Enter toggle / cycle   b toggle bit-perfect   Esc back",
        Style::default().fg(Color::DarkGray),
    )));
    for (i, key) in SETTINGS_ROWS.iter().enumerate() {
        let marker = if i == app.settings_cursor { "›" } else { " " };
        let value = app
            .settings
            .get(key)
            .map(|v| match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "-".to_string());
        let style = if i == app.settings_cursor {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!("{marker} {:<28} {}", key, value),
            style,
        )));
    }
    let _ = area;
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_help(frame: &mut Frame, area: Rect) {
    let lines = [
        "Playback",
        "  Space  Play / pause",
        "  ← / →  Seek 5 s",
        "  Shift+←/→  Seek 30 s",
        "  ↑ / ↓  Volume ±5%",
        "  n / p  Next / previous track   P  Play selected next",
        "  r  Cycle repeat   s  Toggle shuffle",
        "  l  Like current track   f  Full Now Playing",
        "  y  Lyrics   [ / ]  Speed -/+ 0.05×",
        "Navigation",
        "  Tab / Shift+Tab  Next screen (or filter/tab on Search/Library)",
        "  1-9  Jump to screen (Home Search Library Queue Player Lyrics EQ Sources Settings)",
        "  z / Z  Sleep timer duration / at end of track",
        "  Ctrl+S  Save input (same as Enter)",
        "  j / k  Move selection down / up",
        "  Enter  Play / open / toggle",
        "  a  Add to queue   A  Add to playlist   x  Remove from queue / playlist",
        "  J / K  Move queue / playlist item down / up",
        "  /  Search   i  Import (YouTube / Spotify / folder / backup)",
        "  w  Downloads modal   S  Scan local folders   E  Export backup JSON",
        "  ?  Help   Esc  Back   q  Quit",
        "Screens: Home Search Library Queue NowPlaying Lyrics Equalizer Sources Settings",
        "Library: t or [ / ] switches tabs (Playlists, Liked, Local, Downloads, History)",
        "Equalizer: j/k band, ←/→ ±0.5 dB, p preset, Enter master, b bit-perfect",
        "Sources: Enter health, t toggle addon, a add addon, m paste Monochrome token",
    ];
    let text = lines.join("\n");
    let block = Block::default().title("Help").borders(Borders::ALL);
    let paragraph = Paragraph::new(text).block(block);
    frame.render_widget(paragraph, area);
}

fn render_now_playing_bar(frame: &mut Frame, area: Rect, app: &App) {
    let icon = if app.paused { "⏸" } else { "▶" };
    let head = match &app.track {
        Some(track) if !track.artist.is_empty() => {
            format!("{} {} — {}", icon, track.title, track.artist)
        }
        Some(track) => format!("{} {}", icon, track.title),
        None => "No track playing".to_string(),
    };
    let duration = app.duration.unwrap_or(Duration::ZERO);
    let bar = progress_bar(app.position, duration, 20);
    let position_text = match app.duration {
        Some(_) => format_duration(app.position),
        None => "--:--".to_string(),
    };
    let duration_text = match app.duration {
        Some(d) => format_duration(d),
        None => "--:--".to_string(),
    };
    let speed_suffix = if (app.speed - 1.0).abs() > 0.001 {
        format!("  {:.2}×", app.speed)
    } else {
        String::new()
    };
    let line = format!(
        "{}  {}  {} / {}  🔊{}%{}",
        head, bar, position_text, duration_text, app.volume, speed_suffix
    );
    let line: String = line.chars().take(area.width as usize).collect();
    let paragraph = Paragraph::new(line);
    frame.render_widget(paragraph, area);
}
