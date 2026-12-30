//! general-ledger.md acceptance tests of the screens (GL1's screen, GL14 to GL18).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_ui::AppEvent;
use mk_views::testing::{Role, vec2};
use serde_json::json;

type H = mk_views::testing::Harness;

fn transfer(h: &mut H, date: &str, debit: &str, credit: &str, amount: &str) {
    cmd(
        h,
        "txn.create",
        json!({"date": date, "splits": [
            {"account": debit, "value": amount},
            {"account": credit, "value": format!("-{amount}")},
        ]}),
    );
}

/// The spec's book, without an account holding the retained earnings role.
fn gl_harness() -> (H, TestBook) {
    let (app, book) = new_book_app();
    let mut h = harness(app);
    for a in [
        json!({"code": "1000", "name": "Checking", "type": "asset", "subtype": "bank"}),
        json!({"code": "2100", "name": "Card", "type": "liability", "subtype": "credit-card"}),
        json!({"code": "4000", "name": "Sales", "type": "income"}),
        json!({"code": "6000", "name": "Supplies", "type": "expense"}),
        json!({"code": "6100", "name": "Rent", "type": "expense"}),
    ] {
        cmd(&mut h, "account.create", a);
    }
    // A new book has this account already.
    cmd(
        &mut h,
        "account.update",
        json!({"account": "Opening Balances", "code": "3900"}),
    );
    transfer(
        &mut h,
        "2025-01-05",
        "Checking",
        "Opening Balances",
        "1000.00",
    );
    transfer(&mut h, "2025-06-10", "Checking", "Sales", "700.00");
    transfer(&mut h, "2025-09-15", "Rent", "Checking", "400.00");
    transfer(&mut h, "2026-02-03", "Checking", "Sales", "900.00");
    transfer(&mut h, "2026-03-10", "Supplies", "Card", "120.00");
    cmd(
        &mut h,
        "txn.create",
        json!({"date": "2026-03-20", "splits": [
            {"account": "Checking", "value": "-350.00"},
            {"account": "Rent", "value": "300.00"},
            {"account": "Supplies", "value": "50.00"},
        ]}),
    );
    transfer(&mut h, "2026-04-02", "Card", "Supplies", "20.00");
    transfer(&mut h, "2026-04-15", "Card", "Checking", "100.00");
    h.state_mut().set_today("2026-12-31");
    h.run();
    (h, book)
}

fn open_report(h: &mut H, title: &str) {
    h.state_mut().open_view_spec("reports");
    h.run();
    h.get_by_role_and_label(Role::Tab, title).click();
    h.run();
}

#[test]
fn gl1_trial_balance_screen() {
    let (mut h, _b) = gl_harness();
    open_report(&mut h, "Trial balance");
    // Directly after Balance sheet, always listed.
    let tab = |h: &H, t: &str| h.get_by_role_and_label(Role::Tab, t).rect().top();
    let (bs, tb) = (tab(&h, "Balance sheet"), tab(&h, "Trial balance"));
    for t in ["Performance", "Profit and loss", "Tax summary"] {
        if h.query_by_role_and_label(Role::Tab, t).is_some() {
            let y = tab(&h, t);
            assert!(y < bs || y > tb, "{t} is between the two");
        }
    }
    assert!(bs < tb);
    // As of and Export CSV… are its only controls.
    assert!(has(&h, "As of date"));
    assert!(!has(&h, "Period"));
    assert!(!has(&h, "Depth"));
    for label in ["Number", "Account", "Debit", "Credit", "Retained earnings"] {
        assert!(has(&h, label), "{label}");
    }
    assert!(has(&h, "As of 2026-12-31"));
    for amount in ["1,750.00", "150.00", "300.00", "1,000.00", "900.00"] {
        assert!(h.query_all_by_label(amount).count() >= 1, "{amount}");
    }
    assert_eq!(h.query_all_by_label("2,200.00").count(), 2, "both totals");
    assert_eq!(
        h.query_all_by_label("2100").count(),
        0,
        "Card is not listed"
    );
    events(&mut h);
    click(&mut h, "Export CSV…");
    let saved = events(&mut h).into_iter().find_map(|e| match e {
        AppEvent::SaveFile { file_name, content } => Some((file_name, content)),
        _ => None,
    });
    let (name, csv) = saved.expect("a CSV save request");
    assert_eq!(name, "trial-balance-2026-12-31.csv");
    assert!(csv.contains("Total,,2200.00,2200.00"));
}

#[test]
fn gl1_no_number_column_without_numbers() {
    let (mut h, _b) = harness_with_chart();
    transfer(&mut h, "2026-01-05", "Assets:Checking", "Salary", "10.00");
    h.state_mut().set_today("2026-12-31");
    h.run();
    open_report(&mut h, "Trial balance");
    assert!(has(&h, "Assets:Checking"));
    assert!(!has(&h, "Number"));
}

/// The window sizes and text sizes the Reports tables are checked at.
const SIZES: [(u16, f32, f32); 3] = [
    (100, 900.0, 700.0),
    (150, 1000.0, 700.0),
    (200, 1400.0, 900.0),
];

/// Each label is inside the window, and no amount is cut short.
#[allow(clippy::float_arithmetic)]
fn fits(h: &H, labels: &[&str]) {
    let w = h.window_rect();
    for l in labels {
        let r = h.get_by_label(l).rect();
        assert!(
            r.left() >= w.left() - 0.5 && r.right() <= w.right() + 0.5 && r.width() > 0.0,
            "{l} at {r:?} is outside {w:?}"
        );
    }
    let cut: Vec<String> = h
        .output()
        .shapes
        .iter()
        .filter(|c| c.kind == "text" && c.elided && c.text.contains('.'))
        .map(|c| c.text.clone())
        .filter(|t| t.replace(',', "").parse::<f64>().is_ok())
        .collect();
    assert!(cut.is_empty(), "amounts cut short: {cut:?}");
}

/// The book's window at a size, with the text made larger by its shortcut.
fn sized(percent: u16, w: f32, height: f32) -> (H, TestBook) {
    let (mut h, b) = gl_harness();
    resize(&mut h, percent, w, height);
    (h, b)
}

fn resize(h: &mut H, percent: u16, w: f32, height: f32) {
    h.set_size(vec2(w, height));
    h.run();
    while h.state().text_size() < u32::from(percent) {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
        h.run();
    }
}

#[test]
fn gl18_trial_balance_fits() {
    for (percent, w, height) in SIZES {
        let (mut h, _b) = sized(percent, w, height);
        assert_eq!(h.state().text_size(), u32::from(percent));
        open_report(&mut h, "Trial balance");
        fits(&h, &["Account", "Debit", "Credit", "Export CSV…"]);
    }
}

// ----- the General ledger ---------------------------------------------------------------

fn choose(h: &mut H, combo: &str, option: &str) {
    click(h, combo);
    h.get_by_role_and_label(Role::Button, option).click();
    h.run();
}

/// The General ledger for 2026, in a window tall enough for every row.
fn ledger() -> (H, TestBook) {
    let (mut h, b) = gl_harness();
    h.set_size(vec2(1400.0, 1600.0));
    h.run();
    open_report(&mut h, "General ledger");
    (h, b)
}

/// An account's line, by its number and name.
fn press_account(h: &mut H, name: &str) {
    let line = h
        .query_all_by_label_contains(&format!("{name}, opening balance"))
        .next()
        .unwrap_or_else(|| panic!("no line for {name}"));
    line.click();
    h.run();
}

fn state_of(h: &H, name: &str) -> String {
    let label = h
        .query_all_by_label_contains(&format!("{name}, opening balance"))
        .next()
        .unwrap()
        .label()
        .unwrap();
    label.rsplit(", ").next().unwrap().to_owned()
}

#[test]
fn gl_screen_lists_accounts_closed() {
    let (mut h, _b) = ledger();
    let tab = |h: &H, t: &str| h.get_by_role_and_label(Role::Tab, t).rect().top();
    assert!(tab(&h, "Trial balance") < tab(&h, "General ledger"));
    // Year to date is the period it starts on.
    assert_eq!(value(&h, "Period"), "Year to date");
    assert!(has(&h, "2026-01-01 – 2026-12-31"));
    assert!(has(
        &h,
        "1000 Checking, opening balance 1,300.00, debits 900.00, credits 450.00, \
         closing balance 1,750.00, closed"
    ));
    assert!(has_contains(
        &h,
        "Retained earnings, opening balance 300.00"
    ));
    assert_eq!(h.query_all_by_label("1,490.00").count(), 2, "both totals");
    assert!(!has_contains(&h, "Checking, 2026-"), "all start closed");
    assert!(!has(&h, "Clear filters"));
    for label in [
        "Accounts: All",
        "Payee",
        "Export CSV…",
        "Export PDF…",
        "Open all",
    ] {
        assert!(has(&h, label), "{label}");
    }
    // No tag pickers while their modules are off.
    assert!(!has(&h, "Class"));
    press_account(&mut h, "Supplies");
    assert_eq!(state_of(&h, "Supplies"), "open");
    assert!(has(
        &h,
        "Supplies, 2026-03-10, Card, debit 120.00, balance 120.00"
    ));
    assert!(has(
        &h,
        "Supplies, 2026-03-20, Split (2), debit 50.00, balance 170.00"
    ));
    press_account(&mut h, "Supplies");
    assert_eq!(state_of(&h, "Supplies"), "closed");
    assert!(!has_contains(&h, "Supplies, 2026-"));
    click(&mut h, "Open all");
    assert_eq!(state_of(&h, "Rent"), "open");
    assert!(has_contains(&h, "Checking, 2026-04-15"));
    let none = h.query_all_by_label("No entries").count();
    assert_eq!(none, 2, "Opening Balances and Retained earnings have none");
    click(&mut h, "Close all");
    assert_eq!(state_of(&h, "Rent"), "closed");
}

#[test]
fn gl_screen_filters() {
    let (mut h, _b) = ledger();
    cmd(&mut h, "module.enable", json!({"module": "classes"}));
    cmd(&mut h, "class.create", json!({"name": "Shop"}));
    h.state_mut().set_today("2026-12-31");
    h.run();
    click(&mut h, "Accounts: All");
    type_into(&mut h, "Find an account", "suppl");
    assert!(!has(&h, "1000  Checking"));
    click(&mut h, "6000  Supplies");
    click(&mut h, "Show");
    assert!(has(&h, "Accounts: Supplies"));
    assert!(has(
        &h,
        "Filtered: balances and totals cover only the entries shown."
    ));
    assert!(!has_contains(&h, "Checking, opening balance"));
    choose(&mut h, "Class", "Shop");
    assert!(has(&h, "No entries for these choices."));
    click(&mut h, "Clear filters");
    assert!(has(&h, "Accounts: All"));
    assert!(has_contains(&h, "Checking, opening balance"));
    assert!(!has_contains(&h, "Filtered:"));
    choose(&mut h, "Class", "Class not set");
    assert!(has_contains(&h, "Checking, opening balance 1,300.00"));
    click(&mut h, "Clear filters");
    type_into(&mut h, "Payee", "nobody");
    assert!(has(&h, "No entries for these choices."));
    click(&mut h, "Clear filters");
    // Accounts with no activity, when asked for.
    choose(&mut h, "Period", "Last year");
    assert!(!has_contains(&h, "Supplies, opening balance"));
    click(&mut h, "Show accounts with no activity");
    assert!(has_contains(&h, "Supplies, opening balance 0.00"));
}

#[test]
fn gl17_an_entry_opens_its_register_and_back_returns() {
    let (mut h, _b) = ledger();
    press_account(&mut h, "Supplies");
    press_account(&mut h, "Checking");
    h.get_by_label_contains("Supplies, 2026-03-20").click();
    h.run();
    assert!(at_page(&h, "Supplies"));
    let selected: Vec<String> = h
        .nodes()
        .iter()
        .filter(|n| n.is_selected() == Some(true))
        .filter_map(|n| n.label())
        .filter(|l| l.starts_with("Row "))
        .collect();
    assert_eq!(selected.len(), 1, "{selected:?}");
    assert!(selected[0].contains("2026-03-20"), "{selected:?}");
    click(&mut h, "Back");
    assert!(at_page(&h, "Reports"));
    assert_eq!(state_of(&h, "Supplies"), "open");
    assert_eq!(state_of(&h, "Checking"), "open");
    assert_eq!(state_of(&h, "Rent"), "closed");
    // A carry row does nothing.
    choose(&mut h, "Period", "Custom…");
    let field = |h: &mut H, label: &str, text: &str| {
        h.get_by_label(label).focus();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        h.get_by_label(label).type_text(text);
        h.run();
    };
    field(&mut h, "From date", "2025-07-01");
    field(&mut h, "To date", "2026-03-31");
    press_account(&mut h, "Rent");
    let memo = h
        .query_all_by_label("Year-end carry to retained earnings")
        .next()
        .expect("a carry row");
    memo.click();
    h.run();
    assert!(at_page(&h, "Reports"));
}

/// Whether the page shown has this title.
fn at_page(h: &H, title: &str) -> bool {
    h.nodes()
        .iter()
        .any(|n| n.tag() == "heading" && n.label().as_deref() == Some(title))
}

#[test]
fn gl17_the_keyboard_opens_accounts_and_entries() {
    let (mut h, _b) = ledger();
    h.get_by_label_contains("Supplies, opening balance").focus();
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(state_of(&h, "Supplies"), "open");
    // The line keeps the focus, so it can be closed again.
    key(&mut h, Key::Enter);
    assert_eq!(state_of(&h, "Supplies"), "closed");
    key(&mut h, Key::Enter);
    h.get_by_label_contains("Supplies, 2026-03-10").focus();
    h.run();
    key(&mut h, Key::Enter);
    assert!(at_page(&h, "Supplies"));
}

#[test]
fn gl17_back_shows_the_same_place() {
    let (mut h, _b) = gl_harness();
    for i in 1..=28 {
        let day = format!("2026-05-{i:02}");
        transfer(&mut h, &day, "Rent", "Checking", "1.00");
    }
    h.set_size(vec2(1200.0, 1600.0));
    h.run();
    open_report(&mut h, "General ledger");
    h.set_size(vec2(1200.0, 700.0));
    h.run();
    press_account(&mut h, "Rent");
    // Looking a name up scrolls to it.
    let top = |h: &H| {
        h.nodes()
            .iter()
            .find(|n| n.label().is_some_and(|l| l.contains("Rent, 2026-05-27")))
            .map(|n| n.rect().top())
    };
    assert!(top(&h).is_none(), "below the window at first");
    h.get_by_label_contains("Rent, 2026-05-27").click();
    let before = top(&h);
    h.run();
    assert!(at_page(&h, "Rent"));
    click(&mut h, "Back");
    let after = top(&h).expect("the entry is in view again without scrolling");
    if let Some(b) = before {
        assert!((after - b).abs() <= 36.0, "moved from {b} to {after}");
    }
}

#[test]
fn gl_exports_from_the_screen() {
    let (mut h, _b) = ledger();
    events(&mut h);
    click(&mut h, "Export CSV…");
    click(&mut h, "Export PDF…");
    let ev = events(&mut h);
    let mut saved = Vec::new();
    for e in ev {
        match e {
            AppEvent::SaveFile { file_name, content } => {
                assert!(content.contains("Total,,,,,,,,1490.00,1490.00,"));
                saved.push(file_name);
            }
            AppEvent::SaveBytes { file_name, data } => {
                assert!(data.starts_with(b"%PDF-1."));
                saved.push(file_name);
            }
            _ => {}
        }
    }
    assert_eq!(
        saved,
        [
            "general-ledger-2026-01-01-to-2026-12-31.csv",
            "general-ledger-2026-01-01-to-2026-12-31.pdf"
        ]
    );
}

#[test]
fn gl18_general_ledger_fits() {
    for (percent, w, height) in SIZES {
        // Choose the report first: the test driver can't scroll the list of reports.
        let (mut h, _b) = gl_harness();
        h.set_size(vec2(1400.0, 1600.0));
        h.run();
        open_report(&mut h, "General ledger");
        resize(&mut h, percent, w, height);
        fits(&h, &["Accounts: All", "Export CSV…", "Open all"]);
        // The columns that don't fit are reached by scrolling the table sideways.
        for label in ["Debit", "Credit", "Balance"] {
            h.get_by_label(label).scroll_to_me();
            h.run();
            fits(&h, &[label]);
        }
    }
}

// ----- from a statement to its entries --------------------------------------------------

#[test]
fn gl14_a_month_on_profit_and_loss_opens_its_entries() {
    let (mut h, _b) = gl_harness();
    h.set_size(vec2(1600.0, 1600.0));
    h.run();
    open_report(&mut h, "Profit and loss");
    choose(&mut h, "Period", "This year");
    choose(&mut h, "Columns", "Month");
    click(&mut h, "Show entries for Supplies, 2026-03: 170.00");
    assert!(has(&h, "2026-03-01 – 2026-03-31"));
    assert!(has(&h, "Accounts: Supplies"));
    assert_eq!(state_of(&h, "Supplies"), "open");
    assert!(has_contains(&h, "Supplies, 2026-03-10, Card, debit 120.00"));
    assert!(has_contains(
        &h,
        "Supplies, 2026-03-20, Split (2), debit 50.00"
    ));
    assert!(!has_contains(&h, "Checking, opening balance"));
    click(&mut h, "Back");
    assert_eq!(value(&h, "Columns"), "Month");
    assert!(has(&h, "Show entries for Supplies, 2026-03: 170.00"));
}

#[test]
fn gl15_the_balance_sheet_opens_its_entries() {
    let (mut h, _b) = gl_harness();
    h.set_size(vec2(1400.0, 1600.0));
    h.run();
    open_report(&mut h, "Balance sheet");
    choose(&mut h, "Period", "Custom…");
    type_into(&mut h, "As of date", "2026-12-31");
    assert!(has(&h, "As of 2026-12-31"));
    // The keyboard reaches the lines too.
    h.get_by_label("Show entries for Checking").focus();
    h.run();
    key(&mut h, Key::Enter);
    assert!(has(&h, "2026-01-01 – 2026-12-31"));
    assert!(has_contains(&h, "closing balance 1,750.00, open"));
    click(&mut h, "Back");
    assert!(has(&h, "As of 2026-12-31"));
    assert!(has(&h, "Total liabilities and equity"));
    // The computed line opens every account, scrolled to it.
    click(&mut h, "Show entries for Retained earnings");
    assert!(has(&h, "Accounts: All"));
    assert_eq!(state_of(&h, "Retained earnings"), "open");
    click(&mut h, "Back");
    click(&mut h, "Show Profit and loss for Net income");
    assert!(has(&h, "Net income"));
    assert!(has(&h, "Show entries for Rent, Total: 300.00"));
    // Totals and headings can't be pressed.
    assert!(!has_contains(&h, "Show entries for Total"));
    assert!(!has_contains(&h, "Show entries for Net income"));
}
