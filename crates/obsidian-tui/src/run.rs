use std::io::{stdout, Stdout};
use std::path::Path;

use anyhow::Context;
use crossterm::cursor::{Hide, Show};
use crossterm::event::{Event, EventStream, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, LeaveAlternateScreen};
use futures_util::StreamExt;
use obsidian_audio::MpvHandle;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::{render, Action, App};

struct TerminalGuard {
    terminal: Option<Terminal<CrosstermBackend<Stdout>>>,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        if let Some(mut terminal) = self.terminal.take() {
            let _ = execute!(terminal.backend_mut(), Show, LeaveAlternateScreen);
        }
    }
}

pub async fn run_tui(mut handle: MpvHandle, app: App) -> anyhow::Result<()> {
    enable_raw_mode().context("failed to enable raw mode")?;
    let mut terminal = match Terminal::new(CrosstermBackend::new(stdout())) {
        Ok(terminal) => terminal,
        Err(err) => {
            let _ = disable_raw_mode();
            return Err(err).context("failed to create terminal");
        }
    };
    if let Err(err) = execute!(
        terminal.backend_mut(),
        crossterm::terminal::EnterAlternateScreen,
        Hide
    ) {
        let _ = disable_raw_mode();
        return Err(err).context("failed to enter alternate screen");
    }
    let mut guard = TerminalGuard {
        terminal: Some(terminal),
    };

    let mut app = app;
    if let Some(track) = &app.track {
        handle.load(Path::new(&track.source_id));
    }
    handle.set_volume(app.volume);

    let mut events = EventStream::new();
    let result = run_loop(&mut guard, &mut handle, &mut app, &mut events).await;
    drop(guard);
    handle.quit();
    result
}

async fn run_loop(
    guard: &mut TerminalGuard,
    handle: &mut MpvHandle,
    app: &mut App,
    events: &mut EventStream,
) -> anyhow::Result<()> {
    let mut result = Ok(());
    loop {
        if let Err(err) = guard
            .terminal
            .as_mut()
            .expect("terminal is initialized")
            .draw(|frame| render(frame, app))
        {
            result = Err(err.into());
            break;
        }

        tokio::select! {
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
                        match app.handle_key(key) {
                            Action::Quit => break,
                            Action::TogglePause => handle.toggle_pause(),
                            Action::SeekBy(seconds) => handle.seek_by(seconds),
                            Action::SetVolume(volume) => handle.set_volume(volume),
                            Action::None => {}
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(err)) => {
                        result = Err(err.into());
                        break;
                    }
                    None => break,
                }
            }
            maybe_event = handle.events.recv() => {
                match maybe_event {
                    Some(event) => app.apply_audio_event(event),
                    None => break,
                }
            }
        }
    }
    result
}
