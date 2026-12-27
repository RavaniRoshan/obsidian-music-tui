use obsidian_library::{collect_audio_files, scan_file, Library, Paths, TrackInput};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderImportResult {
    pub playlist_id: i64,
    pub name: String,
    pub total: usize,
    pub added: usize,
}

/// Registers a local folder, scans its audio files and imports them into a playlist.
pub fn import_folder_to_playlist(
    library: &Library,
    paths: &Paths,
    folder: &Path,
    playlist_name: Option<&str>,
    force_scan: bool,
) -> anyhow::Result<FolderImportResult> {
    let folder_path = folder.to_string_lossy().to_string();
    library.add_local_folder(&folder_path)?;
    let files = collect_audio_files(folder);
    for file in &files {
        let _ = scan_file(library, paths, file, force_scan);
    }
    library.mark_folder_scanned(&folder_path)?;
    let name = playlist_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            folder
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "Imported Folder".to_string());
    let playlist_id = library.create_playlist(&name)?;
    let mut inputs: Vec<TrackInput> = Vec::new();
    let normalized_root = obsidian_library::absolute_normalized(folder)
        .to_string_lossy()
        .to_lowercase();
    for file in &files {
        let id = obsidian_library::local_track_id(file);
        if let Some(local) = library.get_local_track(&id)? {
            let normalized_path = local.path.to_lowercase();
            if normalized_path == normalized_root
                || normalized_path.starts_with(&format!("{normalized_root}/"))
            {
                inputs.push(TrackInput {
                    video_id: local.id.clone(),
                    title: local.title.clone(),
                    artist: local.artist.clone(),
                    thumbnail_url: local.artwork_path.clone().unwrap_or_default(),
                    duration_sec: local.duration_sec,
                    ..Default::default()
                });
            }
        }
    }
    let added = library.add_tracks(playlist_id, &inputs)?;
    Ok(FolderImportResult {
        playlist_id,
        name,
        total: inputs.len(),
        added,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("obsidian-downloads")
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn imports_a_folder_of_fixtures_into_a_playlist() {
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
        let folder = base.join("My Music");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(fixture("audio/Tone One.mp3"), folder.join("one.mp3")).unwrap();
        std::fs::copy(fixture("audio/Tone Two.flac"), folder.join("two.flac")).unwrap();
        std::fs::write(folder.join("notes.txt"), b"not audio").unwrap();

        let result = import_folder_to_playlist(&library, &paths, &folder, None, false).unwrap();
        assert_eq!(result.name, "My Music");
        assert_eq!(result.total, 2);
        assert_eq!(result.added, 2);
        let playlist = library.get_playlist(result.playlist_id).unwrap().unwrap();
        assert_eq!(playlist.track_count, 2);
        let tracks = library.list_tracks(result.playlist_id).unwrap();
        assert_eq!(tracks.len(), 2);
        assert!(tracks.iter().all(|t| t.video_id.starts_with("local:")));
        assert_eq!(tracks[0].title, "Test Tone One");
        assert_eq!(tracks[1].title, "Test Tone Two");
        // folder is registered and scanned
        let folders = library.list_local_folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert!(folders[0].last_scan_at.is_some());
        assert_eq!(library.list_local_tracks().unwrap().len(), 2);
    }

    #[test]
    fn custom_playlist_name_and_skips_non_audio() {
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
        let folder = base.join("empty");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("readme.md"), b"x").unwrap();
        let result =
            import_folder_to_playlist(&library, &paths, &folder, Some("Named"), false).unwrap();
        assert_eq!(result.name, "Named");
        assert_eq!(result.total, 0);
        assert_eq!(result.added, 0);
    }
}
