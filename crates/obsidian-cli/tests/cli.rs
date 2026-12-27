use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_obsidian-music-tui"))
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
