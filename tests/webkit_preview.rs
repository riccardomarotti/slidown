//! GTK/WebKit integration smoke test. Run on the process main thread,
//! not a libtest worker, so native singleton teardown happens correctly.
#[path = "../src/web_preview.rs"]
mod web_preview;

use gtk::{gio, prelude::*};
use webkit6::{prelude::*, WebView};
use std::fs;
use web_preview::load;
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
    let script = format!("JSON.stringify({})", include_str!("../src/preview_probe.js"));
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

fn main() {
    if std::env::var("SLIDOWN_TEST_WEBKIT").as_deref() != Ok("1") {
        println!("WebKitGTK smoke test skipped (SLIDOWN_TEST_WEBKIT is not set)");
        return;
    }
    gtk::init().expect("GTK display available under Xvfb");
    let dir = tempfile::tempdir().unwrap();
    let library = themes::Library::new(dir.path().join("themes"));
    library.ensure_directory().unwrap();
    fs::write(library.root().join("logo.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="800"><rect width="1600" height="800" fill="blue"/></svg>"#).unwrap();
    let source = dir.path().join("sample.md");
    fs::write(dir.path().join("document.css"), ":root { --r-background-color: #abcdef; }").unwrap();
    fs::write(&source, "---\ntheme: white\ncss: document.css\nslidown:\n  footer:\n    left: Document footer\n---\n\n# First\n\nHello.\n\n# Second\n\nWorld.\n").unwrap();

    let web = WebView::new();
    let window = gtk::Window::builder().default_width(400).default_height(650).child(&web).build();
    window.present();
    let mut draft = Draft::new("white");
    draft.chrome.header.left = "HEADERMARK".into();
    draft.chrome.header.center = "CENTER".into();
    draft.chrome.header.right = "RIGHT".into();
    draft.chrome.footer.left = "LEFT".into();
    draft.chrome.footer.center = "CENTER".into();
    draft.chrome.header.logo = "logo.svg".into();
    draft.chrome.footer.right = "FOOTERMARK {slide}/{total}".into();
    let mut previous = None::<String>;
    for (case, base, background, is_draft) in [
        ("editor-white", "white", "rgb(255, 255, 255)", true),
        ("editor-night", "night", "rgb(17, 17, 17)", true),
        ("saved-white", "white", "rgb(255, 255, 255)", false),
        ("saved-night", "night", "rgb(17, 17, 17)", false),
    ] {
        draft.base = base.into();
        let css = draft.css().unwrap();
        let rendered = if is_draft {
            render::generate_theme_preview(&source, &css, &library).unwrap()
        } else {
            library.save_css("custom:smoke-test", &css, previous.as_deref()).unwrap();
            let rendered = render::generate_with_library(&source, "custom:smoke-test", Some(&library)).unwrap();
            previous = Some(css);
            rendered
        };
        let path = dir.path().join(format!("{case}.html"));
        load(&web, &path, &rendered.html, "/0/0").unwrap();

        let deadline = Instant::now() + Duration::from_secs(35);
        let mut observed = Value::Null;
        let mut last_error = String::new();
        while Instant::now() < deadline {
            if let Ok(value) = inspect(&web).map_err(|error| { last_error = error; }) {
                observed = value;
                if observed["header"] == true && observed["footer"] == true &&
                    observed["logo"] == true && observed["layout"] == true && observed["background"] == background &&
                    observed["scroll"] == false { break; }
            }
            spin_until(Instant::now() + Duration::from_millis(100), || false);
        }
        assert_eq!(observed["background"], background, "{base}: {observed}; {last_error}");
        assert_eq!(observed["scroll"], false, "{base}: {observed}");
        for key in ["header", "footer", "logo", "layout"] {
            assert_eq!(observed[key], true, "{base}: {observed}; {last_error}");
        }
        println!("{case}: background and layout verified: {}", observed["geometry"]);
        println!("{case}: rendered bounds: {}", observed["details"]);
    }
    // Presets and Document mode must also switch the effective background.
    for (selection, background) in [("black", "rgb(25, 25, 25)"), (themes::DOCUMENT, "rgb(171, 205, 239)")] {
        let rendered = render::generate_with_library(&source, selection, Some(&library)).unwrap();
        let path = dir.path().join(format!("selection-{selection}.html"));
        load(&web, &path, &rendered.html, "/0/0").unwrap();
        let deadline = Instant::now() + Duration::from_secs(35);
        let mut observed = Value::Null;
        while Instant::now() < deadline {
            if let Ok(value) = inspect(&web) {
                observed = value;
                if observed["background"] == background && observed["ready"] == true { break; }
            }
            spin_until(Instant::now() + Duration::from_millis(100), || false);
        }
        assert_eq!(observed["background"], background, "{selection}: {observed}");
    }
    // Release the view and drain its pending GTK events on the same thread
    // that initialized GTK and WebKit. Do not bypass normal process teardown.
    web.stop_loading();
    window.set_child(None::<&gtk::Widget>);
    window.close();
    drop(web);
    drop(window);
    spin_until(Instant::now() + Duration::from_millis(250), || false);
    println!("WebKitGTK smoke test passed");
}
