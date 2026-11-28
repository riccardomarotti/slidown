use crate::slides::{self, Slide};
use std::{env, path::{Path, PathBuf}, process::Command};

pub const THEMES: &[&str] = &[
    "white", "black", "league", "beige", "sky", "night", "serif", "simple", "solarized",
];

pub struct Rendered {
    pub html: String,
    pub slides: Vec<Slide>,
    pub warnings: String,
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
    let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    let parent = path.parent().ok_or("Presentation has no parent directory")?;
    let reveal = reveal_dir()?;
    let theme = if THEMES.contains(&theme) { theme } else { "white" };

    // Work in the source directory so Markdown-relative assets resolve, but
    // leave the input file and any neighboring HTML file untouched.
    let output = Command::new("pandoc")
        .current_dir(parent)
        .args(["--from=markdown", "--to=revealjs", "--standalone", "--embed-resources"])
        .args(["-V", "hash=true", "-V", "transition=slide"])
        .arg("-V")
        .arg(format!("theme={theme}"))
        .arg("-V")
        .arg(format!("revealjs-url={}", reveal.display()))
        .arg(&path)
        .output()
        .map_err(|e| format!("Could not run Pandoc: {e}"))?;
    let warnings = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !output.status.success() {
        return Err(format!("Pandoc exited with {}: {warnings}\nSlidown requires Pandoc 3.12.1 or newer and Reveal.js 6.", output.status));
    }
    let html = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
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
        assert_eq!(output.slides.len(), 2);
        assert!(output.html.contains("Reveal.initialize"));
        assert!(output.html.contains("data:image/svg+xml"));
        assert!(!dir.path().join("example.html").exists());
    }
}
