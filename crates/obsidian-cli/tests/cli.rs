use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_obsidian-music-tui"))
}

fn bin_with_env(base: &Path) -> Command {
    let mut cmd = bin();
    cmd.env("OBSIDIAN_CONFIG_DIR", base.join("config"));
    cmd.env("OBSIDIAN_DATA_DIR", base.join("data"));
    cmd.env("OBSIDIAN_CACHE_DIR", base.join("cache"));
    cmd.env("OBSIDIAN_DOWNLOADS_DIR", base.join("downloads"));
    cmd
}

#[test]
fn help_flag_prints_usage() {
    let out = bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("obsidian-music-tui"));
    assert!(stdout.contains("[PATH]"));
}

#[test]
fn help_lists_headless_commands() {
    let out = bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for expected in [
        "play",
        "search",
        "import",
        "scan",
        "export",
        "sources",
        "lyrics",
        "monochrome-login",
        "--mpv-path",
        "--audio-device",
    ] {
        assert!(
            stdout.contains(expected),
            "help missing {expected}:\n{stdout}"
        );
    }
}

#[test]
fn missing_file_exits_with_error() {
    let out = bin().arg("/definitely/not/here.mp3").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
}

#[test]
fn missing_mpv_reports_clean_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("song.mp3");
    std::fs::write(&file, b"x").unwrap();
    let out = bin()
        .arg(&file)
        .arg("--mpv-path")
        .arg("/nonexistent/mpv")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("mpv not found"));
}

#[test]
fn headless_import_and_export_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let backup_in = base.join("backup.json");
    std::fs::write(
        &backup_in,
        r#"{
          "version": 1,
          "exportedAt": 1730000000000,
          "appName": "Obsidian",
          "history": [],
          "searchHistory": [],
          "homeShelves": [],
          "homeTracks": [],
          "playlists": [
            {
              "name": "Imported",
              "isLikedSongs": false,
              "tracks": [
                {"videoId": "v1", "title": "Song", "artist": "Artist", "thumbnailUrl": "", "durationSec": 200}
              ]
            }
          ]
        }"#,
    )
    .unwrap();
    let out = bin_with_env(base)
        .args(["import", backup_in.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Backup restored: 0 history, 0 search, 1 playlists, 1 tracks, 0 shelves"),
        "{stdout}"
    );

    let backup_out = base.join("exported.json");
    let out = bin_with_env(base)
        .args(["export", backup_out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Backup exported to"));
    let content = std::fs::read_to_string(&backup_out).unwrap();
    let json: serde_json::Value = serde_json::from_str(&content).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["appName"], "Obsidian");
    let playlists = json["playlists"].as_array().unwrap();
    let imported = playlists.iter().find(|p| p["name"] == "Imported").unwrap();
    assert_eq!(imported["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(imported["tracks"][0]["videoId"], "v1");

    // Settings file was persisted with 0600 permissions on first open.
    let settings_path = base.join("config").join("settings.json");
    assert!(settings_path.exists());
    let mode = std::fs::metadata(&settings_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn headless_search_uses_configured_ytdlp() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::create_dir_all(base.join("config")).unwrap();
    let script = base.join("fake-ytdlp");
    std::fs::write(
        &script,
        r#"#!/bin/sh
echo '{"entries":[{"id":"v1","title":"Song One","uploader":"Artist One","duration":200,"thumbnails":[{"url":"http://img"}]},{"id":"v2","title":"Song Two","channel":"Channel","duration":180}]}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        base.join("config").join("settings.json"),
        serde_json::json!({"ytdlp_path": script.to_string_lossy()}).to_string(),
    )
    .unwrap();
    let out = bin_with_env(base)
        .args(["search", "Song", "--limit", "2"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Song One — Artist One"), "{stdout}");
    assert!(stdout.contains("(v1)"), "{stdout}");
    assert!(stdout.contains("Song Two — Channel"), "{stdout}");
}

#[test]
fn headless_folder_import_and_scan() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let music = base.join("Music");
    std::fs::create_dir_all(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("obsidian-downloads")
        .join("tests")
        .join("fixtures")
        .join("audio")
        .join("Tone One.mp3");
    std::fs::copy(&fixture, music.join("Tone One.mp3")).unwrap();

    let out = bin_with_env(base)
        .args(["import", music.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Imported 1 track(s)"));

    let out = bin_with_env(base).arg("scan").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Scan complete: 1 files, 0 added, 1 skipped, 0 removed, 0 errors"),
        "{stdout}"
    );
}

#[test]
fn headless_sources_lists_registry() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let out = bin_with_env(base).arg("sources").output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("JioSaavn [jiosaavn]"), "{stdout}");
    assert!(stdout.contains("YouTube Music [youtube]"), "{stdout}");
    assert!(stdout.contains("Native Lossless [monochrome]"), "{stdout}");
}
