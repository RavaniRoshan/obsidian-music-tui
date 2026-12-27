use obsidian_audio::{spawn_mpv, AudioError, AudioEvent, MpvOptions};
use std::path::Path;
use std::time::Duration;

fn mpv_available() -> bool {
    std::process::Command::new("mpv")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn write_wav(path: &Path, seconds: f64) {
    let sample_rate: u32 = 44_100;
    let samples = (sample_rate as f64 * seconds) as u32;
    let data_len = samples * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..samples {
        let t = i as f32 / sample_rate as f32;
        let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 0.2 * i16::MAX as f32) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, out).unwrap();
}

#[tokio::test]
async fn missing_binary_reports_mpv_not_found() {
    let opts = MpvOptions {
        binary: std::path::PathBuf::from("/nonexistent/mpv"),
        ..Default::default()
    };
    let err = spawn_mpv(opts).await.unwrap_err();
    assert!(matches!(err, AudioError::MpvNotFound(_)));
}

#[tokio::test]
async fn plays_wav_with_null_audio_output() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("tone.wav");
    write_wav(&wav, 0.5);
    let mut handle = spawn_mpv(MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    handle.load(&wav);
    let mut got_duration = false;
    let mut got_eof = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline && !(got_duration && got_eof) {
        match tokio::time::timeout(Duration::from_secs(2), handle.events.recv()).await {
            Ok(Some(AudioEvent::Duration(d))) => {
                assert!((d.as_secs_f64() - 0.5).abs() < 0.2);
                got_duration = true;
            }
            Ok(Some(AudioEvent::EndOfFile { .. })) => got_eof = true,
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(got_duration, "never received duration");
    assert!(got_eof, "never received end-of-file");
    handle.quit();
}

#[tokio::test]
async fn pause_command_emits_paused_event() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("tone.wav");
    write_wav(&wav, 3.0);
    let mut handle = spawn_mpv(MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    handle.load(&wav);
    let mut saw_duration = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline && !saw_duration {
        if let Ok(Some(AudioEvent::Duration(_))) =
            tokio::time::timeout(Duration::from_secs(1), handle.events.recv()).await
        {
            saw_duration = true;
        }
    }
    assert!(saw_duration);
    handle.toggle_pause();
    let paused = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match handle.events.recv().await {
                Some(AudioEvent::Paused(true)) => break true,
                Some(_) => continue,
                None => break false,
            }
        }
    })
    .await
    .unwrap_or(false);
    assert!(paused);
    handle.quit();
}

#[tokio::test]
async fn non_audio_file_emits_end_of_file_error() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("not-audio.txt");
    std::fs::write(&path, b"hello").unwrap();
    let mut handle = spawn_mpv(MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    handle.load(&path);
    let err = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match handle.events.recv().await {
                Some(AudioEvent::EndOfFile { error }) => break error,
                Some(_) => continue,
                None => break None,
            }
        }
    })
    .await
    .unwrap();
    assert!(err.is_some());
    handle.quit();
}

#[tokio::test]
async fn quit_emits_exited_event() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    let mut handle = spawn_mpv(MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    handle.quit();
    let exited = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match handle.events.recv().await {
                Some(AudioEvent::Exited) => break true,
                Some(_) => continue,
                None => break false,
            }
        }
    })
    .await
    .unwrap_or(false);
    assert!(exited);
}

fn find_mpv_pid(socket_path: &Path) -> Option<u32> {
    let needle = format!("--input-ipc-server={}", socket_path.display());
    for entry in std::fs::read_dir("/proc").ok()? {
        let Ok(entry) = entry else { continue };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if cmdline
            .split(|&b| b == 0)
            .any(|arg| arg == needle.as_bytes())
        {
            return Some(pid);
        }
    }
    None
}

#[tokio::test]
async fn socket_file_removed_on_abnormal_mpv_exit() {
    // When mpv exits without being sent the quit command (crash / external kill),
    // the socket file must be cleaned up so /tmp does not accumulate stale sockets.
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    use obsidian_audio::spawn_mpv_with_socket_path;
    let dir = tempfile::tempdir().unwrap();
    let socket_path = dir.path().join("test-mpv.sock");
    let mut handle = spawn_mpv_with_socket_path(
        MpvOptions {
            audio_output: Some("null".into()),
            ..Default::default()
        },
        socket_path.clone(),
    )
    .await
    .unwrap();

    // Kill mpv externally without sending MpvCommand::Quit.
    let pid = find_mpv_pid(&socket_path).expect("mpv process for test socket not found");
    let kill = std::process::Command::new("kill")
        .arg("-KILL")
        .arg(pid.to_string())
        .status()
        .expect("failed to run kill");
    assert!(kill.success(), "failed to kill mpv process {pid}");

    // Wait for Exited event
    let exited = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match handle.events.recv().await {
                Some(AudioEvent::Exited) => break true,
                Some(_) => continue,
                None => break false,
            }
        }
    })
    .await
    .unwrap_or(false);
    assert!(exited, "never received Exited after killing mpv");

    // Wait for the actor to remove the socket file.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while socket_path.exists() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !socket_path.exists(),
        "socket file should be removed after abnormal mpv exit"
    );
}

#[tokio::test]
async fn dsp_filter_chain_is_accepted_by_mpv() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    use obsidian_audio::{apply_audio_settings, filters_for_settings};
    use obsidian_core::Settings;
    let mut settings = Settings::default();
    settings.set_bool("bit_perfect_mode", false).unwrap();
    settings.set_bool("master_enabled", true).unwrap();
    settings.set_band_gain(0, 5.5).unwrap();
    settings.set_band_gain(8, -2.0).unwrap();
    settings.set_bool("audio_8d_enabled", true).unwrap();
    settings.set_bool("audio_reverb_enabled", true).unwrap();
    settings.set_bool("crossfeed_enabled", true).unwrap();
    settings.set_str("surround_mode", "Wide").unwrap();
    settings.set_bool("harmonic_exciter_enabled", true).unwrap();
    settings.set_bool("hdr_dynamics_enabled", true).unwrap();
    settings.set_bool("analog_bass_enabled", true).unwrap();
    let chain = filters_for_settings(&settings).expect("filters");

    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("tone.wav");
    write_wav(&wav, 0.3);

    // mpv validates --af at startup and exits non-zero for invalid filters.
    let status = std::process::Command::new("mpv")
        .args(["--no-config", "--no-video", "--ao=null", "--no-terminal"])
        .arg(format!("--af={chain}"))
        .arg(&wav)
        .status()
        .unwrap();
    assert!(status.success(), "mpv rejected filter chain: {chain}");

    // Applying the same chain over IPC must not break playback.
    let mut handle = spawn_mpv(MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    let (filters, volume) = apply_audio_settings(&handle, &settings, 42);
    assert_eq!(filters, Some(chain.clone()));
    assert_eq!(volume, 42);
    handle.load(&wav);
    let mut got_eof = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline && !got_eof {
        match tokio::time::timeout(Duration::from_secs(2), handle.events.recv()).await {
            Ok(Some(AudioEvent::EndOfFile { error })) => {
                assert!(error.is_none(), "playback error: {error:?}");
                got_eof = true;
            }
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(got_eof, "never reached end of file with DSP chain");
    handle.quit();
}

#[tokio::test]
async fn dual_player_crossfades_and_swaps_instances() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    use obsidian_audio::{DualPlayer, MpvOptions};
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.wav");
    let second = dir.path().join("second.wav");
    write_wav(&first, 2.0);
    write_wav(&second, 2.0);
    let options = MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    };
    let mut dual = DualPlayer::spawn(options).await.unwrap();
    dual.active_volume = 80;
    dual.active.load(&first);
    dual.preload(&second);
    tokio::time::sleep(Duration::from_millis(150)).await;
    dual.crossfade(200, true, 70).await.unwrap();
    // The preloaded standby became active; it must advance beyond position 0.
    let mut advanced = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline && !advanced {
        match tokio::time::timeout(Duration::from_secs(2), dual.active.events.recv()).await {
            Ok(Some(AudioEvent::Position(p))) if p > Duration::ZERO => advanced = true,
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(advanced, "standby did not start playing after crossfade");
    dual.quit();
}

#[tokio::test]
async fn playlist_play_index_restarts_after_eof_in_idle_mode() {
    if !mpv_available() {
        eprintln!("skipping: mpv not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("tone.wav");
    write_wav(&wav, 0.3);
    let mut handle = spawn_mpv(MpvOptions {
        audio_output: Some("null".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    handle.load(&wav);
    // wait for first EOF
    let mut saw_eof = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline && !saw_eof {
        match tokio::time::timeout(Duration::from_secs(2), handle.events.recv()).await {
            Ok(Some(AudioEvent::EndOfFile { error: None })) => saw_eof = true,
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(saw_eof, "first playback never reached EOF");
    // Restart the same queue entry; mpv is idle at EOF and must play again.
    handle.play_index(0);
    handle.set_pause(false);
    let mut saw_second_eof = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline && !saw_second_eof {
        match tokio::time::timeout(Duration::from_secs(2), handle.events.recv()).await {
            Ok(Some(AudioEvent::EndOfFile { error: None })) => saw_second_eof = true,
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(
        saw_second_eof,
        "playlist-play-index did not replay after EOF"
    );
    handle.quit();
}
