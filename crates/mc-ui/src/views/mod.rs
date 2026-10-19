//! The application shell: start screen, top bar, sidebar, navigation and shortcuts.
//! Each view lives in its own module.

mod accounts;
mod history;
mod home;
mod import;
mod reconcile;
mod register;
mod settings;
mod widgets;

use serde_json::{Value, json};

use crate::theme::{self, Density, Theme};
use crate::{Backend, UiError};
use widgets::Json;

pub use import::FileRequest;

/// What the main area shows.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Home,
    Register { account: String },
    Import { batch: String },
    Reconcile { account: String },
    Accounts,
    Settings,
    History,
}

/// Start screen or the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Start,
    Main,
}

/// Requests for the app shell (things the UI crate cannot do itself).
#[derive(Debug, Clone, PartialEq)]
pub enum AppEvent {
    /// Show a "save book" dialog; the app calls [`App::create_book`] with the path.
    ChooseNewBookPath { name: String, currency: String },
    /// Show an "open book" dialog; the app calls [`App::open_book`].
    ChooseBookToOpen,
    /// Show an "open import file" dialog; the app calls [`App::import_file`].
    ChooseImportFile,
    /// Show a folder picker for the watched folder; the app calls
    /// [`App::set_watch_folder`].
    ChooseWatchFolder,
    /// Start or stop watching the folder in the background.
    Watch(bool),
    /// The recent-books list or display settings changed; persist the config.
    ConfigChanged,
}

/// Per-user settings the app persists (never inside the book, never financial data).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UserConfig {
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub density: Density,
    #[serde(default)]
    pub window: Option<(f32, f32)>,
}

/// The whole UI. The app crate owns one and calls [`App::ui`] every frame.
pub struct App {
    backend: Box<dyn Backend>,
    pub config: UserConfig,
    screen: Screen,
    view: View,
    back: Vec<View>,
    forward: Vec<View>,
    /// Banner message (errors and notices), shown under the top bar.
    message: Option<(String, bool)>,
    events: Vec<AppEvent>,
    start: home::StartState,
    sidebar: home::Sidebar,
    register: register::RegisterState,
    import: import::ImportState,
    reconcile: reconcile::ReconcileState,
    accounts: accounts::AccountsState,
    settings: settings::SettingsState,
    /// Undo/redo tooltips from history.list, refreshed after every change.
    undo_hint: Option<String>,
    redo_hint: Option<String>,
    /// Set by any successful mutating command; views refresh on it.
    generation: u64,
    open_errors: Vec<(String, String)>,
    pub watching: bool,
    blur: bool,
    /// Theme and text sizes applied (done on the first frame).
    themed: bool,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("screen", &self.screen)
            .field("view", &self.view)
            .finish()
    }
}

impl App {
    pub fn new(backend: Box<dyn Backend>, config: UserConfig) -> Self {
        let screen = if backend.book_name().is_some() {
            Screen::Main
        } else {
            Screen::Start
        };
        let mut app = Self {
            backend,
            config,
            screen,
            view: View::Home,
            back: Vec::new(),
            forward: Vec::new(),
            message: None,
            events: Vec::new(),
            start: home::StartState::default(),
            sidebar: home::Sidebar::default(),
            register: register::RegisterState::default(),
            import: import::ImportState::default(),
            reconcile: reconcile::ReconcileState::default(),
            accounts: accounts::AccountsState::default(),
            settings: settings::SettingsState::default(),
            undo_hint: None,
            redo_hint: None,
            generation: 1,
            open_errors: Vec::new(),
            watching: false,
            blur: false,
            themed: false,
        };
        if app.screen == Screen::Main {
            app.after_open();
        }
        app
    }

    /// Run a command through the backend without going through a view. For tests'
    /// setup and the app shell; views use the internal helpers.
    pub fn test_invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.run(command, args)
    }

    /// Open a view from a short text form (review aid and screenshots):
    /// `home`, `accounts`, `settings`, `history`, `register:<account>`,
    /// `reconcile:<account>`.
    pub fn open_view_spec(&mut self, spec: &str) {
        let (kind, arg) = spec.split_once(':').unwrap_or((spec, ""));
        // A missing or unknown account opens the view with its account picker.
        let account = self.resolve_account(arg).unwrap_or_default();
        match kind {
            "accounts" => self.navigate(View::Accounts),
            "settings" => self.navigate(View::Settings),
            "history" => self.navigate(View::History),
            "register" => self.navigate(View::Register { account }),
            "reconcile" => self.navigate(View::Reconcile { account }),
            _ => self.navigate(View::Home),
        }
    }

    /// The id of an account named by id, full name or code; `None` (and no error
    /// message) when empty or unknown.
    fn resolve_account(&mut self, r: &str) -> Option<String> {
        if r.trim().is_empty() {
            return None;
        }
        self.backend
            .invoke("account.get", json!({"account": r}))
            .ok()
            .map(|a| a.str("id").to_owned())
    }

    /// In place of a view that needs an account it does not have: a plain message
    /// and a list of accounts to choose from.
    fn choose_account(&mut self, ui: &mut egui::Ui, reconcile: bool) {
        let (title, message) = if reconcile {
            ("Reconcile", "Choose an account to reconcile")
        } else {
            ("Register", "Choose an account to open its register")
        };
        ui.heading(title);
        ui.label(message);
        let list = self
            .backend
            .invoke("account.list", json!({}))
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for a in list.iter().filter(|a| {
                a.at("placeholder").as_bool() != Some(true)
                    && (!reconcile || matches!(a.str("type"), "asset" | "liability"))
            }) {
                if ui.link(a.str("full_name")).clicked() {
                    let account = a.str("id").to_owned();
                    self.view = if reconcile {
                        View::Reconcile { account }
                    } else {
                        View::Register { account }
                    };
                }
            }
        });
    }

    /// Drop keyboard focus from every widget (tests use this to leave a text field).
    pub fn blur_for_tests(&mut self) {
        self.blur = true;
    }

    /// Events for the app shell since the last call.
    pub fn take_events(&mut self) -> Vec<AppEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    /// Run a command; on success bump the generation (views refresh) when it mutates.
    pub(crate) fn run(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        let out = self.backend.invoke(command, args)?;
        if is_mutating(command) {
            self.generation += 1;
            self.refresh_history_hints();
        }
        Ok(out)
    }

    /// Run a command for reading; errors become the banner message.
    pub(crate) fn read(&mut self, command: &str, args: Value) -> Option<Value> {
        match self.backend.invoke(command, args) {
            Ok(v) => Some(v),
            Err(e) => {
                self.notify_error(&e);
                None
            }
        }
    }

    pub(crate) fn notify(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), false));
    }

    pub(crate) fn notify_error(&mut self, e: &UiError) {
        self.message = Some((e.display(), true));
    }

    pub(crate) fn emit(&mut self, e: AppEvent) {
        self.events.push(e);
    }

    pub fn navigate(&mut self, view: View) {
        if view != self.view {
            self.back.push(std::mem::replace(&mut self.view, view));
            self.forward.clear();
        }
    }

    fn go_back(&mut self) {
        if let Some(v) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.view, v));
        }
    }

    fn go_forward(&mut self) {
        if let Some(v) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.view, v));
        }
    }

    // ----- book lifecycle (called by the app shell) -------------------------------

    /// Create a book at `path` (after the save dialog) and show the main window.
    pub fn create_book(&mut self, path: &str, name: &str, currency: &str) {
        match self.backend.create_book(path, name, currency) {
            Ok(()) => {
                self.remember(path);
                self.screen = Screen::Main;
                self.after_open();
            }
            Err(e) => self.notify_error(&e),
        }
    }

    /// Open the book at `path` and show the main window. On failure the path stays
    /// in the recent list with its error.
    pub fn open_book(&mut self, path: &str) {
        match self.backend.open_book(path) {
            Ok(()) => {
                self.open_errors.retain(|(p, _)| p != path);
                self.remember(path);
                self.screen = Screen::Main;
                self.after_open();
            }
            Err(e) => {
                self.open_errors.retain(|(p, _)| p != path);
                self.open_errors.push((path.to_owned(), e.display()));
                self.notify_error(&e);
            }
        }
    }

    pub fn close_book(&mut self) {
        self.backend.close_book();
        self.screen = Screen::Start;
        self.view = View::Home;
        self.back.clear();
        self.forward.clear();
        if self.watching {
            self.watching = false;
            self.emit(AppEvent::Watch(false));
        }
    }

    fn remember(&mut self, path: &str) {
        self.config.recent.retain(|p| p != path);
        self.config.recent.insert(0, path.to_owned());
        self.config.recent.truncate(10);
        self.emit(AppEvent::ConfigChanged);
    }

    fn after_open(&mut self) {
        self.view = View::Home;
        self.generation += 1;
        self.message = None;
        self.refresh_history_hints();
    }

    /// The watch loop reported files; refresh what depends on staged batches.
    pub fn watch_reported(&mut self, text: &str) {
        self.generation += 1;
        self.notify(text.to_owned());
    }

    pub fn book_name(&self) -> Option<String> {
        self.backend.book_name()
    }

    fn refresh_history_hints(&mut self) {
        let Ok(list) = self
            .backend
            .invoke("history.list", json!({"limit": 200, "actor": "app"}))
        else {
            return;
        };
        let rows = list.as_array().cloned().unwrap_or_default();
        let cmd = |e: &Value| describe_command(e.str("command"));
        // Undo: the newest change that is not an undo and has not been undone.
        self.undo_hint = rows
            .iter()
            .find(|e| e.at("undoes").is_null() && e.at("undone_by").is_null())
            .map(cmd);
        // Redo: possible while the newest entries are undos not yet redone.
        self.redo_hint = rows
            .iter()
            .find(|e| e.at("redoes").is_null())
            .filter(|e| !e.at("undoes").is_null())
            .and_then(|e| e.at("undoes").as_i64())
            .and_then(|seq| rows.iter().find(|x| x.at("seq").as_i64() == Some(seq)))
            .map(cmd);
    }

    fn undo(&mut self) {
        match self.run("history.undo", json!({})) {
            Ok(v) => self.notify(format!("Undid {}", describe_command(v.str("command")))),
            Err(e) => self.notify_error(&e),
        }
    }

    fn redo(&mut self) {
        match self.run("history.redo", json!({})) {
            Ok(v) => self.notify(format!("Redid {}", describe_command(v.str("command")))),
            Err(e) => self.notify_error(&e),
        }
    }

    // ----- frame ------------------------------------------------------------------

    /// Draw one frame.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if !std::mem::replace(&mut self.themed, true) {
            theme::apply(ui.ctx(), self.config.theme);
        }
        if std::mem::take(&mut self.blur) {
            ui.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        self.handle_dropped_files(ui.ctx());
        match self.screen {
            Screen::Start => home::start_screen(self, ui),
            Screen::Main => self.main_window(ui),
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            if self.screen != Screen::Main {
                self.notify("Open a book before importing files.");
                break;
            }
            let name = f
                .path()
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_owned();
            match f.bytes() {
                Ok(bytes) => self.import_file(&name, &bytes),
                Err(e) => self.notify(format!("Cannot read {name}: {e}")),
            }
        }
    }

    /// Stage an import file the app read (dialog or drop) and open its review.
    pub fn import_file(&mut self, name: &str, bytes: &[u8]) {
        import::stage(self, name, bytes, None);
    }

    /// Set the watched folder chosen in the folder picker.
    pub fn set_watch_folder(&mut self, path: &str) {
        settings::set_watch_folder(self, path);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let (undo, redo) = ctx.input_mut(|i| {
            let redo = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            let undo = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
            (undo, redo)
        });
        // Text fields handle their own undo while being edited.
        if ctx.text_edit_focused() {
            return;
        }
        if redo {
            self.redo();
        } else if undo {
            self.undo();
        }
    }

    fn main_window(&mut self, ui: &mut egui::Ui) {
        self.shortcuts(ui.ctx());
        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));
        if let Some((text, is_error)) = self.message.clone() {
            egui::Panel::top("message").show(ui, |ui| {
                ui.horizontal(|ui| {
                    let rich = egui::RichText::new(&text);
                    let rich = if is_error {
                        rich.color(theme::decrease_color(ui.visuals().dark_mode))
                    } else {
                        rich
                    };
                    ui.label(rich);
                    if ui.button("Dismiss").clicked() {
                        self.message = None;
                    }
                });
            });
        }
        egui::Panel::left("sidebar")
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| {
                home::sidebar(self, ui);
            });
        egui::CentralPanel::default().show(ui, |ui| match self.view.clone() {
            View::Home => home::home(self, ui),
            View::Register { account } | View::Reconcile { account }
                if self.resolve_account(&account).is_none() =>
            {
                let reconcile = matches!(self.view, View::Reconcile { .. });
                self.choose_account(ui, reconcile);
            }
            View::Register { account } => register::view(self, ui, &account),
            View::Import { batch } => import::view(self, ui, &batch),
            View::Reconcile { account } => reconcile::view(self, ui, &account),
            View::Accounts => accounts::view(self, ui),
            View::Settings => settings::view(self, ui),
            View::History => history::view(self, ui),
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.back.is_empty(), egui::Button::new("<"))
                .accessible_name("Back")
                .clicked()
            {
                self.go_back();
            }
            if ui
                .add_enabled(!self.forward.is_empty(), egui::Button::new(">"))
                .accessible_name("Forward")
                .clicked()
            {
                self.go_forward();
            }
            let name = self.backend.book_name().unwrap_or_default();
            ui.heading(name);
            ui.separator();
            let undo = ui.button("Undo").on_hover_text(match &self.undo_hint {
                Some(h) => format!("Undo {h}"),
                None => "Nothing to undo".into(),
            });
            if undo.clicked() {
                self.undo();
            }
            let redo = ui.button("Redo").on_hover_text(match &self.redo_hint {
                Some(h) => format!("Redo {h}"),
                None => "Nothing to redo".into(),
            });
            if redo.clicked() {
                self.redo();
            }
            ui.separator();
            if ui.button("Import…").clicked() {
                self.emit(AppEvent::ChooseImportFile);
            }
            if let View::Register { account } = self.view.clone() {
                if ui.button("Reconcile…").clicked() {
                    self.navigate(View::Reconcile { account });
                }
            }
            ui.separator();
            // Navigation: the current view is highlighted (rule 5). Register,
            // Reconcile and Import review appear while open.
            let current = self.view.clone();
            let mut items: Vec<(&str, View)> = vec![("Home", View::Home)];
            match &current {
                View::Register { .. } => items.push(("Register", current.clone())),
                View::Reconcile { .. } => items.push(("Reconcile", current.clone())),
                View::Import { .. } => items.push(("Import review", current.clone())),
                _ => {}
            }
            items.extend([
                ("Accounts", View::Accounts),
                ("History", View::History),
                ("Settings", View::Settings),
            ]);
            for (label, view) in items {
                let selected = same_kind(&current, &view);
                let resp = ui.selectable_label(selected, label);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label)
                });
                if resp.clicked() && !selected {
                    self.navigate(view);
                }
            }
            ui.separator();
            if ui.button("Close book").clicked() {
                self.close_book();
            }
        });
    }
}

/// Whether two views are the same screen (for the navigation highlight).
fn same_kind(a: &View, b: &View) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// Commands that change the book.
fn is_mutating(command: &str) -> bool {
    !matches!(
        command,
        "book.info"
            | "module.list"
            | "setting.get"
            | "account.get"
            | "account.list"
            | "account.balance"
            | "account.register"
            | "account.suggest"
            | "payee.suggest"
            | "txn.get"
            | "txn.list"
            | "report.trial_balance"
            | "history.list"
            | "audit.list"
            | "import.list"
            | "import.get"
            | "rule.list"
            | "rule.test"
            | "csv.profile_list"
            | "csv.profile_export"
            | "reconcile.get"
            | "reconcile.history"
    )
}

/// Plain words for a command in undo tooltips and history.
pub(crate) fn describe_command(command: &str) -> String {
    match command {
        "txn.create" => "new transaction",
        "txn.update" => "transaction edit",
        "txn.delete" => "transaction delete",
        "txn.void" => "void",
        "txn.unvoid" => "unvoid",
        "txn.reverse" => "reversal",
        "txn.set_reconcile" => "status change",
        "account.create" => "new account",
        "account.update" => "account edit",
        "account.move" => "account move",
        "account.archive" => "archive",
        "account.unarchive" => "unarchive",
        "account.delete" => "account delete",
        "import.stage" => "import staging",
        "import.commit" => "import",
        "import.discard" => "import discard",
        "import.map_account" => "import account choice",
        "import.set_row" => "import row change",
        "reconcile.finish" => "reconciliation",
        "module.enable" => "feature on",
        "module.disable" => "feature off",
        "setting.set" => "setting change",
        "rule.create" => "new rule",
        "book.set_closing_date" => "closing date",
        "history.undo" => "undo",
        "history.redo" => "redo",
        other => return other.to_owned(),
    }
    .to_owned()
}
