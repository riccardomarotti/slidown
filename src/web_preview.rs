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
