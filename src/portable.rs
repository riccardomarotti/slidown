//! Portable themes are ordinary CSS with local image/font URLs embedded.
//! Parse CSS tokens rather than replacing text in comments or strings.
//! No network requests, archive extraction or writes to source assets.
use crate::chrome::{Chrome, PREFIX};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use cssparser::{serialize_string, BasicParseErrorKind, ParseError, Parser, ParserInput, Token};
use std::{fs, io::{self, Read}, path::{Path, PathBuf}};
use url::Url;

const MAX_ASSET: usize = 16 * 1024 * 1024;
const MAX_ASSETS: usize = 32 * 1024 * 1024;
const MAX_CSS: usize = 64 * 1024 * 1024;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn is_data(value: &str) -> bool {
    value.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("data:"))
}

fn mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "avif" => Some("image/avif"),
        "svg" => Some("image/svg+xml"),
        "ico" => Some("image/x-icon"),
        "bmp" => Some("image/bmp"),
        "woff" => Some("font/woff"),
        "woff2" => Some("font/woff2"),
        "ttf" => Some("font/ttf"),
        "otf" => Some("font/otf"),
        _ => None,
    }
}

fn quoted(value: &str) -> String {
    let mut result = String::new();
    serialize_string(value, &mut result).expect("writing to String cannot fail");
    result
}

#[derive(Default)]
struct Bundle {
    bytes: usize,
}

impl Bundle {
    fn file(&mut self, path: &Path, image_only: bool) -> io::Result<String> {
        let media = mime(path).filter(|m| !image_only || m.starts_with("image/"))
            .ok_or_else(|| invalid(format!("Unsupported theme asset: {}", path.display())))?;
        let metadata = fs::metadata(path).map_err(|e| {
            io::Error::new(e.kind(), format!("Theme asset {}: {e}", path.display()))
        })?;
        if !metadata.is_file() {
            return Err(invalid(format!("Not a regular theme asset: {}", path.display())));
        }
        let allowed = MAX_ASSET.min(MAX_ASSETS.saturating_sub(self.bytes));
        if metadata.len() > allowed as u64 {
            return Err(invalid(format!("Theme asset size limit exceeded: {}", path.display())));
        }
        let mut data = Vec::new();
        fs::File::open(path)?.take(allowed as u64 + 1).read_to_end(&mut data)?;
        if data.len() > allowed {
            return Err(invalid(format!("Theme asset size limit exceeded: {}", path.display())));
        }
        self.bytes += data.len();
        Ok(format!("data:{media};base64,{}", STANDARD.encode(data)))
    }

    fn reference(&mut self, value: &str, root: &Path, logo: bool) -> io::Result<String> {
        if value.is_empty() || is_data(value) || (!logo && value.starts_with('#')) {
            return Ok(value.to_owned());
        }

        // The GUI stores a literal filesystem path for logos, not a URL.
        // Respect spaces, '#' and '%' in such filenames.
        if logo && !value.contains("://") && !value.starts_with("//") {
            let candidate = root.join(value);
            if candidate.is_file() {
                return self.file(&candidate, true);
            }
        }

        let base = Url::from_directory_path(root)
            .map_err(|_| invalid("Theme directory must be absolute"))?;
        let url = base.join(value)
            .map_err(|_| invalid(format!("Invalid theme asset URL: {value}")))?;
        if url.scheme() != "file" {
            return Err(invalid(format!("External theme asset is not portable: {value}. Download it locally first.")));
        }
        let fragment = url.fragment().map(str::to_owned);
        let path: PathBuf = url.to_file_path()
            .map_err(|_| invalid(format!("Not a local theme asset: {value}")))?;
        let mut data = self.file(&path, logo)?;
        if let Some(fragment) = fragment {
            data.push('#');
            data.push_str(&fragment);
        }
        Ok(data)
    }

    fn collect<'i>(
        &mut self,
        parser: &mut Parser<'i, '_>,
        root: &Path,
        changes: &mut Vec<(usize, usize, String)>,
        strings_are_images: bool,
    ) -> Result<(), ParseError<'i, String>> {
        loop {
            let start = parser.position().byte_index();
            let token = match parser.next_including_whitespace_and_comments() {
                Ok(token) => token.clone(),
                Err(e) if e.kind == BasicParseErrorKind::EndOfInput => return Ok(()),
                Err(e) => return Err(e.into()),
            };
            let (value, string_only) = match token {
                Token::AtKeyword(name) if name.eq_ignore_ascii_case("import") => {
                    return Err(parser.new_custom_error(
                        "Portable themes do not support @import; include that stylesheet's rules directly in Advanced CSS.".to_owned()));
                }
                Token::UnquotedUrl(value) => (value.to_string(), false),
                Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                    let value = parser.parse_nested_block(|inner| {
                        inner.expect_string_cloned().map_err(ParseError::<String>::from)
                    })?;
                    (value.to_string(), false)
                }
                Token::QuotedString(value) if strings_are_images => (value.to_string(), true),
                Token::Function(name) => {
                    let image_set = name.eq_ignore_ascii_case("image-set")
                        || name.eq_ignore_ascii_case("-webkit-image-set");
                    parser.parse_nested_block(|inner| self.collect(inner, root, changes, image_set))?;
                    continue;
                }
                Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                    parser.parse_nested_block(|inner| self.collect(inner, root, changes, false))?;
                    continue;
                }
                Token::BadUrl(_) | Token::BadString(_) => {
                    return Err(parser.new_custom_error("Invalid CSS URL or string".to_owned()));
                }
                _ => continue,
            };
            let result = self.reference(&value, root, false)
                .map_err(|error| parser.new_custom_error(error.to_string()))?;
            if result != value {
                let replacement = if string_only { quoted(&result) }
                    else { format!("url({})", quoted(&result)) };
                changes.push((start, parser.position().byte_index(), replacement));
            }
        }
    }
}

/// Embed file-based images and fonts, preserving visual editor metadata and
/// ordinary CSS verbatim outside the rewritten URL tokens. The supplied root
/// is the directory containing the original CSS, not the export destination.
pub fn pack(css: &str, root: &Path) -> io::Result<String> {
    if css.len() > MAX_CSS {
        return Err(invalid("Theme exceeds the 64 MiB CSS size limit"));
    }
    let root = root.canonicalize()?;
    let mut bundle = Bundle::default();
    let mut changes = Vec::new();

    // Editor-generated metadata lives immediately after the base marker.
    // Replace only the metadata comment, so visual overrides remain editable.
    if let Some((first, rest)) = css.split_once('\n') {
        if first.starts_with("/* slidown-base: ") {
            let line = rest.lines().next().unwrap_or("");
            if line.starts_with(PREFIX) {
                let mut chrome = Chrome::parse_comment(line)
                    .ok_or_else(|| invalid("Invalid Slidown header/footer metadata"))?;
                let old = chrome.clone();
                for band in [&mut chrome.header, &mut chrome.footer] {
                    band.logo = bundle.reference(&band.logo, &root, true)?;
                }
                if chrome != old {
                    let replacement = chrome.comment().map_err(invalid)?;
                    let start = first.len() + 1;
                    let end = start + line.len() + usize::from(rest.as_bytes().get(line.len()) == Some(&b'\n'));
                    changes.push((start, end, replacement));
                }
            }
        }
    }

    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    bundle.collect(&mut parser, &root, &mut changes, false)
        .map_err(|error| invalid(format!("Cannot make theme portable: {error}")))?;
    changes.sort_by_key(|edit| edit.0);
    let mut output = String::with_capacity(css.len());
    let mut cursor = 0;
    for (start, end, replacement) in changes {
        if start < cursor || end > css.len() {
            return Err(invalid("Overlapping CSS resource references"));
        }
        output.push_str(&css[cursor..start]);
        output.push_str(&replacement);
        cursor = end;
    }
    output.push_str(&css[cursor..]);
    if output.len() > MAX_CSS {
        return Err(invalid("Portable theme exceeds the 64 MiB CSS size limit"));
    }
    Ok(output)
}

/// Explicit font-file selection in the editor. The generated family is
/// unique to the supplied file name; only the selected face is bundled.
pub fn font_face(path: &Path) -> io::Result<(String, String)> {
    let media = mime(path).filter(|m| m.starts_with("font/"))
        .ok_or_else(|| invalid("Choose a WOFF, WOFF2, TTF or OTF font file"))?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Font");
    let name: String = stem.chars().map(|ch| {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '-' }
    }).collect();
    let family = format!("Slidown-{name}");
    let format = match media {
        "font/woff" => "woff", "font/woff2" => "woff2",
        "font/ttf" => "truetype", _ => "opentype",
    };
    let data = Bundle::default().file(path, false)?;
    let rule = format!("\n@font-face {{ font-family: {}; src: url({}) format(\"{format}\"); font-style: normal; font-weight: 400; }}\n",
        quoted(&family), quoted(&data));
    Ok((family, rule))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_draft::Draft;

    #[test]
    fn embeds_css_urls_and_logos_without_changing_visual_metadata() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("logo #1.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        fs::write(dir.path().join("photo one.png"), b"image-fixture").unwrap();
        fs::write(dir.path().join("font.woff2"), b"font-fixture").unwrap();
        let mut draft = Draft::new("night");
        draft.visual.foreground = "#123456".into();
        draft.chrome.header.logo = dir.path().join("logo #1.svg").to_string_lossy().into_owned();
        draft.advanced = r#"/* url(missing.png) */
@font-face { font-family: Company; src: url(font.woff2); }
.reveal { background-image: url("photo%20one.png"); }
@media screen { .sample { background: image-set("photo one.png" 1x, url("photo one.png") 2x); } }
.sample:after { content: "url(missing.png)"; mask: url(#local); }
"#.into();
        let packed = pack(&draft.css().unwrap(), dir.path()).unwrap();
        let reopened = Draft::parse(&packed);
        assert_eq!(reopened.base, "night");
        assert_eq!(reopened.visual, draft.visual);
        assert!(reopened.chrome.header.logo.starts_with("data:image/svg+xml;base64,"));
        assert!(reopened.advanced.contains("data:font/woff2;base64,"));
        assert_eq!(reopened.advanced.matches("data:image/png;base64,").count(), 3);
        assert!(reopened.advanced.contains("/* url(missing.png) */"));
        assert!(reopened.advanced.contains(r#"content: "url(missing.png)""#));
        assert!(reopened.advanced.contains("url(#local)"));
        // Already embedded assets survive another export.
        assert_eq!(pack(&packed, dir.path()).unwrap(), packed);
    }

    #[test]
    fn refuses_unresolved_or_remote_resources_without_fetching() {
        let dir = tempfile::tempdir().unwrap();
        for css in [
            "a { background: url(missing.png); }",
            "a { background: url(https://example.org/image.png); }",
            "@import \"other.css\";",
            "a { background: image-set(\"https://example.org/image.png\" 1x); }",
        ] {
            assert!(pack(css, dir.path()).is_err(), "{css}");
        }
        fs::write(dir.path().join("private.txt"), "not an image or font").unwrap();
        assert!(pack("a { background: url(private.txt); }", dir.path()).is_err());
        let mut draft = Draft::new("white");
        draft.chrome.header.logo = "missing.svg".into();
        assert!(pack(&draft.css().unwrap(), dir.path()).is_err());
    }

    #[test]
    fn font_picker_generates_an_embedded_face() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Company Regular.woff2");
        fs::write(&path, b"font-fixture").unwrap();
        let (family, css) = font_face(&path).unwrap();
        assert_eq!(family, "Slidown-Company-Regular");
        assert!(css.contains("data:font/woff2;base64,"));
        fs::remove_file(path).unwrap();
        assert_eq!(pack(&css, dir.path()).unwrap(), css);
    }
}
