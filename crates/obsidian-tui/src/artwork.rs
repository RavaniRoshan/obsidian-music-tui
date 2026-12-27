use base64::Engine;
use obsidian_core::Settings;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtworkMode {
    None,
    Chafa,
    Kitty,
    Sixel,
}

impl ArtworkMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_lowercase().as_str() {
            "chafa" => ArtworkMode::Chafa,
            "kitty" => ArtworkMode::Kitty,
            "sixel" => ArtworkMode::Sixel,
            _ => ArtworkMode::None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ArtworkMode::None => "none",
            ArtworkMode::Chafa => "chafa",
            ArtworkMode::Kitty => "kitty",
            ArtworkMode::Sixel => "sixel",
        }
    }
}

pub fn artwork_mode_from_settings(settings: &Settings) -> ArtworkMode {
    ArtworkMode::parse(settings.str("terminal_artwork_mode"))
}

/// Compact ASCII placeholder used when artwork rendering is disabled or unavailable.
pub fn ascii_placeholder(title: &str, artist: &str, width: usize) -> Vec<String> {
    let inner_width = width.saturating_sub(2).max(10);
    let title_line = format!("♪ {}", title);
    let artist_line = format!("  {}", artist);
    let pad = |s: &str| -> String {
        let truncated: String = s.chars().take(inner_width).collect();
        let visible = truncated.chars().count();
        format!(
            "{}{}",
            truncated,
            " ".repeat(inner_width.saturating_sub(visible))
        )
    };
    vec![
        format!("┌{}┐", "─".repeat(inner_width)),
        format!("│{}│", pad(&title_line)),
        format!("│{}│", pad(&artist_line)),
        format!("│{}│", pad("")),
        format!("└{}┘", "─".repeat(inner_width)),
    ]
}

/// Builds the `chafa` command line for ANSI/sixel rendering.
pub fn chafa_command(path: &Path, cols: usize, rows: usize, sixel: bool) -> (String, Vec<String>) {
    let mut args: Vec<String> = vec![
        "--format=symbols".to_string(),
        format!("--size={cols}x{rows}"),
    ];
    if sixel {
        args[0] = "--format=sixel".to_string();
    }
    args.push(path.to_string_lossy().to_string());
    ("chafa".to_string(), args)
}

/// Runs `chafa` and returns its output, or `None` if chafa is unavailable or fails.
pub fn render_chafa(path: &Path, cols: usize, rows: usize, sixel: bool) -> Option<String> {
    let (program, args) = chafa_command(path, cols, rows, sixel);
    let output = std::process::Command::new(program)
        .args(&args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Encodes an image for the Kitty graphics protocol, chunked into 4096-byte base64 chunks.
pub fn kitty_graphics_escape(bytes: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let chunks: Vec<&str> = encoded
        .as_bytes()
        .chunks(4096)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    let mut out = String::new();
    for (i, chunk) in chunks.iter().enumerate() {
        let more = if i + 1 < chunks.len() { 1 } else { 0 };
        if i == 0 {
            out.push_str(&format!("\x1b_Ga=T,f=100,m={more};{chunk}\x1b\\"));
        } else {
            out.push_str(&format!("\x1b_Gm={more};{chunk}\x1b\\"));
        }
    }
    if chunks.is_empty() {
        out.push_str("\x1b_Ga=T,f=100,m=0;\x1b\\");
    }
    out
}

pub fn kitty_graphics_for_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(kitty_graphics_escape(&bytes))
}

/// Renders artwork according to the configured mode, falling back to the ASCII placeholder.
pub fn render_artwork(
    mode: ArtworkMode,
    artwork_path: Option<&Path>,
    title: &str,
    artist: &str,
    cols: usize,
    rows: usize,
) -> Vec<String> {
    if let Some(path) = artwork_path.filter(|p| p.is_file()) {
        match mode {
            ArtworkMode::Kitty => {
                if let Some(escape) = kitty_graphics_for_file(path) {
                    return vec![escape];
                }
            }
            ArtworkMode::Chafa => {
                if let Some(text) = render_chafa(path, cols, rows, false) {
                    return text.lines().map(|l| l.to_string()).collect();
                }
            }
            ArtworkMode::Sixel => {
                if let Some(text) = render_chafa(path, cols, rows, true) {
                    return text.lines().map(|l| l.to_string()).collect();
                }
            }
            ArtworkMode::None => {}
        }
    }
    ascii_placeholder(title, artist, cols)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_artwork_modes() {
        assert_eq!(ArtworkMode::parse("none"), ArtworkMode::None);
        assert_eq!(ArtworkMode::parse("chafa"), ArtworkMode::Chafa);
        assert_eq!(ArtworkMode::parse("KITTY"), ArtworkMode::Kitty);
        assert_eq!(ArtworkMode::parse("sixel"), ArtworkMode::Sixel);
        assert_eq!(ArtworkMode::parse("bogus"), ArtworkMode::None);
        assert_eq!(ArtworkMode::parse("").as_str(), "none");
    }

    #[test]
    fn settings_select_artwork_mode() {
        let mut settings = Settings::default();
        assert_eq!(artwork_mode_from_settings(&settings), ArtworkMode::None);
        settings.set_str("terminal_artwork_mode", "kitty").unwrap();
        assert_eq!(artwork_mode_from_settings(&settings), ArtworkMode::Kitty);
    }

    #[test]
    fn placeholder_contains_title_and_artist() {
        let lines = ascii_placeholder("Dreaming of Noise", "Loscil", 40);
        assert!(lines[1].contains("Dreaming of Noise"));
        assert!(lines[2].contains("Loscil"));
        assert!(lines[0].starts_with('┌'));
        assert!(lines[4].starts_with('└'));
        for line in &lines {
            assert!(line.chars().count() <= 40);
        }
    }

    #[test]
    fn chafa_command_uses_requested_format_and_size() {
        let (prog, args) = chafa_command(Path::new("/tmp/a.jpg"), 40, 20, false);
        assert_eq!(prog, "chafa");
        assert_eq!(args[0], "--format=symbols");
        assert_eq!(args[1], "--size=40x20");
        assert_eq!(args[2], "/tmp/a.jpg");
        let (_, args) = chafa_command(Path::new("/tmp/a.jpg"), 40, 20, true);
        assert_eq!(args[0], "--format=sixel");
    }

    #[test]
    fn kitty_escape_single_chunk() {
        let out = kitty_graphics_escape(b"hello");
        assert_eq!(out, "\x1b_Ga=T,f=100,m=0;aGVsbG8=\x1b\\");
    }

    #[test]
    fn kitty_escape_chunks_large_payloads() {
        let bytes = vec![0u8; 9000];
        let out = kitty_graphics_escape(&bytes);
        // 9000 bytes -> 12000 base64 chars -> 3 chunks (4096, 4096, 3808)
        assert_eq!(out.matches("\x1b_G").count(), 3);
        assert!(out.starts_with("\x1b_Ga=T,f=100,m=1;"));
        assert!(out.contains("\x1b_Gm=1;"));
        assert!(out.ends_with("m=0;") || out.contains("\x1b_Gm=0;"));
        assert!(out.ends_with("\x1b\\"));
    }

    #[test]
    fn kitty_escape_empty_payload_is_valid() {
        let out = kitty_graphics_escape(b"");
        assert_eq!(out, "\x1b_Ga=T,f=100,m=0;\x1b\\");
    }

    #[test]
    fn render_artwork_falls_back_to_placeholder() {
        let lines = render_artwork(
            ArtworkMode::Kitty,
            Some(Path::new("/definitely/not/here.jpg")),
            "Song",
            "Artist",
            30,
            10,
        );
        assert!(lines.iter().any(|l| l.contains("Song")));
        let lines = render_artwork(ArtworkMode::None, None, "Song", "Artist", 30, 10);
        assert!(lines[0].starts_with('┌'));
    }
}
