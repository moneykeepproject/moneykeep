//! The General ledger screen (general-ledger.md Part C): when it reads the book, and
//! how it pages. Its other tests drive the window (`mk-views`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use mk_commands::Session;
use mk_ui::ctl::{
    App,
    ui::{Ev, Row, Section},
};
use mk_ui::{Backend, UiError, UserConfig};
use serde_json::{Value, json};

type Calls = Rc<RefCell<Vec<(String, Value)>>>;

/// Runs commands in-process and lists them with their arguments.
struct Listing {
    session: Option<Session>,
    calls: Calls,
}

fn err(e: &mk_commands::CommandError) -> UiError {
    UiError::new(e.code(), e.to_string())
}

impl Backend for Listing {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.calls
            .borrow_mut()
            .push((command.to_owned(), args.clone()));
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

fn table(app: &mut App) -> Section {
    app.vm()
        .page
        .sections
        .iter()
        .find(|s| s.title == "General ledger")
        .expect("the table")
        .clone()
}

fn press(app: &mut App, what: &str, found: impl Fn(&Row) -> Option<String>) {
    let page = app.vm().page.clone();
    let id = page
        .side
        .iter()
        .chain(&page.sections)
        .flat_map(|s| &s.rows)
        .find_map(found)
        .unwrap_or_else(|| panic!("no {what}"));
    app.act(&id, Ev::Click, "");
    app.vm();
}

fn press_item(app: &mut App, text: &str) {
    if matches!(text, "Back" | "Forward") {
        let id = app
            .vm()
            .top
            .iter()
            .find(|i| i.label == text || i.text == text)
            .unwrap_or_else(|| panic!("no {text}"))
            .id
            .clone();
        app.act(&id, Ev::Click, "");
        app.vm();
        return;
    }
    press(app, text, |r| {
        r.items
            .iter()
            .find(|i| i.text == text || i.label == text)
            .map(|i| i.id.clone())
    });
}

fn press_account(app: &mut App, name: &str) {
    let start = format!("{name}, opening balance");
    press(app, name, |r| {
        r.label.starts_with(&start).then(|| r.id.clone())
    });
}

/// The rows' pages read since `calls` was cleared, as offsets.
fn offsets(calls: &Calls) -> Vec<u64> {
    calls
        .borrow()
        .iter()
        .filter(|(c, a)| c == "report.general_ledger" && a["detail"] == "full")
        .map(|(_, a)| {
            assert_eq!(a["limit"], 500);
            a["offset"].as_u64().unwrap()
        })
        .collect()
}

/// The app on a book prepared by `fill`, with the Reports view open.
fn reports(fill: impl FnOnce(&mut dyn FnMut(&str, Value))) -> (App, Calls, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.moneykeep");
    let mut s = Session::create(&path, "Sample", "USD", "app").unwrap();
    fill(&mut |c, a| {
        s.invoke(c, a.clone())
            .unwrap_or_else(|e| panic!("{c} {a}: {e}"));
    });
    drop(s);
    let calls = Calls::default();
    let backend = Listing {
        session: None,
        calls: calls.clone(),
    };
    let mut app = App::new(Box::new(backend), UserConfig::default());
    app.set_today("2026-12-31");
    app.open_book(path.to_str().unwrap());
    app.open_view_spec("reports");
    (app, calls, dir)
}

/// The General ledger's figures as last asked for.
fn asked(app: &mut App, calls: &Calls) -> (Value, Value) {
    let args = calls
        .borrow()
        .iter()
        .rev()
        .find(|(c, a)| c == "report.general_ledger" && a["detail"] != "full")
        .expect("a ledger")
        .1
        .clone();
    let v = app
        .test_invoke("report.general_ledger", args.clone())
        .unwrap();
    (args, v)
}

fn sum(d: &Value, key: &str) -> mk_core::Decimal {
    d["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            a[key]
                .as_str()
                .unwrap()
                .parse::<mk_core::Decimal>()
                .unwrap()
        })
        .sum()
}

/// Choose an option of a drop-down by its text.
fn choose(app: &mut App, combo: &str, option: &str) {
    let page = app.vm().page.clone();
    let id = page
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .flat_map(|r| &r.items)
        .find(|i| i.label == combo)
        .unwrap_or_else(|| panic!("no {combo}"))
        .id
        .clone();
    app.act(&id, Ev::Select, &format!("={option}"));
    app.vm();
}

fn sample(run: &mut dyn FnMut(&str, Value)) {
    for m in ["classes", "projects", "funds", "locations"] {
        run("module.enable", json!({"module": m}));
    }
    for (name, kind, sub, parent) in [
        ("Checking", "asset", "bank", ""),
        ("Savings", "asset", "bank", "Checking"),
        ("Card", "liability", "credit-card", ""),
        ("Capital", "equity", "owner-equity", ""),
        ("Sales", "income", "income", ""),
        ("Repairs", "income", "income", "Sales"),
        ("Shop", "expense", "expense", ""),
        ("Goods", "expense", "cost-of-goods", "Shop"),
        ("Paper", "expense", "cost-of-goods", "Goods"),
        ("Supplies", "expense", "expense", "Shop"),
    ] {
        let mut a = json!({"name": name, "type": kind, "subtype": sub});
        if !parent.is_empty() {
            a["parent"] = json!(match parent {
                "Goods" => "Shop:Goods",
                p => p,
            });
        }
        run("account.create", a);
    }
    for c in ["Store", "Store:Online"] {
        run("class.create", json!({"name": c}));
        run("project.create", json!({"name": c}));
        run("location.create", json!({"name": c}));
    }
    run("fund.create", json!({"name": "Building"}));
    let tags = [
        json!({}),
        json!({"class": "Store", "fund": "Building"}),
        json!({"class": "Store:Online", "project": "Store", "location": "Store:Online"}),
        json!({"project": "Store:Online", "location": "Store"}),
    ];
    for (i, (date, debit, credit, amount)) in [
        ("2025-03-04", "Checking", "Capital", "5000.00"),
        ("2025-06-10", "Checking", "Sales", "700.00"),
        ("2025-09-15", "Shop:Goods", "Checking", "410.00"),
        ("2026-01-09", "Checking", "Sales", "900.00"),
        ("2026-02-11", "Checking:Savings", "Sales:Repairs", "35.10"),
        ("2026-03-10", "Shop:Supplies", "Card", "120.00"),
        ("2026-03-20", "Shop:Supplies", "Checking", "50.00"),
        ("2026-03-21", "Shop:Goods", "Checking", "61.00"),
        ("2026-04-02", "Shop:Goods:Paper", "Card", "17.25"),
        ("2026-05-02", "Shop", "Card", "8.00"),
        ("2026-06-02", "Card", "Shop:Supplies", "20.00"),
        ("2026-07-15", "Checking:Savings", "Checking", "100.00"),
        ("2026-08-15", "Checking", "Sales:Repairs", "12.00"),
    ]
    .into_iter()
    .enumerate()
    {
        let split = |account: &str, value: String| {
            let mut s = json!({"account": account, "value": value});
            if !["Checking", "Card", "Capital"].contains(&account.split(':').next().unwrap()) {
                s.as_object_mut()
                    .unwrap()
                    .extend(tags[i % 4].as_object().unwrap().clone());
            }
            s
        };
        run(
            "txn.create",
            json!({"date": date, "splits": [
                split(debit, amount.to_owned()), split(credit, format!("-{amount}"))]}),
        );
    }
}

/// Part D: every amount that can be pressed opens a ledger that adds up to it (GL14
/// and GL16 for each account, column and depth).
#[test]
fn profit_and_loss_figures_agree_with_their_entries() {
    let (mut app, calls, _dir) = reports(|run| sample(run));
    press_item(&mut app, "Profit and loss");
    choose(&mut app, "Period", "This year");
    let mut pressed = 0;
    for depth in ["All levels", "Top-level only"] {
        choose(&mut app, "Depth", depth);
        for columns in [
            "Total", "Class", "Location", "Fund", "Project", "Month", "Quarter", "Year",
        ] {
            choose(&mut app, "Columns", columns);
            let links: Vec<(String, String)> = app
                .vm()
                .page
                .sections
                .iter()
                .flat_map(|s| &s.rows)
                .flat_map(|r| &r.items)
                .filter(|i| i.label.starts_with("Show entries for "))
                .map(|i| (i.id.clone(), i.label.clone()))
                .collect();
            assert!(links.len() >= 3, "{columns}: {links:?}");
            for (id, label) in links {
                app.act(&id, Ev::Click, "");
                app.vm();
                assert_eq!(app.view(), &mk_ui::View::ReportFrom { depth: 1 });
                let (args, d) = asked(&mut app, &calls);
                let shown = label.rsplit(": ").next().unwrap().replace(',', "");
                assert_eq!(
                    sum(&d, "net_change"),
                    shown.parse::<mk_core::Decimal>().unwrap(),
                    "{depth}, {columns}, {label}: {args}"
                );
                // The matching accounts are open.
                let t = table(&mut app);
                let lines: Vec<&String> = t
                    .rows
                    .iter()
                    .map(|r| &r.label)
                    .filter(|l| l.contains(", opening balance"))
                    .collect();
                assert!(!lines.is_empty() && lines.iter().all(|l| l.ends_with(", open")));
                press_item(&mut app, "Back");
                assert_eq!(app.view(), &mk_ui::View::Reports);
                pressed += 1;
            }
        }
    }
    assert!(pressed > 80, "{pressed}");
}

/// GL14: a month's column gives the month's dates.
#[test]
fn a_month_opens_its_own_dates() {
    let (mut app, calls, _dir) = reports(|run| sample(run));
    press_item(&mut app, "Profit and loss");
    choose(&mut app, "Period", "This year");
    choose(&mut app, "Columns", "Month");
    press_item(&mut app, "Show entries for Shop:Supplies, 2026-03: 170.00");
    let (_, d) = asked(&mut app, &calls);
    assert_eq!(
        (&d["from"], &d["to"]),
        (&json!("2026-03-01"), &json!("2026-03-31"))
    );
    assert_eq!(d["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(d["accounts"][0]["row_count"], 2);
    assert_eq!(d["accounts"][0]["net_change"], "170.00");
}

/// Part D for the balance sheet and the trial balance.
#[test]
fn position_figures_agree_with_their_entries() {
    let (mut app, calls, _dir) = reports(|run| sample(run));
    for report in ["Balance sheet", "Trial balance"] {
        press_item(&mut app, report);
        let rows: Vec<Row> = app
            .vm()
            .page
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| r.label.starts_with("Show "))
            .cloned()
            .collect();
        assert!(rows.len() >= 6, "{report}: {}", rows.len());
        for r in rows {
            app.act(&r.id, Ev::Click, "");
            app.vm();
            let shown = r
                .items
                .iter()
                .rev()
                .find(|i| !i.text.is_empty())
                .unwrap()
                .text
                .replace(',', "")
                .parse::<mk_core::Decimal>()
                .unwrap();
            if r.label.contains("Profit and loss") {
                let v = app
                    .test_invoke(
                        "report.profit_loss",
                        json!({"from": "2026-01-01", "to": "2026-12-31"}),
                    )
                    .unwrap();
                assert_eq!(
                    v["net_income"]["total"].as_str().unwrap().parse(),
                    Ok(shown)
                );
                let used = calls.borrow().iter().rev().any(|(c, a)| {
                    c == "report.profit_loss"
                        && a["from"] == "2026-01-01"
                        && a["to"] == "2026-12-31"
                });
                assert!(used, "Profit and loss opens for the fiscal year");
            } else {
                let (args, d) = asked(&mut app, &calls);
                assert_eq!(d["from"], "2026-01-01");
                assert_eq!(d["to"], "2026-12-31");
                let closing = if r.label.ends_with("Retained earnings") {
                    assert_eq!(d["partial"], false);
                    let line = d["accounts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|a| a["computed"] == true)
                        .unwrap();
                    line["closing_balance"].as_str().unwrap().parse().unwrap()
                } else {
                    sum(&d, "closing_balance")
                };
                assert_eq!(closing, shown, "{report}, {}: {args}", r.label);
            }
            press_item(&mut app, "Back");
            assert_eq!(app.view(), &mk_ui::View::Reports);
        }
    }
}

/// A ledger opened from a report opened from a statement goes back step by step, and
/// the statement keeps its own choices.
#[test]
fn back_goes_step_by_step() {
    let (mut app, _calls, _dir) = reports(|run| sample(run));
    press_item(&mut app, "Balance sheet");
    choose(&mut app, "Depth", "Top-level only");
    press(&mut app, "net income", |r| {
        r.label.contains("for Net income").then(|| r.id.clone())
    });
    press_item(&mut app, "Show entries for Shop:Supplies, Total: 150.00");
    assert_eq!(app.view(), &mk_ui::View::ReportFrom { depth: 2 });
    assert_eq!(table(&mut app).title, "General ledger");
    press_item(&mut app, "Back");
    assert_eq!(app.view(), &mk_ui::View::ReportFrom { depth: 1 });
    press_item(&mut app, "Forward");
    assert_eq!(app.view(), &mk_ui::View::ReportFrom { depth: 2 });
    press_item(&mut app, "Back");
    press_item(&mut app, "Back");
    assert_eq!(app.view(), &mk_ui::View::Reports);
    let depth = app
        .vm()
        .page
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .flat_map(|r| &r.items)
        .find(|i| i.label == "Depth")
        .unwrap()
        .value
        .clone();
    assert_eq!(depth, "Top-level only");
    // The General ledger's own choices weren't touched.
    press_item(&mut app, "General ledger");
    let page = app.vm().page.clone();
    assert!(
        page.sections
            .iter()
            .flat_map(|s| &s.rows)
            .flat_map(|r| &r.items)
            .any(|i| i.text == "Accounts: All")
    );
}

#[test]
fn rows_are_read_as_they_come_into_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.moneykeep");
    let mut s = Session::create(&path, "Sample", "USD", "app").unwrap();
    for (name, kind) in [("Bank", "asset"), ("Rent", "expense")] {
        s.invoke("account.create", json!({"name": name, "type": kind}))
            .unwrap();
    }
    for i in 0..1240 {
        let date = format!("2026-{:02}-{:02}", 1 + i / 125, 1 + i % 28);
        s.invoke(
            "txn.create",
            json!({"date": date, "splits": [
                {"account": "Rent", "value": "1.00"},
                {"account": "Bank", "value": "-1.00"}]}),
        )
        .unwrap();
    }
    drop(s);
    let calls = Calls::default();
    let backend = Listing {
        session: None,
        calls: calls.clone(),
    };
    let mut app = App::new(Box::new(backend), UserConfig::default());
    app.set_today("2026-12-30");
    app.open_book(path.to_str().unwrap());
    app.open_view_spec("reports");
    press_item(&mut app, "General ledger");
    // Two closed accounts and the totals; no rows are read.
    assert_eq!(table(&mut app).total_rows, 3);
    assert_eq!(offsets(&calls), Vec::<u64>::new());
    // Rent's rows come after Bank's 1,240; the first 500 show, then Show more.
    press_account(&mut app, "Rent");
    assert_eq!(table(&mut app).total_rows, 3 + 501);
    assert_eq!(offsets(&calls), [1000]);
    calls.borrow_mut().clear();
    let scroll = |app: &mut App, row: usize| {
        let id = table(app).id;
        app.act(&id, Ev::Key, &format!("scroll:{row}"));
        app.vm();
    };
    // Pages 3 (1000–1499) is there already; the end of the first 500 is on page 4.
    scroll(&mut app, 480);
    assert_eq!(offsets(&calls), [1500]);
    press_item(&mut app, "Show more of Rent");
    assert_eq!(table(&mut app).total_rows, 3 + 1001);
    scroll(&mut app, 990);
    press_item(&mut app, "Show more of Rent");
    assert_eq!(
        table(&mut app).total_rows,
        3 + 1240,
        "every row, nothing more"
    );
    // Balances are the account's own, whatever the page.
    scroll(&mut app, 1235);
    let t = table(&mut app);
    let last = t.rows.iter().rfind(|r| r.label.contains("Rent, ")).unwrap();
    assert!(last.label.ends_with("balance 1,240.00"), "{}", last.label);
    // Drawing again reads nothing more.
    calls.borrow_mut().clear();
    app.vm();
    assert_eq!(calls.borrow().len(), 0, "{:?}", calls.borrow());
    // Open all doesn't read what isn't in view.
    press_item(&mut app, "Close all");
    calls.borrow_mut().clear();
    press_item(&mut app, "Open all");
    assert_eq!(offsets(&calls), [0]);
    assert_eq!(table(&mut app).total_rows, 3 + 2 * 501);
}
