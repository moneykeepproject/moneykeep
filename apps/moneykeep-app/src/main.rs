//! `moneykeep-app`: the MoneyKeep desktop app.
//!
//! This crate owns everything platform-specific: the Slint window, native file dialogs,
//! dropped files, the per-user config file and threads. All book logic is in
//! registry commands, run on the backend's worker thread.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// The immediate-mode UI layer over Slint, under a short name.
extern crate mk_gui as gui;

mod backend;
mod config;
mod fonts;
mod receipt_viewer;
mod window;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use mk_core::brand;
use mk_ui::{App, AppEvent};

/// The file dialogs' name for books.
const BOOK_FILTER: &str = "MoneyKeep book";

struct DesktopApp {
    app: App,
    watch_handle: backend::WatchHandle,
    book_path: Option<String>,
    watch_stop: Option<Arc<AtomicBool>>,
    watch_rx: Option<Receiver<String>>,
    window_save: window::Debounce,
    /// Temporary copies of PDF receipts opened in the system viewer (deleted when
    /// the book closes and on exit; leftovers removed on start).
    pdf_copies: receipt_viewer::TempCopies,
}

impl DesktopApp {
    fn new(ctx: &gui::Context) -> Self {
        let config = config::load();
        mk_ui::theme::apply(ctx, config.theme);
        let worker = backend::WorkerBackend::start();
        let watch_handle = worker.watch_handle();
        let mut app = App::new(Box::new(worker), config);
        app.set_font_provider(Box::new(fonts::SystemFonts::discover()));
        // Text size and fonts before the first frame (no visible jump).
        app.apply_startup_display(ctx);
        let book_path = review_start(&mut app);
        Self {
            app,
            watch_handle,
            book_path,
            watch_stop: None,
            watch_rx: None,
            window_save: window::Debounce::default(),
            pdf_copies: receipt_viewer::TempCopies::start(),
        }
    }

    fn handle(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::ChooseNewBookPath { name, currency } => {
                let file = rfd::FileDialog::new()
                    .add_filter(BOOK_FILTER, &[brand::BOOK_EXTENSION])
                    .set_file_name(format!("{name}.{}", brand::BOOK_EXTENSION))
                    .save_file();
                if let Some(p) = file.and_then(|p| p.to_str().map(str::to_owned)) {
                    self.app.create_book(&p, &name, &currency);
                    self.book_path = Some(p);
                }
            }
            AppEvent::ChooseBookToOpen => {
                let file = rfd::FileDialog::new()
                    .add_filter(BOOK_FILTER, &[brand::BOOK_EXTENSION])
                    .pick_file();
                if let Some(p) = file.and_then(|p| p.to_str().map(str::to_owned)) {
                    self.app.open_book(&p);
                    self.book_path = Some(p);
                }
            }
            AppEvent::ChooseImportFile => {
                let file = rfd::FileDialog::new()
                    .add_filter(
                        "Bank and broker files",
                        &["ofx", "qfx", "qbo", "qif", "iif", "csv", "json", "xml"],
                    )
                    .pick_file();
                if let Some(p) = file {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                        .to_owned();
                    match std::fs::read(&p) {
                        Ok(bytes) => self.app.import_file(&name, &bytes),
                        Err(e) => self.app.watch_reported(&format!("Cannot read {name}: {e}")),
                    }
                }
            }
            AppEvent::ChoosePriceFile => {
                let file = rfd::FileDialog::new()
                    .add_filter("Prices (CSV)", &["csv"])
                    .pick_file();
                if let Some(p) = file {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("prices.csv")
                        .to_owned();
                    match std::fs::read(&p) {
                        Ok(bytes) => self.app.import_prices(&name, &bytes),
                        Err(e) => self.app.watch_reported(&format!("Cannot read {name}: {e}")),
                    }
                }
            }
            AppEvent::ChooseDefinitionFile => {
                let file = rfd::FileDialog::new()
                    .add_filter(
                        format!("{} definition", brand::PRODUCT),
                        &[brand::DEFINITION_EXTENSION],
                    )
                    .pick_file();
                if let Some(p) = file {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("definition")
                        .to_owned();
                    match std::fs::read(&p) {
                        Ok(bytes) => self.app.open_definition(&name, &bytes),
                        Err(e) => self.app.watch_reported(&format!("Cannot read {name}: {e}")),
                    }
                }
            }
            AppEvent::ChooseWatchFolder => {
                if let Some(p) = rfd::FileDialog::new()
                    .pick_folder()
                    .and_then(|p| p.to_str().map(str::to_owned))
                {
                    self.app.set_watch_folder(&p);
                }
            }
            AppEvent::Watch(on) => self.watch(on),
            AppEvent::ConfigChanged => config::save(&self.app.config),
            AppEvent::SaveRecoveryKey { file_name, content } => {
                // Suggest the documents (or home) folder, not the book's folder.
                let mut dialog = rfd::FileDialog::new().set_file_name(&file_name);
                if let Some(dirs) = directories::UserDirs::new() {
                    let dir = dirs.document_dir().unwrap_or(dirs.home_dir()).to_path_buf();
                    dialog = dialog.set_directory(dir);
                }
                if let Some(p) = dialog.save_file() {
                    match std::fs::write(&p, content) {
                        Ok(()) => self
                            .app
                            .watch_reported(&format!("Saved the recovery key at {}", p.display())),
                        Err(e) => self
                            .app
                            .watch_reported(&format!("Couldn't save {}: {e}", p.display())),
                    }
                }
            }
            AppEvent::ChooseUnencryptedCopyPath { file_name } => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter(BOOK_FILTER, &[brand::BOOK_EXTENSION])
                    .set_file_name(&file_name)
                    .save_file()
                    .and_then(|p| p.to_str().map(str::to_owned))
                {
                    self.app.save_unencrypted_copy(&p);
                }
            }
            AppEvent::SaveBytes { file_name, data } => {
                if let Some(p) = rfd::FileDialog::new().set_file_name(&file_name).save_file() {
                    match std::fs::write(&p, data) {
                        Ok(()) => self.app.watch_reported(&format!("Saved {}", p.display())),
                        Err(e) => self
                            .app
                            .watch_reported(&format!("Couldn't save {}: {e}", p.display())),
                    }
                }
            }
            AppEvent::SaveFilesToFolder { files } => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    let mut failed = Vec::new();
                    for (name, data) in &files {
                        // Only the file name: never a path from the book.
                        let safe = std::path::Path::new(name)
                            .file_name()
                            .map_or_else(|| "file.pdf".into(), |n| n.to_os_string());
                        if let Err(e) = std::fs::write(dir.join(&safe), data) {
                            failed.push(format!("{name}: {e}"));
                        }
                    }
                    if failed.is_empty() {
                        self.app.watch_reported(&format!(
                            "Saved {} files in {}",
                            files.len(),
                            dir.display()
                        ));
                    } else {
                        self.app
                            .watch_reported(&format!("Couldn't save {}", failed.join("; ")));
                    }
                }
            }
            AppEvent::ChooseLogoFile { template } => {
                let file = rfd::FileDialog::new()
                    .add_filter("Logo image", &["png", "jpg", "jpeg"])
                    .pick_file();
                if let Some(p) = file {
                    match std::fs::read(&p) {
                        Ok(bytes) => self.app.set_template_logo(&template, &bytes),
                        Err(e) => self
                            .app
                            .watch_reported(&format!("Cannot read {}: {e}", p.display())),
                    }
                }
            }
            AppEvent::ChooseBookIconFile => {
                let file = rfd::FileDialog::new()
                    .add_filter("Picture", &["png", "jpg", "jpeg"])
                    .pick_file();
                if let Some(p) = file {
                    // Larger files are refused by the command without reading them all.
                    let too_big = std::fs::metadata(&p).is_ok_and(|m| m.len() > 2 * 1024 * 1024);
                    let bytes = if too_big {
                        Ok(Vec::new())
                    } else {
                        std::fs::read(&p)
                    };
                    match bytes {
                        Ok(bytes) => self.app.set_book_icon(&bytes),
                        Err(e) => self
                            .app
                            .watch_reported(&format!("Cannot read {}: {e}", p.display())),
                    }
                }
            }
            AppEvent::ChooseReceiptFiles { target } => {
                let files = rfd::FileDialog::new()
                    .add_filter("Receipt", &["png", "jpg", "jpeg", "pdf", "heic", "heif"])
                    .pick_files()
                    .unwrap_or_default();
                let picked: Vec<mk_ui::PickedFile> = files
                    .iter()
                    .map(|p| {
                        let name = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("receipt")
                            .to_owned();
                        // Larger files are refused without reading them.
                        let too_big =
                            std::fs::metadata(p).is_ok_and(|m| m.len() > mk_ui::MAX_RECEIPT_BYTES);
                        let bytes = if too_big {
                            Err(mk_ui::TOO_BIG.to_owned())
                        } else {
                            std::fs::read(p).map_err(|e| format!("Cannot read the file: {e}"))
                        };
                        mk_ui::PickedFile { name, bytes }
                    })
                    .collect();
                if !picked.is_empty() {
                    self.app.add_receipt_files(target, picked);
                }
            }
            AppEvent::OpenReceiptPdf { file_name, data } => {
                match self.pdf_copies.open(&file_name, &data) {
                    Ok(()) => {}
                    Err(e) => self
                        .app
                        .watch_reported(&format!("Couldn't open {file_name}: {e}")),
                }
            }
            AppEvent::SaveExpenseReport {
                file_name,
                data,
                expenses,
            } => {
                // Cancelling the dialog, or a failed write, marks nothing.
                if let Some(p) = rfd::FileDialog::new().set_file_name(&file_name).save_file() {
                    match std::fs::write(&p, data) {
                        Ok(()) => {
                            self.app.watch_reported(&format!("Saved {}", p.display()));
                            self.app.expense_report_saved(&expenses);
                        }
                        Err(e) => self
                            .app
                            .watch_reported(&format!("Couldn't save {}: {e}", p.display())),
                    }
                }
            }
            AppEvent::BookClosed => self.pdf_copies.clear(),
            AppEvent::OpenLink { url } => {
                if let Err(e) = open_link(&url) {
                    self.app
                        .watch_reported(&format!("Couldn't open {url}: {e}"));
                }
            }
            AppEvent::SaveFile { file_name, content } => {
                if let Some(p) = rfd::FileDialog::new().set_file_name(&file_name).save_file() {
                    match std::fs::write(&p, content) {
                        Ok(()) => self.app.watch_reported(&format!("Saved {}", p.display())),
                        Err(e) => self
                            .app
                            .watch_reported(&format!("Couldn't save {}: {e}", p.display())),
                    }
                }
            }
        }
    }

    /// Run the shared watch loop on a background thread (actor `watch`).
    fn watch(&mut self, on: bool) {
        if let Some(stop) = self.watch_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.watch_rx = None;
        if !on {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let flag = Arc::clone(&stop);
        // An encrypted book cannot be opened a second time: run the passes on the
        // worker's own session.
        if self.watch_handle.encrypted() {
            let handle = self.watch_handle.clone();
            let spawned = std::thread::Builder::new()
                .name("moneykeep-watch".into())
                .spawn(move || {
                    while !flag.load(Ordering::Relaxed) {
                        match handle.pass() {
                            Ok(msgs) => {
                                for m in msgs {
                                    let _ = tx.send(m);
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(format!("Watching stopped: {e}"));
                                return;
                            }
                        }
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                });
            if spawned.is_ok() {
                self.watch_stop = Some(stop);
                self.watch_rx = Some(rx);
            }
            return;
        }
        let Some(path) = self.book_path.clone() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("moneykeep-watch".into())
            .spawn(move || {
                let result = mk_watch::watch_book(
                    std::path::Path::new(&path),
                    std::time::Duration::from_secs(2),
                    &flag,
                    |o| {
                        let text = match o {
                            mk_watch::Outcome::Staged { file, .. } => {
                                format!("Imported {} for review.", file.display())
                            }
                            mk_watch::Outcome::Failed { file, error } => {
                                format!("Could not import {}: {error}", file.display())
                            }
                        };
                        let _ = tx.send(text);
                    },
                );
                if let Err(e) = result {
                    let _ = tx.send(format!("Watching stopped: {e}"));
                }
            });
        if spawned.is_ok() {
            self.watch_stop = Some(stop);
            self.watch_rx = Some(rx);
        }
    }
}

impl DesktopApp {
    /// Remember the window's size, position and maximised state (saved at most
    /// once a second; also on exit).
    fn track_window(&mut self, win: &slint::Window, ctx: &gui::Context) {
        let last = self.app.config.window.unwrap_or(window::DEFAULT);
        let now = window::current(win, last);
        if self.app.config.window != Some(now) {
            self.app.config.window = Some(now);
            self.window_save.touch();
        }
        if self.window_save.due(ctx) {
            config::save(&self.app.config);
        }
    }
}

/// Review aid (no effect unless set): open a book and a view at start-up, e.g.
/// `MONEYKEEP_OPEN=/path/book.moneykeep MONEYKEEP_VIEW=register:Assets:Checking`
/// (or `import:/path/file.ofx`). Used for screenshots on a virtual display.
fn review_start(app: &mut App) -> Option<String> {
    let path = std::env::var("MONEYKEEP_OPEN").ok()?;
    app.open_book(&path);
    if let Ok(view) = std::env::var("MONEYKEEP_VIEW") {
        match view.strip_prefix("import:") {
            Some(file) => {
                let name = std::path::Path::new(file)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_owned();
                if let Ok(bytes) = std::fs::read(file) {
                    app.import_file(&name, &bytes);
                }
            }
            None => app.open_view_spec(&view),
        }
    }
    Some(path)
}

impl DesktopApp {
    /// One frame: watched-folder reports, the UI, its requests, the window state,
    /// and text copied to the clipboard.
    fn frame(&mut self, ui: &mut gui::Ui, win: &slint::Window) {
        if let Some(rx) = &self.watch_rx {
            let msgs: Vec<String> = rx.try_iter().collect();
            for m in msgs {
                self.app.watch_reported(&m);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.app.ui(ui);
        for ev in self.app.take_events() {
            self.handle(ev);
        }
        let ctx = ui.ctx().clone();
        self.track_window(win, &ctx);
        for text in ctx.take_copied() {
            if let Ok(mut c) = arboard::Clipboard::new() {
                let _ = c.set_text(text);
            }
        }
    }

    /// The window is closing: stop watching, save the config, remove temporary
    /// copies.
    fn exit(&mut self) {
        if let Some(stop) = self.watch_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        config::save(&self.app.config);
        self.pdf_copies.clear();
    }
}

/// Largest file read when dropped onto the window.
const MAX_DROPPED_BYTES: u64 = 256 * 1024 * 1024;

/// A file dropped onto the window, read for the UI.
fn dropped(path: std::path::PathBuf) -> gui::DroppedFile {
    let bytes = match std::fs::metadata(&path) {
        Ok(m) if m.len() > MAX_DROPPED_BYTES => Err("the file is too large".to_owned()),
        Ok(_) => std::fs::read(&path).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    gui::DroppedFile { path, bytes }
}

/// The window title.
const TITLE: &str = brand::PRODUCT;

/// MoneyKeep's own calculator icon for the window and taskbar (app-desktop.md
/// revision 25), drawn by the UI crate at start-up: RGBA pixels and the side
/// length. (The Windows executable's file icon is not embedded: that needs a
/// resource compiler at build time, rc.exe or windres, which the Linux CI build
/// does not have.)
fn window_icon() -> (Vec<u8>, u32) {
    let side = mk_ui::APP_ICON_SIZE;
    (mk_ui::app_icon_rgba(side), side)
}

/// `--version`: the product name and version.
fn version_text() -> String {
    format!("{} {}", brand::PRODUCT, env!("CARGO_PKG_VERSION"))
}

#[allow(clippy::print_stdout)]
fn main() -> Result<(), slint::PlatformError> {
    if std::env::args()
        .nth(1)
        .is_some_and(|a| a == "--version" || a == "-V")
    {
        println!("{}", version_text());
        return Ok(());
    }
    use slint::winit_030::{WinitWindowAccessor, winit};
    let host = gui::Host::new()?;
    host.ctx().set_title(TITLE);
    let saved = config::load().window.unwrap_or(window::DEFAULT);
    // The saved size now; position, minimum size and the off-screen fallback once
    // the window exists and the screens are known.
    window::apply(host.window(), &window::restore(&saved, &[]));
    let app = Rc::new(RefCell::new(DesktopApp::new(host.ctx())));
    let frame_app = Rc::clone(&app);
    let frame_host = host.clone();
    host.set_app(move |ui| frame_app.borrow_mut().frame(ui, frame_host.window()));
    let exit_app = Rc::clone(&app);
    host.window().on_close_requested(move || {
        exit_app.borrow_mut().exit();
        slint::CloseRequestResponse::HideWindow
    });
    let setup_host = host.clone();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let win = setup_host.window();
        let known = window::screens(win);
        window::apply(win, &window::restore(&saved, &known));
        let (rgba, side) = window_icon();
        win.with_winit_window(|w| {
            w.set_window_icon(winit::window::Icon::from_rgba(rgba, side, side).ok());
        });
        // Files dropped onto the window go to the UI.
        let drop_host = setup_host.clone();
        win.on_winit_window_event(move |_, event| {
            match event {
                winit::event::WindowEvent::DroppedFile(path) => {
                    drop_host.ctx().drop_file(dropped(path.clone()));
                    drop_host.schedule();
                }
                // The UI follows the pointer (hover, panes that slide away).
                winit::event::WindowEvent::CursorMoved { position, .. } => {
                    let scale = drop_host.window().scale_factor().max(0.1);
                    #[allow(clippy::cast_possible_truncation)]
                    let p = gui::pos2(position.x as f32 / scale, position.y as f32 / scale);
                    drop_host.ctx().pointer_moved(Some(p));
                    drop_host.schedule();
                }
                winit::event::WindowEvent::CursorLeft { .. } => {
                    drop_host.ctx().pointer_moved(None);
                    drop_host.schedule();
                }
                _ => {}
            }
            slint::winit_030::EventResult::Propagate
        });
    });
    host.run()
}

/// Open a Cloudflare page in the default browser (phone capture setup,
/// app-desktop.md revision 29). Only Cloudflare's dashboard and documentation
/// addresses are opened.
fn open_link(url: &str) -> Result<(), String> {
    let allowed = [
        "https://dash.cloudflare.com/",
        "https://developers.cloudflare.com/",
    ];
    if !allowed.iter().any(|a| url.starts_with(a)) || url.contains(['"', '\'', ' ', '&', '|', '^'])
    {
        return Err("this address is not opened by MoneyKeep".into());
    }
    let mut cmd = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// app-desktop.md revision 30 test 182 (platform part): the desktop build puts
    /// copied text on the system clipboard through arboard (with Wayland support),
    /// and Slint's text fields use the system clipboard themselves. Checked on the
    /// manifests, as a headless test cannot reach the operating system clipboard.
    #[test]
    fn app_desktop_at182_system_clipboard_is_built_in() {
        let manifest = include_str!("../Cargo.toml");
        let arboard = manifest
            .lines()
            .find(|l| l.starts_with("arboard"))
            .unwrap_or_default();
        assert!(arboard.contains("wayland-data-control"), "{arboard}");
    }

    /// branding.md AT10 (desktop part): the window title and `--version` say
    /// MoneyKeep.
    #[test]
    fn branding_at10_title_and_version() {
        assert_eq!(TITLE, "MoneyKeep");
        assert_eq!(
            version_text(),
            format!("MoneyKeep {}", env!("CARGO_PKG_VERSION"))
        );
    }

    /// app-desktop.md AT158: the window gets an icon of at least 256×256.
    #[test]
    fn app_desktop_at158_window_icon_is_set() {
        let (rgba, side) = window_icon();
        assert!(side >= 256, "{side}");
        assert_eq!(rgba.len(), (side * side * 4) as usize);
    }
}
