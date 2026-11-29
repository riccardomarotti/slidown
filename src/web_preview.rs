//! Shared file-backed WebKit loading for the main window and Theme Editor.
use gtk::{gio, prelude::*};
use std::{fs, io, path::Path};
use webkit6::{prelude::*, WebView};

pub fn fragment(web: &WebView) -> String {
    web.uri().and_then(|uri| uri.split_once('#').map(|(_, fragment)| fragment.to_owned()))
        .unwrap_or_else(|| "/0/0".into())
}

pub fn load(web: &WebView, path: &Path, html: &str, fragment: &str) -> io::Result<()> {
    fs::write(path, html)?;
    let uri = gio::File::for_path(path).uri();
    web.load_uri(&format!("{uri}#{fragment}"));
    Ok(())
}

pub fn report_load_errors(web: &WebView, status: &gtk::Label) {
    let weak = status.downgrade();
    web.connect_load_failed(move |_, _, uri, error| {
        // Replacing a preview can legitimately cancel an earlier navigation.
        if !error.matches(webkit6::NetworkError::Cancelled) {
            if let Some(status) = weak.upgrade() {
                status.set_text(&format!("WebKit could not load preview: {error}"));
                status.set_tooltip_text(Some(uri));
            }
        }
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::glib;
    use serde_json::Value;
    use slidown::{render, theme_draft::Draft, themes};
    use std::{cell::RefCell, rc::Rc, thread, time::{Duration, Instant}};

    fn spin_until(deadline: Instant, condition: impl Fn() -> bool) -> bool {
        let context = glib::MainContext::default();
        while Instant::now() < deadline {
            while context.pending() { context.iteration(false); }
            if condition() { return true; }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn inspect(web: &WebView) -> Result<Value, String> {
        let answer = Rc::new(RefCell::new(None));
        let receiver = answer.clone();
        let script = format!("JSON.stringify({})", include_str!("preview_probe.js"));
        web.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, move |result| {
            *receiver.borrow_mut() = Some(result.map(|value| value.to_str().to_string())
                .map_err(|error| error.to_string()));
        });
        if !spin_until(Instant::now() + Duration::from_secs(5), || answer.borrow().is_some()) {
            return Err("JavaScript evaluation timed out".into());
        }
        let result = answer.borrow_mut().take().unwrap()?;
        serde_json::from_str(&result).map_err(|e| format!("{e}: {result}"))
    }

    #[test]
    fn file_backed_preview_applies_base_and_renders_recurring_bands() {
        if std::env::var("SLIDOWN_TEST_WEBKIT").as_deref() != Ok("1") { return; }
        gtk::init().expect("GTK display available under Xvfb");
        let dir = tempfile::tempdir().unwrap();
        let library = themes::Library::new(dir.path().join("themes"));
        library.ensure_directory().unwrap();
        fs::write(library.root().join("logo.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="20"><rect width="80" height="20" fill="blue"/></svg>"#).unwrap();
        let source = dir.path().join("sample.md");
        fs::write(&source, "# First\n\nHello.\n\n# Second\n\nWorld.\n").unwrap();

        let web = WebView::new();
        let window = gtk::Window::builder().default_width(400).default_height(650).child(&web).build();
        window.present();
        let mut draft = Draft::new("white");
        draft.chrome.header.left = "HEADERMARK".into();
        draft.chrome.header.logo = "logo.svg".into();
        draft.chrome.footer.right = "FOOTERMARK {slide}/{total}".into();
        for (base, background) in [("white", "rgb(255, 255, 255)"), ("night", "rgb(17, 17, 17)")] {
            draft.base = base.into();
            let rendered = render::generate_theme_preview(&source, &draft.css().unwrap(), &library).unwrap();
            let path = dir.path().join(format!("{base}.html"));
            load(&web, &path, &rendered.html, "/0/0").unwrap();

            let deadline = Instant::now() + Duration::from_secs(35);
            let mut observed = Value::Null;
            let mut last_error = String::new();
            while Instant::now() < deadline {
                if let Ok(value) = inspect(&web).map_err(|error| { last_error = error; }) {
                    observed = value;
                    if observed["header"] == true && observed["footer"] == true &&
                        observed["logo"] == true && observed["background"] == background &&
                        observed["scroll"] == false { break; }
                }
                spin_until(Instant::now() + Duration::from_millis(100), || false);
            }
            assert_eq!(observed["background"], background, "{base}: {observed}; {last_error}");
            assert_eq!(observed["scroll"], false, "{base}: {observed}");
            for key in ["header", "footer", "logo"] {
                assert_eq!(observed[key], true, "{base}: {observed}; {last_error}");
            }
        }
        window.close();
    }
}
