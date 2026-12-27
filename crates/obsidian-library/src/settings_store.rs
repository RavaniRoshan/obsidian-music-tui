use obsidian_core::{Settings, SettingsError};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SettingsStoreError {
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error("settings I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("settings JSON error: {0}")]
    Json(String),
}

/// Persists `Settings` as `settings.json` with `0600` permissions (spec §13).
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
    settings: Settings,
}

impl SettingsStore {
    /// Loads settings from `path`. A missing file yields defaults (not yet written).
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, SettingsStoreError> {
        let path = path.into();
        let settings = if path.exists() {
            let text = fs::read_to_string(&path)?;
            Settings::from_json_str(&text).map_err(|e| match e {
                SettingsError::Json(_) => SettingsStoreError::Json(e.to_string()),
                other => SettingsStoreError::Settings(other),
            })?
        } else {
            Settings::default()
        };
        Ok(Self { path, settings })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn get_all(&self) -> &Settings {
        &self.settings
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.settings.get(key)
    }

    pub fn set(&mut self, key: &str, value: Value) -> Result<(), SettingsStoreError> {
        self.settings.set(key, value)?;
        self.save()?;
        Ok(())
    }

    pub fn set_many(&mut self, entries: &[(String, Value)]) -> Result<(), SettingsStoreError> {
        self.settings.set_many(entries)?;
        self.save()?;
        Ok(())
    }

    pub fn reset(&mut self) -> Result<(), SettingsStoreError> {
        self.settings.reset();
        self.save()?;
        Ok(())
    }

    pub fn reload(&mut self) -> Result<(), SettingsStoreError> {
        let text = fs::read_to_string(&self.path)?;
        self.settings =
            Settings::from_json_str(&text).map_err(|e| SettingsStoreError::Json(e.to_string()))?;
        Ok(())
    }

    pub fn save(&self) -> Result<(), SettingsStoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let json = self.settings.to_json_pretty();
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(json.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_file_loads_defaults_without_creating_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = SettingsStore::load(&path).unwrap();
        assert!(!path.exists());
        assert!(store.get_all().bool("jiosaavn_enabled"));
    }

    #[test]
    fn set_validates_and_persists_json_with_0600_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut store = SettingsStore::load(&path).unwrap();
        store.set("playback_speed", json!(1.25)).unwrap();
        assert!(path.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let reloaded = SettingsStore::load(&path).unwrap();
        assert_eq!(reloaded.get_all().f64("playback_speed"), 1.25);
    }

    #[test]
    fn invalid_setting_does_not_modify_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut store = SettingsStore::load(&path).unwrap();
        store.set("playback_speed", json!(1.5)).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        let err = store.set("not_a_key", json!(1)).unwrap_err();
        assert!(matches!(
            err,
            SettingsStoreError::Settings(SettingsError::UnknownKey(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn set_many_persists_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut store = SettingsStore::load(&path).unwrap();
        let entries = vec![
            ("playback_speed".to_string(), json!(0.75)),
            ("crossfade_duration".to_string(), json!(3)),
        ];
        store.set_many(&entries).unwrap();
        let reloaded = SettingsStore::load(&path).unwrap();
        assert_eq!(reloaded.get_all().f64("playback_speed"), 0.75);
        assert_eq!(reloaded.get_all().i64("crossfade_duration"), 3);
    }

    #[test]
    fn malformed_json_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, b"{not json").unwrap();
        let err = SettingsStore::load(&path).unwrap_err();
        assert!(matches!(err, SettingsStoreError::Json(_)));
    }

    #[test]
    fn reset_restores_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut store = SettingsStore::load(&path).unwrap();
        store.set("playback_speed", json!(2.0)).unwrap();
        store.reset().unwrap();
        assert_eq!(store.get_all().f64("playback_speed"), 1.0);
    }
}
