//! Test support: an in-process backend over `mc_commands::Session`, and helpers to
//! drive the UI through the accessibility tree.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use mc_commands::Session;
use mc_ui::{App, AppEvent, Backend, UiError, UserConfig};
use serde_json::{Value, json};

/// Runs commands in-process (the app runs them on a worker thread instead).
#[derive(Debug)]
pub struct LocalBackend {
    pub session: Option<Session>,
    pub name: Option<String>,
}

fn err(e: &mc_commands::CommandError) -> UiError {
    UiError::new(e.code(), e.to_string())
}

impl Backend for LocalBackend {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        match self.session.as_mut() {
            Some(s) => s.invoke(command, args).map_err(|e| err(&e)),
            None => Err(UiError::new("no_book", "No book is open.")),
        }
    }
    fn book_name(&self) -> Option<String> {
        self.name.clone()
    }
    fn create_book(&mut self, path: &str, name: &str, currency: &str) -> Result<(), UiError> {
        self.session = Some(
            Session::create(std::path::Path::new(path), name, currency, "app")
                .map_err(|e| err(&e))?,
        );
        self.name = Some(name.to_owned());
        Ok(())
    }
    fn open_book(&mut self, path: &str) -> Result<(), UiError> {
        let mut s = Session::open(std::path::Path::new(path), "app").map_err(|e| err(&e))?;
        let info = s.invoke("book.info", json!({})).map_err(|e| err(&e))?;
        self.name = info["name"].as_str().map(str::to_owned);
        self.session = Some(s);
        Ok(())
    }
    fn close_book(&mut self) {
        self.session = None;
        self.name = None;
    }
}

/// A book in a temporary directory, opened in the app.
#[derive(Debug)]
pub struct TestBook {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
}

pub fn new_book_app() -> (App, TestBook) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.moneykeep");
    let mut app = App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        UserConfig::default(),
    );
    app.create_book(path.to_str().unwrap(), "Test Books", "USD");
    (app, TestBook { dir, path })
}

/// A harness over a fresh book with the standard test chart: Assets:Checking (bank),
/// Expenses:Groceries, Liabilities:Visa (credit card), Income:Salary.
pub fn harness_with_chart() -> (Harness<'static, App>, TestBook) {
    let (app, book) = new_book_app();
    let mut h = harness(app);
    for args in [
        json!({"name": "Assets", "type": "asset", "placeholder": true}),
        json!({"name": "Checking", "type": "asset", "subtype": "bank", "parent": "Assets"}),
        json!({"name": "Expenses", "type": "expense", "placeholder": true}),
        json!({"name": "Groceries", "type": "expense", "parent": "Expenses"}),
        json!({"name": "Liabilities", "type": "liability", "placeholder": true}),
        json!({"name": "Visa", "type": "liability", "subtype": "credit-card", "parent": "Liabilities"}),
        json!({"name": "Salary", "type": "income"}),
    ] {
        cmd(&mut h, "account.create", args);
    }
    h.run();
    (h, book)
}

pub fn harness(app: App) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_max_steps(12)
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app)
}

/// Run a command directly through the app's backend (test setup only; the UI
/// itself goes through views).
pub fn cmd(h: &mut Harness<'static, App>, command: &str, args: Value) -> Value {
    let v = h.state_mut().test_invoke(command, args.clone());
    v.unwrap_or_else(|e| panic!("{command} {args}: {}", e.message))
}

pub fn has(h: &Harness<'static, App>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

pub fn has_contains(h: &Harness<'static, App>, part: &str) -> bool {
    h.query_by_label_contains(part).is_some()
}

pub fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.run();
}

pub fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run();
    h.get_by_label(label).type_text(text);
    h.run();
}

pub fn key(h: &mut Harness<'static, App>, k: egui::Key) {
    h.key_press(k);
    h.run();
}

/// The text value of a field (empty when none).
pub fn value(h: &Harness<'static, App>, label: &str) -> String {
    h.get_by_label(label).value().unwrap_or_default()
}

pub fn disabled(h: &Harness<'static, App>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

pub fn events(h: &mut Harness<'static, App>) -> Vec<AppEvent> {
    h.state_mut().take_events()
}

/// Open the register of an account through the sidebar.
pub fn open_register(h: &mut Harness<'static, App>, full_name: &str) {
    click(h, &format!("Account {full_name}"));
}

/// Labels of every node whose label contains `part`.
pub fn labels_containing(h: &Harness<'static, App>, part: &str) -> Vec<String> {
    h.query_all_by_label_contains(part)
        .filter_map(|n| {
            n.accesskit_node()
                .label()
                .or_else(|| n.accesskit_node().value())
        })
        .collect()
}

pub fn fixture(path: &str) -> Vec<u8> {
    let p = format!(
        "{}/../../examples/fixtures/{path}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}
