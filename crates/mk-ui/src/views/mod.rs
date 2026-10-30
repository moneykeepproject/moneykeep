//! The application shell: start screen, top bar, accounts rail, navigation and
//! shortcuts.
//! Each view lives in its own module.

mod accounts;
mod budget;
mod calculator;
mod capture;
mod capture_setup;
mod charts;
mod connections;
mod corporate;
mod dashboard;
mod definitions;
mod dimensions;
mod display;
mod expenses;
mod history;
mod home;
mod icons;
mod iif;
mod import;
mod inv_import;
mod investments;
mod period_table;
mod profile;
mod purchases;
mod rail;
mod receipts;
mod recent;
mod reconcile;
mod register;
mod reports;
mod sales;
mod scheduled;
mod security;
mod settings;
mod statements;
mod tags;
mod templates;
mod tiles;
mod widgets;

use serde_json::{Value, json};

use crate::theme::{self, Density, Theme};
use crate::{Backend, UiError};
use widgets::Json;

pub use calculator::CalculatorConfig;
pub use import::FileRequest;
pub use rail::AccountsPaneConfig;
pub use receipts::{MAX_RECEIPT_BYTES, PickedFile, ReceiptTarget, TOO_BIG};
pub use recent::{RecentBook, TileCache, TileIcon};

/// What the main area shows.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// The startup dashboard (revision 31; the Home navigation item).
    Home,
    /// A dashboard by id (dashboards.md).
    Dashboard {
        id: String,
    },
    Register {
        account: String,
    },
    Import {
        batch: String,
    },
    Reconcile {
        account: String,
    },
    Accounts,
    Settings,
    History,
    Scheduled,
    Budget,
    Reports,
    /// Securities and prices (investments module).
    Securities,
    /// Invoices, payments, estimates, customers, items and sales tax (invoicing module).
    Sales,
    /// Bills, bill payments, purchase orders, vendors and 1099 (bills module).
    Purchases,
    /// Expenses and the receipt inbox (expenses module, revision 28).
    Expenses,
}

/// A link shown after the banner message.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MessageAction {
    /// "Show": open a view.
    Show(View),
    /// "Undo": undo the change just made.
    Undo,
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
    /// Show a save dialog suggesting `file_name` and write `content` to the chosen file.
    SaveFile { file_name: String, content: String },
    /// Like `SaveFile`, for the recovery key: the dialog suggests a folder other than
    /// the book's.
    SaveRecoveryKey { file_name: String, content: String },
    /// Show a save dialog for an unencrypted copy; the app calls
    /// [`App::save_unencrypted_copy`] with the path.
    ChooseUnencryptedCopyPath { file_name: String },
    /// Show an "open CSV" dialog for prices; the app calls [`App::import_prices`].
    ChoosePriceFile,
    /// Show an "open definition file" dialog (`.mkdef`); the app calls
    /// [`App::open_definition`].
    ChooseDefinitionFile,
    /// Show a save dialog suggesting `file_name` and write the bytes (invoice PDFs).
    SaveBytes { file_name: String, data: Vec<u8> },
    /// Show a folder picker and write each (file name, bytes) into the chosen folder
    /// (customer statements, one PDF each).
    SaveFilesToFolder { files: Vec<(String, Vec<u8>)> },
    /// Show an "open image" dialog (PNG or JPEG) for a document template's logo; the
    /// app calls [`App::set_template_logo`] with the template and the file.
    ChooseLogoFile { template: String },
    /// Show an "open image" dialog (PNG or JPEG) for the open book's icon picture
    /// (Settings → Book, revision 26); the app calls [`App::set_book_icon`].
    ChooseBookIconFile,
    /// Show an "open files" dialog for receipts (PNG, JPEG or PDF; several at
    /// once, revision 28); the app calls [`App::add_receipt_files`] with `target`.
    ChooseReceiptFiles { target: ReceiptTarget },
    /// Open a PDF receipt in the system's PDF viewer (after the user confirmed).
    OpenReceiptPdf { file_name: String, data: Vec<u8> },
    /// Show a save dialog for an expense report PDF and write it; once it is
    /// written the app calls [`App::expense_report_saved`] with `expenses`, which
    /// marks them reported (expenses.md revision 2). Cancelling marks nothing.
    SaveExpenseReport {
        file_name: String,
        data: Vec<u8>,
        expenses: Vec<String>,
    },
    /// The open book was closed: the app deletes this session's temporary copies of
    /// PDF receipts (expenses.md revision 2).
    BookClosed,
    /// Open a Cloudflare page in the browser (phone capture setup, revision 29); the
    /// app opens only `https://dash.cloudflare.com/` and
    /// `https://developers.cloudflare.com/` addresses.
    OpenLink { url: String },
}

/// Per-user settings the app persists (never inside the book, never financial data).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UserConfig {
    /// Recent books, most recent first, each with its tile cache (revision 26;
    /// configs holding plain path strings still load).
    #[serde(default)]
    pub recent: Vec<RecentBook>,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub density: Density,
    /// The main window's last size, position and maximised state (the app shell
    /// writes it; per user, never in a book).
    #[serde(default)]
    pub window: Option<crate::WindowState>,
    /// Widths of the panels the user resized.
    #[serde(default)]
    pub panels: crate::PanelWidths,
    /// Close a password-protected book after this many minutes without input
    /// (0 = never).
    #[serde(default)]
    pub lock_after_minutes: u32,
    /// Text size in percent (90–200; values outside are clamped).
    #[serde(default = "default_text_size")]
    pub text_size: u32,
    /// Interface font family (None = built-in).
    #[serde(default)]
    pub ui_font: Option<String>,
    /// Number (monospace) font family (None = built-in).
    #[serde(default)]
    pub number_font: Option<String>,
    /// The Settings section shown last.
    #[serde(default)]
    pub settings_section: String,
    /// Fast entry in the transaction pop-up (revision 24): Enter saves and a new
    /// blank transaction opens. (The old `edit_popup` field of revision 9 is
    /// ignored when read.)
    #[serde(default)]
    pub fast_entry: bool,
    /// How dates are shown and typed (revision 20): one of
    /// `mk_core::datefmt::PATTERNS`; anything else reads as the default.
    #[serde(default = "default_date_format")]
    pub date_format: String,
    /// The accounts pane: pinned, last group, open when pinned (revision 23). Its
    /// width is `panels.sidebar`.
    #[serde(default)]
    pub accounts_pane: AccountsPaneConfig,
    /// The calculator: position, pinned, open when pinned (revision 25).
    #[serde(default)]
    pub calculator: CalculatorConfig,
    /// Sort transactions by date (revision 27): every account register and the
    /// investment register.
    #[serde(default)]
    pub date_order: DateOrder,
    /// Scroll bar width in points (revision 27; 6–30, values outside are clamped).
    #[serde(default = "default_scroll_width")]
    pub scroll_bar_width: u32,
}

/// Sort transactions by date (Settings → Operation, revision 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DateOrder {
    /// Newest first.
    #[default]
    Descending,
    /// Oldest first.
    Ascending,
}

fn default_scroll_width() -> u32 {
    theme::SCROLL_WIDTH_DEFAULT
}

fn default_date_format() -> String {
    mk_core::datefmt::DEFAULT_PATTERN.to_owned()
}

fn default_text_size() -> u32 {
    display::DEFAULT_SIZE
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            theme: Theme::default(),
            density: Density::default(),
            window: None,
            panels: crate::PanelWidths::default(),
            lock_after_minutes: 0,
            text_size: display::DEFAULT_SIZE,
            ui_font: None,
            number_font: None,
            settings_section: String::new(),
            fast_entry: false,
            date_format: default_date_format(),
            accounts_pane: AccountsPaneConfig::default(),
            calculator: CalculatorConfig::default(),
            date_order: DateOrder::default(),
            scroll_bar_width: theme::SCROLL_WIDTH_DEFAULT,
        }
    }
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
    /// A link after the message ("Show", "Undo").
    message_action: Option<MessageAction>,
    /// The underlying error text, under a "Details" disclosure.
    message_details: Option<String>,
    events: Vec<AppEvent>,
    start: home::StartState,
    sidebar: home::Sidebar,
    register: register::RegisterState,
    import: import::ImportState,
    reconcile: reconcile::ReconcileState,
    accounts: accounts::AccountsState,
    dims: dimensions::DimState,
    statements: statements::StatementsState,
    templates: templates::TemplatesState,
    iif: iif::IifState,
    conn: connections::ConnState,
    capture: capture::CaptureState,
    settings: settings::SettingsState,
    scheduled: scheduled::ScheduledState,
    budget: budget::BudgetState,
    reports: reports::ReportsState,
    inv: investments::InvState,
    security: security::SecurityState,
    sales: sales::SalesState,
    purchases: purchases::PurchasesState,
    expenses: expenses::ExpensesState,
    receipts: receipts::ReceiptsState,
    defs: definitions::DefState,
    fonts: display::FontState,
    /// The accounts rail's pane (revision 23).
    pane: rail::PaneState,
    /// Dashboards (revision 31).
    dash: dashboard::DashState,
    /// The floating calculator (revision 25).
    calc: calculator::CalcState,
    /// Failures from the last `schedule.run_due`, listed under Attention.
    schedule_failures: Vec<String>,
    /// The current date for views and commands; tests inject one.
    today_override: Option<String>,
    /// Whether the budgets module is on, cached per generation.
    budgets_on: (u64, bool),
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
    /// Bumped by Reset display settings so resizable panels start at their defaults.
    panel_gen: u32,
    /// When a debounced config change (a panel width) was first seen.
    config_dirty_since: Option<f64>,
    /// The open book's profile name (revision 26), refreshed after profile changes.
    profile_name: Option<String>,
    /// Settings → Book (revision 26).
    profile: profile::ProfileState,
}

fn kind_salt(kind: PanelKind) -> &'static str {
    match kind {
        PanelKind::Reports => "reports-list",
        PanelKind::Settings => "settings-list",
    }
}

/// The panels whose widths are remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelKind {
    Reports,
    Settings,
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
        let pane = rail::PaneState::from_config(&config.accounts_pane);
        let calc = calculator::CalcState::from_config(&config.calculator);
        let mut app = Self {
            backend,
            config,
            screen,
            view: View::Home,
            back: Vec::new(),
            forward: Vec::new(),
            message: None,
            message_action: None,
            message_details: None,
            events: Vec::new(),
            start: home::StartState::default(),
            sidebar: home::Sidebar::default(),
            register: register::RegisterState::default(),
            import: import::ImportState::default(),
            defs: definitions::DefState::default(),
            reconcile: reconcile::ReconcileState::default(),
            accounts: accounts::AccountsState::default(),
            dims: dimensions::DimState::default(),
            statements: statements::StatementsState::default(),
            templates: templates::TemplatesState::default(),
            iif: iif::IifState::default(),
            conn: connections::ConnState::default(),
            capture: capture::CaptureState::default(),
            settings: settings::SettingsState::default(),
            scheduled: scheduled::ScheduledState::default(),
            budget: budget::BudgetState::default(),
            reports: reports::ReportsState::default(),
            inv: investments::InvState::default(),
            security: security::SecurityState::default(),
            sales: sales::SalesState::default(),
            purchases: purchases::PurchasesState::default(),
            expenses: expenses::ExpensesState::default(),
            receipts: receipts::ReceiptsState::default(),
            fonts: display::FontState::default(),
            pane,
            dash: dashboard::DashState::default(),
            calc,
            schedule_failures: Vec::new(),
            today_override: None,
            budgets_on: (0, false),
            undo_hint: None,
            redo_hint: None,
            generation: 1,
            open_errors: Vec::new(),
            watching: false,
            blur: false,
            themed: false,
            panel_gen: 0,
            config_dirty_since: None,
            profile_name: None,
            profile: profile::ProfileState::default(),
        };
        app.sync_dates();
        if app.screen == Screen::Main {
            app.after_open();
        }
        app
    }

    /// The chosen date style (revision 20).
    pub(crate) fn date_style(&self) -> mk_core::datefmt::DateStyle {
        mk_core::datefmt::DateStyle::parse(&self.config.date_format).unwrap_or_default()
    }

    /// Hand the date style and today's date to the views and widgets of this thread.
    pub(crate) fn sync_dates(&self) {
        crate::fmt::set_dates(self.date_style(), self.today().parse().ok());
    }

    /// Run a command through the backend without going through a view. For tests'
    /// setup and the app shell; views use the internal helpers.
    pub fn test_invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.run(command, args)
    }

    /// Use `date` (YYYY-MM-DD) as today instead of the clock (tests, reviews).
    pub fn set_today(&mut self, date: &str) {
        self.today_override = Some(date.to_owned());
        self.generation += 1;
        self.sync_dates();
    }

    /// Today's date, YYYY-MM-DD.
    pub(crate) fn today(&self) -> String {
        self.today_override.clone().unwrap_or_else(register::today)
    }

    /// Whether the budgets module is on (cached per generation).
    pub(crate) fn budgets_enabled(&mut self) -> bool {
        if self.budgets_on.0 != self.generation {
            let on = self
                .backend
                .invoke(
                    "setting.get",
                    json!({"module": "budgets", "key": "enabled"}),
                )
                .ok()
                .is_some_and(|v| v.at("value").as_bool() == Some(true));
            self.budgets_on = (self.generation, on);
        }
        self.budgets_on.1
    }

    /// Open a view from a short text form (review aid and screenshots):
    /// `home`, `accounts`, `settings`, `history`, `scheduled`, `budget`, `reports`,
    /// `register:<account>`, `reconcile:<account>`.
    pub fn open_view_spec(&mut self, spec: &str) {
        let (kind, arg) = spec.split_once(':').unwrap_or((spec, ""));
        // A missing or unknown account opens the view with its account picker.
        let account = self.resolve_account(arg).unwrap_or_default();
        match kind {
            "accounts" => self.navigate(View::Accounts),
            "settings" => self.navigate(View::Settings),
            "history" => self.navigate(View::History),
            "scheduled" => self.navigate(View::Scheduled),
            "budget" => self.navigate(View::Budget),
            "reports" => self.navigate(View::Reports),
            "securities" => self.navigate(View::Securities),
            "sales" => self.navigate(View::Sales),
            "purchases" => self.navigate(View::Purchases),
            "expenses" => self.navigate(View::Expenses),
            "dashboard" => {
                let found = self
                    .backend
                    .invoke("dashboard.get", json!({"dashboard": arg}))
                    .ok()
                    .map(|d| d.str("id").to_owned());
                match found {
                    Some(id) => dashboard::open(self, &id),
                    None => self.navigate(View::Home),
                }
            }
            "register" => self.navigate(View::Register { account }),
            "reconcile" => self.navigate(View::Reconcile { account }),
            "import" if !arg.is_empty() => self.navigate(View::Import {
                batch: arg.to_owned(),
            }),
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
            // The tile cache follows profile changes, and undo/redo of them.
            if command.starts_with("book.") || command.starts_with("history.") {
                self.refresh_tile();
            }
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
        self.message_action = None;
        self.message_details = None;
    }

    /// A notice with a link after it.
    pub(crate) fn notify_with(&mut self, text: impl Into<String>, action: MessageAction) {
        self.notify(text);
        self.message_action = Some(action);
    }

    pub(crate) fn notify_error(&mut self, e: &UiError) {
        self.message = Some((e.display(), true));
        self.message_action = None;
        self.message_details = None;
    }

    /// A book file could not be created or opened: plain words naming the path and
    /// the likely cause; the underlying error under "Details".
    fn notify_file_error(&mut self, creating: bool, path: &str, e: &UiError) {
        if e.code != "io" {
            self.notify_error(e);
            return;
        }
        let text = if creating {
            let cause = if cfg!(windows) {
                "Windows or another program may be blocking MoneyKeep from writing to this \
                 folder (for example Controlled folder access)."
            } else {
                "Check that you can write to this folder."
            };
            format!(
                "Couldn't create the book at {path}. {cause} Choose another folder, or allow \
                 MoneyKeep in your security settings."
            )
        } else {
            format!(
                "Couldn't open the book at {path}. Check that the file is still there and that \
                 you can read and write its folder."
            )
        };
        self.message = Some((text, true));
        self.message_action = None;
        self.message_details = Some(e.message.clone());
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
    /// With "Protect with a password" ticked on the start screen, the book is
    /// created encrypted.
    pub fn create_book(&mut self, path: &str, name: &str, currency: &str) {
        let description = std::mem::take(&mut self.start.description);
        if self.start.protect {
            let password = std::mem::take(&mut self.start.password);
            self.start.confirm.clear();
            let recovery = !self.start.no_recovery;
            match self
                .backend
                .create_protected_book(path, name, currency, &password, recovery)
            {
                Ok(key) => {
                    self.start.protect = false;
                    self.set_new_description(&description);
                    self.opened(path);
                    if let Some(k) = key {
                        self.security.recovery_key = Some((k, false));
                    }
                }
                Err(e) => self.notify_file_error(true, path, &e),
            }
            return;
        }
        match self.backend.create_book(path, name, currency) {
            Ok(()) => {
                self.set_new_description(&description);
                self.opened(path);
            }
            Err(e) => self.notify_file_error(true, path, &e),
        }
    }

    /// The description typed in the Create a new book dialog becomes the new book's
    /// profile description.
    fn set_new_description(&mut self, description: &str) {
        if description.trim().is_empty() {
            return;
        }
        if let Err(e) = self
            .backend
            .invoke("book.update_profile", json!({"description": description}))
        {
            self.notify_error(&e);
        }
    }

    /// A book is open: remember it and show the main window.
    pub(crate) fn opened(&mut self, path: &str) {
        self.open_errors.retain(|(p, _)| p != path);
        self.remember(path);
        self.security.book_path = Some(path.to_owned());
        self.screen = Screen::Main;
        self.after_open();
    }

    /// Open the book at `path` and show the main window. On failure the path stays
    /// in the recent list with its error.
    pub fn open_book(&mut self, path: &str) {
        // A password-protected book asks for its password first.
        if self.backend.is_protected_file(path) == Some(true) {
            if self.screen == Screen::Main {
                self.close_book();
            }
            self.prompt_unlock(path);
            return;
        }
        match self.backend.open_book(path) {
            Ok(()) => self.opened(path),
            Err(e) => {
                self.open_errors.retain(|(p, _)| p != path);
                self.open_errors.push((path.to_owned(), e.display()));
                self.notify_file_error(false, path, &e);
            }
        }
    }

    pub fn close_book(&mut self) {
        self.backend.close_book();
        self.emit(AppEvent::BookClosed);
        self.security.book_path = None;
        self.profile_name = None;
        self.profile = profile::ProfileState::default();
        self.dash = dashboard::DashState::default();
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
        let tile = self
            .config
            .recent
            .iter()
            .find(|r| r.path == path)
            .and_then(|r| r.tile.clone());
        self.config.recent.retain(|r| r.path != path);
        self.config.recent.insert(
            0,
            RecentBook {
                path: path.to_owned(),
                tile,
            },
        );
        // Books that fall off the list take their cache with them.
        for gone in self
            .config
            .recent
            .split_off(10.min(self.config.recent.len()))
        {
            self.backend.save_tile_image(&gone.path, None);
        }
        self.emit(AppEvent::ConfigChanged);
    }

    /// Refresh the open book's profile name and its tile cache (revision 26): on
    /// open and after every profile change.
    pub(crate) fn refresh_tile(&mut self) {
        let Ok(info) = self.backend.invoke("book.info", json!({})) else {
            return;
        };
        self.profile_name = info.get("name").and_then(Value::as_str).map(str::to_owned);
        let Some(path) = self.security.book_path.clone() else {
            return;
        };
        let Some(tile) = recent::tile_from_info(&info) else {
            return;
        };
        let image = if tile.icon == TileIcon::Image {
            use base64::Engine;
            info.at("icon")
                .get("image_png_base64")
                .and_then(Value::as_str)
                .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        } else {
            None
        };
        self.backend.save_tile_image(&path, image.as_deref());
        self.start.forget_texture(&path);
        if let Some(entry) = self.config.recent.iter_mut().find(|r| r.path == path) {
            if entry.tile.as_ref() != Some(&tile) {
                entry.tile = Some(tile);
                self.emit(AppEvent::ConfigChanged);
            }
        }
    }

    /// Remove a book from the recent list with its tile cache and icon file.
    pub(crate) fn forget_recent(&mut self, path: &str) {
        self.config.recent.retain(|r| r.path != path);
        self.open_errors.retain(|(p, _)| p != path);
        self.backend.save_tile_image(path, None);
        self.start.forget_texture(path);
        self.emit(AppEvent::ConfigChanged);
    }

    /// **Rename file to .moneykeep** on a start screen tile (branding.md step 1): the
    /// book is closed (the start screen shows no open book); the file is renamed on
    /// disk and the recent list, its tile and its cached picture follow.
    pub(crate) fn rename_recent_file(&mut self, path: &str) {
        if self.backend.book_name().is_some() {
            self.backend.close_book();
        }
        match self.backend.rename_book_file(path) {
            Ok(new) => {
                for r in &mut self.config.recent {
                    if r.path == path {
                        r.path.clone_from(&new);
                    }
                }
                if let Some(png) = self.backend.load_tile_image(path) {
                    self.backend.save_tile_image(&new, Some(&png));
                }
                self.backend.save_tile_image(path, None);
                self.start.forget_texture(path);
                self.open_errors.retain(|(p, _)| p != path);
                self.message = None;
                self.emit(AppEvent::ConfigChanged);
                self.notify(format!("Renamed to {new}"));
            }
            Err(e) => {
                self.message = Some((format!("Couldn't rename {path}: {}", e.message), true));
            }
        }
    }

    /// Set the open book's icon picture from an image file (after
    /// [`AppEvent::ChooseBookIconFile`]); a refusal shows under the field.
    pub fn set_book_icon(&mut self, bytes: &[u8]) {
        profile::set_picture(self, bytes);
    }

    fn after_open(&mut self) {
        self.refresh_tile();
        self.view = View::Home;
        self.generation += 1;
        self.message = None;
        self.message_action = None;
        self.message_details = None;
        self.run_due();
        self.refresh_history_hints();
        // Bank feeds sync on open (revision 17), then hourly checks.
        self.conn.last_check = None;
        // Phone capture collects on open, then on its interval (revision 28).
        capture::reset(self);
    }

    /// Enter due occurrences of auto-enter schedules (recorded as actor `schedule`).
    fn run_due(&mut self) {
        self.schedule_failures.clear();
        let today = self.today();
        let Ok(r) = self
            .backend
            .invoke("schedule.run_due", json!({"today": today}))
        else {
            return;
        };
        let n = r.list("entered").len();
        for f in r.list("failed") {
            self.schedule_failures.push(format!(
                "Couldn't enter {} due {}: {}",
                f.str("name"),
                crate::fmt::date(f.str("due")),
                f.at("error").str("message")
            ));
        }
        if n > 0 {
            self.generation += 1;
            let text = if n == 1 {
                "Entered 1 scheduled transaction".to_owned()
            } else {
                format!("Entered {n} scheduled transactions")
            };
            self.notify_with(text, MessageAction::Show(View::History));
        }
    }

    /// The watch loop reported files; refresh what depends on staged batches.
    pub fn watch_reported(&mut self, text: &str) {
        self.generation += 1;
        self.notify(text.to_owned());
    }

    pub fn book_name(&self) -> Option<String> {
        self.backend.book_name()
    }

    pub(crate) fn refresh_history_hints(&mut self) {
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
        self.sync_dates();
        if !std::mem::replace(&mut self.themed, true) {
            theme::apply(ui.ctx(), self.config.theme);
            self.apply_startup_display(ui.ctx());
        }
        self.display_shortcuts(ui.ctx());
        theme::apply_scroll(ui.ctx(), self.config.scroll_bar_width);
        self.rebuild_fonts(ui.ctx());
        if std::mem::take(&mut self.blur) {
            ui.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        self.handle_dropped_files(ui.ctx());
        self.lock_if_idle(ui.ctx());
        match self.screen {
            Screen::Start => home::start_screen(self, ui),
            Screen::Main => self.main_window(ui),
        }
        security::dialogs(self, ui);
        if self.screen == Screen::Main {
            definitions::dialogs(self, ui);
            let now = ui.input(|i| i.time);
            connections::poll(self, ui.ctx());
            connections::scheduled(self, now);
            capture::scheduled(self, now);
            capture::dialogs(self, ui);
        }
        self.flush_config(ui.ctx());
    }

    fn panel_slot(&mut self, kind: PanelKind) -> &mut Option<u32> {
        match kind {
            PanelKind::Reports => &mut self.config.panels.reports,
            PanelKind::Settings => &mut self.config.panels.settings,
        }
    }

    /// A resizable left panel that remembers its width (revision 8).
    pub(crate) fn remembered_panel(
        &mut self,
        ui: &mut egui::Ui,
        kind: PanelKind,
        default: f32,
        add: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let saved = *self.panel_slot(kind);
        let panel = egui::Panel::left((kind_salt(kind), self.panel_gen))
            .resizable(true)
            .default_size(saved.map_or(default, crate::layout::width_points));
        let resp = panel.show(ui, |ui| add(self, ui));
        let width = crate::layout::whole_width(resp.response.rect.width());
        let current = saved.unwrap_or_else(|| crate::layout::whole_width(default));
        if width > 0 && width != current {
            *self.panel_slot(kind) = Some(width);
            let now = ui.input(|i| i.time);
            self.config_dirty_since.get_or_insert(now);
        }
    }

    /// Save a debounced config change at most once a second.
    fn flush_config(&mut self, ctx: &egui::Context) {
        let Some(since) = self.config_dirty_since else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if crate::layout::elapsed_at_least(now, since, 1.0) {
            self.config_dirty_since = None;
            self.emit(AppEvent::ConfigChanged);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// Forget remembered panel widths and the accounts pane's settings (Reset
    /// display settings; not the window).
    pub(crate) fn reset_panels(&mut self) {
        self.config.panels = crate::PanelWidths::default();
        self.reset_pane();
        self.panel_gen = self.panel_gen.wrapping_add(1);
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        // Receipts (revision 28): onto an open expense or transaction pop-up, or
        // the Expenses screen.
        if !dropped.is_empty() && self.screen == Screen::Main {
            if let Some(target) = self.receipt_drop_target() {
                let files = dropped
                    .iter()
                    .map(|f| PickedFile {
                        name: f
                            .path()
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("receipt")
                            .to_owned(),
                        bytes: f.bytes(),
                    })
                    .collect();
                receipts::add_files(self, target, files);
                return;
            }
        }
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

    /// Where dropped files go as receipts, if anywhere.
    fn receipt_drop_target(&mut self) -> Option<ReceiptTarget> {
        if !sales::module_on(self, expenses::MODULE) {
            return None;
        }
        if self.register.popup.is_some() && matches!(self.view, View::Register { .. }) {
            return Some(ReceiptTarget::TransactionPopup);
        }
        expenses::drop_target(self)
    }

    /// The expense report PDF was written after [`AppEvent::SaveExpenseReport`]:
    /// mark its expenses reported (one undo step).
    pub fn expense_report_saved(&mut self, expenses: &[String]) {
        expenses::report_saved(self, expenses);
    }

    /// Add receipt files the app read after [`AppEvent::ChooseReceiptFiles`].
    pub fn add_receipt_files(&mut self, target: ReceiptTarget, files: Vec<PickedFile>) {
        receipts::add_files(self, target, files);
    }

    /// Stage an import file the app read (dialog or drop) and open its review.
    pub fn import_file(&mut self, name: &str, bytes: &[u8]) {
        // Definition files with the old extension too (branding.md step 4).
        if mk_core::brand::is_definition_file(name) {
            self.open_definition(name, bytes);
        } else {
            import::stage(self, name, bytes, None);
        }
    }

    /// Open the install review for a definition file (dialog or drop).
    /// Set a document template's logo from an image file (after
    /// [`AppEvent::ChooseLogoFile`]); a refusal shows under the logo.
    pub fn set_template_logo(&mut self, template: &str, bytes: &[u8]) {
        templates::set_logo(self, template, bytes);
    }

    pub fn open_definition(&mut self, name: &str, bytes: &[u8]) {
        definitions::open_file(self, name, bytes);
    }

    /// Import prices from the CSV file chosen after [`AppEvent::ChoosePriceFile`].
    pub fn import_prices(&mut self, name: &str, bytes: &[u8]) {
        investments::import_prices(self, name, bytes);
    }

    /// Set the watched folder chosen in the folder picker.
    pub fn set_watch_folder(&mut self, path: &str) {
        settings::set_watch_folder(self, path);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // Ctrl+, opens Settings (revision 25).
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.navigate(View::Settings);
        }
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
        // Keys typed into the focused calculator go to it before anything else.
        self.calculator_keys(ui.ctx());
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
                    match self.message_action.clone() {
                        Some(MessageAction::Show(view)) if ui.link("Show").clicked() => {
                            self.navigate(view);
                        }
                        Some(MessageAction::Undo) if ui.link("Undo").clicked() => self.undo(),
                        _ => {}
                    }
                    if ui.button("Dismiss").clicked() {
                        self.message = None;
                        self.message_action = None;
                        self.message_details = None;
                    }
                });
                if let Some(d) = self.message_details.clone() {
                    egui::CollapsingHeader::new("Details")
                        .id_salt("message-details")
                        .show(ui, |ui| {
                            ui.label(d);
                        });
                }
            });
        }
        // The accounts rail and its pane (revision 23), before the main area.
        rail::show(self, ui);
        egui::CentralPanel::default().show(ui, |ui| match self.view.clone() {
            View::Home => dashboard::view(self, ui, None),
            View::Dashboard { id } => dashboard::view(self, ui, Some(id)),
            View::Register { account } | View::Reconcile { account }
                if self.resolve_account(&account).is_none() =>
            {
                let reconcile = matches!(self.view, View::Reconcile { .. });
                self.choose_account(ui, reconcile);
            }
            View::Register { account } if investments::is_brokerage(self, &account) => {
                investments::view(self, ui, &account);
            }
            View::Register { account } => register::view(self, ui, &account),
            View::Import { batch } => import::view(self, ui, &batch),
            View::Reconcile { account } => reconcile::view(self, ui, &account),
            View::Accounts => accounts::view(self, ui),
            View::Settings => settings::view(self, ui),
            View::History => history::view(self, ui),
            View::Scheduled => scheduled::view(self, ui),
            View::Budget if self.budgets_enabled() => budget::view(self, ui),
            View::Budget => dashboard::view(self, ui, None),
            View::Reports => reports::view(self, ui),
            View::Securities => investments::securities_view(self, ui),
            View::Sales if sales::module_on(self, "invoicing") => sales::view(self, ui),
            View::Sales => dashboard::view(self, ui, None),
            View::Purchases if sales::module_on(self, "bills") => purchases::view(self, ui),
            View::Purchases => dashboard::view(self, ui, None),
            View::Expenses if sales::module_on(self, expenses::MODULE) => {
                expenses::view(self, ui);
            }
            View::Expenses => dashboard::view(self, ui, None),
        });
        receipts::dialogs(self, ui);
        scheduled::dialogs(self, ui);
        dashboard::dialogs(self, ui);
        iif::export_dialog(self, ui);
        // Above all other content (revision 25).
        self.calculator_window(ui.ctx());
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        // Wraps onto a second line rather than pushing the window wider.
        ui.horizontal_wrapped(|ui| {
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
            // The profile name (revision 26), else the backend's (file) name.
            let name = self
                .profile_name
                .clone()
                .or_else(|| self.backend.book_name())
                .unwrap_or_default();
            ui.heading(name);
            ui.separator();
            // Undo and Redo: icon buttons, dimmed when there is nothing to do
            // (revision 25).
            let tip = match &self.undo_hint {
                Some(h) => format!("Undo {h}"),
                None => "Nothing to undo".into(),
            };
            let undo = icons::icon_button(
                ui,
                icons::Icon::Undo,
                "Undo",
                &tip,
                self.undo_hint.is_some(),
                None,
                egui::Role::Button,
            );
            if undo.clicked() {
                self.undo();
            }
            let tip = match &self.redo_hint {
                Some(h) => format!("Redo {h}"),
                None => "Nothing to redo".into(),
            };
            let redo = icons::icon_button(
                ui,
                icons::Icon::Redo,
                "Redo",
                &tip,
                self.redo_hint.is_some(),
                None,
                egui::Role::Button,
            );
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
            // Navigation: the current view is highlighted (rule 5). The module
            // screens sit in the Features menu (revision 25); Register, Reconcile and
            // Import review appear while open.
            let current = self.view.clone();
            self.nav_items(
                ui,
                &current,
                &[("Home", View::Home), ("Scheduled", View::Scheduled)],
            );
            self.features_menu(ui, &current);
            let mut items: Vec<(&str, View)> = vec![("Reports", View::Reports)];
            match &current {
                View::Register { .. } => items.push(("Register", current.clone())),
                View::Reconcile { .. } => items.push(("Reconcile", current.clone())),
                View::Import { .. } => items.push(("Import review", current.clone())),
                _ => {}
            }
            items.extend([("Accounts", View::Accounts), ("History", View::History)]);
            self.nav_items(ui, &current, &items);
            // The phone capture light (revision 29), Calculator, Settings and Close
            // book at the far right.
            let light = capture::top_light(self);
            icons::push_right(ui, if light.is_some() { 4 } else { 3 });
            if let Some(v) = light {
                let resp = capture_setup::light(ui, v.str("state"), 18.0, v.str("accessible_name"))
                    .on_hover_text(capture_setup::tooltip(&v));
                if resp.clicked() {
                    self.config.settings_section = "Phone capture".to_owned();
                    self.emit(AppEvent::ConfigChanged);
                    self.navigate(View::Settings);
                }
            }
            if icons::icon_button(
                ui,
                icons::Icon::Calculator,
                "Calculator",
                "Calculator",
                true,
                Some(self.calc.open),
                egui::Role::Button,
            )
            .clicked()
            {
                self.toggle_calculator(ui.ctx());
            }
            let settings = matches!(current, View::Settings);
            if icons::icon_button(
                ui,
                icons::Icon::Gear,
                "Settings",
                "Settings",
                true,
                Some(settings),
                egui::Role::Tab,
            )
            .clicked()
                && !settings
            {
                self.navigate(View::Settings);
            }
            if icons::icon_button(
                ui,
                icons::Icon::CloseBook,
                "Close book",
                "Close book",
                true,
                None,
                egui::Role::Button,
            )
            .clicked()
            {
                self.close_book();
            }
        });
    }

    /// Navigation items as selectable tabs; the current view's is selected.
    fn nav_items(&mut self, ui: &mut egui::Ui, current: &View, items: &[(&str, View)]) {
        for (label, view) in items {
            let selected = same_kind(current, view);
            let resp = ui.selectable_label(selected, *label);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
            if resp.clicked() && !selected {
                self.navigate(view.clone());
            }
        }
    }

    /// The screens of the modules that are on, alphabetically (revision 25).
    pub(crate) fn feature_screens(&mut self) -> Vec<(&'static str, View)> {
        let mut items = Vec::new();
        if self.budgets_enabled() {
            items.push(("Budget", View::Budget));
        }
        if sales::module_on(self, "bills") {
            items.push(("Purchases", View::Purchases));
        }
        if sales::module_on(self, expenses::MODULE) {
            items.push(("Expenses", View::Expenses));
        }
        if sales::module_on(self, "invoicing") {
            items.push(("Sales", View::Sales));
        }
        if sales::module_on(self, "investments") {
            items.push(("Securities", View::Securities));
        }
        items.sort_by_key(|(label, _)| *label);
        items
    }

    /// The Features drop-down: hidden when no module screen is on; selected while
    /// one of its screens is open, which is checked in the menu.
    fn features_menu(&mut self, ui: &mut egui::Ui, current: &View) {
        let items = self.feature_screens();
        if items.is_empty() {
            return;
        }
        let selected = items.iter().any(|(_, v)| same_kind(current, v));
        let resp = icons::menu_button(ui, "Features", selected);
        let shown = egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(140.0);
            let mut chosen = None;
            for (label, view) in &items {
                let checked = same_kind(current, view);
                if icons::menu_item(ui, label, checked).clicked() && !checked {
                    chosen = Some(view.clone());
                }
            }
            chosen
        });
        let expanded = shown.is_some();
        ui.ctx().accesskit_node_builder(resp.id, |n| {
            n.set_has_popup(egui::accesskit::HasPopup::Menu);
            n.set_expanded(expanded);
            n.set_selected(selected);
        });
        if let Some(view) = shown.and_then(|r| r.inner) {
            self.navigate(view);
        }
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
            | "schedule.get"
            | "schedule.list"
            | "schedule.upcoming"
            | "schedule.forecast"
            | "schedule.preview"
            | "budget.list"
            | "budget.get"
            | "budget.suggest"
            | "budget.report"
            | "security.get"
            | "security.list"
            | "price.list"
            | "price.latest"
            | "inv.get"
            | "inv.preview"
            | "inv.preview_sell"
            | "inv.holdings"
            | "inv.lots"
            | "inv.activity"
            | "definition.inspect"
            | "definition.list"
            | "definition.export"
            | "definition.validate"
            | "definition.candidates"
            | "inv_profile.list"
            | "inv_profile.get"
            | "inv_profile.suggest"
            | "inv_profile.preview"
            | "module.settings"
            | "party.get"
            | "party.list"
            | "item.get"
            | "item.list"
            | "tax_rate.list"
            | "invoice.get"
            | "invoice.list"
            | "invoice.preview"
            | "invoice.render_pdf"
            | "estimate.get"
            | "estimate.list"
            | "estimate.render_pdf"
            | "credit_memo.get"
            | "credit_memo.list"
            | "payment.get"
            | "payment.list"
            | "payment.open_invoices"
            | "deposit.list"
            | "deposit.preview"
            | "customer.summary"
            | "bill.get"
            | "bill.list"
            | "bill.preview"
            | "bill.open"
            | "bill.attention"
            | "bill_payment.get"
            | "bill_payment.list"
            | "bill_payment.next_check"
            | "vendor_credit.get"
            | "vendor_credit.list"
            | "vendor.summary"
            | "txn.vendor_links"
            | "po.get"
            | "po.list"
            | "po.render_pdf"
            | "credit_memo.render_pdf"
            | "class.list"
            | "location.list"
            | "fund.list"
            | "fund.attention"
            | "dimension.names"
            | "template.list"
            | "template.get"
            | "statement.render"
            | "statement.batch"
            | "late_fee.preview"
            | "export.iif"
            | "connect.providers"
            | "connect.list"
            | "connect.get"
            | "connect.attention"
            | "connect.unused"
            | "processor.settings"
            | "expense.get"
            | "expense.list"
            | "expense.match_candidates"
            | "expense.report"
            | "receipt.get"
            | "receipt.thumbnail"
            | "receipt.inbox"
            | "receipt.list"
            | "receipt.find_transactions"
            | "dashboard.list"
            | "dashboard.get"
            | "dashboard.block_data"
    ) && !command.starts_with("report.")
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
        "definition.install" => "definition install",
        "definition.uninstall" => "definition uninstall",
        "reconcile.finish" => "reconciliation",
        "module.enable" => "feature on",
        "module.disable" => "feature off",
        "setting.set" => "setting change",
        "rule.create" => "new rule",
        "book.set_closing_date" => "closing date",
        "book.update_profile" => "profile change",
        "book.set_icon_image" => "icon picture",
        "book.clear_icon_image" => "icon picture removal",
        "history.undo" => "undo",
        "history.redo" => "redo",
        "schedule.create" => "new schedule",
        "schedule.update" => "schedule edit",
        "schedule.delete" => "schedule delete",
        "schedule.pause" => "schedule pause",
        "schedule.resume" => "schedule resume",
        "schedule.enter" => "scheduled transaction",
        "schedule.skip" => "skip",
        "schedule.from_txn" => "new schedule",
        "schedule.run_due" => "scheduled transactions",
        "budget.create" => "new budget",
        "budget.set_line" => "budget change",
        "budget.set_month" => "budget change",
        "budget.remove_line" => "budget change",
        "budget.apply_suggestion" => "budget fill",
        "module.set_setting" => "setting change",
        "party.create" => "new customer",
        "party.update" => "customer edit",
        "item.create" => "new item",
        "item.update" => "item edit",
        "tax_rate.create" => "new tax rate",
        "tax_rate.update" => "tax rate edit",
        "invoice.create" => "new invoice",
        "invoice.update" => "invoice edit",
        "invoice.finalize" => "invoice finalise",
        "invoice.void" => "invoice void",
        "invoice.delete" => "invoice delete",
        "invoice.duplicate" => "invoice copy",
        "estimate.create" => "new estimate",
        "estimate.update" => "estimate edit",
        "estimate.convert" => "estimate conversion",
        "payment.receive" => "payment",
        "deposit.create" => "deposit",
        "customer.refund" => "refund",
        "sales_tax.pay" => "sales tax payment",
        "bill.create" => "new bill",
        "bill.update" => "bill edit",
        "bill.void" => "bill void",
        "bill.delete" => "bill delete",
        "bill.pay" => "bill payment",
        "bill.pay_many" => "bill payments",
        "bill_payment.void" => "payment void",
        "vendor_credit.create" => "vendor credit",
        "po.create" => "new purchase order",
        "po.update" => "purchase order edit",
        "po.receive" => "receipt",
        "txn.set_vendor" => "vendor link",
        "class.create" => "new class",
        "class.update" => "class edit",
        "class.set_active" => "class change",
        "class.delete" => "class delete",
        "location.create" => "new location",
        "location.update" => "location edit",
        "location.set_active" => "location change",
        "location.delete" => "location delete",
        "fund.create" => "new fund",
        "fund.update" => "fund edit",
        "fund.set_active" => "fund change",
        "fund.delete" => "fund delete",
        "fund.release" => "release from restriction",
        "fund.transfer" => "fund transfer",
        "template.create" => "new template",
        "template.update" => "template edit",
        "template.delete" => "template delete",
        "template.set_logo" => "logo",
        "template.clear_logo" => "logo removal",
        "late_fee.assess" => "late fees",
        "import.map_name" => "import name choice",
        "import.create_lists" => "import lists",
        "connect.add" => "new connection",
        "connect.link_account" => "account link",
        "connect.sync" => "bank feed sync",
        "connect.disconnect" => "disconnect",
        "connect.set_label" => "connection rename",
        "connect.disable" => "connection off",
        "connect.enable" => "connection on",
        "connect.resume" => "connection finished",
        "connect.delete_credential" => "unused credential delete",
        "processor.set" => "processor settings",
        "expense.create" => "new expense",
        "expense.update" => "expense edit",
        "expense.delete" => "expense delete",
        "expense.post" => "expense posting",
        "expense.record_reimbursement" => "reimbursement",
        "expense.mark_reported" => "expenses marked reported",
        "receipt.add" => "new receipt",
        "receipt.link" => "receipt attached",
        "receipt.unlink" => "receipt removed",
        "receipt.delete" => "receipt delete",
        "dashboard.create" => "new dashboard",
        "dashboard.update" => "dashboard rename",
        "dashboard.delete" => "dashboard delete",
        "dashboard.reorder" => "dashboard order",
        "dashboard.set_startup" => "startup dashboard",
        "dashboard.reset_home" => "Home reset",
        "dashboard.add_block" => "new block",
        "dashboard.update_block" => "block settings",
        "dashboard.move_blocks" => "layout change",
        "dashboard.remove_block" => "block removal",
        other => return other.to_owned(),
    }
    .to_owned()
}
