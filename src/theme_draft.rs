//! Plain CSS remains the source of truth. The editor owns only its marked
//! suffix, leaving imported and manually written CSS untouched.
use crate::{chrome::Chrome, themes};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

const BASE_PREFIX: &str = "/* slidown-base: ";
const VISUAL_PREFIX: &str = "/* slidown-visual: ";
const END_COMMENT: &str = " */";

/// Empty values inherit from the chosen base or advanced CSS.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visual {
    pub background: String,
    pub foreground: String,
    pub heading_color: String,
    pub link_color: String,
    pub font: String,
    pub heading_font: String,
    pub font_size: String,
    pub heading_size: String,
    pub heading_transform: String,
    pub heading_weight: String,
    pub block_margin: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub base: String,
    pub visual: Visual,
    pub chrome: Chrome,
    pub advanced: String,
}

fn color(value: &str, label: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() { return Ok(None); }
    if let Some(hex) = value.strip_prefix('#') {
        if matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(Some(value.to_owned()));
        }
    }
    Err(format!("{label}: use #RRGGBB or #RRGGBBAA, or leave blank"))
}

fn number(value: &str, min: u32, max: u32, unit: &str, label: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() { return Ok(None); }
    match value.parse::<u32>() {
        Ok(value) if (min..=max).contains(&value) => Ok(Some(format!("{value}{unit}"))),
        _ => Err(format!("{label}: enter a whole number between {min} and {max}, or leave blank")),
    }
}

fn font(value: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() { return Ok(None); }
    if value.chars().any(char::is_control) {
        return Err("Font names must not contain control characters".into());
    }
    if ["serif", "sans-serif", "monospace", "system-ui", "cursive", "fantasy"].contains(&value) {
        return Ok(Some(value.into()));
    }
    // CSS string escaping; font stacks can be specified in advanced CSS.
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"").replace('<', "\\3c ");
    Ok(Some(format!("\"{escaped}\", sans-serif")))
}

impl Visual {
    fn rules(&self) -> Result<String, String> {
        let mut rules = String::new();
        let mut add = |name: &str, value: Option<String>| {
            if let Some(value) = value {
                rules.push_str(&format!("  --r-{name}: {value};\n"));
            }
        };
        let background = color(&self.background, "Background")?;
        add("background", background.clone());
        add("background-color", background);
        add("main-color", color(&self.foreground, "Text color")?);
        add("heading-color", color(&self.heading_color, "Heading color")?);
        let link = color(&self.link_color, "Link color")?;
        add("link-color", link.clone());
        add("link-color-dark", link.clone());
        add("link-color-hover", link);
        add("main-font", font(&self.font)?);
        add("heading-font", font(&self.heading_font)?);
        add("main-font-size", number(&self.font_size, 12, 120, "px", "Text size")?);
        if let Some(size) = number(&self.heading_size, 16, 240, "px", "H1 size")? {
            add("heading1-size", Some(size));
        }
        if !self.heading_transform.is_empty() {
            if !["none", "uppercase", "lowercase", "capitalize"].contains(&self.heading_transform.as_str()) {
                return Err("Unknown heading capitalization".into());
            }
            add("heading-text-transform", Some(self.heading_transform.clone()));
        }
        if !self.heading_weight.is_empty() {
            add("heading-font-weight", number(&self.heading_weight, 100, 900, "", "Heading weight")?);
        }
        add("block-margin", number(&self.block_margin, 0, 120, "px", "Block spacing")?);
        Ok(rules)
    }

    fn suffix(&self) -> Result<String, String> {
        let rules = self.rules()?;
        if rules.is_empty() { return Ok(String::new()); }
        let encoded = STANDARD.encode(serde_json::to_vec(self).map_err(|e| e.to_string())?);
        Ok(format!("{VISUAL_PREFIX}{encoded}{END_COMMENT}\n:root {{\n{rules}}}\n"))
    }
}

impl Draft {
    pub fn new(base: &str) -> Self {
        Self {
            base: if themes::BUILTIN.contains(&base) { base.into() } else { "white".into() },
            visual: Visual::default(),
            chrome: Chrome::default(),
            advanced: String::new(),
        }
    }

    pub fn parse(css: &str) -> Self {
        let mut draft = Self::new("white");
        let mut rest = css;
        if let Some((line, body)) = rest.split_once('\n') {
            if let Some(base) = line.strip_prefix(BASE_PREFIX).and_then(|s| s.strip_suffix(END_COMMENT)) {
                if themes::BUILTIN.contains(&base) {
                    draft.base = base.into();
                    rest = body;
                }
            }
        }
        if let Some((line, body)) = rest.split_once('\n') {
            if let Some(chrome) = Chrome::parse_comment(line) {
                draft.chrome = chrome;
                rest = body;
            }
        }
        // Only remove a suffix if it exactly matches the CSS regenerated
        // from our metadata. Manual edits to that block are preserved as CSS.
        if let Some(index) = rest.rfind(VISUAL_PREFIX) {
            let candidate = &rest[index..];
            let visual = candidate.lines().next()
                .and_then(|s| s.strip_prefix(VISUAL_PREFIX))
                .and_then(|s| s.strip_suffix(END_COMMENT))
                .and_then(|s| STANDARD.decode(s).ok())
                .and_then(|bytes| serde_json::from_slice::<Visual>(&bytes).ok());
            if let Some(visual) = visual {
                if visual.suffix().ok().as_deref() == Some(candidate) {
                    draft.visual = visual;
                    rest = &rest[..index];
                }
            }
        }
        draft.advanced = rest.to_owned();
        draft
    }

    pub fn css(&self) -> Result<String, String> {
        if !themes::BUILTIN.contains(&self.base.as_str()) {
            return Err("Choose a bundled base theme".into());
        }
        let mut css = format!("{BASE_PREFIX}{}{END_COMMENT}\n", self.base);
        css.push_str(&self.chrome.comment()?);
        css.push_str(&self.advanced);
        if !css.ends_with('\n') { css.push('\n'); }
        css.push_str(&self.visual.suffix()?);
        Ok(css)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_theme_round_trips_and_preserves_advanced_rules() {
        let mut draft = Draft::new("night");
        draft.advanced = ".reveal p { line-height: 1.5; }\n".into();
        draft.visual.background = "#123456".into();
        draft.visual.font = "A \"quoted\" font".into();
        draft.visual.font_size = "38".into();
        draft.visual.heading_transform = "none".into();
        draft.chrome.header.left = "{title}".into();
        draft.chrome.footer.right = "{slide}/{total}".into();
        let css = draft.css().unwrap();
        assert!(css.starts_with("/* slidown-base: night */\n"));
        assert!(css.contains("--r-background-color: #123456;"));
        assert!(css.contains("--r-main-font-size: 38px;"));
        assert_eq!(Draft::parse(&css), draft);
    }

    #[test]
    fn imported_css_is_preserved_and_manual_edits_are_not_removed() {
        let source = "/* Existing CSS */\n.reveal { color: red; }\n";
        let mut draft = Draft::parse(source);
        assert_eq!(draft.base, "white");
        assert_eq!(draft.advanced, source);
        draft.visual.foreground = "#abcdef".into();
        let css = draft.css().unwrap().replace("#abcdef;", "#123456;");
        let reopened = Draft::parse(&css);
        assert_eq!(reopened.visual, Visual::default());
        assert!(reopened.advanced.contains("#123456"));
        assert!(reopened.advanced.contains(source));
    }

    #[test]
    fn invalid_controls_cannot_inject_css() {
        let mut draft = Draft::new("white");
        draft.visual.background = "#fff; color: red".into();
        assert!(draft.css().is_err());
        draft.visual.background.clear();
        draft.visual.font_size = "9999".into();
        assert!(draft.css().is_err());
        draft.visual.font_size.clear();
        draft.visual.font = "X\"; color: red; /*".into();
        let css = draft.css().unwrap();
        assert!(css.contains("X\\\"; color: red; /*"));
    }

    #[test]
    fn saved_drafts_refuse_conflicts_and_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let library = themes::Library::new(dir.path().join("themes"));
        let id = "custom:company";
        library.save_css(id, "first", None).unwrap();
        assert!(library.save_css(id, "second", None).is_err());
        assert!(library.save_css(id, "second", Some("stale")).is_err());
        assert_eq!(library.load_css(id).unwrap(), "first");
        library.save_css(id, "second", Some("first")).unwrap();
        assert_eq!(library.load_css(id).unwrap(), "second");
    }
}
