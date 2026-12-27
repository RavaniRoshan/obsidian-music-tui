use obsidian_core::{Settings, Track};
use std::process::Command;

/// Sends a desktop notification via `notify-send` on track change.
pub fn send_track_notification(settings: &Settings, track: &Track) -> bool {
    if !settings.bool("notifications_enabled") && !settings.bool("show_os_notifications") {
        return false;
    }
    let body = if track.artist.is_empty() {
        track.title.clone()
    } else {
        format!("{} — {}", track.title, track.artist)
    };
    notify_with_command("notify-send", "Obsidian Music", &body)
}

/// Runs `notify-send` with the given title/body; returns false if the command is missing or fails.
pub fn notify_with_command(binary: &str, title: &str, body: &str) -> bool {
    let output = Command::new(binary)
        .args(["--app-name=obsidian-music-tui", title, body])
        .output();
    match output {
        Ok(out) => out.status.success(),
        Err(_) => false,
    }
}

pub fn notify_send_available() -> bool {
    Command::new("notify-send")
        .arg("--version")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use obsidian_core::{SourceKind, Track};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn notify_with_command_invokes_notify_send_with_expected_args() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("args.txt");
        let script = dir.path().join("fake-notify-send");
        std::fs::write(
            &script,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n", log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ok = notify_with_command(&script.to_string_lossy(), "Obsidian Music", "Song — Artist");
        assert!(ok);
        let logged = std::fs::read_to_string(&log).unwrap();
        assert!(logged.contains("--app-name=obsidian-music-tui"));
        assert!(logged.contains("Obsidian Music"));
        assert!(logged.contains("Song — Artist"));
    }

    #[test]
    fn missing_notify_command_returns_false() {
        assert!(!notify_with_command("/nonexistent/notify-send", "t", "b"));
    }

    #[test]
    fn disabled_settings_skip_notification() {
        let mut settings = Settings::default();
        settings.set_bool("notifications_enabled", false).unwrap();
        settings.set_bool("show_os_notifications", false).unwrap();
        let track = Track::new(SourceKind::Local, "/music/a.mp3", "Song", "Artist");
        assert!(!send_track_notification(&settings, &track));
    }
}
