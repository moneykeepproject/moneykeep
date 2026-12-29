//! The Accounts view (which includes archived accounts) and the rail beside it
//! (which leaves them out) are built together on every user action: neither may make
//! the other read every balance again.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use mk_commands::Session;
use mk_ui::ctl::{App, ui::Ev};
use mk_ui::{Backend, UiError, UserConfig};
use serde_json::{Value, json};

/// Runs commands in-process and counts the balances read.
struct Counting {
    session: Option<Session>,
    balances: Rc<Cell<usize>>,
}

fn err(e: &mk_commands::CommandError) -> UiError {
    UiError::new(e.code(), e.to_string())
}

impl Backend for Counting {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        if command == "account.balance" {
            self.balances.set(self.balances.get() + 1);
        }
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

/// The ids of the open dialog's items.
fn dialog_ids(app: &mut App) -> Vec<String> {
    app.vm()
        .page
        .dialogs
        .iter()
        .flat_map(|d| &d.sections)
        .flat_map(|s| &s.rows)
        .flat_map(|r| &r.items)
        .map(|i| i.id.clone())
        .collect()
}

#[test]
fn editing_an_account_reads_no_balances_until_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("sample.moneykeep");
    let mut s = Session::create(&book, "Sample", "USD", "app").unwrap();
    let id = s
        .invoke(
            "account.create",
            json!({"name": "Everyday", "type": "asset", "subtype": "bank"}),
        )
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    drop(s);

    let balances = Rc::new(Cell::new(0));
    let backend = Counting {
        session: None,
        balances: Rc::clone(&balances),
    };
    let mut app = App::new(Box::new(backend), UserConfig::default());
    app.open_book(book.to_str().unwrap());
    app.open_view_spec("accounts");
    let menu = app
        .vm()
        .page
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .flat_map(|r| &r.items)
        .map(|i| i.id.clone())
        .find(|i| i.contains(&format!("actions:{id}")))
        .unwrap();
    app.act(&menu, Ev::Select, "1");
    let ids = dialog_ids(&mut app);
    let find = |end: &str| ids.iter().find(|i| i.ends_with(end)).unwrap().clone();
    let (name, number, save) = (find("Account name"), find("Account number"), find("Save"));

    balances.set(0);
    app.act(&name, Ev::Focus, "");
    app.vm();
    app.act(&name, Ev::Edit, "Everyday bank");
    app.vm();
    app.act(&name, Ev::Blur, "");
    app.vm();
    app.act(&number, Ev::Focus, "");
    app.vm();
    assert_eq!(balances.get(), 0, "moving and typing read no balances");

    // Saving changes the book: the balances are read again.
    app.act(&save, Ev::Click, "");
    assert!(dialog_ids(&mut app).is_empty(), "the dialog closed");
    assert!(balances.get() > 0);
}
