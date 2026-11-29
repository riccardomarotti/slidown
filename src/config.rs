//! Per-document preferences, compatible with Slidown 1's Linux JSON config.
use crate::themes;
const MAX_RECENT: usize = 10;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs, io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct WindowState {
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self { width: 1100, height: 700, maximized: false }
    }
}

impl WindowState {
    fn validated(mut self) -> Self {
        let defaults = Self::default();
        if !(320..=16384).contains(&self.width) { self.width = defaults.width; }
        if !(240..=16384).contains(&self.height) { self.height = defaults.height; }
        self
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Config {
    #[serde(default)]
    presentations: BTreeMap<String, String>,
    // Use the original Slidown 1 field name and preserve unknown preferences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_presentation: Option<PathBuf>,
    #[serde(default)]
    recent_documents: Vec<PathBuf>,
    #[serde(default)]
    window: WindowState,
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
            .filter(|theme| themes::valid_selection(theme))
            .cloned()
            .unwrap_or_else(|| themes::DOCUMENT.into()))
    }

    /// Ignore a missing, non-local or no-longer-existing last document.
    pub fn last_document(&self) -> io::Result<Option<PathBuf>> {
        Ok(self.read()?.last_presentation
            .filter(|path| path.is_absolute() && path.is_file()))
    }

    pub fn recent_documents(&self) -> io::Result<Vec<PathBuf>> {
        let config = self.read()?;
        let mut recent = Vec::new();
        for path in config.last_presentation.into_iter().chain(config.recent_documents) {
            if path.is_absolute() && path.is_file() && !recent.contains(&path) {
                recent.push(path);
                if recent.len() == MAX_RECENT {
                    break;
                }
            }
        }
        Ok(recent)
    }

    pub fn remember_document(&self, document: &Path) -> io::Result<()> {
        let document = document.canonicalize()?;
        if !document.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Not a presentation file"));
        }
        let mut config = self.read()?;
        let previous = config.last_presentation.replace(document.clone());
        let mut recent = vec![document];
        for path in previous.into_iter().chain(config.recent_documents) {
            if recent.len() >= MAX_RECENT {
                break;
            }
            if path.is_absolute() && path.is_file() && !recent.contains(&path) {
                recent.push(path);
            }
        }
        config.recent_documents = recent;
        self.write(&config)
    }

    pub fn window_state(&self) -> io::Result<WindowState> {
        Ok(self.read()?.window.validated())
    }

    pub fn save_window_state(&self, window: WindowState) -> io::Result<()> {
        let mut config = self.read()?;
        config.window = window.validated();
        self.write(&config)
    }

    pub fn save_theme(&self, document: &Path, theme: &str) -> io::Result<()> {
        if !themes::valid_selection(theme) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Unknown theme"));
        }
        // Reload on each write so different windows do not overwrite each
        // other's document preferences. Invalid JSON is never overwritten.
        let mut config = self.read()?;
        config.presentations.insert(Self::key(document), theme.into());
        self.write(&config)
    }

    fn write(&self, config: &Config) -> io::Result<()> {
        let parent = self.path.parent().ok_or_else(|| io::Error::other("Missing config directory"))?;
        fs::create_dir_all(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temporary, config).map_err(io::Error::other)?;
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
        assert_eq!(store.theme(&a).unwrap(), themes::DOCUMENT);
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
    fn unknown_theme_falls_back_to_document() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("a.md");
        let key = Store::key(&document);
        fs::write(&store.path, serde_json::to_vec(&serde_json::json!({
            "presentations": { (key): "nonexistent" }
        })).unwrap()).unwrap();
        assert_eq!(store.theme(&document).unwrap(), themes::DOCUMENT);
        assert!(store.save_theme(&document, "nonexistent").is_err());
    }

    #[test]
    fn last_document_is_restored_and_missing_file_is_ignored() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("last.md");
        assert_eq!(store.last_document().unwrap(), None);
        fs::write(&document, "# Last").unwrap();
        store.remember_document(&document).unwrap();
        assert_eq!(store.last_document().unwrap(), Some(document.canonicalize().unwrap()));
        fs::remove_file(&document).unwrap();
        assert_eq!(store.last_document().unwrap(), None);
    }

    #[test]
    fn window_size_and_maximized_state_survive_other_settings() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("deck.md");
        fs::write(&document, "# Deck").unwrap();
        let window = WindowState { width: 1440, height: 810, maximized: true };
        assert_eq!(store.window_state().unwrap(), WindowState::default());
        store.remember_document(&document).unwrap();
        store.save_window_state(window).unwrap();
        store.save_theme(&document, "black").unwrap();
        assert_eq!(store.window_state().unwrap(), window);
        assert_eq!(store.last_document().unwrap(), Some(document.canonicalize().unwrap()));
        assert_eq!(store.theme(&document).unwrap(), "black");
    }

    #[test]
    fn invalid_window_dimensions_use_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        fs::write(&store.path, br#"{"window":{"width":-1,"height":999999,"maximized":true}}"#).unwrap();
        assert_eq!(store.window_state().unwrap(), WindowState {
            maximized: true, ..WindowState::default()
        });
    }

    #[test]
    fn legacy_last_presentation_is_readable() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("legacy.md");
        fs::write(&document, "# Legacy").unwrap();
        fs::write(&store.path, serde_json::to_vec(&serde_json::json!({
            "last_presentation": document
        })).unwrap()).unwrap();
        assert_eq!(store.last_document().unwrap(), Some(document));
        assert_eq!(store.window_state().unwrap(), WindowState::default());
    }

    #[test]
    fn recent_documents_are_ordered_unique_bounded_and_skip_missing_files() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let documents: Vec<_> = (0..12).map(|n| temp.path().join(format!("{n}.md"))).collect();
        for path in &documents {
            fs::write(path, "# Deck").unwrap();
            store.remember_document(path).unwrap();
        }
        let recent = store.recent_documents().unwrap();
        assert_eq!(recent.len(), 10);
        assert_eq!(recent[0], documents[11]);
        assert_eq!(recent[9], documents[2]);
        store.remember_document(&documents[5]).unwrap();
        let recent = store.recent_documents().unwrap();
        assert_eq!(recent[0], documents[5]);
        assert_eq!(recent.len(), 10);
        assert_eq!(recent.iter().filter(|p| *p == &documents[5]).count(), 1);
        fs::remove_file(&documents[5]).unwrap();
        assert_eq!(store.recent_documents().unwrap().len(), 9);
        assert_eq!(store.recent_documents().unwrap()[0], documents[11]);
    }

    #[test]
    fn legacy_last_document_appears_in_recent_menu() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("old.md");
        fs::write(&document, "# Legacy").unwrap();
        fs::write(&store.path, serde_json::to_vec(&serde_json::json!({
            "last_presentation": document
        })).unwrap()).unwrap();
        assert_eq!(store.recent_documents().unwrap(), vec![document]);
    }

    #[test]
    fn custom_and_document_theme_selections_are_persisted() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { path: temp.path().join("config.json") };
        let document = temp.path().join("deck.md");
        store.save_theme(&document, "custom:company").unwrap();
        assert_eq!(store.theme(&document).unwrap(), "custom:company");
        store.save_theme(&document, themes::DOCUMENT).unwrap();
        assert_eq!(store.theme(&document).unwrap(), themes::DOCUMENT);
        assert!(store.save_theme(&document, "custom:../outside").is_err());
    }
}
