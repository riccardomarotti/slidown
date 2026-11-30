//! Export the same rendered Reveal.js document used for the live preview.
use crate::{pdf, render};
use std::{
    env, fs, io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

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

/// Keep browser snapshots outside the window's preview directory so that
/// refreshing a tab still works after Slidown closes. Cache files are private
/// and old snapshots are pruned on subsequent browser launches.
pub fn browser_snapshot(source: &Path, theme: &str) -> Result<PathBuf, String> {
    let cache = env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .ok_or("No user cache directory")?
        .join("slidown/browser");
    fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
    prune_browser_snapshots(&cache);
    let rendered = render::generate(source, theme)?;
    write_snapshot(&cache, &rendered.html)
}

fn write_snapshot(cache: &Path, html: &str) -> Result<PathBuf, String> {
    let mut file = tempfile::Builder::new()
        .prefix("deck-").suffix(".html").tempfile_in(cache)
        .map_err(|error| error.to_string())?;
    file.write_all(html.as_bytes()).map_err(|error| error.to_string())?;
    file.as_file().sync_all().map_err(|error| error.to_string())?;
    let (_, path) = file.keep().map_err(|error| error.error.to_string())?;
    Ok(path)
}

fn prune_browser_snapshots(cache: &Path) {
    let Ok(entries) = fs::read_dir(cache) else { return };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("deck-") && name.ends_with(".html")) {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let age = entry.metadata().ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok());
        if age.is_some_and(|age| age > Duration::from_secs(7 * 24 * 60 * 60)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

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

    #[test]
    fn browser_snapshots_are_independent_and_survive_writing() {
        let dir = tempfile::tempdir().unwrap();
        let first = write_snapshot(dir.path(), "<html>First</html>").unwrap();
        let second = write_snapshot(dir.path(), "<html>Second</html>").unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read_to_string(first).unwrap(), "<html>First</html>");
        assert_eq!(fs::read_to_string(second).unwrap(), "<html>Second</html>");
        prune_browser_snapshots(dir.path());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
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

    #[test]
    fn pdf_repeats_bands_with_slide_numbers_and_honors_opt_out() {
        if std::env::var("SLIDOWN_TEST_PDF").as_deref() != Ok("1") { return; }
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("deck.md");
        let target = dir.path().join("deck.pdf");
        fs::write(&source, "---\nslidown:\n  header:\n    left: HEADERMARK\n    hide_first: true\n  footer:\n    center: 'FOOTERMARK {slide}/{total}'\n---\n\n# Opening\n\nAlpha body.\n\n## Vertical\n\nBeta body.\n\n# Closing {.no-footer}\n\nGamma body.\n").unwrap();
        save(&source, crate::themes::DOCUMENT, &target, Format::Pdf).unwrap();
        let output = Command::new("pdftotext").arg("-layout").arg(&target).arg("-").output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!(text.matches("HEADERMARK").count(), 2, "{text}");
        assert_eq!(text.matches("FOOTERMARK").count(), 2, "{text}");
        assert!(text.contains("FOOTERMARK 1/3"), "{text}");
        assert!(text.contains("FOOTERMARK 2/3"), "{text}");
        assert!(!text.contains("FOOTERMARK 3/3"), "{text}");

        // Verify printed positions too, not just presence in extracted text.
        let bbox = Command::new("pdftotext").arg("-bbox").arg(&target).arg("-").output().unwrap();
        assert!(bbox.status.success());
        let html = scraper::Html::parse_document(&String::from_utf8_lossy(&bbox.stdout));
        let pages = scraper::Selector::parse("page").unwrap();
        let words = scraper::Selector::parse("word").unwrap();
        let mut positioned = 0;
        for page in html.select(&pages) {
            let height: f64 = page.value().attr("height").unwrap().parse().unwrap();
            for word in page.select(&words) {
                let label = word.text().collect::<String>();
                if label == "HEADERMARK" || label == "FOOTERMARK" {
                    let y: f64 = word.value().attr("ymin").unwrap().parse().unwrap();
                    if label == "HEADERMARK" {
                        assert!(y < height * 0.2, "header at {y} / {height}");
                    } else {
                        assert!(y > height * 0.8, "footer at {y} / {height}");
                    }
                    positioned += 1;
                }
            }
        }
        assert_eq!(positioned, 4, "Expected four printed band markers");
    }
}
