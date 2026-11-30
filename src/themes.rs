//! User-installed Reveal.js CSS themes. A theme ID is stable across sessions;
//! the document itself can also select a theme through Pandoc's YAML metadata.
use std::{
    env, fs, io::{self, Write},
    path::{Path, PathBuf},
};

pub const DOCUMENT: &str = "document";
pub const BUILTIN: &[&str] = &[
    "white", "black", "league", "beige", "sky", "night", "serif", "simple",
    "solarized", "blood", "moon", "dracula", "black-contrast", "white-contrast",
];
const CUSTOM_PREFIX: &str = "custom:";

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 80 &&
        name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn custom_name(id: &str) -> Option<&str> {
    id.strip_prefix(CUSTOM_PREFIX).filter(|name| valid_name(name))
}

pub fn valid_selection(id: &str) -> bool {
    id == DOCUMENT || BUILTIN.contains(&id) || custom_name(id).is_some()
}

pub fn label(id: &str) -> String {
    if id == DOCUMENT {
        "Document (YAML)".into()
    } else if let Some(name) = custom_name(id) {
        format!("Custom: {name}")
    } else {
        id.into()
    }
}

pub fn selection_from_label(label: &str) -> String {
    if label == "Document (YAML)" {
        DOCUMENT.into()
    } else if let Some(name) = label.strip_prefix("Custom: ") {
        format!("{CUSTOM_PREFIX}{name}")
    } else {
        label.into()
    }
}

pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn user() -> io::Result<Self> {
        let root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No user config directory"))?;
        Ok(Self::new(root.join("slidown/themes")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn ensure_directory(&self) -> io::Result<()> {
        fs::create_dir_all(&self.root)
    }

    pub fn path(&self, id: &str) -> io::Result<PathBuf> {
        let name = custom_name(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Select a custom CSS theme"))?;
        Ok(self.root.join(format!("{name}.css")))
    }

    /// Suggest an unused filename without changing the theme library.
    /// The actual save still uses persist_noclobber to handle races.
    pub fn available_name(&self, preferred: &str) -> io::Result<String> {
        if !valid_name(preferred) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid theme name"));
        }
        for number in 1..=10_000 {
            let name = if number == 1 {
                preferred.to_owned()
            } else {
                let suffix = format!("-{number}");
                // Theme names are ASCII, so slicing at this boundary is safe.
                let stem = &preferred[..preferred.len().min(80 - suffix.len())];
                format!("{stem}{suffix}")
            };
            let path = self.path(&format!("{CUSTOM_PREFIX}{name}"))?;
            match fs::symlink_metadata(path) {
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(name),
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "Could not find a free theme name"))
    }

    pub fn selections(&self) -> io::Result<Vec<String>> {
        let mut selections = default_selections();
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(selections),
            Err(error) => return Err(error),
        };
        let mut custom = Vec::new();
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("css") || !path.is_file() {
                continue;
            }
            if let Some(name) = path.file_stem().and_then(|s| s.to_str()).filter(|name| valid_name(name)) {
                custom.push(format!("{CUSTOM_PREFIX}{name}"));
            }
        }
        custom.sort();
        selections.extend(custom);
        Ok(selections)
    }

    /// Import plain CSS without changing its references.
    pub fn import(&self, source: &Path) -> io::Result<String> {
        self.import_inner(source, false)
    }

    /// Import a theme while resolving local resources beside the original CSS.
    pub fn import_portable(&self, source: &Path) -> io::Result<String> {
        self.import_inner(source, true)
    }

    fn import_inner(&self, source: &Path, embed: bool) -> io::Result<String> {
        if !source.extension().and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("css")) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Choose a CSS file"));
        }
        let name = source.file_stem().and_then(|s| s.to_str()).filter(|name| valid_name(name))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput,
                "Theme names must contain only ASCII letters, numbers, hyphens or underscores (1–80 characters)"))?;
        let id = format!("{CUSTOM_PREFIX}{name}");
        let css = fs::read_to_string(source)?;
        let css = if embed {
            let root = source.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            crate::portable::pack(&css, root)?
        } else { css };
        self.ensure_directory()?;
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        file.write_all(css.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(self.path(&id)?).map_err(|err| err.error)?;
        Ok(id)
    }

    pub fn load_css(&self, id: &str) -> io::Result<String> {
        fs::read_to_string(self.path(id)?)
    }

    /// Save a new theme without clobbering another file, or replace an
    /// existing theme only if its contents still match the opened version.
    pub fn save_css(&self, id: &str, css: &str, expected: Option<&str>) -> io::Result<()> {
        let path = self.path(id)?;
        self.ensure_directory()?;
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        file.write_all(css.as_bytes())?;
        file.as_file().sync_all()?;
        if let Some(expected) = expected {
            if fs::read_to_string(&path)? != expected {
                return Err(io::Error::other("Theme changed on disk; reopen the editor or save under another name"));
            }
            file.persist(path).map_err(|error| error.error)?;
        } else {
            file.persist_noclobber(path).map_err(|error| error.error)?;
        }
        Ok(())
    }

    pub fn export(&self, id: &str, destination: &Path) -> io::Result<()> {
        let css = fs::read(self.path(id)?)?;
        self.write_export(&css, destination)
    }

    pub fn export_portable(&self, id: &str, destination: &Path) -> io::Result<()> {
        let source = self.path(id)?;
        // Export is a copy, never replace the installed theme (even when the
        // file chooser points back to the library).
        if source.canonicalize().ok().is_some_and(|path|
            destination.canonicalize().ok().as_ref() == Some(&path)) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Choose a destination outside the original theme file"));
        }
        let css = crate::portable::pack(&self.load_css(id)?, &self.root)?;
        self.write_export(css.as_bytes(), destination)
    }

    fn write_export(&self, css: &[u8], destination: &Path) -> io::Result<()> {
        let parent = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(css)?;
        file.as_file().sync_all()?;
        file.persist(destination).map_err(|err| err.error)?;
        Ok(())
    }
}

pub fn default_selections() -> Vec<String> {
    std::iter::once(DOCUMENT).chain(BUILTIN.iter().copied()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_ids_are_safe_and_distinct_from_builtins() {
        assert_eq!(custom_name("custom:white"), Some("white"));
        for id in ["custom:", "custom:../outside", "custom:a/b", "custom:a.b", "custom:á", "unknown"] {
            assert!(!valid_selection(id), "{id}");
        }
        for id in default_selections().into_iter().chain(["custom:company".into()]) {
            assert!(valid_selection(&id));
            assert_eq!(selection_from_label(&label(&id)), id);
        }
    }

    #[test]
    fn import_list_export_and_preserve_existing_theme() {
        let temp = tempfile::tempdir().unwrap();
        let library = Library::new(temp.path().join("themes"));
        let source = temp.path().join("company.css");
        let target = temp.path().join("export.css");
        fs::write(&source, ":root { --r-main-color: navy; }").unwrap();
        assert_eq!(library.selections().unwrap(), default_selections());
        let id = library.import(&source).unwrap();
        assert_eq!(id, "custom:company");
        assert!(library.selections().unwrap().contains(&id));
        fs::write(&source, "replacement").unwrap();
        assert_eq!(library.import(&source).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        library.export(&id, &target).unwrap();
        assert_eq!(fs::read_to_string(target).unwrap(), ":root { --r-main-color: navy; }");
        assert!(library.export("white", &source).is_err());
    }

    #[test]
    fn suggests_unused_names_without_overwriting_existing_themes() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::new(dir.path().join("themes"));
        assert_eq!(library.available_name("my-theme").unwrap(), "my-theme");
        library.save_css("custom:my-theme", "original", None).unwrap();
        assert_eq!(library.available_name("my-theme").unwrap(), "my-theme-2");
        library.save_css("custom:my-theme-2", "second", None).unwrap();
        assert_eq!(library.available_name("my-theme").unwrap(), "my-theme-3");
        assert_eq!(library.load_css("custom:my-theme").unwrap(), "original");
        assert!(library.available_name("../other").is_err());
        let long = "x".repeat(80);
        library.save_css(&format!("custom:{long}"), "long", None).unwrap();
        let suggested = library.available_name(&long).unwrap();
        assert_eq!(suggested.len(), 80);
        assert!(suggested.ends_with("-2"));
    }
}
