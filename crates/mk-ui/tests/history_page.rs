//! The History page (history-page.md): when it reads the book, how it pages, and the
//! words of the undo and redo buttons.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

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

const PAGE: &str = "history.page";
const DETAIL: &str = "history.detail";

fn accounts(s: &mut Session, from: usize, to: usize) {
    for i in from..to {
        run(
            s,
            "account.create",
            json!({"name": format!("Sample {i}"), "type": "expense"}),
        );
    }
}

/// The page's rows: each one's id.
fn rows(app: &mut App) -> Vec<String> {
    let page = app.vm().page.clone();
    (page.sections.iter().flat_map(|s| &s.rows))
        .filter(|r| r.id.starts_with("history:"))
        .map(|r| r.id.clone())
        .collect()
}

fn has(app: &mut App, text: &str) -> bool {
    let all = items(app);
    all.iter()
        .chain(all.iter().flat_map(|i| &i.children))
        .any(|i| i.text == text)
}

/// Acceptance 15: drawing, tooltips and the filter's focus read nothing; a details
/// window is read once.
#[test]
fn drawing_reads_nothing_and_a_window_is_read_once() {
    let (mut app, log, _dir) = open(|s| accounts(s, 0, 5));
    app.open_view_spec("history");
    assert!(rows(&mut app).len() >= 5);
    log.clear();
    for _ in 0..10 {
        app.vm();
    }
    let filter = id(&mut app, "Changes by AI assistants");
    app.act(&filter, Ev::Focus, "");
    app.vm();
    app.act(&filter, Ev::Blur, "");
    app.vm();
    assert_eq!(*log.0.borrow(), [""; 0]);

    let row = rows(&mut app)[0].clone();
    app.act(&row, Ev::Click, "");
    for _ in 0..5 {
        app.vm();
    }
    assert_eq!(app.vm().page.dialogs[0].title, "Added account");
    assert_eq!(*log.0.borrow(), [DETAIL]);

    // Closing it gives the row the focus back and reads nothing.
    app.act("", Ev::Key, "escape");
    let page = app.vm().page.clone();
    assert!(page.dialogs.is_empty());
    let focus = |id: &str| {
        (page.sections.iter().flat_map(|s| &s.rows))
            .find(|r| r.id == id)
            .unwrap()
            .focus
    };
    assert!(focus(&row) > 0);
    assert_eq!(*log.0.borrow(), [DETAIL]);
}

/// Acceptance 12.
#[test]
fn older_changes_come_a_hundred_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let book: PathBuf = dir.path().join("sample.moneykeep");
    let mut s = Session::create(&book, "Sample", "USD", "app").unwrap();
    accounts(&mut s, 0, 10);
    drop(s);
    let mut s = Session::open(&book, "mcp:Helper").unwrap();
    accounts(&mut s, 10, 11);
    drop(s);
    let mut s = Session::open(&book, "app").unwrap();
    accounts(&mut s, 11, 250);
    let all = run(&mut s, "audit.list", json!({"limit": 1000}));
    assert_eq!(all.as_array().unwrap().len(), 250);
    drop(s);
    let log = Log::default();
    let backend = Counting {
        session: None,
        log: log.clone(),
    };
    let mut app = App::new(Box::new(backend), UserConfig::default());
    app.open_book(book.to_str().unwrap());
    app.open_view_spec("history");
    assert_eq!(rows(&mut app).len(), 100);
    click(&mut app, "Show older");
    assert_eq!(rows(&mut app).len(), 200);
    click(&mut app, "Show older");
    assert_eq!(rows(&mut app).len(), 250);
    assert!(!has(&mut app, "Show older"));

    // A change to the book keeps as many rows on the page.
    app.test_invoke("account.create", json!({"name": "New", "type": "expense"}))
        .unwrap();
    log.clear();
    assert!(rows(&mut app).len() >= 250);
    assert_eq!(log.count(PAGE), 2);

    // The assistant's entry is older than the newest 200.
    click(&mut app, "Changes by AI assistants");
    assert_eq!(rows(&mut app).len(), 1);
    assert!(has(&mut app, "AI assistant: Helper"));
    click(&mut app, "Changes by AI assistants");
    assert_eq!(rows(&mut app).len(), 100, "from the top again");
}

#[test]
fn an_empty_list_says_so() {
    let (mut app, _log, _dir) = open(|_| {});
    app.open_view_spec("history");
    assert!(has(&mut app, "Nothing has been changed yet."));
    click(&mut app, "Changes by AI assistants");
    assert!(has(&mut app, "No changes by AI assistants."));
    assert!(!has(&mut app, "Show older"));
}

/// Undo and redo keep their words, and use the title where a command had none.
#[test]
fn undo_and_redo_name_the_change() {
    let (mut app, _log, _dir) = open(|s| {
        accounts(s, 0, 1);
        run(s, "module.enable", json!({"module": "investments"}));
        run(
            s,
            "security.create",
            json!({"symbol": "XMPL", "name": "Sample Fund", "kind": "etf"}),
        );
    });
    app.open_view_spec("history");
    let tips = |app: &mut App| -> (String, String) {
        let page = app.vm().page.clone();
        let tip = |name: &str| {
            page.toolbar
                .iter()
                .find(|i| i.text == name)
                .unwrap()
                .desc
                .clone()
        };
        (tip("Undo"), tip("Redo"))
    };
    let title = "last change (Added security)";
    assert_eq!(
        tips(&mut app),
        (format!("Undo {title}"), "Nothing to redo".into())
    );
    click(&mut app, "Undo");
    assert_eq!(app.message_for_tests().unwrap().0, format!("Undid {title}"));
    assert_eq!(
        tips(&mut app),
        ("Undo feature on".into(), format!("Redo {title}"))
    );
    assert!(has(&mut app, "Undid: Added security"));
    assert!(has(&mut app, "Undone"));
    click(&mut app, "Redo");
    assert_eq!(app.message_for_tests().unwrap().0, format!("Redid {title}"));
    assert!(!has(&mut app, "Undone"));
}

/// Times are the computer's; without a zone they say UTC.
#[test]
fn times_are_the_computers() {
    let (mut app, _log, _dir) = open(|s| accounts(s, 0, 1));
    app.open_view_spec("history");
    let when = |app: &mut App| {
        let page = app.vm().page.clone();
        let row = (page.sections.iter().flat_map(|s| &s.rows))
            .find(|r| r.id.starts_with("history:"))
            .unwrap()
            .clone();
        assert!(row.label.starts_with(&row.items[0].text), "{}", row.label);
        row.items[0].text.clone()
    };
    let utc = when(&mut app);
    assert!(utc.ends_with(" UTC"), "{utc}");
    app.set_local_offset(|_| Some(-5 * 3600));
    let local = when(&mut app);
    assert!(!local.contains("UTC"), "{local}");
    let hour = |t: &str| t[11..13].parse::<i32>().unwrap();
    assert_eq!((hour(&utc) - hour(&local)).rem_euclid(24), 5);
}

/// Acceptance 18, for a transaction in the middle of a long register.
#[test]
fn open_in_register_selects_the_transaction() {
    let (mut app, _log, _dir) = open(|s| {
        accounts(s, 0, 1);
        run(
            s,
            "account.create",
            json!({"name": "Everyday Checking", "type": "asset", "subtype": "bank"}),
        );
        let mut buy = |date: &str, payee: &str| {
            run(
                s,
                "txn.create",
                json!({"date": date, "payee": payee, "splits": [
                    {"account": "Sample 0", "value": "45.20"},
                    {"account": "Everyday Checking", "value": "-45.20"}]}),
            );
        };
        for i in 0..230 {
            buy("2026-11-01", &format!("Older {i}"));
        }
        buy("2026-11-15", "Corner Market");
        for i in 0..230 {
            buy("2026-12-01", &format!("Newer {i}"));
        }
    });
    app.open_view_spec("history");
    click(&mut app, "Show older");
    click(&mut app, "Show older");
    let row = (app.vm().page.sections.iter().flat_map(|s| &s.rows))
        .find(|r| r.label.contains("Corner Market"))
        .unwrap()
        .id
        .clone();
    app.act(&row, Ev::Click, "");
    click(&mut app, "Open in register");
    let page = app.vm().page.clone();
    assert!(page.dialogs.is_empty());
    // Newest first: the table is asked to scroll to it, past the first page of rows.
    let table = page.sections.iter().find(|s| s.scroll_serial > 0).unwrap();
    assert_eq!(table.scroll_row, 230);
    app.act(&table.id, Ev::Key, "scroll:225");
    let selected: Vec<_> = (app.vm().page.sections.iter().flat_map(|s| &s.rows))
        .filter(|r| r.selected)
        .cloned()
        .collect();
    assert_eq!(selected.len(), 1);
    assert!(selected[0].items.iter().any(|i| i.text == "Corner Market"));
}
