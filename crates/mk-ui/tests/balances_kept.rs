//! A view is built twice for every key and click: what it shows is read from the book
//! once and kept until the book changes. (The Accounts view, which includes archived
//! accounts, and the rail beside it, which leaves them out, are also built together:
//! neither may make the other read every balance again.)
#![allow(clippy::unwrap_used, clippy::panic)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mk_commands::Session;
use mk_ui::ctl::{
    App,
    ui::{Ev, Item},
};
use mk_ui::{Backend, UiError, UserConfig};
use serde_json::{Value, json};

/// Runs commands in-process and lists the commands run.
struct Counting {
    session: Option<Session>,
    log: Log,
}

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    fn count(&self, command: &str) -> usize {
        self.0.borrow().iter().filter(|c| *c == command).count()
    }
}

fn err(e: &mk_commands::CommandError) -> UiError {
    UiError::new(e.code(), e.to_string())
}

impl Backend for Counting {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.log.0.borrow_mut().push(command.to_owned());
        match self.session.as_mut() {
            Some(s) => s.invoke(command, args).map_err(|e| err(&e)),
            None => Err(UiError::new("no_book", "No book is open.")),
        }
    }
    fn book_name(&self) -> Option<String> {
        self.session.as_ref().map(|_| "Sample".to_owned())
    }
    fn create_book(&mut self, _: &str, _: &str, _: &str, _: Option<&str>) -> Result<(), UiError> {
        Err(UiError::new("unsupported", "not in this test"))
    }
    fn open_book(&mut self, path: &str) -> Result<(), UiError> {
        self.session = Some(Session::open(Path::new(path), "app").map_err(|e| err(&e))?);
        Ok(())
    }
    fn close_book(&mut self) {
        self.session = None;
    }
}

/// Everything on the page and in its dialogs.
fn items(app: &mut App) -> Vec<Item> {
    let page = app.vm().page.clone();
    let mut out = page.toolbar.clone();
    out.extend(
        (page.side.iter())
            .chain(&page.sections)
            .chain(page.dialogs.iter().flat_map(|d| &d.sections))
            .flat_map(|s| &s.rows)
            .flat_map(|r| &r.items)
            .cloned(),
    );
    out
}

/// The id of the last item with this text or label (a dialog's before the page's).
fn id(app: &mut App, text: &str) -> String {
    items(app)
        .iter()
        .rev()
        .find(|i| i.text == text || i.label == text)
        .unwrap_or_else(|| panic!("no {text}"))
        .id
        .clone()
}

fn click(app: &mut App, text: &str) {
    let id = id(app, text);
    app.act(&id, Ev::Click, "");
    app.vm();
}

fn type_in(app: &mut App, label: &str, text: &str) {
    let id = id(app, label);
    app.act(&id, Ev::Focus, "");
    app.vm();
    app.act(&id, Ev::Edit, text);
    app.vm();
    app.act(&id, Ev::Blur, "");
    app.vm();
}

/// A made-up book prepared by `fill`, open in the app.
fn open(fill: impl FnOnce(&mut Session)) -> (App, Log, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let book: PathBuf = dir.path().join("sample.moneykeep");
    let mut s = Session::create(&book, "Sample", "USD", "app").unwrap();
    fill(&mut s);
    drop(s);
    let log = Log::default();
    let backend = Counting {
        session: None,
        log: log.clone(),
    };
    let mut app = App::new(Box::new(backend), UserConfig::default());
    app.set_today("2026-12-29");
    app.open_book(book.to_str().unwrap());
    (app, log, dir)
}

fn run(s: &mut Session, command: &str, args: Value) -> Value {
    s.invoke(command, args)
        .unwrap_or_else(|e| panic!("{command}: {e}"))
}

#[test]
fn editing_an_account_reads_no_balances_until_it_is_saved() {
    let mut account = String::new();
    let (mut app, log, _dir) = open(|s| {
        let a = run(
            s,
            "account.create",
            json!({"name": "Everyday", "type": "asset", "subtype": "bank"}),
        );
        a["id"].as_str().unwrap().clone_into(&mut account);
    });
    app.open_view_spec("accounts");
    let menu = items(&mut app)
        .iter()
        .map(|i| i.id.clone())
        .find(|i| i.contains(&format!("actions:{account}")))
        .unwrap();
    app.act(&menu, Ev::Select, "1");
    app.vm();

    log.clear();
    type_in(&mut app, "Account name", "Everyday bank");
    let number = id(&mut app, "Account number");
    app.act(&number, Ev::Focus, "");
    app.vm();
    assert_eq!(log.count("account.balance"), 0, "moving and typing");

    // Saving changes the book: the balances are read again.
    click(&mut app, "Save");
    assert!(app.vm().page.dialogs.is_empty(), "the dialog closed");
    assert!(log.count("account.balance") > 0);
}

fn brokerage(s: &mut Session) {
    run(s, "module.enable", json!({"module": "investments"}));
    run(
        s,
        "account.create",
        json!({"name": "Broker", "type": "asset", "subtype": "brokerage"}),
    );
    run(
        s,
        "security.create",
        json!({"symbol": "SMPL", "name": "Sample Fund", "kind": "etf"}),
    );
    run(
        s,
        "inv.buy",
        json!({"account": "Broker", "security": "SMPL", "date": "2026-03-02",
               "quantity": "10", "price": "20.00"}),
    );
}

#[test]
fn a_buy_form_reads_the_holdings_only_when_the_book_changes() {
    let (mut app, log, _dir) = open(brokerage);
    app.open_view_spec("register:Broker");
    click(&mut app, "Buy");

    log.clear();
    let security = id(&mut app, "Security field");
    app.act(&security, Ev::Select, "0");
    app.vm();
    type_in(&mut app, "Shares field", "5");
    type_in(&mut app, "Price field", "21");
    assert_eq!(log.count("inv.holdings"), 0);
    assert_eq!(log.count("security.list"), 0);

    // Recording the purchase shows the new holding.
    click(&mut app, "Save");
    assert!(app.vm().page.dialogs.is_empty(), "the dialog closed");
    assert!(log.count("inv.holdings") > 0);
    assert!(items(&mut app).iter().any(|i| i.text == "15"), "15 shares");
}

#[test]
fn the_opening_holdings_wizard_asks_each_question_once() {
    let (mut app, log, _dir) = open(brokerage);
    app.open_view_spec("register:Broker");
    click(&mut app, "Set opening holdings…");
    app.vm();
    log.clear();
    app.vm();
    app.vm();
    assert_eq!(log.count("opening.inv_plan"), 0);
}

#[test]
fn payments_are_read_only_when_the_book_changes() {
    let (mut app, log, _dir) = open(|s| {
        for m in ["invoicing", "items", "bills"] {
            run(s, "module.enable", json!({"module": m}));
        }
        run(
            s,
            "account.create",
            json!({"name": "Everyday", "type": "asset", "subtype": "bank"}),
        );
        run(
            s,
            "party.create",
            json!({"name": "Acme LLC", "roles": ["customer"]}),
        );
        run(
            s,
            "payment.receive",
            json!({"customer": "Acme LLC", "date": "2026-12-20", "amount": "100.00"}),
        );
    });
    app.open_view_spec("sales");
    click(&mut app, "Payments");
    click(&mut app, "Make deposit…");
    log.clear();
    type_in(&mut app, "Deposit date", "12-22-2026");
    assert_eq!(log.count("payment.list"), 0);

    app.open_view_spec("purchases");
    click(&mut app, "Payments");
    log.clear();
    app.vm();
    assert_eq!(log.count("bill_payment.list"), 0);
}

/// app-desktop.md test 263.
#[test]
fn searching_and_sorting_accounts_runs_no_command() {
    let (mut app, log, _dir) = open(|s| {
        run(s, "module.enable", json!({"module": "bank-feeds"}));
        for (name, code) in [("Rent", "5000"), ("Water", "6020")] {
            run(
                s,
                "account.create",
                json!({"name": name, "type": "expense", "code": code}),
            );
        }
    });
    app.open_view_spec("accounts");
    app.vm();
    log.clear();
    let icon = app.vm().page.title_items[0].id.clone();
    app.act(&icon, Ev::Click, "");
    let field = app.vm().page.title_items[1].id.clone();
    for text in ["w", "wa", "wat", "wate", "water"] {
        app.act(&field, Ev::Edit, text);
        app.vm();
    }
    assert!(!items(&mut app).iter().any(|i| i.text == "Rent"));
    app.act(&field, Ev::Edit, "");
    let headings: Vec<String> = (app.vm().page.sections.iter())
        .flat_map(|s| &s.columns)
        .map(|c| c.id.clone())
        .filter(|id| !id.is_empty())
        .collect();
    // Expenses, and Equity with the book's opening balances account.
    assert_eq!(headings.len(), 6);
    for id in &headings {
        app.act(id, Ev::Click, "");
        app.vm();
    }
    let asked: Vec<String> = log.0.borrow().clone();
    assert!(
        !asked
            .iter()
            .any(|c| c.starts_with("account.") || c.starts_with("connect.")),
        "{asked:?}"
    );
    assert_eq!(asked, [""; 0]);
}
