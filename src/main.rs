use gtk::{gio, glib, prelude::*};
use slidown::{config::Store, render::{self, Rendered, THEMES}, slides};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use webkit6::{prelude::*, WebView};

const DEBOUNCE: Duration = Duration::from_millis(180);
type RenderMessage = (u64, Result<Rendered, String>);

struct Session {
    path: Option<PathBuf>,
    theme: String,
    watcher: Option<gio::FileMonitor>,
    watch_error: Option<String>,
    config_error: Option<String>,
    pending: Option<Instant>,
    revision: u64,
    running: bool,
    tx: Sender<RenderMessage>,
    rx: Receiver<RenderMessage>,
    rendered: Option<Rendered>,
    preview: Option<PathBuf>,
    temp: tempfile::TempDir,
    web: WebView,
    status: gtk::Label,
}

impl Session {
    fn new(web: WebView, status: gtk::Label) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        Ok(Self {
            path: None, theme: "white".into(), watcher: None, watch_error: None, config_error: None,
            pending: None, revision: 0, running: false, tx, rx,
            rendered: None, preview: None, temp: tempfile::tempdir()?, web, status,
        })
    }

    fn queue(&mut self) {
        if self.path.is_some() {
            self.revision += 1;
            self.pending = Some(Instant::now() + DEBOUNCE);
            self.status.set_text("Updating preview…");
        }
    }

    fn tick(&mut self) {
        if let Ok((revision, result)) = self.rx.try_recv() {
            self.running = false;
            if revision == self.revision {
                match result {
                    Ok(rendered) => self.display(revision, rendered),
                    Err(error) => self.status.set_text(&error),
                }
            }
        }

        if self.running || !self.pending.is_some_and(|due| Instant::now() >= due) {
            return;
        }
        self.pending = None;
        let Some(path) = self.path.clone() else { return };
        let theme = self.theme.clone();
        let revision = self.revision;
        let tx = self.tx.clone();
        self.running = true;
        // No GTK or WebKit objects leave the main thread.
        thread::spawn(move || {
            let result = render::generate(&path, &theme);
            let _ = tx.send((revision, result));
        });
    }

    fn display(&mut self, revision: u64, rendered: Rendered) {
        let unchanged = self.rendered.as_ref().is_some_and(|old| old.html == rendered.html);
        if !unchanged {
            let target = self.rendered.as_ref()
                .and_then(|old| slides::first_change(&old.slides, &rendered.slides))
                .map(|position| position.fragment())
                .or_else(|| self.web.uri().and_then(|uri| {
                    uri.split_once('#').map(|(_, fragment)| fragment.to_owned())
                }))
                .unwrap_or_else(|| "/0/0".into());

            let path = self.temp.path().join(format!("preview-{revision}.html"));
            if let Err(error) = fs::write(&path, &rendered.html) {
                self.status.set_text(&format!("Could not write preview: {error}"));
                return;
            }
            let uri = gio::File::for_path(&path).uri();
            self.web.load_uri(&format!("{uri}#{target}"));
            if let Some(previous) = self.preview.replace(path) {
                let _ = fs::remove_file(previous);
            }
        }

        let mut message = format!("{} slides · Live preview", rendered.slides.len());
        if self.watch_error.is_some() {
            message.push_str(" · File monitoring unavailable; use Reload");
        }
        if self.config_error.is_some() {
            message.push_str(" · Preferences could not be loaded or saved");
        }
        self.status.set_text(&message);
        let warnings = [
            self.watch_error.as_deref().unwrap_or(""),
            self.config_error.as_deref().unwrap_or(""),
            &rendered.warnings,
        ]
            .join("\n");
        self.status.set_tooltip_text(Some(warnings.trim()));
        self.rendered = Some(rendered);
    }
}

fn open_document(
    state: &Rc<RefCell<Session>>,
    window: &gtk::ApplicationWindow,
    theme_dropdown: &gtk::DropDown,
    path: PathBuf,
) {
    let path = if path.is_absolute() {
        path
    } else {
        match std::env::current_dir() {
            Ok(dir) => dir.join(path),
            Err(error) => {
                state.borrow().status.set_text(&error.to_string());
                return;
            }
        }
    };
    let path = path.canonicalize().unwrap_or(path);
    let Some(parent) = path.parent().map(|p| p.to_path_buf()) else { return };
    let (theme, config_error) = match Store::user().and_then(|store| store.theme(&path)) {
        Ok(theme) => (theme, None),
        Err(error) => ("white".into(), Some(error.to_string())),
    };
    let selected = THEMES.iter().position(|candidate| *candidate == theme.as_str()).unwrap_or(0) as u32;
    let mut session = state.borrow_mut();
    if let Some(watcher) = session.watcher.take() {
        watcher.cancel();
    }
    session.path = Some(path.clone());
    session.theme = theme;
    session.config_error = config_error;
    session.rendered = None;
    session.watch_error = None;
    session.web.load_html("<html><body></body></html>", None);
    window.set_title(Some(&format!("Slidown — {}", path.file_name()
        .map(|name| name.to_string_lossy()).unwrap_or_else(|| path.to_string_lossy()))));

    // Watch the parent directory, not the file inode: editors commonly save
    // by renaming a temporary file over the original.
    match gio::File::for_path(parent).monitor_directory(
        gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE,
    ) {
        Ok(watcher) => {
            let weak = Rc::downgrade(state);
            watcher.connect_changed(move |_, file, other, _| {
                let matches = file.path().as_deref() == Some(path.as_path())
                    || other.and_then(|file| file.path()).as_deref() == Some(path.as_path());
                if matches {
                    if let Some(state) = weak.upgrade() {
                        state.borrow_mut().queue();
                    }
                }
            });
            session.watcher = Some(watcher);
        }
        Err(error) => session.watch_error = Some(error.to_string()),
    }
    session.queue();
    // GTK property notifications run synchronously; release the RefCell before
    // selecting the saved theme. The callback sees that the theme is unchanged.
    drop(session);
    theme_dropdown.set_selected(selected);
    theme_dropdown.set_sensitive(true);
}

fn build_window(app: &gtk::Application, path: Option<PathBuf>) {
    let window = gtk::ApplicationWindow::builder()
        .application(app).title("Slidown").default_width(1100).default_height(700).build();
    let web = WebView::new();
    web.set_hexpand(true);
    web.set_vexpand(true);
    let status = gtk::Label::new(Some("Open a Markdown file to begin"));
    status.set_xalign(0.0);
    status.set_margin_start(12);
    status.set_margin_end(12);
    status.set_margin_top(6);
    status.set_margin_bottom(6);
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let state = match Session::new(web.clone(), status.clone()) {
        Ok(state) => Rc::new(RefCell::new(state)),
        Err(error) => {
            eprintln!("Could not create temporary directory: {error}");
            window.set_child(Some(&gtk::Label::new(Some(&error.to_string()))));
            window.present();
            return;
        }
    };

    let header = gtk::HeaderBar::new();
    let open = gtk::Button::with_label("Open");
    let editor = gtk::Button::with_label("Editor");
    let reload = gtk::Button::with_label("Reload");
    let theme = gtk::DropDown::from_strings(THEMES);
    theme.set_sensitive(false);
    let edit_mode = gtk::ToggleButton::with_label("Edit mode");
    edit_mode.set_tooltip_text(Some("Translucent preview (F2)"));
    let fullscreen = gtk::Button::with_label("Fullscreen");
    header.pack_start(&open);
    header.pack_start(&editor);
    header.pack_start(&reload);
    header.pack_end(&fullscreen);
    header.pack_end(&theme);
    header.pack_end(&edit_mode);
    window.set_titlebar(Some(&header));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&web);
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status.set_hexpand(true);
    footer.append(&status);

    let opacity_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    opacity_controls.set_margin_end(12);
    opacity_controls.append(&gtk::Label::new(Some("Opacity")));
    let opacity = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.35, 1.0, 0.05);
    opacity.set_value(0.8);
    opacity.set_draw_value(false);
    opacity.set_size_request(110, -1);
    opacity.set_tooltip_text(Some("Adjust preview window opacity"));
    opacity_controls.append(&opacity);
    opacity_controls.set_visible(false);
    footer.append(&opacity_controls);
    content.append(&footer);
    window.set_child(Some(&content));

    let weak = Rc::downgrade(&state);
    let weak_window = window.downgrade();
    let theme_for_open = theme.clone();
    open.connect_clicked(move |_| {
        if let (Some(state), Some(window)) = (weak.upgrade(), weak_window.upgrade()) {
            let dialog = gtk::FileDialog::builder().title("Open Markdown presentation").build();
            let parent = window.clone();
            let theme = theme_for_open.clone();
            dialog.open(Some(&window), gio::Cancellable::NONE, move |result| {
                if let Ok(file) = result {
                    if let Some(path) = file.path() {
                        open_document(&state, &parent, &theme, path);
                    } else {
                        state.borrow().status.set_text("Select a local Markdown file");
                    }
                }
            });
        }
    });

    let weak = Rc::downgrade(&state);
    editor.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            let session = state.borrow();
            if let Some(path) = &session.path {
                let uri = gio::File::for_path(path).uri();
                if let Err(error) = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE) {
                    session.status.set_text(&format!("Could not open editor: {error}"));
                }
            }
        }
    });

    let weak = Rc::downgrade(&state);
    reload.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            state.borrow_mut().queue();
        }
    });

    let weak = Rc::downgrade(&state);
    theme.connect_selected_notify(move |dropdown| {
        if let (Some(state), Some(theme)) = (weak.upgrade(), THEMES.get(dropdown.selected() as usize)) {
            let mut session = state.borrow_mut();
            if session.theme == *theme {
                return;
            }
            let Some(path) = session.path.clone() else { return };
            session.theme = (*theme).into();
            session.config_error = Store::user()
                .and_then(|store| store.save_theme(&path, theme))
                .err()
                .map(|error| error.to_string());
            session.queue();
        }
    });

    let weak_window = window.downgrade();
    let opacity_for_toggle = opacity.clone();
    edit_mode.connect_toggled(move |toggle| {
        if let Some(window) = weak_window.upgrade() {
            let active = toggle.is_active();
            window.set_opacity(if active { opacity_for_toggle.value() } else { 1.0 });
            opacity_controls.set_visible(active);
        }
    });

    let weak_window = window.downgrade();
    let weak_edit = edit_mode.downgrade();
    opacity.connect_value_changed(move |scale| {
        if let (Some(window), Some(edit)) = (weak_window.upgrade(), weak_edit.upgrade()) {
            if edit.is_active() {
                window.set_opacity(scale.value());
            }
        }
    });

    // Presentations must always be fully opaque, including when the window
    // manager changes fullscreen state independently of our shortcuts.
    let weak_edit = edit_mode.downgrade();
    window.connect_fullscreened_notify(move |window| {
        if let Some(edit) = weak_edit.upgrade() {
            if window.is_fullscreen() {
                edit.set_active(false);
            }
            edit.set_sensitive(!window.is_fullscreen());
        }
    });

    let weak_window = window.downgrade();
    let weak_edit = edit_mode.downgrade();
    fullscreen.connect_clicked(move |_| {
        if let Some(window) = weak_window.upgrade() {
            if window.is_fullscreen() {
                window.unfullscreen();
            } else {
                if let Some(edit) = weak_edit.upgrade() { edit.set_active(false); }
                window.fullscreen();
            }
        }
    });

    // GTK handles the Escape/F11 shortcut even when the preview has focus.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak_window = window.downgrade();
    let weak_edit = edit_mode.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if let Some(window) = weak_window.upgrade() {
            if key == gtk::gdk::Key::F2 && !window.is_fullscreen() {
                if let Some(edit) = weak_edit.upgrade() {
                    edit.set_active(!edit.is_active());
                }
                return glib::Propagation::Stop;
            }
            if key == gtk::gdk::Key::F11 {
                if window.is_fullscreen() {
                    window.unfullscreen();
                } else {
                    if let Some(edit) = weak_edit.upgrade() { edit.set_active(false); }
                    window.fullscreen();
                }
                return glib::Propagation::Stop;
            }
            if key == gtk::gdk::Key::Escape && window.is_fullscreen() {
                window.unfullscreen();
                return glib::Propagation::Stop;
            }
            if key == gtk::gdk::Key::Escape {
                if let Some(edit) = weak_edit.upgrade() {
                    if edit.is_active() {
                        edit.set_active(false);
                        return glib::Propagation::Stop;
                    }
                }
            }
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);

    // Keep the session alive for the lifetime of the window. All other
    // callbacks use weak references; closing releases the monitor and files.
    let keep_alive = state.clone();
    window.connect_close_request(move |_| {
        if let Some(watcher) = keep_alive.borrow_mut().watcher.take() {
            watcher.cancel();
        }
        glib::Propagation::Proceed
    });
    let weak = Rc::downgrade(&state);
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let Some(state) = weak.upgrade() else { return glib::ControlFlow::Break };
        state.borrow_mut().tick();
        glib::ControlFlow::Continue
    });

    if let Some(path) = path {
        open_document(&state, &window, &theme, path);
    } else {
        web.load_html("<html><body style='font-family:sans-serif;text-align:center;margin-top:15vh'><h1>Slidown</h1><p>Open a Markdown presentation to get started.</p></body></html>", None);
    }
    window.present();
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("io.github.riccardomarotti.Slidown")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(|app| build_window(app, None));
    app.connect_open(|app, files, _| {
        for file in files {
            if let Some(path) = file.path() {
                build_window(app, Some(path));
            }
        }
    });
    app.run()
}
