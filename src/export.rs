//! Export the same rendered Reveal.js document used for the live preview.
use crate::{pdf, render};
use std::{io::Write, path::Path};

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Html,
    Pdf,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Pdf => "pdf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Pdf => "PDF",
        }
    }
}

/// Re-render from the saved source with the chosen theme, then atomically
/// replace the selected output only after rendering and printing succeed.
pub fn save(source: &Path, theme: &str, destination: &Path, format: Format) -> Result<String, String> {
    let source = source.canonicalize().map_err(|error| error.to_string())?;
    if destination.canonicalize().ok().as_ref() == Some(&source) {
        return Err("The export destination cannot be the Markdown source.".into());
    }
    let rendered = render::generate(&source, theme)?;
    let bytes = match format {
        Format::Html => rendered.html.into_bytes(),
        Format::Pdf => pdf::print(&rendered.html)?,
    };
    let parent = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not create export: {error}"))?;
    temporary.write_all(&bytes).map_err(|error| error.to_string())?;
    temporary.as_file().sync_all().map_err(|error| error.to_string())?;
    temporary.persist(destination)
        .map_err(|error| format!("Could not save {}: {}", destination.display(), error.error))?;
    Ok(rendered.warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    fn html_export_embeds_presentation_and_does_not_touch_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("deck.md");
        let target = dir.path().join("deck.html");
        let markdown = "# Opening\n\nHello from Slidown.\n";
        fs::write(&source, markdown).unwrap();
        fs::write(&target, "old contents").unwrap();
        save(&source, "night", &target, Format::Html).unwrap();
        let html = fs::read_to_string(&target).unwrap();
        assert!(html.contains("Reveal.initialize"));
        assert!(html.contains("Hello from Slidown."));
        assert_eq!(fs::read_to_string(&source).unwrap(), markdown);
    }

    #[test]
    fn rejects_source_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("deck.md");
        fs::write(&source, "# Keep this").unwrap();
        assert!(save(&source, "white", &source, Format::Html).is_err());
        assert_eq!(fs::read_to_string(&source).unwrap(), "# Keep this");
    }

    #[test]
    fn failed_render_preserves_existing_export() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("existing.html");
        fs::write(&target, "keep this").unwrap();
        assert!(save(&dir.path().join("missing.md"), "white", &target, Format::Html).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep this");
    }

    // Explicitly enabled in CI; Chromium is optional for normal desktop use.
    #[test]
    fn pdf_export_contains_horizontal_and_vertical_slides_without_notes() {
        if std::env::var("SLIDOWN_TEST_PDF").as_deref() != Ok("1") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("deck.md");
        let target = dir.path().join("deck.pdf");
        fs::write(&source, "# Opening\n\nAlpha slide\n\n## Vertical\n\nBeta slide\n\n::: {.notes}\nPrivate notes\n:::\n\n# Closing\n\nGamma slide\n").unwrap();
        save(&source, "night", &target, Format::Pdf).unwrap();
        assert!(fs::read(&target).unwrap().starts_with(b"%PDF-"));
        let info = Command::new("pdfinfo").arg(&target).output().unwrap();
        assert!(info.status.success());
        let info = String::from_utf8_lossy(&info.stdout);
        assert!(info.lines().any(|line| line.split_whitespace().collect::<Vec<_>>() == ["Pages:", "3"]), "{info}");
        let text = Command::new("pdftotext").arg(&target).arg("-").output().unwrap();
        assert!(text.status.success());
        let text = String::from_utf8_lossy(&text.stdout);
        let alpha = text.find("Alpha slide").expect("missing first slide");
        let beta = text.find("Beta slide").expect("missing vertical slide");
        let gamma = text.find("Gamma slide").expect("missing closing slide");
        assert!(alpha < beta && beta < gamma);
        assert!(!text.contains("Private notes"));
    }
}
