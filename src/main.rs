use gtk::{gio, glib, prelude::*};
use slidown::{config::{Store, WindowState}, export::{self, Format}, render::{self, Rendered}, slides, themes};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use webkit6::{prelude::*, WebView};

mod theme_editor;
mod web_preview;

const APP_ID: &str = "io.github.riccardomarotti.Slidown";
const ICON_NAME: &str = "slidown";
const DEBOUNCE: Duration = Duration::from_millis(180);
type RenderMessage = (u64, Result<Rendered, String>);

struct Session {
    path: Option<PathBuf>,
    theme: String,
    updating_themes: bool,
    watcher: Option<gio::FileMonitor>,
    watch_error: Option<String>,
    config_error: Option<String>,
    pending: Option<Instant>,
    revision: u64,
    running: bool,
    force_reload: bool,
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
            path: None, theme: themes::DOCUMENT.into(), updating_themes: false, watcher: None, watch_error: None, config_error: None,
            pending: None, revision: 0, running: false, force_reload: false, tx, rx,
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

    fn queue_reload(&mut self) {
        self.force_reload = true;
        self.queue();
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
        if self.force_reload || !unchanged {
            let target = self.rendered.as_ref()
                .and_then(|old| slides::first_change(&old.slides, &rendered.slides))
                .map(|position| position.fragment())
                .or_else(|| self.web.uri().and_then(|uri| {
                    uri.split_once('#').map(|(_, fragment)| fragment.to_owned())
                }))
                .unwrap_or_else(|| "/0/0".into());

            let path = self.temp.path().join(format!("preview-{revision}.html"));
            if let Err(error) = web_preview::load(&self.web, &path, &rendered.html, &target) {
                self.status.set_text(&format!("Could not write preview: {error}"));
                return;
            }
            self.force_reload = false;
            if let Some(previous) = self.preview.replace(path) {
                let _ = fs::remove_file(previous);
            }
        }

        let mut message = format!("{} slides · Live preview", rendered.slides.len());
        if let Some(effective) = rendered.effective_theme() {
            message.push_str(&format!(" · {}", themes::label(&effective)));
        }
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
    let (theme, mut config_error) = match Store::user().and_then(|store| store.theme(&path)) {
        Ok(theme) => (theme, None),
        Err(error) => (themes::DOCUMENT.into(), Some(error.to_string())),
    };
    if path.is_file() {
        if let Err(error) = Store::user().and_then(|store| store.remember_document(&path)) {
            config_error = Some(error.to_string());
        }
    }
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
    refresh_theme_dropdown(state, theme_dropdown);
    theme_dropdown.set_sensitive(true);
}

fn refresh_theme_dropdown(state: &Rc<RefCell<Session>>, dropdown: &gtk::DropDown) {
    let mut choices = themes::Library::user().and_then(|library| library.selections())
        .unwrap_or_else(|_| themes::default_selections());
    let selected_id = {
        let mut session = state.borrow_mut();
        session.updating_themes = true;
        session.theme.clone()
    };
    // Keep the saved ID even if its CSS has been moved or deleted, so the
    // renderer can report a missing theme rather than silently change it.
    if !choices.contains(&selected_id) {
        choices.push(selected_id.clone());
    }
    let selected = choices.iter().position(|id| id == &selected_id).unwrap_or(0) as u32;
    let labels: Vec<String> = choices.iter().map(|id| themes::label(id)).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let model = gtk::StringList::new(&labels);
    dropdown.set_model(Some(&model));
    dropdown.set_selected(selected);
    state.borrow_mut().updating_themes = false;
}

fn apply_theme(state: &Rc<RefCell<Session>>, theme: &str, force: bool) {
    let mut session = state.borrow_mut();
    if session.updating_themes || (!force && session.theme == theme) {
        return;
    }
    let Some(path) = session.path.clone() else { return };
    session.theme = theme.into();
    session.config_error = Store::user()
        .and_then(|store| store.save_theme(&path, theme))
        .err()
        .map(|error| error.to_string());
    session.queue_reload();
}

fn request_export(
    state: &Rc<RefCell<Session>>,
    window: &gtk::ApplicationWindow,
    menu: &gtk::MenuButton,
    format: Format,
) {
    let (source, theme) = {
        let session = state.borrow();
        let Some(source) = session.path.clone() else {
            session.status.set_text("Open a presentation before exporting");
            return;
        };
        (source, session.theme.clone())
    };

    let suggested = source.with_extension(format.extension());
    let dialog = gtk::FileDialog::builder()
        .title(format!("Export {}", format.label()))
        .accept_label("Export")
        .modal(true)
        .build();
    if let Some(name) = suggested.file_name() {
        dialog.set_initial_name(Some(&name.to_string_lossy()));
    }
    if let Some(parent) = suggested.parent() {
        dialog.set_initial_folder(Some(&gio::File::for_path(parent)));
    }

    let weak_state = Rc::downgrade(state);
    let weak_window = window.downgrade();
    let weak_menu = menu.downgrade();
    dialog.save(Some(window), gio::Cancellable::NONE, move |result| {
        let Ok(file) = result else { return };
        let (Some(state), Some(window), Some(menu)) =
            (weak_state.upgrade(), weak_window.upgrade(), weak_menu.upgrade()) else { return };
        let Some(destination) = file.path() else {
            state.borrow().status.set_text("Choose a local export destination");
            return;
        };
        menu.set_sensitive(false);
        state.borrow().status.set_text(&format!("Exporting {}…", format.label()));

        let (tx, rx) = mpsc::channel();
        let output = destination.clone();
        thread::spawn(move || {
            let _ = tx.send(export::save(&source, &theme, &output, format));
        });

        let weak_state = Rc::downgrade(&state);
        let weak_window = window.downgrade();
        let weak_menu = menu.downgrade();
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => Err("Export worker stopped unexpectedly".into()),
            };
            if let Some(menu) = weak_menu.upgrade() {
                menu.set_sensitive(true);
            }
            if let Some(state) = weak_state.upgrade() {
                let session = state.borrow();
                match &result {
                    Ok(warnings) => {
                        session.status.set_text(&format!("Exported {}: {}", format.label(), destination.display()));
                        session.status.set_tooltip_text(Some(warnings));
                    }
                    Err(_) => session.status.set_text("Export failed"),
                }
            }
            if let (Err(error), Some(window)) = (result, weak_window.upgrade()) {
                gtk::AlertDialog::builder()
                    .message(format!("{} export failed", format.label()))
                    .detail(error)
                    .build()
                    .show(Some(&window));
            }
            glib::ControlFlow::Break
        });
    });
}

fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_tooltip_text(Some(tooltip));
    button
}

fn open_in_browser(state: &Rc<RefCell<Session>>, button: &gtk::Button) {
    let (source, theme) = {
        let session = state.borrow();
        let Some(source) = session.path.clone() else {
            session.status.set_text("Open a presentation first");
            return;
        };
        session.status.set_text("Preparing browser presentation…");
        (source, session.theme.clone())
    };
    button.set_sensitive(false);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(export::browser_snapshot(&source, &theme));
    });
    let weak_state = Rc::downgrade(state);
    let weak_button = button.downgrade();
    glib::timeout_add_local(Duration::from_millis(100), move || {
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => Err("Browser export worker stopped".into()),
        };
        if let Some(button) = weak_button.upgrade() {
            button.set_sensitive(true);
        }
        if let Some(state) = weak_state.upgrade() {
            let result = result.and_then(|path| {
                let uri = gio::File::for_path(&path).uri();
                // Use the configured web browser rather than an HTML editor.
                let opened = if let Some(browser) = gio::AppInfo::default_for_uri_scheme("https") {
                    browser.launch_uris(&[uri.as_str()], gio::AppLaunchContext::NONE)
                } else {
                    gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE)
                };
                opened.map_err(|error| error.to_string())
            });
            let session = state.borrow();
            match result {
                Ok(()) => session.status.set_text("Opened presentation in browser"),
                Err(error) => session.status.set_text(&format!("Could not open browser: {error}")),
            }
        }
        glib::ControlFlow::Break
    });
}

fn theme_menu(
    state: &Rc<RefCell<Session>>,
    window: &gtk::ApplicationWindow,
    dropdown: &gtk::DropDown,
) -> gtk::MenuButton {
    let menu = gtk::MenuButton::new();
    menu.set_icon_name("preferences-desktop-theme-symbolic");
    menu.set_tooltip_text(Some("Manage custom CSS themes"));
    let popover = gtk::Popover::new();
    let actions = gtk::Box::new(gtk::Orientation::Vertical, 4);
    actions.set_margin_top(6);
    actions.set_margin_bottom(6);
    actions.set_margin_start(6);
    actions.set_margin_end(6);

    let edit = gtk::Button::with_label("Theme Editor…");
    let weak = Rc::downgrade(state);
    let weak_window = window.downgrade();
    let weak_dropdown = dropdown.downgrade();
    let weak_popover = popover.downgrade();
    edit.connect_clicked(move |_| {
        if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
        let (Some(state), Some(window)) = (weak.upgrade(), weak_window.upgrade()) else { return };
        let selected = {
            let session = state.borrow();
            if session.theme == themes::DOCUMENT {
                session.rendered.as_ref().and_then(Rendered::effective_theme)
                    .unwrap_or_else(|| "white".into())
            } else {
                session.theme.clone()
            }
        };
        let weak_state = Rc::downgrade(&state);
        let weak_dropdown = weak_dropdown.clone();
        let result = theme_editor::open(&window, &selected, move |id| {
            if let (Some(state), Some(dropdown)) = (weak_state.upgrade(), weak_dropdown.upgrade()) {
                apply_theme(&state, &id, true);
                refresh_theme_dropdown(&state, &dropdown);
            }
        });
        if let Err(error) = result {
            gtk::AlertDialog::builder().message("Could not open Theme Editor").detail(error).build().show(Some(&window));
        }
    });
    actions.append(&edit);

    let import = gtk::Button::with_label("Import CSS theme…");
    let weak = Rc::downgrade(state);
    let weak_window = window.downgrade();
    let weak_dropdown = dropdown.downgrade();
    let weak_popover = popover.downgrade();
    import.connect_clicked(move |_| {
        if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
        let Some(window) = weak_window.upgrade() else { return };
        let dialog = gtk::FileDialog::builder().title("Import CSS theme").modal(true).build();
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("CSS stylesheets"));
        filter.add_pattern("*.css");
        filter.add_pattern("*.CSS");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let weak = weak.clone();
        let weak_dropdown = weak_dropdown.clone();
        let weak_window = weak_window.clone();
        dialog.open(Some(&window), gio::Cancellable::NONE, move |result| {
            let Ok(file) = result else { return };
            let (Some(state), Some(dropdown)) = (weak.upgrade(), weak_dropdown.upgrade()) else { return };
            let result = file.path().ok_or_else(|| "Choose a local CSS file".to_string())
                .and_then(|path| themes::Library::user().and_then(|library| library.import(&path))
                    .map_err(|error| error.to_string()));
            match result {
                Ok(id) => {
                    apply_theme(&state, &id, true);
                    refresh_theme_dropdown(&state, &dropdown);
                    if state.borrow().path.is_none() {
                        state.borrow().status.set_text(&format!("Imported {}", themes::label(&id)));
                    }
                }
                Err(error) => {
                    if let Some(window) = weak_window.upgrade() {
                        gtk::AlertDialog::builder().message("Could not import theme")
                            .detail(error).build().show(Some(&window));
                    }
                }
            }
        });
    });
    actions.append(&import);

    let export = gtk::Button::with_label("Export selected CSS theme…");
    let weak = Rc::downgrade(state);
    let weak_window = window.downgrade();
    let weak_popover = popover.downgrade();
    export.connect_clicked(move |_| {
        if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
        let (Some(state), Some(window)) = (weak.upgrade(), weak_window.upgrade()) else { return };
        let id = state.borrow().theme.clone();
        let Some(name) = themes::custom_name(&id) else { return };
        let dialog = gtk::FileDialog::builder().title("Export CSS theme").modal(true).build();
        dialog.set_initial_name(Some(&format!("{name}.css")));
        let weak_window = weak_window.clone();
        let weak = Rc::downgrade(&state);
        dialog.save(Some(&window), gio::Cancellable::NONE, move |result| {
            let Ok(file) = result else { return };
            let result = file.path().ok_or_else(|| "Choose a local CSS destination".to_string())
                .and_then(|path| themes::Library::user().and_then(|library| library.export(&id, &path))
                    .map_err(|error| error.to_string()));
            match result {
                Ok(()) => {
                    if let Some(state) = weak.upgrade() {
                        state.borrow().status.set_text("Exported custom CSS theme");
                    }
                }
                Err(error) => {
                    if let Some(window) = weak_window.upgrade() {
                        gtk::AlertDialog::builder().message("Could not export theme")
                            .detail(error).build().show(Some(&window));
                    }
                }
            }
        });
    });
    let weak = Rc::downgrade(state);
    let weak_export = export.downgrade();
    popover.connect_show(move |_| {
        if let (Some(state), Some(export)) = (weak.upgrade(), weak_export.upgrade()) {
            export.set_sensitive(themes::custom_name(&state.borrow().theme).is_some());
        }
    });
    actions.append(&export);

    let import = gtk::Button::with_label("Import portable template…");
    let weak = Rc::downgrade(state);
    let weak_window = window.downgrade();
    let weak_dropdown = dropdown.downgrade();
    let weak_popover = popover.downgrade();
    import.connect_clicked(move |_| {
        if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
        let Some(window) = weak_window.upgrade() else { return };
        let dialog = gtk::FileDialog::builder().title("Import portable template").modal(true).build();
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("CSS stylesheets"));
        filter.add_pattern("*.css");
        filter.add_pattern("*.CSS");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let weak = weak.clone();
        let weak_dropdown = weak_dropdown.clone();
        let weak_window = weak_window.clone();
        dialog.open(Some(&window), gio::Cancellable::NONE, move |result| {
            let Ok(file) = result else { return };
            let (Some(state), Some(dropdown)) = (weak.upgrade(), weak_dropdown.upgrade()) else { return };
            let result = file.path().ok_or_else(|| "Choose a local CSS file".to_string())
                .and_then(|path| themes::Library::user().and_then(|library| library.import_portable(&path))
                    .map_err(|error| error.to_string()));
            match result {
                Ok(id) => {
                    apply_theme(&state, &id, true);
                    refresh_theme_dropdown(&state, &dropdown);
                    if state.borrow().path.is_none() {
                        state.borrow().status.set_text(&format!("Imported {}", themes::label(&id)));
                    }
                }
                Err(error) => {
                    if let Some(window) = weak_window.upgrade() {
                        gtk::AlertDialog::builder().message("Could not import theme")
                            .detail(error).build().show(Some(&window));
                    }
                }
            }
        });
    });
    actions.append(&import);

    let export = gtk::Button::with_label("Export portable template…");
    let weak = Rc::downgrade(state);
    let weak_window = window.downgrade();
    let weak_popover = popover.downgrade();
    export.connect_clicked(move |_| {
        if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
        let (Some(state), Some(window)) = (weak.upgrade(), weak_window.upgrade()) else { return };
        let id = state.borrow().theme.clone();
        let Some(name) = themes::custom_name(&id) else { return };
        let dialog = gtk::FileDialog::builder().title("Export portable template").modal(true).build();
        dialog.set_initial_name(Some(&format!("{name}.css")));
        let weak_window = weak_window.clone();
        let weak = Rc::downgrade(&state);
        dialog.save(Some(&window), gio::Cancellable::NONE, move |result| {
            let Ok(file) = result else { return };
            let result = file.path().ok_or_else(|| "Choose a local CSS destination".to_string())
                .and_then(|path| themes::Library::user().and_then(|library| library.export_portable(&id, &path))
                    .map_err(|error| error.to_string()));
            match result {
                Ok(()) => {
                    if let Some(state) = weak.upgrade() {
                        state.borrow().status.set_text("Exported portable template");
                    }
                }
                Err(error) => {
                    if let Some(window) = weak_window.upgrade() {
                        gtk::AlertDialog::builder().message("Could not export theme")
                            .detail(error).build().show(Some(&window));
                    }
                }
            }
        });
    });
    let weak = Rc::downgrade(state);
    let weak_export = export.downgrade();
    popover.connect_show(move |_| {
        if let (Some(state), Some(export)) = (weak.upgrade(), weak_export.upgrade()) {
            export.set_sensitive(themes::custom_name(&state.borrow().theme).is_some());
        }
    });
    actions.append(&export);

    let folder = gtk::Button::with_label("Open themes folder");
    let weak = Rc::downgrade(state);
    let weak_popover = popover.downgrade();
    folder.connect_clicked(move |_| {
        if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
        let result = themes::Library::user().and_then(|library| {
            library.ensure_directory()?;
            Ok(gio::File::for_path(library.root()).uri())
        }).map_err(|error| error.to_string()).and_then(|uri| {
            gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE)
                .map_err(|error| error.to_string())
        });
        if let (Err(error), Some(state)) = (result, weak.upgrade()) {
            state.borrow().status.set_text(&format!("Could not open themes folder: {error}"));
        }
    });
    actions.append(&folder);
    popover.set_child(Some(&actions));
    menu.set_popover(Some(&popover));
    menu
}

fn build_window(app: &gtk::Application, path: Option<PathBuf>) {
    let window_state = Store::user().and_then(|store| store.window_state()).unwrap_or_default();
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Slidown")
        .icon_name(ICON_NAME)
        .default_width(window_state.width)
        .default_height(window_state.height)
        .build();
    if window_state.maximized {
        window.maximize();
    }
    // GTK retains the unmaximized default size even in fullscreen.
    let normal_maximized = Rc::new(Cell::new(window_state.maximized));
    let remember_maximized = normal_maximized.clone();
    window.connect_maximized_notify(move |window| {
        if !window.is_fullscreen() {
            remember_maximized.set(window.is_maximized());
        }
    });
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
    web_preview::report_load_errors(&web, &status);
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
    let open = icon_button("document-open-symbolic", "Open Markdown presentation");
    let recent = gtk::MenuButton::new();
    recent.set_icon_name("document-open-recent-symbolic");
    recent.set_tooltip_text(Some("Recent presentations"));
    let recent_popover = gtk::Popover::new();
    let recent_box = gtk::Box::new(gtk::Orientation::Vertical, 3);
    recent_box.set_margin_top(6);
    recent_box.set_margin_bottom(6);
    recent_box.set_margin_start(6);
    recent_box.set_margin_end(6);
    recent_popover.set_child(Some(&recent_box));
    recent.set_popover(Some(&recent_popover));

    let editor = icon_button("accessories-text-editor-symbolic", "Open in external editor");
    let reload = icon_button("view-refresh-symbolic", "Reload preview");
    let browser = icon_button("web-browser-symbolic", "Open in web browser");
    let export_menu = gtk::MenuButton::new();
    export_menu.set_icon_name("document-save-as-symbolic");
    export_menu.set_tooltip_text(Some("Export presentation"));
    let export_popover = gtk::Popover::new();
    let export_actions = gtk::Box::new(gtk::Orientation::Vertical, 4);
    export_actions.set_margin_top(6);
    export_actions.set_margin_bottom(6);
    export_actions.set_margin_start(6);
    export_actions.set_margin_end(6);
    for format in [Format::Html, Format::Pdf] {
        let button = gtk::Button::with_label(&format!("Export {}", format.label()));
        let weak = Rc::downgrade(&state);
        let weak_window = window.downgrade();
        let weak_menu = export_menu.downgrade();
        let weak_popover = export_popover.downgrade();
        button.connect_clicked(move |_| {
            if let Some(popover) = weak_popover.upgrade() { popover.popdown(); }
            if let (Some(state), Some(window), Some(menu)) =
                (weak.upgrade(), weak_window.upgrade(), weak_menu.upgrade()) {
                request_export(&state, &window, &menu, format);
            }
        });
        export_actions.append(&button);
    }
    export_popover.set_child(Some(&export_actions));
    export_menu.set_popover(Some(&export_popover));
    let theme = gtk::DropDown::from_strings(&[]);
    refresh_theme_dropdown(&state, &theme);
    let manage_themes = theme_menu(&state, &window, &theme);
    theme.set_sensitive(false);
    theme.set_tooltip_text(Some("Presentation theme; Document (YAML) follows the Markdown metadata"));
    let edit_mode = gtk::ToggleButton::new();
    edit_mode.set_icon_name("view-reveal-symbolic");
    edit_mode.set_tooltip_text(Some("Translucent edit mode (F2)"));
    let fullscreen = icon_button("view-fullscreen-symbolic", "Fullscreen (F11)");
    let weak = Rc::downgrade(&state);
    let weak_window = window.downgrade();
    let weak_theme = theme.downgrade();
    let weak_box = recent_box.downgrade();
    recent_popover.connect_show(move |popover| {
        let Some(list) = weak_box.upgrade() else { return };
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        match Store::user().and_then(|store| store.recent_documents()) {
            Ok(paths) if !paths.is_empty() => {
                for path in paths {
                    let label = gtk::Label::new(Some(&path.file_name()
                        .map(|name| name.to_string_lossy()).unwrap_or_else(|| path.to_string_lossy())));
                    label.set_xalign(0.0);
                    label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                    label.set_max_width_chars(48);
                    let item = gtk::Button::new();
                    item.set_child(Some(&label));
                    item.set_tooltip_text(Some(&path.to_string_lossy()));
                    item.add_css_class("flat");
                    let weak = weak.clone();
                    let weak_window = weak_window.clone();
                    let weak_theme = weak_theme.clone();
                    let weak_popover = popover.downgrade();
                    item.connect_clicked(move |_| {
                        if let Some(popover) = weak_popover.upgrade() {
                            popover.popdown();
                        }
                        if let (Some(state), Some(window), Some(theme)) =
                            (weak.upgrade(), weak_window.upgrade(), weak_theme.upgrade()) {
                            open_document(&state, &window, &theme, path.clone());
                        }
                    });
                    list.append(&item);
                }
            }
            Ok(_) => list.append(&gtk::Label::new(Some("No recent presentations"))),
            Err(error) => {
                let label = gtk::Label::new(Some("Could not load recent presentations"));
                label.set_tooltip_text(Some(&error.to_string()));
                list.append(&label);
            }
        }
    });
    let weak = Rc::downgrade(&state);
    browser.connect_clicked(move |button| {
        if let Some(state) = weak.upgrade() {
            open_in_browser(&state, button);
        }
    });
    header.pack_start(&open);
    header.pack_start(&recent);
    header.pack_start(&editor);
    header.pack_start(&reload);
    header.pack_start(&browser);
    header.pack_start(&export_menu);
    header.pack_end(&fullscreen);
    header.pack_end(&manage_themes);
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
                // Do not recursively launch another Slidown window if the
                // user has chosen Slidown as their default Markdown handler.
                let file = gio::File::for_path(path);
                if file.query_default_handler(gio::Cancellable::NONE).ok()
                    .and_then(|handler| handler.id())
                    .is_some_and(|id| id.as_str() == format!("{APP_ID}.desktop")) {
                    session.status.set_text("Slidown is the default Markdown app; choose another default editor or open the file from your editor.");
                    return;
                }
                if let Err(error) = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE) {
                    session.status.set_text(&format!("Could not open editor: {error}"));
                }
            }
        }
    });

    let weak = Rc::downgrade(&state);
    let weak_theme = theme.downgrade();
    reload.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            if let Some(dropdown) = weak_theme.upgrade() {
                refresh_theme_dropdown(&state, &dropdown);
            }
            state.borrow_mut().queue_reload();
        }
    });

    let weak = Rc::downgrade(&state);
    theme.connect_selected_notify(move |dropdown| {
        if let (Some(state), Some(item)) = (weak.upgrade(), dropdown.selected_item()) {
            if let Ok(item) = item.downcast::<gtk::StringObject>() {
                apply_theme(&state, &themes::selection_from_label(item.string().as_str()), false);
            }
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
    let weak_header = header.downgrade();
    let weak_footer = footer.downgrade();
    let weak_web = web.downgrade();
    window.connect_fullscreened_notify(move |window| {
        let fullscreen = window.is_fullscreen();
        if let Some(edit) = weak_edit.upgrade() {
            if fullscreen {
                edit.set_active(false);
            }
            edit.set_sensitive(!fullscreen);
        }
        if let Some(header) = weak_header.upgrade() {
            header.set_visible(!fullscreen);
        }
        if let Some(footer) = weak_footer.upgrade() {
            footer.set_visible(!fullscreen);
        }
        if fullscreen {
            if let Some(web) = weak_web.upgrade() {
                web.grab_focus();
            }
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
    window.connect_close_request(move |window| {
        let (width, height) = window.default_size();
        let maximized = if window.is_fullscreen() {
            normal_maximized.get()
        } else {
            window.is_maximized()
        };
        if let Err(error) = Store::user().and_then(|store| store.save_window_state(
            WindowState { width, height, maximized }
        )) {
            eprintln!("Could not save window preferences: {error}");
        }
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
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_startup(|_| {
        glib::set_application_name("Slidown");
        gtk::Window::set_default_icon_name(ICON_NAME);
        // The installed package registers its icon with the desktop. Also
        // allow cargo run from a source checkout to find the original icon.
        if let Some(display) = gtk::gdk::Display::default() {
            let icon_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icon");
            if icon_dir.is_dir() {
                gtk::IconTheme::for_display(&display).add_search_path(&icon_dir);
            }
        }
    });
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let previous = match Store::user().and_then(|store| store.last_document()) {
            Ok(path) => path,
            Err(error) => {
                eprintln!("Could not restore last presentation: {error}");
                None
            }
        };
        build_window(app, previous);
    });
    app.connect_open(|app, files, _| {
        for file in files {
            if let Some(path) = file.path() {
                build_window(app, Some(path));
            }
        }
    });
    app.run()
}
