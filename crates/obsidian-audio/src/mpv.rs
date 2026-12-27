use serde_json::json;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::process::Command;
use tokio::sync::mpsc;

static SOCKET_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct MpvOptions {
    pub binary: std::path::PathBuf,
    pub audio_output: Option<String>,
}

impl Default for MpvOptions {
    fn default() -> Self {
        Self {
            binary: std::path::PathBuf::from("mpv"),
            audio_output: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AudioEvent {
    Position(Duration),
    Duration(Duration),
    Paused(bool),
    Buffering(u8),
    EndOfFile {
        error: Option<String>,
    },
    /// mpv stopped the current file because a new one was loaded (not a natural EOF).
    Stopped,
    Exited,
}

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("mpv not found at {0} (install mpv or pass --mpv-path)")]
    MpvNotFound(std::path::PathBuf),
    #[error("mpv failed to start: {0}")]
    Io(#[from] std::io::Error),
    #[error("timed out waiting for mpv IPC socket")]
    SocketTimeout,
}

enum MpvCommand {
    Load(std::path::PathBuf),
    TogglePause,
    SetPause(bool),
    SeekBy(f64),
    SeekAbsolute(f64),
    PlayIndex(i64),
    SetVolume(u8),
    SetSpeed(f64),
    SetAudioFilters(Option<String>),
    SetHttpHeaders(Vec<String>),
    Stop,
    Quit,
}

#[derive(Debug)]
pub struct MpvHandle {
    commands: mpsc::UnboundedSender<MpvCommand>,
    pub events: mpsc::UnboundedReceiver<AudioEvent>,
}

impl MpvHandle {
    pub fn load(&self, path: &Path) {
        let _ = self.commands.send(MpvCommand::Load(path.to_path_buf()));
    }
    pub fn toggle_pause(&self) {
        let _ = self.commands.send(MpvCommand::TogglePause);
    }
    pub fn set_pause(&self, paused: bool) {
        let _ = self.commands.send(MpvCommand::SetPause(paused));
    }
    pub fn seek_by(&self, seconds: f64) {
        let _ = self.commands.send(MpvCommand::SeekBy(seconds));
    }
    pub fn seek_absolute(&self, seconds: f64) {
        let _ = self.commands.send(MpvCommand::SeekAbsolute(seconds));
    }
    /// Restarts the queue entry at `index` (works after the previous file reached EOF/idle).
    pub fn play_index(&self, index: i64) {
        let _ = self.commands.send(MpvCommand::PlayIndex(index));
    }
    pub fn set_volume(&self, percent: u8) {
        let _ = self.commands.send(MpvCommand::SetVolume(percent));
    }
    pub fn set_speed(&self, speed: f64) {
        let _ = self.commands.send(MpvCommand::SetSpeed(speed));
    }
    pub fn set_audio_filters(&self, filters: Option<String>) {
        let _ = self.commands.send(MpvCommand::SetAudioFilters(filters));
    }
    pub fn set_http_headers(&self, headers: &std::collections::HashMap<String, String>) {
        let fields: Vec<String> = headers
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
        let _ = self.commands.send(MpvCommand::SetHttpHeaders(fields));
    }
    pub fn stop(&self) {
        let _ = self.commands.send(MpvCommand::Stop);
    }
    pub fn quit(&self) {
        let _ = self.commands.send(MpvCommand::Quit);
    }
}

pub fn clamp_volume(percent: u8) -> u8 {
    percent.min(100)
}

pub fn parse_event_line(line: &str) -> Option<AudioEvent> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let event = v.get("event")?.as_str()?;
    match event {
        "property-change" => {
            let name = v.get("name")?.as_str()?;
            match name {
                "time-pos" => {
                    let data = v.get("data")?;
                    if data.is_null() {
                        return None;
                    }
                    let n = data.as_f64()?;
                    Some(AudioEvent::Position(Duration::from_secs_f64(n)))
                }
                "duration" => {
                    let data = v.get("data")?;
                    if data.is_null() {
                        return None;
                    }
                    let n = data.as_f64()?;
                    Some(AudioEvent::Duration(Duration::from_secs_f64(n)))
                }
                "pause" => {
                    let b = v.get("data")?.as_bool()?;
                    Some(AudioEvent::Paused(b))
                }
                "cache-buffering-state" => {
                    let n = v.get("data")?.as_i64()?;
                    if !(0..=100).contains(&n) {
                        return None;
                    }
                    Some(AudioEvent::Buffering(n as u8))
                }
                _ => None,
            }
        }
        "end-file" => {
            let reason = v.get("reason").and_then(|x| x.as_str()).unwrap_or("");
            if reason == "error" {
                let err = v
                    .get("error")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "playback error".to_string());
                Some(AudioEvent::EndOfFile { error: Some(err) })
            } else if reason == "eof" {
                Some(AudioEvent::EndOfFile { error: None })
            } else if reason == "stop" {
                Some(AudioEvent::Stopped)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn unique_socket_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "obsidian-music-mpv-{}-{}.sock",
        std::process::id(),
        SOCKET_COUNTER.fetch_add(1, Ordering::SeqCst)
    ))
}

pub async fn spawn_mpv(options: MpvOptions) -> Result<MpvHandle, AudioError> {
    spawn_mpv_with_socket_path(options, unique_socket_path()).await
}

/// Spawns mpv with additional raw CLI arguments (for example `--audio-device=...`).
pub async fn spawn_mpv_with_args(
    options: MpvOptions,
    extra_args: &[String],
) -> Result<MpvHandle, AudioError> {
    spawn_mpv_with_socket_path_and_args(options, unique_socket_path(), extra_args).await
}

pub async fn spawn_mpv_with_socket_path(
    options: MpvOptions,
    socket: std::path::PathBuf,
) -> Result<MpvHandle, AudioError> {
    spawn_mpv_with_socket_path_and_args(options, socket, &[]).await
}

pub async fn spawn_mpv_with_socket_path_and_args(
    options: MpvOptions,
    socket: std::path::PathBuf,
    extra_args: &[String],
) -> Result<MpvHandle, AudioError> {
    let binary = options.binary.clone();

    let mut cmd = Command::new(&binary);
    cmd.arg("--idle")
        .arg("--no-video")
        .arg("--no-terminal")
        .arg(format!("--input-ipc-server={}", socket.display()));
    if let Some(ao) = &options.audio_output {
        cmd.arg(format!("--ao={}", ao));
    }
    for arg in extra_args {
        cmd.arg(arg);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(AudioError::MpvNotFound(binary));
        }
        Err(e) => return Err(AudioError::Io(e)),
    };

    // poll socket
    let deadline = Instant::now() + Duration::from_secs(2);
    let stream = loop {
        match UnixStream::connect(&socket).await {
            Ok(s) => break s,
            Err(_) => {
                if let Ok(Some(_)) = child.try_wait() {
                    return Err(AudioError::SocketTimeout);
                }
                if Instant::now() >= deadline {
                    return Err(AudioError::SocketTimeout);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    };
    let (reader, mut writer) = stream.into_split();

    // send observe_property
    for (id, name) in [
        (1u64, "time-pos"),
        (2, "duration"),
        (3, "pause"),
        (4, "cache-buffering-state"),
    ] {
        let line = json!({"command": ["observe_property", id, name]}).to_string() + "\n";
        writer
            .write_all(line.as_bytes())
            .await
            .map_err(AudioError::Io)?;
    }
    writer.flush().await.map_err(AudioError::Io)?;

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<MpvCommand>();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel::<AudioEvent>();

    let sock_clone = socket.clone();
    tokio::spawn(async move {
        let mut reader = tokio::io::BufReader::new(reader);
        let mut line_buf = String::new();
        let mut req_counter: u64 = 0;
        loop {
            tokio::select! {
                res = reader.read_line(&mut line_buf) => {
                    match res {
                        Ok(0) | Err(_) => {
                            let _ = ev_tx.send(AudioEvent::Exited);
                            break;
                        }
                        Ok(_) => {
                            let l = line_buf.trim_end_matches('\n').trim_end_matches('\r').to_string();
                            if let Some(ev) = parse_event_line(&l) {
                                let _ = ev_tx.send(ev);
                            }
                            line_buf.clear();
                        }
                    }
                }
                Some(cmd) = cmd_rx.recv() => {
                    let obj = match cmd {
                        MpvCommand::Load(p) => {
                            req_counter += 1;
                            json!({"command": ["loadfile", p.to_string_lossy().to_string(), "replace"], "request_id": req_counter})
                        }
                        MpvCommand::TogglePause => json!({"command": ["cycle", "pause"]}),
                        MpvCommand::SetPause(paused) => json!({"command": ["set_property", "pause", paused]}),
                        MpvCommand::SeekBy(s) => json!({"command": ["seek", s, "relative"]}),
                        MpvCommand::SeekAbsolute(s) => json!({"command": ["seek", s, "absolute"]}),
                        MpvCommand::PlayIndex(idx) => json!({"command": ["playlist-play-index", idx]}),
                        MpvCommand::SetVolume(v) => json!({"command": ["set_property", "volume", clamp_volume(v)]}),
                        MpvCommand::SetSpeed(speed) => json!({"command": ["set_property", "speed", speed]}),
                        MpvCommand::SetAudioFilters(filters) => {
                            json!({"command": ["set_property", "af", filters.unwrap_or_default()]})
                        }
                        MpvCommand::SetHttpHeaders(fields) => {
                            json!({"command": ["set_property", "http-header-fields", fields]})
                        }
                        MpvCommand::Stop => json!({"command": ["stop"]}),
                        MpvCommand::Quit => {
                            json!({"command": ["quit"]})
                        }
                    };
                    let line = obj.to_string() + "\n";
                    let _ = writer.write_all(line.as_bytes()).await;
                    let _ = writer.flush().await;
                }
                res = child.wait() => {
                    let _ = res;
                    let _ = ev_tx.send(AudioEvent::Exited);
                    break;
                }
            }
        }
        // Always clean up the socket file, whether we exited normally or abnormally.
        let _ = std::fs::remove_file(&sock_clone);
    });

    Ok(MpvHandle {
        commands: cmd_tx,
        events: ev_rx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn parses_position_and_duration_events() {
        assert_eq!(
            parse_event_line(r#"{"event":"property-change","id":1,"name":"time-pos","data":12.5}"#),
            Some(AudioEvent::Position(Duration::from_secs_f64(12.5)))
        );
        assert_eq!(
            parse_event_line(
                r#"{"event":"property-change","id":2,"name":"duration","data":296.0}"#
            ),
            Some(AudioEvent::Duration(Duration::from_secs_f64(296.0)))
        );
    }

    #[test]
    fn parses_pause_event() {
        assert_eq!(
            parse_event_line(r#"{"event":"property-change","id":3,"name":"pause","data":true}"#),
            Some(AudioEvent::Paused(true))
        );
    }

    #[test]
    fn parses_end_file_eof_and_error() {
        assert_eq!(
            parse_event_line(r#"{"event":"end-file","reason":"eof"}"#),
            Some(AudioEvent::EndOfFile { error: None })
        );
        assert_eq!(
            parse_event_line(
                r#"{"event":"end-file","reason":"error","error":"unrecognized file format"}"#
            ),
            Some(AudioEvent::EndOfFile {
                error: Some("unrecognized file format".into())
            })
        );
    }

    #[test]
    fn parses_stop_as_stopped_not_eof() {
        assert_eq!(
            parse_event_line(r#"{"event":"end-file","reason":"stop"}"#),
            Some(AudioEvent::Stopped)
        );
    }

    #[test]
    fn parses_buffering_state() {
        assert_eq!(
            parse_event_line(
                r#"{"event":"property-change","id":4,"name":"cache-buffering-state","data":37}"#
            ),
            Some(AudioEvent::Buffering(37))
        );
    }

    #[test]
    fn clamps_volume_to_100() {
        assert_eq!(clamp_volume(70), 70);
        assert_eq!(clamp_volume(150), 100);
    }
}
