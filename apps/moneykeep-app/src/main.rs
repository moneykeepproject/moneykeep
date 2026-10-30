//! `moneykeep-app`: the MoneyKeep desktop app.
//!
//! This crate owns everything platform-specific: the window, native file dialogs,
//! dropped files, the per-user config file and threads. All book logic is in
//! registry commands, run on the backend's worker thread.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod backend;
mod config;
mod fonts;
mod receipt_viewer;
mod window;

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
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = config::load();
        mk_ui::theme::apply(&cc.egui_ctx, config.theme);
        let worker = backend::WorkerBackend::start();
        let watch_handle = worker.watch_handle();
        let mut app = App::new(Box::new(worker), config);
        app.set_font_provider(Box::new(fonts::SystemFonts::discover()));
        // Text size and fonts before the first frame (no visible jump).
        app.apply_startup_display(&cc.egui_ctx);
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
                // Books with the extension from before the rename open too
                // (branding.md step 1).
                let file = rfd::FileDialog::new()
                    .add_filter(BOOK_FILTER, &brand::BOOK_EXTENSIONS)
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
                        &brand::DEFINITION_EXTENSIONS,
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
    fn track_window(&mut self, ctx: &egui::Context) {
        let last = self.app.config.window.unwrap_or(window::DEFAULT);
        let now = window::current(ctx, last);
        if self.app.config.window != Some(now) {
            self.app.config.window = Some(now);
            self.window_save.touch();
        }
        if self.window_save.due(ctx) {
            config::save(&self.app.config);
        }
    }
}

/// An environment variable `MONEYKEEP_<suffix>`, or the old one when it is unset
/// (branding.md step 5, with a deprecation note in the log).
fn env_var(suffix: &str) -> Option<String> {
    let v = brand::env_var(suffix, |k| std::env::var(k).ok())?;
    if let brand::EnvValue::Deprecated { note, .. } = &v {
        log(note);
    }
    Some(v.value().to_owned())
}

/// The app's log: standard error.
#[allow(clippy::print_stderr)]
fn log(line: &str) {
    eprintln!("moneykeep: {line}");
}

/// Review aid (no effect unless set): open a book and a view at start-up, e.g.
/// `MONEYKEEP_OPEN=/path/book.moneykeep MONEYKEEP_VIEW=register:Assets:Checking`
/// (or `import:/path/file.ofx`). Used for screenshots on a virtual display.
fn review_start(app: &mut App) -> Option<String> {
    let path = env_var("OPEN")?;
    app.open_book(&path);
    if let Some(view) = env_var("VIEW") {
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

impl eframe::App for DesktopApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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
        self.track_window(ui.ctx());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(stop) = self.watch_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        config::save(&self.app.config);
        self.pdf_copies.clear();
    }
}

/// The window as built before the saved size and position are applied: title, drag
/// and drop, and MoneyKeep's own calculator icon for the window and taskbar
/// (app-desktop.md revision 25), drawn by the UI crate at start-up. (The Windows
/// executable's file icon is not embedded: that needs a resource compiler at build
/// time, rc.exe or windres, which the Linux CI build does not have.)
fn base_viewport() -> egui::ViewportBuilder {
    let side = mk_ui::APP_ICON_SIZE;
    egui::ViewportBuilder::default()
        .with_title(brand::PRODUCT)
        .with_drag_and_drop(true)
        .with_icon(egui::IconData {
            rgba: mk_ui::app_icon_rgba(side),
            width: side,
            height: side,
        })
}

/// `--version`: the product name and version.
fn version_text() -> String {
    format!("{} {}", brand::PRODUCT, env!("CARGO_PKG_VERSION"))
}

#[allow(clippy::print_stdout)]
fn main() -> eframe::Result {
    if std::env::args()
        .nth(1)
        .is_some_and(|a| a == "--version" || a == "-V")
    {
        println!("{}", version_text());
        return Ok(());
    }
    // branding.md step 2: settings from before the rename, copied once.
    if let Some(note) = config::copy_old_config() {
        log(&note);
    }
    let saved = config::load().window.unwrap_or(window::DEFAULT);
    let screens: Arc<std::sync::Mutex<Option<Vec<mk_ui::ScreenRect>>>> =
        Arc::new(std::sync::Mutex::new(None));
    let hook_screens = Arc::clone(&screens);
    let options = eframe::NativeOptions {
        viewport: base_viewport(),
        // Runs as the window is created, once the screens are known.
        window_builder: Some(Box::new(move |builder| {
            let known = hook_screens
                .lock()
                .ok()
                .and_then(|s| s.clone())
                .unwrap_or_default();
            window::restore(builder, &saved, &known)
        })),
        ..Default::default()
    };
    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .build()
        .map_err(eframe::Error::WinitEventLoop)?;
    let inner = eframe::create_native(
        brand::PRODUCT,
        options,
        Box::new(|cc| Ok(Box::new(DesktopApp::new(cc)))),
        &event_loop,
    );
    let mut app = window::WithScreens { inner, screens };
    event_loop
        .run_app(&mut app)
        .map_err(eframe::Error::WinitEventLoop)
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

    /// app-desktop.md revision 30 test 182 (platform part): the desktop build has the
    /// windowing layer's system clipboard (eframe `clipboard`, so egui-winit talks to
    /// the OS clipboard through arboard, and smithay-clipboard on Wayland). Checked on
    /// the workspace manifest and the lock file, as a headless test cannot reach the
    /// operating system clipboard.
    #[test]
    fn app_desktop_at182_system_clipboard_is_built_in() {
        let manifest = include_str!("../../../Cargo.toml");
        let eframe = manifest
            .lines()
            .find(|l| l.starts_with("eframe ="))
            .unwrap_or_default();
        assert!(eframe.contains("\"clipboard\""), "{eframe}");
        let lock = include_str!("../../../Cargo.lock");
        let winit = lock
            .split("[[package]]")
            .find(|p| p.contains("name = \"egui-winit\""))
            .unwrap_or_default();
        assert!(winit.contains("\"arboard\""), "{winit}");
        assert!(winit.contains("\"smithay-clipboard\""), "{winit}");
    }

    /// branding.md AT10 (desktop part): the window title and `--version` say
    /// MoneyKeep.
    #[test]
    fn branding_at10_title_and_version() {
        assert_eq!(base_viewport().title.as_deref(), Some("MoneyKeep"));
        assert_eq!(
            version_text(),
            format!("MoneyKeep {}", env!("CARGO_PKG_VERSION"))
        );
    }

    /// app-desktop.md AT158: the window builder carries an icon of at least 256×256.
    #[test]
    fn app_desktop_at158_window_icon_is_set() {
        let builder = base_viewport();
        let icon = builder.icon.as_ref();
        assert!(icon.is_some(), "no window icon");
        let icon = icon.map(|i| (i.width, i.height, i.rgba.len()));
        assert!(
            icon.is_some_and(|(w, h, n)| w >= 256 && h >= 256 && n == (w * h * 4) as usize),
            "{icon:?}"
        );
        // The saved window state is applied on top and keeps the icon.
        let restored = window::restore(builder, &window::DEFAULT, &[]);
        assert!(restored.icon.is_some());
    }
}
