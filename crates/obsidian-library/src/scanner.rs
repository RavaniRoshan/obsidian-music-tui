use crate::db::{now_ms, Library};
use crate::paths::Paths;
use anyhow::{Context, Result};
use lofty::prelude::*;
use obsidian_core::LocalTrack;
use sha1::{Digest, Sha1};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

pub const AUDIO_EXTENSIONS: [&str; 8] = ["mp3", "m4a", "flac", "ogg", "opus", "wav", "aac", "webm"];

pub fn is_audio_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

/// Lexically normalizes a path (like Node's `path.resolve` without symlink resolution).
pub fn absolute_normalized(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn sha1_hex(input: &[u8]) -> String {
    let digest = Sha1::digest(input);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Stable local track id matching the Windows/Android app: `local:` + SHA-1 of the lowercased,
/// slash-normalized absolute path.
pub fn local_track_id(file_path: &Path) -> String {
    let normalized = absolute_normalized(file_path)
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "/");
    format!("local:{}", sha1_hex(normalized.as_bytes()))
}

pub fn collect_audio_files(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.')
        })
        .flatten()
        .filter(|entry| entry.file_type().is_file() && is_audio_extension(entry.path()))
        .map(|entry| entry.path().to_path_buf())
        .collect();
    out.sort();
    out
}

#[derive(Debug, Clone, Default)]
pub struct ScanProgress {
    pub folder: String,
    pub current: usize,
    pub total: usize,
    pub file: String,
    pub added: usize,
    pub skipped: usize,
    pub errors: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanResult {
    pub total: usize,
    pub added: usize,
    pub skipped: usize,
    pub removed: usize,
    pub errors: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ScanFileOutcome {
    pub added: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct RawMetadata {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    duration_sec: Option<f64>,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    year: Option<String>,
    genre: Option<String>,
    picture: Option<(Vec<u8>, String)>,
}

fn mime_extension(mime: &str) -> &'static str {
    match mime.to_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/png" => ".png",
        "image/webp" => ".webp",
        "image/gif" => ".gif",
        "image/bmp" => ".bmp",
        _ => ".jpg",
    }
}

fn clean(value: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn read_tags_lofty(path: &Path) -> Result<RawMetadata> {
    let tagged = lofty::read_from_path(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let properties = tagged.properties();
    let duration = properties.duration().as_secs_f64();
    let mut meta = RawMetadata {
        duration_sec: if duration.is_finite() && duration > 0.0 {
            Some(duration)
        } else {
            None
        },
        ..Default::default()
    };
    if let Some(tag) = tag {
        meta.title = clean(tag.title());
        meta.artist = clean(tag.artist());
        meta.album = clean(tag.album());
        meta.genre = clean(tag.genre());
        meta.track_no = tag.track().map(|v| v as i64);
        meta.disc_no = tag.disk().map(|v| v as i64);
        meta.year = tag.date().map(|d| d.year.to_string());
        if let Some(pic) = tag.pictures().first() {
            let data = pic.data();
            if !data.is_empty() {
                let mime = pic
                    .mime_type()
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_else(|| "image/jpeg".to_string());
                meta.picture = Some((data.to_vec(), mime));
            }
        }
    }
    Ok(meta)
}

fn parse_leading_number(value: &str) -> Option<i64> {
    value
        .trim()
        .split(['/', '-'])
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
}

fn read_tags_ffprobe(path: &Path) -> Result<RawMetadata> {
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .with_context(|| "failed to run ffprobe")?;
    if !output.status.success() {
        anyhow::bail!("ffprobe exited with {}", output.status);
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let tags = value.pointer("/format/tags");
    let get = |key: &str| -> Option<String> {
        tags.and_then(|t| t.get(key))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let duration = value
        .pointer("/format/duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| value.pointer("/format/duration").and_then(|v| v.as_f64()));
    let date = get("date").or_else(|| get("year"));
    let year = date.map(|d| d[..d.len().min(4)].to_string());
    Ok(RawMetadata {
        title: get("title"),
        artist: get("artist"),
        album: get("album"),
        album_artist: get("album_artist").or_else(|| get("albumArtist")),
        duration_sec: duration.filter(|d| d.is_finite() && *d > 0.0),
        track_no: get("track").and_then(|v| parse_leading_number(&v)),
        disc_no: get("disc").and_then(|v| parse_leading_number(&v)),
        year,
        genre: get("genre"),
        picture: None,
    })
}

fn read_metadata(path: &Path) -> Result<RawMetadata> {
    match read_tags_lofty(path) {
        Ok(meta) => Ok(meta),
        Err(lofty_err) => read_tags_ffprobe(path)
            .map_err(|ffprobe_err| anyhow::anyhow!("{lofty_err}; ffprobe fallback: {ffprobe_err}")),
    }
}

/// Scans one audio file, extracting tags + embedded cover art. Returns `added == false` when the
/// file is unchanged and already indexed.
pub fn scan_file(
    library: &Library,
    paths: &Paths,
    file_path: &Path,
    force: bool,
) -> ScanFileOutcome {
    let stat = match std::fs::metadata(file_path) {
        Ok(stat) => stat,
        Err(err) => {
            return ScanFileOutcome {
                added: false,
                error: Some(format!("stat failed: {err}")),
            };
        }
    };
    let id = local_track_id(file_path);
    let existing = library.get_local_track(&id).ok().flatten();
    let mtime_ms = stat
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let file_size = stat.len() as i64;
    if !force {
        if let Some(existing) = &existing {
            if existing.mtime_ms == mtime_ms && existing.file_size == file_size {
                return ScanFileOutcome {
                    added: false,
                    error: None,
                };
            }
        }
    }
    let meta = match read_metadata(file_path) {
        Ok(meta) => meta,
        Err(err) => {
            return ScanFileOutcome {
                added: false,
                error: Some(err.to_string()),
            };
        }
    };

    let abs_path = absolute_normalized(file_path);
    let mut artwork_path: Option<String> = None;
    if let Some((data, mime)) = &meta.picture {
        let ext = mime_extension(mime);
        let art_hash = sha1_hex(id.trim_start_matches("local:").as_bytes());
        let art_name = format!(
            "{}.{}",
            &art_hash[..20.min(art_hash.len())],
            ext.trim_start_matches('.')
        );
        let art_path = paths.artwork_dir().join(art_name);
        let needs_write = !art_path.exists()
            || existing
                .as_ref()
                .and_then(|e| e.artwork_path.as_deref())
                .map(|p| p != art_path.to_string_lossy())
                .unwrap_or(true);
        if needs_write {
            let _ = std::fs::create_dir_all(paths.artwork_dir());
            if let Err(err) = std::fs::write(&art_path, data) {
                let _ = std::io::stderr().write_all(
                    format!(
                        "warning: cover extraction failed for {}: {err}\n",
                        file_path.display()
                    )
                    .as_bytes(),
                );
            } else {
                artwork_path = Some(art_path.to_string_lossy().to_string());
            }
        } else {
            artwork_path = Some(art_path.to_string_lossy().to_string());
        }
    }

    let title = meta
        .title
        .clone()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            file_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        });
    let artist = meta
        .artist
        .clone()
        .filter(|a| !a.is_empty())
        .or_else(|| meta.album_artist.clone().filter(|a| !a.is_empty()))
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let track = LocalTrack {
        id: id.clone(),
        path: abs_path.to_string_lossy().to_string(),
        title,
        artist,
        album: meta.album.clone(),
        album_artist: meta.album_artist.clone(),
        duration_sec: meta.duration_sec,
        track_no: meta.track_no,
        disc_no: meta.disc_no,
        year: meta.year.clone(),
        genre: meta.genre.clone(),
        artwork_path,
        file_size,
        mtime_ms,
        added_at: existing.map(|e| e.added_at).unwrap_or_else(now_ms),
    };
    match library.upsert_local_track(&track) {
        Ok(()) => ScanFileOutcome {
            added: true,
            error: None,
        },
        Err(err) => ScanFileOutcome {
            added: false,
            error: Some(err.to_string()),
        },
    }
}

/// Scans all configured local folders, then removes tracks that are no longer under any folder.
pub fn scan_all_folders(
    library: &Library,
    paths: &Paths,
    on_progress: &mut dyn FnMut(ScanProgress),
    force: bool,
) -> Result<ScanResult> {
    let folders = library.list_local_folders()?;
    let mut result = ScanResult::default();
    for folder in &folders {
        let files = collect_audio_files(Path::new(&folder.path));
        let mut added = 0usize;
        let mut skipped = 0usize;
        let mut errors = 0usize;
        for (i, file) in files.iter().enumerate() {
            on_progress(ScanProgress {
                folder: folder.path.clone(),
                current: i + 1,
                total: files.len(),
                file: file
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                added,
                skipped,
                errors,
            });
            let outcome = scan_file(library, paths, file, force);
            if outcome.error.is_some() {
                errors += 1;
            } else if outcome.added {
                added += 1;
            } else {
                skipped += 1;
            }
        }
        library.mark_folder_scanned(&folder.path)?;
        result.total += files.len();
        result.added += added;
        result.skipped += skipped;
        result.errors += errors;
    }
    let folder_paths: Vec<String> = folders.iter().map(|f| f.path.clone()).collect();
    result.removed = library.delete_local_tracks_not_under(&folder_paths)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Library;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("audio")
            .join(name)
    }

    fn test_ctx() -> (tempfile::TempDir, Library, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let paths = Paths::new(
            base.join("config"),
            base.join("data"),
            base.join("cache"),
            base.join("downloads"),
        );
        paths.ensure().unwrap();
        let library = Library::open(paths.db_file()).unwrap();
        (dir, library, paths)
    }

    #[test]
    fn local_track_id_matches_sha1_of_lowercased_path() {
        // sha1("/music/tone one.mp3")
        let id = local_track_id(Path::new("/music/Tone One.mp3"));
        assert!(id.starts_with("local:"));
        assert_eq!(id.len(), 6 + 40);
        let id_lower = local_track_id(Path::new("/music/tone one.mp3"));
        assert_eq!(id, id_lower);
        // known SHA-1 of the lowercase string
        assert_eq!(id, format!("local:{}", sha1_hex(b"/music/tone one.mp3")));
    }

    #[test]
    fn absolute_normalized_cleans_components() {
        assert_eq!(
            absolute_normalized(Path::new("/a/b/../c/./d")),
            PathBuf::from("/a/c/d")
        );
    }

    #[test]
    fn audio_extensions_cover_spec_list() {
        for ext in ["mp3", "m4a", "flac", "ogg", "opus", "wav", "aac", "webm"] {
            assert!(is_audio_extension(Path::new(&format!("song.{ext}"))));
            assert!(is_audio_extension(Path::new(&format!(
                "song.{}",
                ext.to_uppercase()
            ))));
        }
        assert!(!is_audio_extension(Path::new("lyrics.lrc")));
        assert!(!is_audio_extension(Path::new("README")));
    }

    #[test]
    fn collect_audio_files_skips_hidden_and_non_audio() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.mp3"), b"x").unwrap();
        std::fs::write(root.join("b.txt"), b"x").unwrap();
        std::fs::write(root.join("sub/c.flac"), b"x").unwrap();
        std::fs::write(root.join(".hidden/d.mp3"), b"x").unwrap();
        std::fs::write(root.join(".hidden.mp3"), b"x").unwrap();
        let files = collect_audio_files(root);
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["a.mp3", "c.flac"]);
    }

    #[test]
    fn scan_file_extracts_tags_duration_and_artwork() {
        let (_dir, library, paths) = test_ctx();
        let file = fixture("Tone One.mp3");
        let outcome = scan_file(&library, &paths, &file, false);
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.added);
        let tracks = library.list_local_tracks().unwrap();
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        assert_eq!(t.title, "Test Tone One");
        assert_eq!(t.artist, "Obsidian Test");
        assert_eq!(t.album.as_deref(), Some("Fixtures"));
        assert_eq!(t.track_no, Some(1));
        assert_eq!(t.year.as_deref(), Some("2026"));
        assert!(t.duration_sec.unwrap() > 1.0);
        assert!(t.artwork_path.as_ref().unwrap().ends_with(".png"));
        assert!(Path::new(t.artwork_path.as_ref().unwrap()).exists());
    }

    #[test]
    fn scan_file_skips_unchanged_and_rescans_when_forced() {
        let (_dir, library, paths) = test_ctx();
        let file = fixture("Tone Two.flac");
        let first = scan_file(&library, &paths, &file, false);
        assert!(first.added);
        let second = scan_file(&library, &paths, &file, false);
        assert!(!second.added);
        assert!(second.error.is_none());
        let third = scan_file(&library, &paths, &file, true);
        assert!(third.added);
        let t = &library.list_local_tracks().unwrap()[0];
        assert_eq!(t.title, "Test Tone Two");
        assert_eq!(t.track_no, Some(2));
    }

    #[test]
    fn scan_all_folders_reports_progress_and_removes_stale_tracks() {
        let (_dir, library, paths) = test_ctx();
        let root = tempfile::tempdir().unwrap();
        let root_path = root.path().to_string_lossy().to_string();
        library.add_local_folder(&root_path).unwrap();
        std::fs::copy(fixture("Tone One.mp3"), root.path().join("one.mp3")).unwrap();
        let mut progress = Vec::new();
        let result = scan_all_folders(&library, &paths, &mut |p| progress.push(p), false).unwrap();
        assert_eq!(result.total, 1);
        assert_eq!(result.added, 1);
        assert_eq!(result.skipped, 0);
        assert_eq!(result.errors, 0);
        assert_eq!(progress.len(), 1);
        assert_eq!(progress[0].current, 1);
        assert_eq!(progress[0].total, 1);
        assert_eq!(progress[0].file, "one.mp3");
        let folders = library.list_local_folders().unwrap();
        assert!(folders[0].last_scan_at.is_some());

        // Removing the folder and rescanning deletes its tracks.
        library.remove_local_folder(&root_path).unwrap();
        let mut noop = |_p: ScanProgress| {};
        let result2 = scan_all_folders(&library, &paths, &mut noop, false).unwrap();
        assert_eq!(result2.removed, 1);
        assert!(library.list_local_tracks().unwrap().is_empty());
    }

    #[test]
    fn scan_file_reports_error_for_missing_file() {
        let (_dir, library, paths) = test_ctx();
        let outcome = scan_file(
            &library,
            &paths,
            Path::new("/definitely/missing.mp3"),
            false,
        );
        assert!(!outcome.added);
        assert!(outcome.error.unwrap().contains("stat failed"));
    }
}
