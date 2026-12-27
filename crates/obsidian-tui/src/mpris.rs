use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId};
use obsidian_core::Track;
use tokio::sync::mpsc;

#[derive(Debug, Clone, PartialEq)]
pub enum MprisCommand {
    UpdateTrack {
        track_id: String,
        title: String,
        artist: String,
        album: Option<String>,
        length_ms: i64,
        art_url: Option<String>,
    },
    SetPlaying(bool),
    SetPositionMs(i64),
    SetVolume(f64),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MprisEvent {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekByMs(i64),
    SeekAbsoluteMs(i64),
    SetVolume(f64),
    Quit,
}

/// Builds MPRIS metadata for the current track.
pub fn build_metadata(
    track_id: &str,
    title: &str,
    artist: &str,
    album: Option<&str>,
    length_ms: i64,
    art_url: Option<&str>,
) -> Metadata {
    let track_path = format!(
        "/com/obsidian/music/{}",
        obsidian_core::hash_string(track_id)
    );
    let mut metadata = Metadata::builder()
        .title(title)
        .artist([artist])
        .length(Time::from_millis(length_ms.max(0)))
        .build();
    if let Some(album) = album.filter(|a| !a.is_empty()) {
        metadata.set_album(Some(album));
    }
    if let Some(art) = art_url.filter(|a| !a.is_empty()) {
        metadata.set_art_url(Some(art));
    }
    if let Ok(tid) = TrackId::try_from(track_path.as_str()) {
        metadata.set_trackid(Some(tid));
    }
    metadata
}

/// Handle for the MPRIS D-Bus service thread.
pub struct MprisService {
    tx: mpsc::UnboundedSender<MprisCommand>,
}

impl MprisService {
    /// Starts the MPRIS service on a dedicated thread with a current-thread runtime.
    /// Returns `None` when no D-Bus session bus is available (MPRIS is optional).
    pub fn start(event_tx: mpsc::UnboundedSender<MprisEvent>) -> Option<Self> {
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<MprisCommand>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
        let spawn = std::thread::Builder::new()
            .name("obsidian-mpris".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = ready_tx.send(false);
                    return;
                };
                let local = tokio::task::LocalSet::new();
                local.block_on(&rt, async move {
                    let builder = Player::builder("obsidian-music-tui")
                        .identity("Obsidian Music TUI")
                        .desktop_entry("obsidian-music-tui")
                        .supported_uri_schemes(["obsidian", "file"])
                        .supported_mime_types([
                            "audio/mpeg",
                            "audio/flac",
                            "audio/ogg",
                            "audio/opus",
                            "audio/mp4",
                            "audio/wav",
                            "audio/webm",
                        ])
                        .can_play(true)
                        .can_pause(true)
                        .can_seek(true)
                        .can_control(true)
                        .can_go_next(true)
                        .can_go_previous(true)
                        .playback_status(PlaybackStatus::Stopped);
                    let player = match builder.build().await {
                        Ok(p) => p,
                        Err(_) => {
                            let _ = ready_tx.send(false);
                            return;
                        }
                    };
                    {
                        let ev = event_tx.clone();
                        player.connect_play(move |_| {
                            let _ = ev.send(MprisEvent::Play);
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_pause(move |_| {
                            let _ = ev.send(MprisEvent::Pause);
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_play_pause(move |_| {
                            let _ = ev.send(MprisEvent::PlayPause);
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_stop(move |_| {
                            let _ = ev.send(MprisEvent::Stop);
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_next(move |_| {
                            let _ = ev.send(MprisEvent::Next);
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_previous(move |_| {
                            let _ = ev.send(MprisEvent::Previous);
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_seek(move |_, offset: Time| {
                            let _ = ev.send(MprisEvent::SeekByMs(offset.as_micros() / 1000));
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_set_position(move |_, _track_id, time: Time| {
                            let _ = ev.send(MprisEvent::SeekAbsoluteMs(time.as_micros() / 1000));
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_set_volume(move |_, volume| {
                            let _ = ev.send(MprisEvent::SetVolume(volume));
                        });
                    }
                    {
                        let ev = event_tx.clone();
                        player.connect_quit(move |_| {
                            let _ = ev.send(MprisEvent::Quit);
                        });
                    }
                    tokio::task::spawn_local(player.run());
                    let _ = ready_tx.send(true);
                    while let Some(cmd) = cmd_rx.recv().await {
                        match cmd {
                            MprisCommand::UpdateTrack {
                                track_id,
                                title,
                                artist,
                                album,
                                length_ms,
                                art_url,
                            } => {
                                let metadata = build_metadata(
                                    &track_id,
                                    &title,
                                    &artist,
                                    album.as_deref(),
                                    length_ms,
                                    art_url.as_deref(),
                                );
                                let _ = player.set_metadata(metadata).await;
                            }
                            MprisCommand::SetPlaying(playing) => {
                                let status = if playing {
                                    PlaybackStatus::Playing
                                } else {
                                    PlaybackStatus::Paused
                                };
                                let _ = player.set_playback_status(status).await;
                            }
                            MprisCommand::SetPositionMs(ms) => {
                                player.set_position(Time::from_millis(ms.max(0)));
                            }
                            MprisCommand::SetVolume(volume) => {
                                let _ = player.set_volume(volume.clamp(0.0, 1.0)).await;
                            }
                            MprisCommand::Shutdown => {
                                let _ = player.set_playback_status(PlaybackStatus::Stopped).await;
                                break;
                            }
                        }
                    }
                });
            });
        if spawn.is_err() {
            return None;
        }
        if ready_rx.recv().unwrap_or(false) {
            Some(Self { tx: cmd_tx })
        } else {
            None
        }
    }

    pub fn update_track(&self, track: &Track, length_ms: i64, art_url: Option<String>) {
        let _ = self.tx.send(MprisCommand::UpdateTrack {
            track_id: track.source_id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            length_ms,
            art_url,
        });
    }

    pub fn set_playing(&self, playing: bool) {
        let _ = self.tx.send(MprisCommand::SetPlaying(playing));
    }

    pub fn set_position(&self, ms: i64) {
        let _ = self.tx.send(MprisCommand::SetPositionMs(ms));
    }

    pub fn set_volume(&self, percent: u8) {
        let _ = self
            .tx
            .send(MprisCommand::SetVolume(percent.min(100) as f64 / 100.0));
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(MprisCommand::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_mpris_metadata_with_track_fields() {
        let metadata = build_metadata(
            "vid1",
            "Blinding Lights",
            "The Weeknd",
            Some("After Hours"),
            200_000,
            Some("file:///art.jpg"),
        );
        assert_eq!(metadata.title(), Some("Blinding Lights"));
        assert_eq!(metadata.album(), Some("After Hours"));
        assert_eq!(metadata.length(), Some(Time::from_millis(200_000)));
        assert_eq!(metadata.artist(), Some(vec!["The Weeknd".to_string()]));
        assert!(metadata.trackid().is_some());
    }

    #[test]
    fn metadata_handles_missing_optional_fields() {
        let metadata = build_metadata("x", "Title", "Artist", None, -5, None);
        assert_eq!(metadata.title(), Some("Title"));
        assert_eq!(metadata.album(), None);
        assert_eq!(metadata.art_url(), None);
        assert_eq!(metadata.length(), Some(Time::from_millis(0)));
    }
}
