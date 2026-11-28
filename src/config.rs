//! Per-document preferences, compatible with Slidown 1's Linux JSON config.
use crate::render::THEMES;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs, io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Deserialize, Serialize)]
struct Config {
    #[serde(default)]
    presentations: BTreeMap<String, String>,
    // Preserve Slidown 1's last_presentation and any future preferences.
    #[serde(flatten)]
    other: BTreeMap<String, serde_json::Value>,
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn user() -> io::Result<Self> {
        let root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No user config directory"))?;
        Ok(Self { path: root.join("slidown/config.json") })
    }

    fn read(&self) -> io::Result<Config> {
        match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(error) => Err(error),
        }
    }

    fn key(path: &Path) -> String {
        path.canonicalize().unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
    }

    pub fn theme(&self, document: &Path) -> io::Result<String> {
        let config = self.read()?;
        Ok(config.presentations.get(&Self::key(document))
            .filter(|theme| THEMES.contains(&theme.as_str()))
            .cloned()
            .unwrap_or_else(|| "white".into()))
    }

    pub fn save_theme(&self, document: &Path, theme: &str) -> io::Result<()> {
        if !THEMES.contains(&theme) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Unknown theme"));
        }
        // Reload on each write so different windows do not overwrite each
        // other's document preferences. Invalid JSON is never overwritten.
        let mut config = self.read()?;
        config.presentations.insert(Self::key(document), theme.into());
        let parent = self.path.parent().ok_or_else(|| io::Error::other("Missing config directory"))?;
        fs::create_dir_all(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temporary, &config).map_err(io::Error::other)?;
        temporary.write_all(b"\n")?;
        temporary.as_file().sync_all()?;
        temporary.persist(&self.path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_independent_and_survive_reopening() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("slidown/config.json") };
        let a = temp.path().join("a.md");
        let b = temp.path().join("b.md");
        assert_eq!(store.theme(&a).unwrap(), "white");
        store.save_theme(&a, "night").unwrap();
        store.save_theme(&b, "solarized").unwrap();
        let reopened = Store { path: store.path.clone() };
        assert_eq!(reopened.theme(&a).unwrap(), "night");
        assert_eq!(reopened.theme(&b).unwrap(), "solarized");
    }

    #[test]
    fn legacy_and_unknown_settings_are_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let a = temp.path().join("a.md");
        let key = Store::key(&a);
        let original = serde_json::json!({
            "last_presentation": "/tmp/legacy.md",
            "presentations": { (key): "black" },
            "future": {"setting": true}
        });
        fs::write(&store.path, serde_json::to_vec(&original).unwrap()).unwrap();
        assert_eq!(store.theme(&a).unwrap(), "black");
        store.save_theme(&a, "sky").unwrap();
        let actual: serde_json::Value = serde_json::from_slice(&fs::read(&store.path).unwrap()).unwrap();
        assert_eq!(actual["last_presentation"], original["last_presentation"]);
        assert_eq!(actual["future"], original["future"]);
        assert_eq!(store.theme(&a).unwrap(), "sky");
    }

    #[test]
    fn broken_configuration_is_not_destroyed() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        fs::write(&store.path, b"not JSON").unwrap();
        let document = temp.path().join("a.md");
        assert!(store.theme(&document).is_err());
        assert!(store.save_theme(&document, "black").is_err());
        assert_eq!(fs::read(&store.path).unwrap(), b"not JSON");
    }

    #[test]
    fn unknown_theme_falls_back_to_white() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("a.md");
        let key = Store::key(&document);
        fs::write(&store.path, serde_json::to_vec(&serde_json::json!({
            "presentations": { (key): "nonexistent" }
        })).unwrap()).unwrap();
        assert_eq!(store.theme(&document).unwrap(), "white");
        assert!(store.save_theme(&document, "nonexistent").is_err());
    }
}
