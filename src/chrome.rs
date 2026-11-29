//! Reusable header/footer settings embedded in a CSS theme's metadata.
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "/* slidown-chrome: ";
const END: &str = " */";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Band {
    pub left: String,
    pub center: String,
    pub right: String,
    pub logo: String,
    pub logo_position: String,
    pub hide_first: bool,
    pub separator: bool,
    pub font_size: String,
    pub color: String,
    pub inset: String,
}

impl Default for Band {
    fn default() -> Self {
        Self {
            left: String::new(), center: String::new(), right: String::new(),
            logo: String::new(), logo_position: "left".into(),
            hide_first: false, separator: true, font_size: String::new(),
            color: String::new(), inset: String::new(),
        }
    }
}

impl Band {
    fn validate(&self) -> Result<(), String> {
        if !["left", "center", "right"].contains(&self.logo_position.as_str()) {
            return Err("Logo position must be left, center or right".into());
        }
        for (value, min, max, name) in [
            (&self.font_size, 10, 40, "Font size"),
            (&self.inset, 0, 100, "Horizontal inset"),
        ] {
            if !value.trim().is_empty() &&
                !value.trim().parse::<u32>().is_ok_and(|n| (min..=max).contains(&n)) {
                return Err(format!("{name} must be {min}–{max}, or blank"));
            }
        }
        let color = self.color.trim();
        if !color.is_empty() && !color.strip_prefix('#').is_some_and(|hex|
            matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())) {
            return Err("Color must be #RRGGBB or #RRGGBBAA, or blank".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chrome {
    pub header: Band,
    pub footer: Band,
}

impl Chrome {
    pub fn comment(&self) -> Result<String, String> {
        self.header.validate().map_err(|e| format!("Header: {e}"))?;
        self.footer.validate().map_err(|e| format!("Footer: {e}"))?;
        if self == &Self::default() { return Ok(String::new()); }
        // Escape asterisks inside JSON strings so user text can never terminate
        // the CSS comment. The JSON decoder restores the original characters.
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?.replace('*', "\\u002a");
        Ok(format!("{PREFIX}{json}{END}\n"))
    }

    pub fn parse_comment(line: &str) -> Option<Self> {
        let json = line.strip_prefix(PREFIX)?.strip_suffix(END)?;
        serde_json::from_str(json).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_round_trips_literal_css_comment_terminators() {
        let mut chrome = Chrome::default();
        chrome.header.left = "R&D */ <Company>".into();
        chrome.footer.right = "{slide} / {total}".into();
        let comment = chrome.comment().unwrap();
        assert_eq!(comment.matches("*/").count(), 1);
        assert_eq!(Chrome::parse_comment(comment.trim_end()), Some(chrome));
    }

    #[test]
    fn validates_band_dimensions_and_color() {
        let mut chrome = Chrome::default();
        chrome.header.font_size = "1000".into();
        assert!(chrome.comment().is_err());
        chrome.header.font_size = "24".into();
        chrome.footer.color = "#fff; display:none".into();
        assert!(chrome.comment().is_err());
        chrome.footer.color = "#112233".into();
        assert!(chrome.comment().is_ok());
    }
}
