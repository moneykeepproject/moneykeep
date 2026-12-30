//! history-page.md on the screen: rows by mouse and keyboard (test 17), the details
//! window (test 2) and Open in register (test 18). Paging, reads and a long register are in mk-ui's
//! `history_page`; the screenshots of test 20 are the `history_screens` example.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_views::testing::{Harness as H, Key, Node, vec2};
use serde_json::{Value, json};

fn txn(date: &str, payee: &str, amount: &str) -> Value {
    json!({"date": date, "payee": payee, "splits": [
        {"account": "Expenses:Groceries", "value": amount},
        {"account": "Assets:Checking", "value": format!("-{amount}")}]})
}

/// Corner Market added, changed from 45.20 to 52.40, then deleted.
fn market() -> (H, TestBook) {
    let (mut h, book) = harness_with_chart();
    h.set_size(vec2(1280.0, 1600.0));
    let t = cmd(
        &mut h,
        "txn.create",
        txn("2026-12-14", "Corner Market", "45.20"),
    );
    let mut to = txn("2026-12-14", "Corner Market", "52.40");
    to["id"] = t["id"].clone();
    cmd(&mut h, "txn.update", to);
    cmd(&mut h, "txn.delete", json!({"id": t["id"]}));
    show(&mut h);
    (h, book)
}

fn show(h: &mut H) {
    h.state_mut().open_view_spec("history");
    h.run_steps(2);
}

fn row<'h>(h: &'h H, title: &str) -> Node<'h> {
    h.query_all_by(|n| n.tag() == "row")
        .find(|n| n.label().is_some_and(|l| l.contains(title)))
        .unwrap_or_else(|| panic!("no {title}: {:?}", h.all_labels()))
}

/// Whether a text is there, once or more often.
fn shows(h: &H, text: &str) -> bool {
    h.query_all_by_label(text).next().is_some()
}

fn window_open(h: &H) -> bool {
    has(h, "What changed")
}

/// 1 and 17: a row's accessible name, and the window from the keyboard and back.
#[test]
fn rows_open_from_the_keyboard_and_get_the_focus_back() {
    let (mut h, _b) = market();
    let name = row(&h, "Changed transaction").label().unwrap();
    assert!(
        name.ends_with(
            " UTC, Changed transaction, Corner Market · amount 45.20 → 52.40, MoneyKeep app"
        ),
        "{name}"
    );
    for k in [Key::Enter, Key::Space] {
        row(&h, "Changed transaction").focus();
        h.run_steps(2);
        assert!(row(&h, "Changed transaction").is_focused());
        key(&mut h, k);
        h.run_steps(2);
        assert!(window_open(&h), "{k:?}");
        key(&mut h, Key::Escape);
        h.run_steps(2);
        assert!(!window_open(&h));
        assert!(row(&h, "Changed transaction").is_focused(), "{k:?}");
    }
    // The next row is one Tab away.
    key(&mut h, Key::Tab);
    h.run_steps(2);
    assert!(row(&h, "Added transaction").is_focused());

    cmd(&mut h, "history.undo", json!({}));
    h.run_steps(2);
    let name = row(&h, ", Deleted transaction").label().unwrap();
    assert!(name.ends_with(", undone"), "{name}");
    assert!(has(&h, "Undone"));
}

/// 2: a click anywhere on a row opens it; unchanged fields on request; a deleted
/// transaction has nothing to open.
#[test]
fn the_window_shows_before_and_after() {
    let (mut h, _b) = market();
    let r = row(&h, "Changed transaction").rect();
    h.click_at(r.center());
    h.run_steps(2);
    assert!(window_open(&h));
    for text in [
        "Transaction: Corner Market",
        "Amount",
        "45.20",
        "52.40",
        "Lines before",
        "Lines after",
    ] {
        assert!(shows(&h, text), "{text}");
    }
    assert!(!shows(&h, "Payee"));
    click(&mut h, "Show unchanged fields");
    h.run_steps(2);
    assert!(shows(&h, "Payee") && shows(&h, "Date"));
    // Deleted since: no way into the register.
    assert!(!has(&h, "Open in register"));
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(!window_open(&h));

    row(&h, "Deleted transaction").click();
    h.run_steps(2);
    assert!(has(&h, "This was deleted. It held:"));
    assert!(!has(&h, "Open in register"));
    assert!(!has(&h, "Show unchanged fields"));
    for text in ["Payee", "Corner Market", "Posted", "Lines"] {
        assert!(shows(&h, text), "{text}");
    }
}

/// The Details line is cut to one line, and its tooltip has all of it.
#[test]
fn a_long_line_is_cut_and_whole_in_its_tooltip() {
    let (mut h, _b) = harness_with_chart();
    let payee = "Lakeside Community Garden Supply & Sons";
    cmd(&mut h, "txn.create", txn("2026-12-14", payee, "1.00"));
    h.set_size(vec2(1000.0, 900.0));
    show(&mut h);
    let long = row(&h, payee).rect();
    let short = row(&h, "Added account, Salary").rect();
    assert!((long.height() - short.height()).abs() < 1.0);
    let cell = h
        .query_all_by_label_contains(payee)
        .find(|n| n.tag() != "row")
        .unwrap()
        .rect();
    h.hover_at(cell.center());
    h.run_steps(8);
    assert_eq!(
        h.tooltip().as_deref(),
        Some(
            "Lakeside Community Garden Supply & Sons · 1.00 · from Checking to Groceries · 2026-12-14"
        )
    );
}

/// 18: the window closes and the register opens with the row selected. (mk-ui's
/// `history_page` has a long register.)
#[test]
fn open_in_register_shows_the_transaction() {
    let (mut h, _b) = harness_with_chart();
    for payee in ["Harbor Hardware", "Corner Market", "Riverside Pharmacy"] {
        cmd(&mut h, "txn.create", txn("2026-12-14", payee, "45.20"));
    }
    show(&mut h);
    row(&h, "Corner Market").click();
    h.run_steps(2);
    click(&mut h, "Open in register");
    h.run_steps(4);
    assert!(!window_open(&h));
    assert!(h.on_screen_contains("Corner Market"));
}
