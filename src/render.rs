use crate::{slides::{self, Slide}, themes};
use std::{env, io::Write, path::{Path, PathBuf}, process::Command};

pub use crate::themes::BUILTIN as THEMES;

pub struct Rendered {
    pub html: String,
    pub slides: Vec<Slide>,
    pub warnings: String,
}

impl Rendered {
    /// The actual theme resolved by the Pandoc metadata filter.
    pub fn effective_theme(&self) -> Option<String> {
        let document = scraper::Html::parse_document(&self.html);
        let selector = scraper::Selector::parse("meta[name=slidown-theme-selection]").ok()?;
        let value = document.select(&selector).last()?.value().attr("content")?;
        themes::valid_selection(value).then(|| value.to_owned())
    }
}

fn valid_reveal(path: &Path) -> bool {
    [
        "dist/reveal.js",
        "dist/reveal.css",
        "dist/reset.css",
        "dist/plugin/notes.js",
        "dist/plugin/search.js",
        "dist/plugin/zoom.js",
    ]
    .iter()
    .all(|asset| path.join(asset).is_file())
}

pub fn reveal_dir() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("SLIDOWN_REVEAL_DIR") {
        let path = PathBuf::from(path);
        return if valid_reveal(&path) {
            path.canonicalize().map_err(|e| e.to_string())
        } else {
            Err(format!("SLIDOWN_REVEAL_DIR does not contain Reveal.js 6 assets: {}", path.display()))
        };
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("reveal.js"));
            candidates.push(parent.join("../share/slidown/reveal.js"));
        }
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("reveal.js"));
    candidates.push(PathBuf::from("/usr/local/share/slidown/reveal.js"));
    candidates.push(PathBuf::from("/usr/share/slidown/reveal.js"));

    candidates
        .into_iter()
        .find(|path| valid_reveal(path))
        .ok_or_else(|| "Reveal.js 6 assets not found. Run git submodule sync --recursive && git submodule update --init --recursive, or set SLIDOWN_REVEAL_DIR.".into())
        .and_then(|path| path.canonicalize().map_err(|e| e.to_string()))
}

pub fn generate(path: &Path, theme: &str) -> Result<Rendered, String> {
    let library = themes::Library::user().ok();
    generate_with_library(path, theme, library.as_ref())
}

/// Render using a particular theme library (also used by integration tests).
pub fn generate_with_library(path: &Path, theme: &str, library: Option<&themes::Library>) -> Result<Rendered, String> {
    generate_internal(path, theme, library, None)
}

/// Render an unsaved draft through exactly the same Pandoc path as the
/// presentation. Keep the temporary stylesheet beside installed themes so
/// CSS-relative images/fonts resolve as they will after saving.
pub fn generate_theme_preview(path: &Path, css: &str, library: &themes::Library) -> Result<Rendered, String> {
    library.ensure_directory().map_err(|e| e.to_string())?;
    let mut draft = tempfile::Builder::new().prefix(".slidown-preview-").suffix(".css")
        .tempfile_in(library.root()).map_err(|e| e.to_string())?;
    draft.write_all(css.as_bytes()).map_err(|e| e.to_string())?;
    draft.as_file().sync_all().map_err(|e| e.to_string())?;
    generate_internal(path, themes::DOCUMENT, Some(library), Some(draft.path()))
}

fn generate_internal(path: &Path, theme: &str, library: Option<&themes::Library>, preview: Option<&Path>) -> Result<Rendered, String> {
    let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    let parent = path.parent().ok_or("Presentation has no parent directory")?;
    let reveal = reveal_dir()?;
    if !themes::valid_selection(theme) {
        return Err(format!("Unknown theme selection: {theme}"));
    }
    let mut filter = tempfile::Builder::new().suffix(".lua").tempfile()
        .map_err(|e| format!("Could not create theme filter: {e}"))?;
    // Put the recurring-band stylesheet into Pandoc's actual header-includes.
    // Embedded Reveal plugins (especially Notes) contain their own literal
    // </head> inside JavaScript strings. Searching the output for the last
    // closing head tag therefore does not reliably locate the document head.
    filter.write_all(b"local slidown_chrome_style = [=[<style id=\"slidown-chrome-style\">\n").map_err(|e| e.to_string())?;
    filter.write_all(include_bytes!("chrome.css")).map_err(|e| e.to_string())?;
    filter.write_all(b"\n</style>]=]\n").map_err(|e| e.to_string())?;
    filter.write_all(include_bytes!("chrome.lua")).map_err(|e| e.to_string())?;
    filter.write_all(b"\n").map_err(|e| e.to_string())?;
    filter.write_all(include_bytes!("theme.lua")).map_err(|e| e.to_string())?;
    filter.as_file().sync_all().map_err(|e| e.to_string())?;

    // Work in the source directory so Markdown-relative assets resolve, but
    // leave the input file and any neighboring HTML file untouched.
    let output = Command::new("pandoc")
        .current_dir(parent)
        // A fixed level makes # horizontal and ## vertical, even when
        // a level-one heading is immediately followed by content.
        // Pandoc otherwise wraps long CSS hrefs at spaces before embedding
        // them, turning valid stylesheet paths into filenames with newlines.
        .args(["--from=markdown", "--to=revealjs", "--standalone", "--embed-resources", "--slide-level=2", "--wrap=none"])
        .args(["-V", "hash=true", "-V", "transition=slide"])
        .arg("--lua-filter")
        .arg(filter.path())
        .env("SLIDOWN_THEME_SELECTION", theme)
        .env("SLIDOWN_THEME_DIRECTORY", library.map(|library| library.root()).unwrap_or(Path::new("")))
        .env("SLIDOWN_THEME_PREVIEW", preview.unwrap_or(Path::new("")))
        .arg("-V")
        .arg(format!("revealjs-url={}", reveal.display()))
        .arg(&path)
        .output()
        .map_err(|e| format!("Could not run Pandoc: {e}"))?;
    let warnings = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !output.status.success() {
        return Err(format!("Pandoc exited with {}: {warnings}\nSlidown requires Pandoc 3.12.1 or newer and Reveal.js 6.", output.status));
    }
    let mut html = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    let has_chrome = html.contains("id=\"slidown-chrome-config\"");
    if has_chrome || preview.is_some() {
        // Reveal 6 automatically switches to scroll view below 435 logical
        // pixels, especially in the Theme Editor's narrow preview pane.
        // Keep the slide view in that case. Explicit view/scroll settings
        // later in Pandoc's initialization object retain precedence.
        let init = "Reveal.initialize({";
        let index = html.rfind(init).ok_or("Could not locate Reveal.js initialization")? + init.len();
        html.insert_str(index, "\n        scrollActivationWidth: 0,");
    }
    if has_chrome {
        if let Some(index) = html.rfind("</body>") {
            html.insert_str(index, &format!("<script>\n{}\n</script>\n", include_str!("chrome.js")));
        }
    }
    let slides = slides::extract(&html);
    Ok(Rendered { html, slides, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn pandoc_renders_relative_assets_and_slides() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("example.md");
        fs::write(dir.path().join("figure.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="blue"/></svg>"#).unwrap();
        fs::write(&input, "# Introduction\n\nHello\n\n# Picture\n\n![A figure](figure.svg)\n").unwrap();
        let output = generate(&input, "white").expect("Pandoc and initialized Reveal.js submodule required");
        assert_eq!(
            output.slides.iter().map(|slide| slide.position).collect::<Vec<_>>(),
            vec![
                slides::Position { horizontal: 0, vertical: 0 },
                slides::Position { horizontal: 1, vertical: 0 },
            ]
        );
        assert!(output.html.contains("Reveal.initialize"));
        assert!(output.html.contains("data:image/svg+xml"));
        assert!(!dir.path().join("example.html").exists());
    }

    #[test]
    fn pandoc_renders_vertical_slides_and_detects_their_changes() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("vertical.md");
        let source = "# Welcome\n\nIntro.\n\n# Group\n\nParent content.\n\n## First vertical\n\nFirst body.\n\n## Second vertical\n\nSecond body.\n\n### Subheading\n\nNot a new slide.\n\n# End\n\nEnd content.\n";
        fs::write(&input, source).unwrap();
        let before = generate(&input, "white").expect("Pandoc and Reveal.js required");
        let positions: Vec<_> = before.slides.iter().map(|slide| slide.position).collect();
        use crate::slides::Position;
        assert_eq!(
            positions,
            vec![
                Position { horizontal: 0, vertical: 0 },
                Position { horizontal: 1, vertical: 0 },
                Position { horizontal: 1, vertical: 1 },
                Position { horizontal: 1, vertical: 2 },
                Position { horizontal: 2, vertical: 0 },
            ]
        );

        fs::write(&input, source.replace("Second body.", "Updated body.")).unwrap();
        let after = generate(&input, "white").unwrap();
        assert_eq!(
            slides::first_change(&before.slides, &after.slides),
            Some(Position { horizontal: 1, vertical: 2 })
        );
    }

    // Pandoc embeds stylesheet links as data URLs or inline CSS depending
    // on its version. Inspect either representation.
    fn embedded_css(html: &str) -> String {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let document = scraper::Html::parse_document(html);
        let mut css = String::new();
        for style in document.select(&scraper::Selector::parse("style").unwrap()) {
            css.push_str(&style.text().collect::<String>());
        }
        for link in document.select(&scraper::Selector::parse("link[rel=stylesheet]").unwrap()) {
            if let Some(href) = link.value().attr("href") {
                if let Some((header, data)) = href.split_once(',') {
                    if header.starts_with("data:text/css") && header.contains(";base64") {
                        if let Ok(bytes) = STANDARD.decode(data) {
                            css.push_str(&String::from_utf8_lossy(&bytes));
                        }
                    }
                }
            }
        }
        css
    }

    #[test]
    fn document_yaml_css_is_embedded_only_in_document_mode() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("deck.md");
        fs::write(dir.path().join("local.css"), ":root { --slidown-local-test: 12345; }").unwrap();
        fs::write(&input, "---\ntheme: night\ncss: local.css\n---\n\n# Welcome\n\nHello.\n").unwrap();
        let yaml = generate_with_library(&input, themes::DOCUMENT, None).unwrap();
        let explicit = generate_with_library(&input, "white", None).unwrap();
        assert_eq!(yaml.effective_theme().as_deref(), Some("night"));
        assert_eq!(explicit.effective_theme().as_deref(), Some("white"));
        assert!(embedded_css(&yaml.html).contains("--slidown-local-test"));
        assert!(!embedded_css(&explicit.html).contains("--slidown-local-test"));
        assert_ne!(yaml.html, explicit.html);
        assert!(!yaml.warnings.contains("Could not fetch resource"), "{}", yaml.warnings);
    }

    #[test]
    fn custom_theme_works_from_selector_and_yaml_with_correct_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let library = themes::Library::new(dir.path().join("themes with spaces"));
        library.ensure_directory().unwrap();
        fs::write(library.path("custom:company").unwrap(), ":root { --slidown-company-test: 12345; }").unwrap();
        fs::write(dir.path().join("local.css"), ":root { --slidown-local-test: 67890; }").unwrap();
        let input = dir.path().join("deck.md");
        fs::write(&input, "---\ntheme: 'custom:company'\ncss:\n  - local.css\n---\n\n# Welcome\n\nHello.\n").unwrap();
        for selection in [themes::DOCUMENT, "custom:company"] {
            let rendered = generate_with_library(&input, selection, Some(&library)).unwrap();
            let css = embedded_css(&rendered.html);
            assert!(css.contains("--slidown-company-test"), "custom stylesheet was not embedded");
            assert_eq!(css.contains("--slidown-local-test"), selection == themes::DOCUMENT, "incorrect document CSS precedence");
            assert!(!rendered.warnings.contains("Could not fetch resource"), "{}", rendered.warnings);
        }
        let explicit = generate_with_library(&input, "white", Some(&library)).unwrap();
        assert!(!embedded_css(&explicit.html).contains("--slidown-company-test"));
        let error = generate_with_library(&input, "custom:missing", Some(&library)).err().unwrap();
        assert!(error.contains("custom theme not found"), "{error}");
    }

    #[test]
    fn visual_theme_preview_matches_saved_theme_and_does_not_publish_draft() {
        let dir = tempfile::tempdir().unwrap();
        let library = themes::Library::new(dir.path().join("themes with spaces"));
        let input = dir.path().join("deck.md");
        fs::write(&input, "# Sample\n\nPreview text.\n").unwrap();
        let mut draft = crate::theme_draft::Draft::new("night");
        draft.visual.foreground = "#c0ffee".into();
        let css = draft.css().unwrap();
        let preview = generate_theme_preview(&input, &css, &library).unwrap();
        assert_eq!(library.selections().unwrap(), themes::default_selections());
        library.save_css("custom:sample", &css, None).unwrap();
        let saved = generate_with_library(&input, "custom:sample", Some(&library)).unwrap();
        assert_eq!(preview.effective_theme().as_deref(), Some("night"));
        assert_eq!(saved.effective_theme().as_deref(), Some("custom:sample"));
        assert!(embedded_css(&preview.html).contains("--r-main-color: #c0ffee"));
        assert!(embedded_css(&preview.html).contains("--r-background-color:#111"), "night base missing");
        assert_eq!(embedded_css(&preview.html), embedded_css(&saved.html));
        let white = generate_with_library(&input, "white", Some(&library)).unwrap();
        assert_ne!(embedded_css(&white.html), embedded_css(&saved.html));
    }

    #[test]
    fn recurring_bands_embed_document_logo_and_escape_text() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("deck.md");
        fs::write(dir.path().join("logo.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="20"><rect width="80" height="20" fill="blue"/></svg>"#).unwrap();
        fs::write(&input, "---\ntitle: Product\nslidown:\n  header:\n    left: 'R&D <Company>'\n    logo: logo.svg\n  footer:\n    right: '{slide} / {total}'\n---\n\n# Opening\n\nHello.\n\n## Details {.no-footer}\n\nWorld.\n").unwrap();
        let rendered = generate(&input, themes::DOCUMENT).unwrap();
        let doc = scraper::Html::parse_document(&rendered.html);
        let sel = |s: &str| scraper::Selector::parse(s).unwrap();
        let style = doc.select(&sel("head > style#slidown-chrome-style")).next()
            .expect("Band stylesheet must be in the document head, not inside an embedded plugin script");
        let css = style.text().collect::<String>();
        assert!(css.contains("grid-template-columns"));
        assert!(css.contains(".slidown-footer { top: auto; bottom: 8px; }"));
        let root = doc.select(&sel("#slidown-chrome-config")).next().unwrap();
        assert_eq!(root.value().attr("data-title"), Some("Product"));
        assert!(root.text().collect::<String>().contains("R&D <Company>"), "{}", root.html());
        let logo = root.select(&sel("img")).next().unwrap();
        assert!(logo.value().attr("src").unwrap().starts_with("data:image/svg+xml"));
        assert!(rendered.html.contains("Reveal.on(\"pdf-ready\", updatePrint)"));
        assert!(rendered.html.contains("scrollActivationWidth: 0,"));
        assert_eq!(rendered.slides.len(), 3);
        assert!(rendered.html.contains("no-footer"));
        assert!(!rendered.warnings.contains("Could not fetch resource"), "{}", rendered.warnings);
    }

    #[test]
    fn document_mode_preserves_yaml_bands_and_explicit_selection_uses_theme_bands() {
        let dir = tempfile::tempdir().unwrap();
        let library = themes::Library::new(dir.path().join("themes"));
        let input = dir.path().join("deck.md");
        let mut draft = crate::theme_draft::Draft::new("white");
        draft.chrome.header.left = "Theme header".into();
        draft.chrome.footer.right = "Theme footer".into();
        let css = draft.css().unwrap();
        library.save_css("custom:company", &css, None).unwrap();
        fs::write(&input, "---\ntheme: 'custom:company'\nslidown:\n  header: false\n  footer:\n    center: Document footer\n---\n\n# Opening\n\nHello.\n").unwrap();
        let selector = scraper::Selector::parse("#slidown-chrome-config").unwrap();
        let document = generate_with_library(&input, themes::DOCUMENT, Some(&library)).unwrap();
        let html = scraper::Html::parse_document(&document.html);
        let text = html.select(&selector).next().unwrap().text().collect::<String>();
        assert!(text.contains("Document footer"));
        assert!(!text.contains("Theme header"));
        assert!(!text.contains("Theme footer"));
        for rendered in [
            generate_with_library(&input, "custom:company", Some(&library)).unwrap(),
            generate_theme_preview(&input, &css, &library).unwrap(),
        ] {
            let doc = scraper::Html::parse_document(&rendered.html);
            let text = doc.select(&selector).next().unwrap().text().collect::<String>();
            assert!(!text.contains("Document footer"));
            assert!(text.contains("Theme header"));
            assert!(text.contains("Theme footer"));
        }
        let preset = generate_with_library(&input, "night", Some(&library)).unwrap();
        assert!(scraper::Html::parse_document(&preset.html).select(&selector).next().is_none());
    }

    #[test]
    fn resaving_selected_theme_renders_new_styles_and_bands() {
        let dir = tempfile::tempdir().unwrap();
        let library = themes::Library::new(dir.path().join("themes"));
        let input = dir.path().join("deck.md");
        fs::write(dir.path().join("local.css"), ":root { --r-background-color: #abcdef; }").unwrap();
        fs::write(&input, "---\ntheme: white\ncss: local.css\nslidown:\n  footer:\n    left: Document footer\n---\n\n# Sample\n\nText.\n").unwrap();
        let id = "custom:company";
        let mut draft = crate::theme_draft::Draft::new("white");
        draft.visual.background = "#112233".into();
        draft.chrome.footer.left = "Old footer".into();
        let old_css = draft.css().unwrap();
        library.save_css(id, &old_css, None).unwrap();
        let old = generate_with_library(&input, id, Some(&library)).unwrap();
        draft.base = "night".into();
        draft.visual.background = "#445566".into();
        draft.chrome.footer.left = "New footer".into();
        let new_css = draft.css().unwrap();
        library.save_css(id, &new_css, Some(&old_css)).unwrap();
        let new = generate_with_library(&input, id, Some(&library)).unwrap();
        assert_eq!(new.effective_theme().as_deref(), Some(id));
        assert!(embedded_css(&old.html).contains("--r-background-color: #112233"));
        assert!(embedded_css(&new.html).contains("--r-background-color: #445566"));
        assert!(!embedded_css(&new.html).contains("#abcdef"));
        assert!(new.html.contains("New footer"));
        assert!(!new.html.contains("Old footer"));
        assert!(!new.html.contains("Document footer"));
        assert_ne!(old.html, new.html);
    }

    #[test]
    fn portable_theme_renders_after_original_assets_and_library_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let original = themes::Library::new(dir.path().join("original"));
        original.ensure_directory().unwrap();
        fs::write(original.root().join("logo.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="20"><rect width="80" height="20" fill="blue"/></svg>"#).unwrap();
        fs::write(original.root().join("background.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="red"/></svg>"#).unwrap();
        let mut draft = crate::theme_draft::Draft::new("night");
        draft.chrome.header.logo = "logo.svg".into();
        draft.chrome.footer.right = "{slide}/{total}".into();
        draft.advanced = ".reveal { background-image: url(background.svg); }\n".into();
        draft.visual.foreground = "#abcdef".into();
        let css = draft.css().unwrap();
        original.save_css("custom:corporate", &css, None).unwrap();
        let shared = dir.path().join("corporate.css");
        original.export_portable("custom:corporate", &shared).unwrap();
        assert_eq!(original.load_css("custom:corporate").unwrap(), css);
        fs::remove_dir_all(original.root()).unwrap();

        let received = themes::Library::new(dir.path().join("received"));
        let id = received.import_portable(&shared).unwrap();
        fs::remove_file(shared).unwrap();
        let input = dir.path().join("deck.md");
        fs::write(&input, "# Sample\n\nA presentation.\n").unwrap();
        let rendered = generate_with_library(&input, &id, Some(&received)).unwrap();
        let doc = scraper::Html::parse_document(&rendered.html);
        let selector = scraper::Selector::parse("#slidown-chrome-config img").unwrap();
        let logo = doc.select(&selector).next().unwrap().value().attr("src").unwrap();
        assert!(logo.starts_with("data:image/svg+xml"), "{logo}");
        let css = embedded_css(&rendered.html);
        assert!(css.contains("data:image/svg+xml"), "Background not embedded");
        assert!(css.contains("--r-main-color: #abcdef"));
        assert!(!rendered.warnings.contains("Could not fetch resource"), "{}", rendered.warnings);
    }
}
