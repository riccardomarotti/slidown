//! Native GTK theme editor with an isolated, debounced Reveal.js preview.
use gtk::{gio, glib, prelude::*};
use slidown::{chrome::{Band, Chrome}, render, theme_draft::{Draft, Visual}, themes};
use std::{cell::RefCell, rc::Rc, sync::mpsc, thread, time::{Duration, Instant}};
use webkit6::{prelude::*, WebView};

struct Controls {
    base: gtk::DropDown,
    entries: Vec<gtk::Entry>,
    advanced: gtk::TextBuffer,
    header: BandControls,
    footer: BandControls,
}

impl Controls {
    fn draft(&self) -> Draft {
        let v: Vec<String> = self.entries.iter().map(|entry| entry.text().to_string()).collect();
        Draft {
            base: themes::BUILTIN.get(self.base.selected() as usize).unwrap_or(&"white").to_string(),
            advanced: self.advanced.text(&self.advanced.start_iter(), &self.advanced.end_iter(), true).to_string(),
            chrome: Chrome { header: self.header.band(), footer: self.footer.band() },
            visual: Visual {
                background: v[0].clone(), foreground: v[1].clone(), heading_color: v[2].clone(),
                link_color: v[3].clone(), font: v[4].clone(), heading_font: v[5].clone(),
                font_size: v[6].clone(), heading_size: v[7].clone(), heading_transform: v[8].clone(),
                heading_weight: v[9].clone(), block_margin: v[10].clone(),
            },
        }
    }
}

struct BandControls {
    entries: Vec<gtk::Entry>,
    position: gtk::DropDown,
    hide_first: gtk::CheckButton,
    separator: gtk::CheckButton,
    embedded_logo: Rc<RefCell<Option<String>>>,
}

impl BandControls {
    fn band(&self) -> Band {
        let v: Vec<String> = self.entries.iter().map(|entry| entry.text().to_string()).collect();
        Band {
            left: v[0].clone(), center: v[1].clone(), right: v[2].clone(),
            logo: self.embedded_logo.borrow().clone().unwrap_or_else(|| v[3].trim().to_owned()), color: v[4].clone(),
            font_size: v[5].clone(), inset: v[6].clone(),
            logo_position: ["left", "center", "right"].get(self.position.selected() as usize)
                .unwrap_or(&"left").to_string(),
            hide_first: self.hide_first.is_active(),
            separator: self.separator.is_active(),
        }
    }
}

fn band_controls(parent: &gtk::Window, title: &str, band: Band) -> (gtk::Expander, BandControls) {
    let expander = gtk::Expander::new(Some(title));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.set_margin_top(8);
    let grid = gtk::Grid::builder().column_spacing(10).row_spacing(8).build();
    let embedded_logo = Rc::new(RefCell::new(if band.logo.starts_with("data:") { Some(band.logo.clone()) } else { None }));
    let fields = [
        ("Left", "{title}", band.left),
        ("Center", "{author}", band.center),
        ("Right", "{slide} / {total}", band.right),
        ("Logo", "Image file (optional)", band.logo),
        ("Color", "#RRGGBB (optional)", band.color),
        ("Text size (px)", "18", band.font_size),
        ("Side inset (px)", "24", band.inset),
    ];
    let mut entries = Vec::new();
    for (i, (label, hint, value)) in fields.into_iter().enumerate() {
        let entry = gtk::Entry::new();
        entry.set_hexpand(true);
        entry.set_placeholder_text(Some(hint));
        if i == 3 && embedded_logo.borrow().is_some() {
            entry.set_placeholder_text(Some("Embedded logo"));
        } else {
            entry.set_text(&value);
        }
        if i == 3 {
            let embedded = embedded_logo.clone();
            entry.connect_changed(move |_| { embedded.borrow_mut().take(); });
            let browse = gtk::Button::with_label("Browse…");
            let weak_parent = parent.downgrade();
            let weak_entry = entry.downgrade();
            browse.connect_clicked(move |_| {
                let Some(parent) = weak_parent.upgrade() else { return };
                let dialog = gtk::FileDialog::builder().title("Choose a logo").modal(true).build();
                let filter = gtk::FileFilter::new();
                filter.set_name(Some("Images"));
                filter.add_mime_type("image/*");
                let filters = gio::ListStore::new::<gtk::FileFilter>();
                filters.append(&filter);
                dialog.set_filters(Some(&filters));
                let weak_entry = weak_entry.clone();
                dialog.open(Some(&parent), gio::Cancellable::NONE, move |result| {
                    if let (Ok(file), Some(entry)) = (result, weak_entry.upgrade()) {
                        if let Some(path) = file.path() { entry.set_text(&path.to_string_lossy()); }
                    }
                });
            });
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.append(&entry); row.append(&browse);
            let clear = gtk::Button::with_label("Clear");
            let weak_entry = entry.downgrade();
            let embedded = embedded_logo.clone();
            clear.connect_clicked(move |_| {
                embedded.borrow_mut().take();
                if let Some(entry) = weak_entry.upgrade() {
                    entry.set_text("");
                    entry.set_placeholder_text(Some("Image file (optional)"));
                }
            });
            row.append(&clear);
            labeled(&grid, i as i32, label, &row);
        } else {
            labeled(&grid, i as i32, label, &entry);
        }
        entries.push(entry);
    }
    let position = gtk::DropDown::from_strings(&["Left", "Center", "Right"]);
    position.set_selected(match band.logo_position.as_str() { "center" => 1, "right" => 2, _ => 0 });
    labeled(&grid, 7, "Logo alignment", &position);
    content.append(&grid);
    let separator = gtk::CheckButton::with_label("Show separator line");
    separator.set_active(band.separator);
    let hide_first = gtk::CheckButton::with_label("Hide on first slide");
    hide_first.set_active(band.hide_first);
    content.append(&separator);
    content.append(&hide_first);
    let hint = gtk::Label::new(Some("Use {title}, {author}, {date}, {slide}, {total}. Leave all text and logo fields empty to disable this band."));
    hint.set_wrap(true); hint.set_xalign(0.0);
    content.append(&hint);
    expander.set_child(Some(&content));
    (expander, BandControls { entries, position, hide_first, separator, embedded_logo })
}

fn labeled(grid: &gtk::Grid, row: i32, title: &str, widget: &impl IsA<gtk::Widget>) {
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    grid.attach(&label, 0, row, 1, 1);
    grid.attach(widget, 1, row, 1, 1);
}

fn show_save_error(dialog: &gtk::Window, error: &str) {
    gtk::AlertDialog::builder().message("Could not save theme")
        .detail(error).build().show(Some(dialog));
}

pub fn open(parent: &gtk::ApplicationWindow, selected: &str, on_saved: impl Fn(String) + 'static) -> Result<(), String> {
    let library = themes::Library::user().map_err(|e| e.to_string())?;
    library.ensure_directory().map_err(|e| e.to_string())?;
    let original = if themes::custom_name(selected).is_some() {
        Some(library.load_css(selected).map_err(|e| e.to_string())?)
    } else { None };
    let draft = original.as_deref().map(Draft::parse).unwrap_or_else(|| Draft::new(selected));
    let original_id = selected.to_owned();
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let sample = temp.path().join("sample.md");
    std::fs::write(&sample, "---\ntitle: Theme preview\nauthor: Sample author\ndate: 2026\n---\n\n# Typography\n\nA sample presentation with **bold** and *italic* text.\n\n- Colors and typography\n- [Example link](https://example.com)\n\n## Details\n\nA vertical slide.\n").map_err(|e| e.to_string())?;

    let dialog = gtk::Window::builder().title("Theme Editor").transient_for(parent)
        .modal(true).default_width(1050).default_height(720).build();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_margin_top(12); root.set_margin_bottom(12);
    root.set_margin_start(12); root.set_margin_end(12);
    let body = gtk::Paned::new(gtk::Orientation::Horizontal);
    body.set_vexpand(true);
    body.set_position(390);
    let form = gtk::Box::new(gtk::Orientation::Vertical, 10);
    form.set_margin_end(12);
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(8).build();
    let name = gtk::Entry::new();
    name.set_hexpand(true);
    let initial_name = match themes::custom_name(selected) {
        Some(name) => name.to_owned(),
        None => library.available_name("my-theme").map_err(|e| e.to_string())?,
    };
    name.set_text(&initial_name);
    labeled(&grid, 0, "Theme name", &name);
    let base = gtk::DropDown::from_strings(themes::BUILTIN);
    base.set_selected(themes::BUILTIN.iter().position(|v| *v == draft.base.as_str()).unwrap_or(0) as u32);
    labeled(&grid, 1, "Base theme", &base);

    let v = draft.visual;
    let fields = [
        ("Background", "#RRGGBB", v.background), ("Text color", "#RRGGBB", v.foreground),
        ("Heading color", "#RRGGBB", v.heading_color), ("Link color", "#RRGGBB", v.link_color),
        ("Text font", "e.g. Inter", v.font), ("Heading font", "e.g. Georgia", v.heading_font),
        ("Text size (px)", "12–120", v.font_size), ("H1 size (px)", "16–240", v.heading_size),
        ("Heading case", "none / uppercase / lowercase", v.heading_transform),
        ("Heading weight", "100–900", v.heading_weight), ("Block spacing (px)", "0–120", v.block_margin),
    ];
    let mut entries = Vec::new();
    for (i, (title, hint, value)) in fields.into_iter().enumerate() {
        let entry = gtk::Entry::new();
        entry.set_hexpand(true); entry.set_placeholder_text(Some(hint)); entry.set_text(&value);
        if i < 4 {
            let chooser = gtk::ColorButton::new();
            if let Ok(rgba) = gtk::gdk::RGBA::parse(&value) { chooser.set_rgba(&rgba); }
            let weak = entry.downgrade();
            chooser.connect_color_set(move |chooser| {
                if let Some(entry) = weak.upgrade() {
                    let rgba = chooser.rgba();
                    let byte = |v: f32| (v.clamp(0.0, 1.0)*255.0).round() as u8;
                    entry.set_text(&format!("#{:02x}{:02x}{:02x}",byte(rgba.red()),byte(rgba.green()),byte(rgba.blue())));
                }
            });
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.append(&entry); row.append(&chooser);
            labeled(&grid, i as i32 + 2, title, &row);
        } else {
            labeled(&grid, i as i32 + 2, title, &entry);
        }
        entries.push(entry);
    }
    form.append(&grid);
    let hint = gtk::Label::new(Some("Leave any field empty to inherit its value. Visual overrides are applied after advanced CSS."));
    hint.set_wrap(true); hint.set_xalign(0.0); form.append(&hint);
    let (header_section, header) = band_controls(&dialog, "Header", draft.chrome.header);
    let (footer_section, footer_controls) = band_controls(&dialog, "Footer", draft.chrome.footer);
    form.append(&header_section);
    form.append(&footer_section);
    let advanced = gtk::TextView::new();
    advanced.set_monospace(true);
    let buffer = advanced.buffer();
    buffer.set_text(&draft.advanced);
    let css_scroll = gtk::ScrolledWindow::builder().min_content_height(150).child(&advanced).build();
    let label = gtk::Label::new(Some("Advanced CSS")); label.set_xalign(0.0);
    form.append(&label); form.append(&css_scroll);
    let font_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for (caption, index) in [("Embed text font…", 4usize), ("Embed heading font…", 5usize)] {
        let button = gtk::Button::with_label(caption);
        let weak_dialog = dialog.downgrade();
        let weak_entry = entries[index].downgrade();
        let weak_buffer = buffer.downgrade();
        button.connect_clicked(move |_| {
            let Some(dialog) = weak_dialog.upgrade() else { return };
            let picker = gtk::FileDialog::builder().title("Choose a font file").modal(true).build();
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Font files"));
            for pattern in ["*.woff", "*.woff2", "*.ttf", "*.otf", "*.WOFF", "*.WOFF2", "*.TTF", "*.OTF"] {
                filter.add_pattern(pattern);
            }
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            picker.set_filters(Some(&filters));
            let weak_entry = weak_entry.clone();
            let weak_buffer = weak_buffer.clone();
            let weak_dialog = weak_dialog.clone();
            picker.open(Some(&dialog), gio::Cancellable::NONE, move |result| {
                let Ok(file) = result else { return };
                let result = file.path().ok_or_else(|| "Choose a local font file".to_owned())
                    .and_then(|path| slidown::portable::font_face(&path).map_err(|e| e.to_string()));
                match result {
                    Ok((family, css)) => {
                        if let (Some(entry), Some(buffer)) = (weak_entry.upgrade(), weak_buffer.upgrade()) {
                            buffer.insert(&mut buffer.end_iter(), &css);
                            entry.set_text(&family);
                        }
                    }
                    Err(error) => {
                        if let Some(dialog) = weak_dialog.upgrade() {
                            gtk::AlertDialog::builder().message("Could not embed font").detail(error).build().show(Some(&dialog));
                        }
                    }
                }
            });
        });
        font_buttons.append(&button);
    }
    form.append(&font_buttons);
    let scroll = gtk::ScrolledWindow::builder().child(&form).build();
    body.set_start_child(Some(&scroll));
    let web = WebView::new();
    web.set_hexpand(true); web.set_vexpand(true);
    body.set_end_child(Some(&web));
    root.append(&body);
    let status = gtk::Label::new(Some("Preparing preview…"));
    status.set_xalign(0.0); status.set_wrap(true); status.set_hexpand(true);
    crate::web_preview::report_load_errors(&web, &status);
    let save = gtk::Button::with_label("Save & Apply");
    save.add_css_class("suggested-action");
    let cancel = gtk::Button::with_label("Cancel");
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.append(&status); footer.append(&cancel); footer.append(&save); root.append(&footer);
    dialog.set_child(Some(&root));
    let controls = Rc::new(Controls { base, entries, advanced: buffer, header, footer: footer_controls });

    // Poll the small draft state, debounce changes, and keep Pandoc off the GTK thread.
    let (tx, rx) = mpsc::channel::<(u64, Result<String, String>)>();
    let weak_window = dialog.downgrade();
    let weak_web = web.downgrade();
    let weak_status = status.downgrade();
    let weak_save = save.downgrade();
    let preview_controls = controls.clone();
    let mut last: Option<Draft> = None;
    let mut pending: Option<Instant> = None;
    let mut revision = 0u64;
    let mut running = false;
    let mut previous_preview = None::<std::path::PathBuf>;
    let library_root = library.root().to_path_buf();
    let timer = glib::timeout_add_local(Duration::from_millis(100), move || {
        let (Some(_window), Some(web), Some(status), Some(save)) =
            (weak_window.upgrade(), weak_web.upgrade(), weak_status.upgrade(), weak_save.upgrade()) else { return glib::ControlFlow::Break };
        let _keep_temp = &temp;
        let draft = preview_controls.draft();
        let css = draft.css();
        if last.as_ref() != Some(&draft) {
            last = Some(draft);
            revision += 1;
            pending = Some(Instant::now() + Duration::from_millis(250));
            match &css {
                Ok(_) => { status.set_text("Updating preview…"); save.set_sensitive(true); }
                Err(error) => { status.set_text(error); save.set_sensitive(false); }
            }
        }
        if let Ok((rev, result)) = rx.try_recv() {
            running = false;
            if rev == revision {
                match result {
                    Ok(html) => {
                        // Match the main window and PDF exporter: load a unique
                        // file URL, not an about:blank HTML string. Preserve the
                        // current sample slide when adjusting the controls.
                        let path = temp.path().join(format!("preview-{rev}.html"));
                        let fragment = crate::web_preview::fragment(&web);
                        match crate::web_preview::load(&web, &path, &html, &fragment) {
                            Ok(()) => {
                                if let Some(previous) = previous_preview.replace(path) {
                                    let _ = std::fs::remove_file(previous);
                                }
                                status.set_text("Preview · changes not saved");
                            }
                            Err(error) => status.set_text(&format!("Could not write preview: {error}")),
                        }
                    }
                    Err(error) => status.set_text(&error),
                }
            }
        }
        if !running && pending.is_some_and(|due| Instant::now() >= due) {
            pending = None;
            if let Ok(css) = css {
                let tx = tx.clone();
                let path = sample.clone();
                let library_root = library_root.clone();
                let rev = revision;
                running = true;
                thread::spawn(move || {
                    let library = themes::Library::new(library_root);
                    let result = render::generate_theme_preview(&path, &css, &library).map(|r| r.html);
                    let _ = tx.send((rev, result));
                });
            }
        }
        glib::ControlFlow::Continue
    });
    let timer = Rc::new(RefCell::new(Some(timer)));
    dialog.connect_close_request(move |_| {
        if let Some(timer) = timer.borrow_mut().take() { timer.remove(); }
        glib::Propagation::Proceed
    });
    let weak = dialog.downgrade();
    cancel.connect_clicked(move |_| { if let Some(dialog) = weak.upgrade() { dialog.close(); } });
    let weak = dialog.downgrade();
    let library = Rc::new(library);
    let on_saved = Rc::new(on_saved);
    save.connect_clicked(move |_| {
        let Some(dialog) = weak.upgrade() else { return };
        let id = format!("custom:{}", name.text().trim());
        if themes::custom_name(&id).is_none() {
            gtk::AlertDialog::builder().message("Invalid theme name")
                .detail("Use 1–80 ASCII letters, numbers, hyphens or underscores.")
                .build().show(Some(&dialog));
            return;
        }
        let css = match controls.draft().css() {
            Ok(css) => css,
            Err(error) => {
                show_save_error(&dialog, &error);
                return;
            }
        };
        let expected = if id == original_id { original.as_deref() } else { None };
        match library.save_css(&id, &css, expected) {
            Ok(()) => {
                on_saved(id);
                dialog.close();
            }
            Err(error) if expected.is_none() && error.kind() == std::io::ErrorKind::AlreadyExists => {
                // Only replace the exact version the user is consenting to.
                // A later external change still produces a conflict.
                let existing = match library.load_css(&id) {
                    Ok(existing) => existing,
                    Err(error) => {
                        show_save_error(&dialog, &error.to_string());
                        return;
                    }
                };
                let confirm = gtk::AlertDialog::builder()
                    .message(format!("Replace theme '{}'?", themes::custom_name(&id).unwrap_or("")))
                    .detail("A theme with this name already exists. Replace it, or cancel and choose another name.")
                    .modal(true).build();
                confirm.set_buttons(&["Cancel", "Replace"]);
                confirm.set_cancel_button(0);
                confirm.set_default_button(0);
                let weak = dialog.downgrade();
                let library = library.clone();
                let on_saved = on_saved.clone();
                confirm.choose(Some(&dialog), gio::Cancellable::NONE, move |result| {
                    if !matches!(result, Ok(1)) { return; }
                    let Some(dialog) = weak.upgrade() else { return };
                    match library.save_css(&id, &css, Some(&existing)) {
                        Ok(()) => {
                            on_saved(id);
                            dialog.close();
                        }
                        Err(error) => show_save_error(&dialog, &error.to_string()),
                    }
                });
            }
            Err(error) => show_save_error(&dialog, &error.to_string()),
        }
    });
    dialog.present();
    Ok(())
}
