use obsidian_audio::AudioEvent;
use obsidian_core::Track;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    Main,
    Help,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    None,
    Quit,
    TogglePause,
    SeekBy(f64),
    SetVolume(u8),
}

pub struct App {
    pub track: Option<Track>,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
    pub volume: u8,
    pub screen: Screen,
    pub status: Option<String>,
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
        }
    }

    pub fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> Action {
        use crossterm::event::{KeyCode, KeyModifiers};
        if key.kind != crossterm::event::KeyEventKind::Press {
            return Action::None;
        }
        match (key.code, key.modifiers) {
            (KeyCode::Char(' '), _) => Action::TogglePause,
            (KeyCode::Left, KeyModifiers::NONE) => Action::SeekBy(-5.0),
            (KeyCode::Left, KeyModifiers::SHIFT) => Action::SeekBy(-30.0),
            (KeyCode::Right, KeyModifiers::NONE) => Action::SeekBy(5.0),
            (KeyCode::Right, KeyModifiers::SHIFT) => Action::SeekBy(30.0),
            (KeyCode::Up, _) => {
                self.volume = self.volume.saturating_add(5).min(100);
                Action::SetVolume(self.volume)
            }
            (KeyCode::Down, _) => {
                self.volume = self.volume.saturating_sub(5);
                Action::SetVolume(self.volume)
            }
            (KeyCode::Char('?'), _) => {
                self.screen = match self.screen {
                    Screen::Main => Screen::Help,
                    Screen::Help => Screen::Main,
                };
                Action::None
            }
            (KeyCode::Esc, _) => {
                self.screen = Screen::Main;
                Action::None
            }
            (KeyCode::Char('q'), _) => Action::Quit,
            _ => Action::None,
        }
    }

    pub fn apply_audio_event(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Position(d) => self.position = d,
            AudioEvent::Duration(d) => self.duration = Some(d),
            AudioEvent::Paused(b) => self.paused = b,
            AudioEvent::Buffering(_) => {}
            AudioEvent::EndOfFile { error: Some(m) } => self.status = Some(m),
            AudioEvent::EndOfFile { error: None } => {}
            AudioEvent::Exited => self.status = Some("mpv disconnected".into()),
        }
    }
}
