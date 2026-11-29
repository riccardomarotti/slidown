//! Native GTK theme editor with an isolated, debounced Reveal.js preview.
use gtk::{glib, prelude::*};
use slidown::{render, theme_draft::{Draft, Visual}, themes};
use std::{cell::RefCell, rc::Rc, sync::mpsc, thread, time::{Duration, Instant}};
use webkit6::{prelude::*, WebView};

struct Controls {
    base: gtk::DropDown,
    entries: Vec<gtk::Entry>,
    advanced: gtk::TextBuffer,
}

impl Controls {
    fn draft(&self) -> Draft {
        let v: Vec<String> = self.entries.iter().map(|entry| entry.text().to_string()).collect();
        Draft {
            base: themes::BUILTIN.get(self.base.selected() as usize).unwrap_or(&"white").to_string(),
            advanced: self.advanced.text(&self.advanced.start_iter(), &self.advanced.end_iter(), true).to_string(),
            visual: Visual {
                background: v[0].clone(), foreground: v[1].clone(), heading_color: v[2].clone(),
                link_color: v[3].clone(), font: v[4].clone(), heading_font: v[5].clone(),
                font_size: v[6].clone(), heading_size: v[7].clone(), heading_transform: v[8].clone(),
                heading_weight: v[9].clone(), block_margin: v[10].clone(),
            },
        }
    }
}

fn labeled(grid: &gtk::Grid, row: i32, title: &str, widget: &impl IsA<gtk::Widget>) {
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    grid.attach(&label, 0, row, 1, 1);
    grid.attach(widget, 1, row, 1, 1);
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
    std::fs::write(&sample, "# Theme preview\n\nA sample presentation with **bold** and *italic* text.\n\n- Colors and typography\n- [Example link](https://example.com)\n\n## Details\n\nA vertical slide.\n").map_err(|e| e.to_string())?;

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
    name.set_text(themes::custom_name(selected).unwrap_or("my-theme"));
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
    let advanced = gtk::TextView::new();
    advanced.set_monospace(true);
    let buffer = advanced.buffer();
    buffer.set_text(&draft.advanced);
    let css_scroll = gtk::ScrolledWindow::builder().min_content_height(150).child(&advanced).build();
    let label = gtk::Label::new(Some("Advanced CSS")); label.set_xalign(0.0);
    form.append(&label); form.append(&css_scroll);
    let scroll = gtk::ScrolledWindow::builder().child(&form).build();
    body.set_start_child(Some(&scroll));
    let web = WebView::new();
    web.set_hexpand(true); web.set_vexpand(true);
    body.set_end_child(Some(&web));
    root.append(&body);
    let status = gtk::Label::new(Some("Preparing preview…"));
    status.set_xalign(0.0); status.set_wrap(true); status.set_hexpand(true);
    let save = gtk::Button::with_label("Save & Apply");
    save.add_css_class("suggested-action");
    let cancel = gtk::Button::with_label("Cancel");
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.append(&status); footer.append(&cancel); footer.append(&save); root.append(&footer);
    dialog.set_child(Some(&root));
    let controls = Rc::new(Controls { base, entries, advanced: buffer });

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
                    Ok(html) => { web.load_html(&html, None); status.set_text("Preview · changes not saved"); }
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
    save.connect_clicked(move |_| {
        let id = format!("custom:{}", name.text().trim());
        let expected = if id == original_id { original.as_deref() } else { None };
        let result = controls.draft().css().and_then(|css| library.save_css(&id, &css, expected).map_err(|e| e.to_string()));
        match result {
            Ok(()) => { on_saved(id); if let Some(dialog) = weak.upgrade() { dialog.close(); } }
            Err(error) => {
                if let Some(dialog) = weak.upgrade() {
                    gtk::AlertDialog::builder().message("Could not save theme").detail(error).build().show(Some(&dialog));
                }
            }
        }
    });
    dialog.present();
    Ok(())
}
