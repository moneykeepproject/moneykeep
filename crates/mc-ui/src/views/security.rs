//! Password-protected books (app-desktop.md revision 6): the unlock prompt, the
//! recovery-key modal, Settings → Security and Lock after.

use std::time::{Duration, Instant};

use egui::{Id, RichText, Ui};

use super::widgets;
use super::{App, AppEvent};
use crate::{SecurityOp, UiError, UiSecret};

/// "Lock after" choices in minutes (0 = never).
pub(crate) const LOCK_CHOICES: [(u32, &str); 5] = [
    (0, "Never"),
    (5, "5 minutes"),
    (15, "15 minutes"),
    (30, "30 minutes"),
    (60, "60 minutes"),
];

pub(crate) const PASSPHRASE_NOTE: &str = "A long passphrase of several words is best.";
const LEFTOVER_NOTE: &str =
    "Earlier unencrypted copies of this file may remain on the disk until they are overwritten.";

#[derive(Debug, Default)]
pub(crate) struct SecurityState {
    pub unlock: Option<Unlock>,
    pub recovery_key: Option<(String, bool)>,
    pub dialog: Option<Dialog>,
    /// The open book's path (to lock it and reopen the same book).
    pub book_path: Option<String>,
    /// When the user last gave any input.
    pub last_input: Option<Instant>,
    /// Added to the clock (tests advance time).
    pub clock_offset: Duration,
    /// The current secret was checked and a save dialog for an unencrypted copy is open.
    pub copy_pending: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Unlock {
    pub path: String,
    pub recovery: bool,
    pub text: String,
    pub error: Option<String>,
    /// Set when Open was clicked: the next frame runs the (slow) unlock, so this
    /// frame can show "Unlocking…".
    pub unlocking: bool,
    /// The damaged-book message, with "Open previous version" when it names one.
    pub damaged: Option<String>,
    pub focused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogKind {
    Protect,
    ChangePassword,
    NewRecoveryKey,
    RemoveRecoveryKey,
    SaveCopy,
    RemoveProtection,
}

#[derive(Debug, Clone)]
pub(crate) struct Dialog {
    pub kind: DialogKind,
    pub current: String,
    pub use_recovery: bool,
    pub new: String,
    pub confirm: String,
    pub recovery: bool,
    pub error: Option<String>,
}

impl Dialog {
    fn new(kind: DialogKind) -> Self {
        Self {
            kind,
            current: String::new(),
            use_recovery: false,
            new: String::new(),
            confirm: String::new(),
            recovery: true,
            error: None,
        }
    }

    fn secret(&self) -> UiSecret {
        if self.use_recovery {
            UiSecret::RecoveryKey(self.current.clone())
        } else {
            UiSecret::Password(self.current.clone())
        }
    }
}

fn book_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_owned()
}

/// Check a new password and its confirmation (front-end hint; the store enforces
/// the rule too).
pub(crate) fn new_password_problem(new: &str, confirm: &str) -> Option<String> {
    if new.trim().chars().count() < 8 {
        return Some(
            "Use at least 8 characters. A long passphrase of several words is best.".into(),
        );
    }
    if new != confirm {
        return Some("The two passwords are different.".into());
    }
    None
}

impl App {
    fn now(&self) -> Instant {
        Instant::now() + self.security.clock_offset
    }

    /// Move the clock forward (tests of Lock after).
    pub fn advance_clock_for_tests(&mut self, by: Duration) {
        self.security.clock_offset += by;
    }

    /// Ask for the password of the protected book at `path`.
    pub(crate) fn prompt_unlock(&mut self, path: &str) {
        self.security.unlock = Some(Unlock {
            path: path.to_owned(),
            ..Unlock::default()
        });
    }

    /// The save dialog for an unencrypted copy returned a path.
    pub fn save_unencrypted_copy(&mut self, path: &str) {
        if !std::mem::take(&mut self.security.copy_pending) {
            return;
        }
        match self.backend.security(SecurityOp::SaveUnencryptedCopy {
            path: path.to_owned(),
        }) {
            Ok(_) => self.notify(format!("Saved an unencrypted copy at {path}")),
            Err(e) => self.notify_error(&e),
        }
    }

    fn show_recovery_key(&mut self, key: Option<String>) {
        if let Some(k) = key {
            self.security.recovery_key = Some((k, false));
        }
    }

    /// Track input and lock the book when it has been idle for the chosen time.
    pub(crate) fn lock_if_idle(&mut self, ctx: &egui::Context) {
        let now = self.now();
        let input = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::PointerMoved(_)
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Paste(_)
                )
            })
        });
        if input || self.security.last_input.is_none() {
            self.security.last_input = Some(now);
        }
        let minutes = self.config.lock_after_minutes;
        if minutes == 0 || self.screen != super::Screen::Main || !self.backend.protection().0 {
            return;
        }
        let idle = self
            .security
            .last_input
            .map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        if idle >= Duration::from_secs(u64::from(minutes) * 60) {
            let path = self.security.book_path.clone();
            self.close_book();
            if let Some(p) = path {
                self.prompt_unlock(&p);
            }
            self.security.last_input = Some(now);
        }
    }
}

// ----- unlock prompt ---------------------------------------------------------------

fn unlock_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut u) = app.security.unlock.take() else {
        return;
    };
    // The slow part runs in the frame after "Unlocking…" was shown.
    if u.unlocking {
        u.unlocking = false;
        let secret = if u.recovery {
            UiSecret::RecoveryKey(u.text.clone())
        } else {
            UiSecret::Password(u.text.clone())
        };
        match app.backend.open_book_with(&u.path, &secret) {
            Ok(()) => {
                let path = u.path.clone();
                app.opened(&path);
                return;
            }
            Err(e) => apply_open_error(&mut u, &e),
        }
    }
    let mut open = false;
    let mut cancel = false;
    let mut previous = false;
    let name = book_name(&u.path);
    egui::Modal::new(Id::unique("unlock")).show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        ui.heading(format!("Unlock {name}"));
        ui.label("This book is password protected.");
        let label = if u.recovery {
            "Recovery key"
        } else {
            "Password"
        };
        let l = ui.label(label);
        let resp = ui
            .add(
                egui::TextEdit::singleline(&mut u.text)
                    .password(!u.recovery)
                    .desired_width(380.0),
            )
            .labelled_by(l.id);
        if !u.focused {
            resp.request_focus();
            u.focused = true;
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            open = true;
        }
        let other = if u.recovery {
            "Use password instead"
        } else {
            "Use recovery key instead"
        };
        if ui.link(other).clicked() {
            u.recovery = !u.recovery;
            u.text.clear();
            u.error = None;
        }
        if let Some(e) = &u.error {
            widgets::error_text(ui, e);
        }
        if let Some(d) = &u.damaged {
            widgets::error_text(ui, d);
            if d.contains(".prev") && ui.button("Open previous version").clicked() {
                previous = true;
            }
        }
        if u.unlocking {
            ui.label("Unlocking…");
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Open")).clicked() {
                open = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        app.screen = super::Screen::Start;
        return;
    }
    if previous {
        let secret = if u.recovery {
            UiSecret::RecoveryKey(u.text.clone())
        } else {
            UiSecret::Password(u.text.clone())
        };
        match app.backend.open_previous(&u.path, &secret) {
            Ok(()) => {
                let path = u.path.clone();
                app.opened(&path);
                app.notify("Opened the previous version. The damaged file was kept with the ending .damaged.");
                return;
            }
            Err(e) => apply_open_error(&mut u, &e),
        }
    }
    if open && !u.text.is_empty() {
        u.unlocking = true;
        u.error = None;
        ui.ctx().request_repaint();
    }
    app.security.unlock = Some(u);
}

fn apply_open_error(u: &mut Unlock, e: &UiError) {
    u.text.clear();
    u.focused = false;
    match e.code.as_str() {
        "wrong_password" | "password_required" => {
            u.error = Some("That password didn't work.".into());
        }
        "book_damaged" => {
            u.error = None;
            u.damaged = Some(e.display());
        }
        _ => u.error = Some(e.display()),
    }
}

// ----- recovery key ----------------------------------------------------------------

fn recovery_dialog(app: &mut App, ui: &mut Ui) {
    let Some((key, mut stored)) = app.security.recovery_key.clone() else {
        return;
    };
    let mut done = false;
    let mut save = false;
    egui::Modal::new(Id::unique("recovery-key")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading("Your recovery key");
        ui.label(
            "Without the password and without this key, nobody — including MoneyKeep — can \
             open the book. Keep it somewhere safe, away from the book file.",
        );
        ui.add_space(8.0);
        ui.add(egui::Label::new(RichText::new(&key).monospace().size(20.0)).wrap())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Recovery key"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(key.clone());
            }
            if ui.button("Save to file…").clicked() {
                save = true;
            }
        });
        ui.checkbox(&mut stored, "I've stored this key somewhere safe");
        if ui
            .add_enabled(stored, crate::theme::primary("Done"))
            .clicked()
        {
            done = true;
        }
    });
    if save {
        let name = app.book_name().unwrap_or_else(|| "book".into());
        app.emit(AppEvent::SaveRecoveryKey {
            file_name: format!("{name} recovery key.txt"),
            content: format!(
                "MoneyKeep recovery key for {name}\r\n{key}\r\n\r\nWithout the password and without this key, nobody can open the book.\r\n"
            ),
        });
    }
    app.security.recovery_key = if done { None } else { Some((key, stored)) };
}

// ----- Settings → Security ---------------------------------------------------------

pub(crate) fn settings_section(app: &mut App, ui: &mut Ui) {
    ui.add_space(12.0);
    ui.label(RichText::new("Security").strong());
    let (protected, has_key) = app.backend.protection();
    if protected {
        ui.label("This book is password protected.");
        ui.horizontal_wrapped(|ui| {
            for (label, kind, show) in [
                ("Change password…", DialogKind::ChangePassword, true),
                ("New recovery key…", DialogKind::NewRecoveryKey, true),
                (
                    "Remove recovery key…",
                    DialogKind::RemoveRecoveryKey,
                    has_key,
                ),
                ("Save an unencrypted copy…", DialogKind::SaveCopy, true),
                (
                    "Remove password protection…",
                    DialogKind::RemoveProtection,
                    true,
                ),
            ] {
                if show && ui.button(label).clicked() {
                    app.security.dialog = Some(Dialog::new(kind));
                }
            }
        });
    } else {
        ui.label("This book is not password protected.");
        if ui.button("Protect with a password…").clicked() {
            app.security.dialog = Some(Dialog::new(DialogKind::Protect));
        }
    }
    ui.horizontal(|ui| {
        let l = ui.label("Lock after");
        let current = app.config.lock_after_minutes;
        let shown = LOCK_CHOICES
            .iter()
            .find(|(m, _)| *m == current)
            .map_or("Never", |c| c.1);
        egui::ComboBox::from_id_salt("lock-after")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (m, label) in LOCK_CHOICES {
                    if ui.selectable_label(m == current, label).clicked() {
                        app.config.lock_after_minutes = m;
                        app.emit(AppEvent::ConfigChanged);
                    }
                }
            })
            .response
            .labelled_by(l.id);
        ui.label(widgets::secondary(
            ui,
            "without input (password-protected books)",
        ));
    });
}

fn secret_fields(ui: &mut Ui, d: &mut Dialog) {
    let label = if d.use_recovery {
        "Current recovery key"
    } else {
        "Current password"
    };
    let l = ui.label(label);
    ui.add(
        egui::TextEdit::singleline(&mut d.current)
            .password(!d.use_recovery)
            .desired_width(360.0),
    )
    .labelled_by(l.id);
    let other = if d.use_recovery {
        "Use password instead"
    } else {
        "Use recovery key instead"
    };
    if ui.link(other).clicked() {
        d.use_recovery = !d.use_recovery;
        d.current.clear();
    }
}

fn new_password_fields(ui: &mut Ui, d: &mut Dialog) {
    for (label, text) in [
        ("New password", &mut d.new),
        ("Confirm new password", &mut d.confirm),
    ] {
        let l = ui.label(label);
        ui.add(
            egui::TextEdit::singleline(text)
                .password(true)
                .desired_width(360.0),
        )
        .labelled_by(l.id);
    }
    ui.label(widgets::secondary(ui, PASSPHRASE_NOTE));
}

fn settings_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut d) = app.security.dialog.take() else {
        return;
    };
    let (title, action) = match d.kind {
        DialogKind::Protect => ("Protect with a password", "Protect"),
        DialogKind::ChangePassword => ("Change password", "Save new password"),
        DialogKind::NewRecoveryKey => ("New recovery key", "Create new key"),
        DialogKind::RemoveRecoveryKey => ("Remove recovery key", "Remove key"),
        DialogKind::SaveCopy => ("Save an unencrypted copy", "Choose where to save…"),
        DialogKind::RemoveProtection => ("Remove password protection", "Remove protection"),
    };
    let mut go = false;
    let mut cancel = false;
    egui::Modal::new(Id::unique("security-dialog")).show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading(title);
        match d.kind {
            DialogKind::Protect => {
                new_password_fields(ui, &mut d);
                ui.checkbox(&mut d.recovery, "Create a recovery key");
                ui.label(widgets::secondary(ui, LEFTOVER_NOTE));
            }
            DialogKind::ChangePassword => {
                secret_fields(ui, &mut d);
                new_password_fields(ui, &mut d);
            }
            DialogKind::NewRecoveryKey => {
                ui.label("The old recovery key stops working.");
                secret_fields(ui, &mut d);
            }
            DialogKind::RemoveRecoveryKey => {
                ui.label(
                    "Without a recovery key, a forgotten password means the book cannot be opened.",
                );
                secret_fields(ui, &mut d);
            }
            DialogKind::SaveCopy => {
                ui.label("The copy is not protected: anyone with the file can read it.");
                secret_fields(ui, &mut d);
            }
            DialogKind::RemoveProtection => {
                ui.label("The book file will no longer be protected by a password.");
                secret_fields(ui, &mut d);
            }
        }
        if let Some(e) = &d.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary(action)).clicked() {
                go = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if go {
        let needs_new = matches!(d.kind, DialogKind::Protect | DialogKind::ChangePassword);
        if needs_new {
            if let Some(p) = new_password_problem(&d.new, &d.confirm) {
                d.error = Some(p);
                app.security.dialog = Some(d);
                return;
            }
        }
        let op = match d.kind {
            DialogKind::Protect => SecurityOp::Encrypt {
                password: d.new.clone(),
                recovery: d.recovery,
            },
            DialogKind::ChangePassword => SecurityOp::ChangePassword {
                current: d.secret(),
                new: d.new.clone(),
            },
            DialogKind::NewRecoveryKey => SecurityOp::NewRecoveryKey {
                current: d.secret(),
            },
            DialogKind::RemoveRecoveryKey => SecurityOp::RemoveRecoveryKey {
                current: d.secret(),
            },
            DialogKind::SaveCopy => SecurityOp::Verify {
                current: d.secret(),
            },
            DialogKind::RemoveProtection => SecurityOp::RemoveEncryption {
                current: d.secret(),
            },
        };
        match app.backend.security(op) {
            Ok(key) => {
                app.generation += 1;
                app.refresh_history_hints();
                match d.kind {
                    DialogKind::Protect => {
                        app.notify("This book is now password protected.");
                        app.show_recovery_key(key);
                    }
                    DialogKind::ChangePassword => app.notify("Password changed."),
                    DialogKind::NewRecoveryKey => app.show_recovery_key(key),
                    DialogKind::RemoveRecoveryKey => app.notify("Recovery key removed."),
                    DialogKind::SaveCopy => {
                        app.security.copy_pending = true;
                        let name = app.book_name().unwrap_or_else(|| "book".into());
                        app.emit(AppEvent::ChooseUnencryptedCopyPath {
                            file_name: format!("{name} (unencrypted).moneykeep"),
                        });
                    }
                    DialogKind::RemoveProtection => app.notify("Password protection removed."),
                }
                return;
            }
            Err(e) => {
                d.error = Some(if e.code == "wrong_password" {
                    "That password didn't work.".into()
                } else {
                    e.display()
                });
                d.current.clear();
            }
        }
    }
    app.security.dialog = Some(d);
}

/// All security dialogs (drawn on the start screen and in the main window).
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    unlock_dialog(app, ui);
    recovery_dialog(app, ui);
    settings_dialog(app, ui);
}
