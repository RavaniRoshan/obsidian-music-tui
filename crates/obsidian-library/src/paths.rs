use std::path::{Path, PathBuf};

/// XDG-compatible application paths (spec §14.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub downloads_dir: PathBuf,
}

fn env_or(name: &str, fallback: impl FnOnce() -> PathBuf) -> PathBuf {
    match std::env::var_os(name) {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => fallback(),
    }
}

fn home_dir() -> PathBuf {
    env_or("HOME", || PathBuf::from("."))
}

pub fn default_downloads_dir_for_home(home: &Path) -> PathBuf {
    home.join("Music").join("Obsidian")
}

/// Detects WSL from `/proc/version` style text.
pub fn detect_wsl_from_proc_version(version: &str) -> bool {
    version.to_lowercase().contains("microsoft")
}

pub fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/version")
        .map(|v| detect_wsl_from_proc_version(&v))
        .unwrap_or(false)
}

/// Best-effort WSL Windows Music folder candidate (`/mnt/c/Users/<user>/Music`).
pub fn wsl_music_candidate() -> Option<PathBuf> {
    if !is_wsl() {
        return None;
    }
    if let Ok(user) = std::env::var("USER") {
        let candidate = PathBuf::from("/mnt/c/Users").join(user).join("Music");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Ok(entries) = std::fs::read_dir("/mnt/c/Users") {
        for entry in entries.flatten() {
            let candidate = entry.path().join("Music");
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

impl Paths {
    pub fn new(
        config_dir: impl Into<PathBuf>,
        data_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        downloads_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
            cache_dir: cache_dir.into(),
            downloads_dir: downloads_dir.into(),
        }
    }

    /// Resolves the XDG paths, honouring test overrides:
    /// `OBSIDIAN_CONFIG_DIR`, `OBSIDIAN_DATA_DIR`, `OBSIDIAN_CACHE_DIR`,
    /// `OBSIDIAN_DOWNLOADS_DIR`, then `XDG_*`, then the spec defaults.
    pub fn from_env() -> Self {
        let home = home_dir();
        let config_dir = env_or("OBSIDIAN_CONFIG_DIR", || {
            env_or("XDG_CONFIG_HOME", || home.join(".config")).join("obsidian-music-tui")
        });
        let data_dir = env_or("OBSIDIAN_DATA_DIR", || {
            env_or("XDG_DATA_HOME", || home.join(".local").join("share")).join("obsidian-music-tui")
        });
        let cache_dir = env_or("OBSIDIAN_CACHE_DIR", || {
            env_or("XDG_CACHE_HOME", || home.join(".cache")).join("obsidian-music-tui")
        });
        let downloads_dir = env_or("OBSIDIAN_DOWNLOADS_DIR", || {
            default_downloads_dir_for_home(&home)
        });
        Self {
            config_dir,
            data_dir,
            cache_dir,
            downloads_dir,
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn db_file(&self) -> PathBuf {
        self.data_dir.join("obsidian.db")
    }

    pub fn artwork_dir(&self) -> PathBuf {
        self.cache_dir.join("artwork")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.data_dir.join("instance.sock")
    }

    pub fn queue_checkpoint_file(&self) -> PathBuf {
        self.data_dir.join("queue_checkpoint.json")
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        std::fs::create_dir_all(self.artwork_dir())?;
        std::fs::create_dir_all(&self.downloads_dir)?;
        Ok(())
    }
}

impl Default for Paths {
    fn default() -> Self {
        Self::from_env()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_settings_db_and_artwork_paths() {
        let paths = Paths::new("/cfg", "/data", "/cache", "/music");
        assert_eq!(paths.settings_file(), PathBuf::from("/cfg/settings.json"));
        assert_eq!(paths.db_file(), PathBuf::from("/data/obsidian.db"));
        assert_eq!(paths.artwork_dir(), PathBuf::from("/cache/artwork"));
        assert_eq!(paths.downloads_dir, PathBuf::from("/music"));
    }

    #[test]
    fn creates_all_directories() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let paths = Paths::new(
            base.join("cfg"),
            base.join("data"),
            base.join("cache"),
            base.join("downloads"),
        );
        paths.ensure().unwrap();
        assert!(paths.config_dir.is_dir());
        assert!(paths.data_dir.is_dir());
        assert!(paths.cache_dir.is_dir());
        assert!(paths.artwork_dir().is_dir());
        assert!(paths.downloads_dir.is_dir());
    }

    #[test]
    fn detects_wsl_from_proc_version_text() {
        assert!(detect_wsl_from_proc_version(
            "Linux version 6.18.58.1-microsoft-standard-WSL2 (root@host)"
        ));
        assert!(!detect_wsl_from_proc_version(
            "Linux version 6.8.0-45-generic (buildd@lcy02)"
        ));
    }

    #[test]
    fn default_downloads_dir_is_music_obsidian() {
        assert_eq!(
            default_downloads_dir_for_home(Path::new("/home/ada")),
            PathBuf::from("/home/ada/Music/Obsidian")
        );
    }
}
