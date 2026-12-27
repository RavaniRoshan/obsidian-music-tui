use crate::{App, Screen};
use obsidian_core::format_duration;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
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
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(area);
    let main_pane = chunks[0];
    let bar_row = chunks[1];

    if app.screen == Screen::Help {
        render_help(frame, main_pane);
    } else if let Some(status) = &app.status {
        let status_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(0)])
            .split(main_pane);
        frame.render_widget(Paragraph::new(status.clone()), status_chunks[0]);
    }

    render_now_playing_bar(frame, bar_row, app);
}

fn render_help(frame: &mut Frame, area: ratatui::layout::Rect) {
    let lines = [
        "Space  Play / pause",
        "← / →  Seek 5 s",
        "Shift+←/→  Seek 30 s",
        "↑ / ↓  Volume",
        "?  Help",
        "Esc  Close",
        "q  Quit",
    ];
    let text = lines.join("\n");
    let line_count = lines.len() as u16;
    let max_width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u16;
    let block = Block::default().title("Help").borders(Borders::ALL);
    let paragraph = Paragraph::new(text)
        .block(block)
        .alignment(Alignment::Center);
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(line_count + 2),
            Constraint::Fill(1),
        ])
        .split(area);
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(max_width + 4),
            Constraint::Fill(1),
        ])
        .split(vertical[1]);
    frame.render_widget(paragraph, horizontal[1]);
}

fn render_now_playing_bar(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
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
    let line = format!(
        "{}  {}  {} / {}  🔊{}%",
        head, bar, position_text, duration_text, app.volume
    );
    let line: String = line.chars().take(area.width as usize).collect();
    let paragraph = Paragraph::new(line);
    frame.render_widget(paragraph, area);
}
