//! app-desktop.md acceptance tests, driven through the accessibility tree.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use egui::Key;
use egui_kittest::kittest::Queryable;
use mc_ui::{App, AppEvent, Screen, UserConfig};
use serde_json::json;

#[test]
fn app_desktop_at1_create_book_from_start_screen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("household.moneykeep");
    let app = App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        UserConfig::default(),
    );
    let mut h = harness(app);
    assert_eq!(h.state().screen(), Screen::Start);
    assert!(has(&h, "Create a new book"));
    h.get_by_label("Book name").focus();
    h.run();
    // Replace the default name.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_label("Book name").type_text("Household");
    h.run();
    click(&mut h, "Create book…");
    let evs = events(&mut h);
    assert_eq!(
        evs,
        [AppEvent::ChooseNewBookPath {
            name: "Household".into(),
            currency: "USD".into()
        }]
    );
    // The app shell shows the save dialog, then calls create_book with the path.
    h.state_mut()
        .create_book(path.to_str().unwrap(), "Household", "USD");
    h.run();
    assert_eq!(h.state().screen(), Screen::Main);
    assert!(has(&h, "Household"), "book name in the top bar");
    assert!(
        has(&h, "Account Opening Balances"),
        "Opening Balances in the sidebar"
    );
    assert!(path.exists());
    assert_eq!(h.state().config.recent, [path.to_str().unwrap().to_owned()]);
}

#[test]
fn app_desktop_at2_new_account_with_opening_balance() {
    let (app, _book) = new_book_app();
    let mut h = harness(app);
    click(&mut h, "Accounts");
    click(&mut h, "New account…");
    type_into(&mut h, "Account name", "Checking");
    // Kind: bank account is the first (default) kind.
    type_into(&mut h, "Opening balance (optional)", "1,000.00");
    type_into(&mut h, "Opening balance date", "2026-10-01");
    click(&mut h, "Create account");
    assert!(!has(&h, "Create account"), "dialog closed");
    assert!(has(&h, "Account Checking"));
    assert!(!labels_containing(&h, "1,000.00").is_empty());
    let txns = cmd(&mut h, "txn.list", json!({"account": "Checking"}));
    assert_eq!(txns.as_array().unwrap().len(), 1);
    assert!(
        txns[0]["splits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["account_name"] == "Opening Balances")
    );
}

/// Type the register entry row from the keyboard: Tab between fields, Enter saves.
fn enter_keyboard(
    h: &mut egui_kittest::Harness<'static, App>,
    date: &str,
    payee: &str,
    cat_prefix: &str,
    spent: &str,
) {
    h.get_by_label("Entry date").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_label("Entry date").type_text(date);
    h.run();
    key(h, Key::Tab); // No.
    key(h, Key::Tab); // Payee
    h.get_by_label("Entry payee").type_text(payee);
    h.run();
    key(h, Key::Tab); // Category
    h.get_by_label("Entry category").type_text(cat_prefix);
    h.run();
    h.run();
    key(h, Key::Tab); // accepts the first suggestion, moves to Memo
    key(h, Key::Tab); // Spent
    h.get_by_label("Entry spent").type_text(spent);
    h.run();
    key(h, Key::Enter);
}

fn opening(h: &mut egui_kittest::Harness<'static, App>, amount: &str) {
    cmd(
        h,
        "txn.create",
        json!({"date": "2026-10-01", "payee": "Opening balance", "splits": [
        {"account": "Assets:Checking", "value": amount}, {"account": "Opening Balances", "value": format!("-{amount}")}]}),
    );
    h.run();
}

#[test]
fn app_desktop_at3_register_entry_from_keyboard() {
    let (mut h, _book) = harness_with_chart();
    opening(&mut h, "1000.00");
    open_register(&mut h, "Assets:Checking");
    assert!(
        has(&h, "Entry spent") && has(&h, "Entry received"),
        "bank column titles"
    );
    assert!(has(&h, "Spent") && has(&h, "Received"));
    enter_keyboard(&mut h, "2026-10-05", "Corner Grocery", "groc", "50.00");
    assert!(
        has_contains(&h, "Corner Grocery Expenses:Groceries, Spent -50.00"),
        "{:?}",
        labels_containing(&h, "Row 2")
    );
    assert!(has_contains(&h, "status uncleared, balance 950.00"));
    assert!(has(&h, "Closing balance 950.00"));
    // The entry row is ready for the next one: cleared, date kept, focus on Date.
    assert_eq!(value(&h, "Entry payee"), "");
    assert_eq!(value(&h, "Entry date"), "2026-10-05");
    assert!(h.get_by_label("Entry date").is_focused());
}

#[test]
fn app_desktop_at4_payee_autocomplete_prefills() {
    let (mut h, _book) = harness_with_chart();
    opening(&mut h, "1000.00");
    cmd(
        &mut h,
        "txn.create",
        json!({"date": "2026-10-02", "payee": "KROGER #512", "splits": [
        {"account": "Expenses:Groceries", "value": "54.20"}, {"account": "Assets:Checking", "value": "-54.20"}]}),
    );
    open_register(&mut h, "Assets:Checking");
    type_into(&mut h, "Entry payee", "kro");
    h.run();
    assert!(has(&h, "Payee suggestion KROGER #512"));
    click(&mut h, "Payee suggestion KROGER #512");
    assert_eq!(value(&h, "Entry category"), "Expenses:Groceries");
    assert_eq!(value(&h, "Entry spent"), "54.20");
    // The amount is selected when reached, so typing replaces it.
    h.get_by_label("Entry spent").focus();
    h.run();
    h.get_by_label("Entry spent").type_text("60.00");
    h.run();
    assert_eq!(value(&h, "Entry spent"), "60.00");
}

#[test]
fn app_desktop_at5_invalid_entry_shows_error_and_keeps_values() {
    let (mut h, _book) = harness_with_chart();
    open_register(&mut h, "Assets:Checking");
    type_into(&mut h, "Entry payee", "Mystery");
    type_into(&mut h, "Entry category", "Nonexistent Category");
    type_into(&mut h, "Entry spent", "12.00");
    click(&mut h, "Add entry");
    assert!(
        has_contains(&h, "no account with id, full name or code"),
        "command's error under the row"
    );
    assert_eq!(value(&h, "Entry payee"), "Mystery");
    assert_eq!(value(&h, "Entry category"), "Nonexistent Category");
    assert_eq!(value(&h, "Entry spent"), "12.00");
    assert_eq!(
        cmd(&mut h, "txn.list", json!({})).as_array().unwrap().len(),
        0
    );
}

fn select_row(h: &mut egui_kittest::Harness<'static, App>, part: &str) {
    h.get_by_label_contains(part).click();
    h.run();
}

#[test]
fn app_desktop_at6_space_toggles_status() {
    let (mut h, _book) = harness_with_chart();
    opening(&mut h, "1000.00");
    open_register(&mut h, "Assets:Checking");
    select_row(&mut h, "Row 1:");
    key(&mut h, Key::Space);
    assert!(has_contains(&h, "status cleared"));
    key(&mut h, Key::Space);
    assert!(has_contains(&h, "status uncleared"));
    // A reconciled row is not toggled; a message explains why.
    let t = cmd(&mut h, "txn.list", json!({}))[0]["id"].clone();
    cmd(
        &mut h,
        "txn.set_reconcile",
        json!({"splits": [{"id": t, "split": 0, "state": "r"}]}),
    );
    h.run();
    select_row(&mut h, "Row 1:");
    key(&mut h, Key::Space);
    assert!(has_contains(&h, "status reconciled"));
    assert!(has_contains(
        &h,
        "Reconciled transactions keep their status"
    ));
}

#[test]
fn app_desktop_at7_split_editor() {
    let (mut h, _book) = harness_with_chart();
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Household", "type": "expense"}),
    );
    opening(&mut h, "1000.00");
    open_register(&mut h, "Assets:Checking");
    type_into(&mut h, "Entry payee", "MegaMart");
    type_into(&mut h, "Entry spent", "100.00");
    click(&mut h, "Split…");
    assert!(has(&h, "Split transaction"));
    // Line 1 starts with the whole amount; change it and add a second line.
    h.get_by_label("Line 1 amount").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_label("Line 1 amount").type_text("60.00");
    h.run();
    type_into(&mut h, "Line 1 category", "Expenses:Groceries");
    assert!(has(&h, "Left to assign 40.00"));
    assert!(disabled(&h, "Save split"));
    type_into(&mut h, "Line 2 category", "Household");
    type_into(&mut h, "Line 2 amount", "30.00");
    assert!(has(&h, "Left to assign 10.00"));
    assert!(disabled(&h, "Save split"));
    h.get_by_label("Line 2 amount").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_label("Line 2 amount").type_text("40.00");
    h.run();
    assert!(has(&h, "Left to assign 0.00"));
    assert!(!disabled(&h, "Save split"));
    click(&mut h, "Save split");
    assert!(!has(&h, "Split transaction"));
    assert!(has_contains(&h, "MegaMart Split (2)"));
    let t = cmd(&mut h, "txn.list", json!({"account": "Household"}));
    assert_eq!(t[0]["splits"].as_array().unwrap().len(), 3);
}

#[test]
fn app_desktop_at8_ctrl_z_undo_and_redo() {
    let (mut h, _book) = harness_with_chart();
    opening(&mut h, "1000.00");
    open_register(&mut h, "Assets:Checking");
    enter_keyboard(&mut h, "2026-10-05", "Corner Grocery", "groc", "50.00");
    assert!(has(&h, "Closing balance 950.00"));
    // Leave the entry row so Ctrl+Z means "undo the last change".
    key(&mut h, Key::Escape);
    h.state_mut().blur_for_tests();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(
        has(&h, "Closing balance 1,000.00"),
        "{:?}",
        labels_containing(&h, "Closing")
    );
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
    h.run();
    assert!(has(&h, "Closing balance 950.00"));
}

#[test]
fn app_desktop_at9_void_row_struck_through_balance_unchanged() {
    let (mut h, _book) = harness_with_chart();
    opening(&mut h, "1000.00");
    cmd(
        &mut h,
        "txn.create",
        json!({"date": "2026-10-05", "payee": "Corner Grocery", "splits": [
        {"account": "Expenses:Groceries", "value": "50.00"}, {"account": "Assets:Checking", "value": "-50.00"}]}),
    );
    open_register(&mut h, "Assets:Checking");
    assert!(has_contains(
        &h,
        "Corner Grocery Expenses:Groceries, Spent -50.00, status uncleared, balance 950.00"
    ));
    h.get_by_label_contains("Row 2:").click_secondary();
    h.run();
    click(&mut h, "Void");
    assert!(has_contains(
        &h,
        "Corner Grocery Expenses:Groceries, Spent -50.00, status void, balance 1000.00"
    ));
    assert!(has(&h, "Closing balance 1,000.00"));
}

#[test]
fn app_desktop_at10_import_review_and_reimport() {
    let (mut h, _book) = harness_with_chart();
    let bytes = fixture("ofx/checking-v1.ofx");
    h.state_mut().import_file("checking-v1.ofx", &bytes);
    h.run();
    assert!(
        has(&h, "Example Savings Bank CHECKING ending 6789"),
        "the bank's account description"
    );
    assert!(has(&h, "Account for section 1"), "account picker");
    for (i, payee) in ["Employer Payroll", "City Water", "Corner Grocery"]
        .iter()
        .enumerate()
    {
        assert!(has(
            &h,
            &format!("Row {} {payee}: Choose an account first", i + 1)
        ));
    }
    assert!(disabled(&h, "Add to books"), "disabled while unresolved");
    click(&mut h, "Account for section 1");
    click(&mut h, "Assets:Checking");
    assert!(has(&h, "Row 1 Employer Payroll: New"));
    assert!(has(&h, "New: 3"));
    assert!(!disabled(&h, "Add to books"));
    click(&mut h, "Add to books");
    assert!(has_contains(&h, "Added to books: 3 new"));
    assert_eq!(
        cmd(&mut h, "txn.list", json!({"account": "Assets:Checking"}))
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // Re-import: the mapping was remembered and every row is already imported.
    h.state_mut().import_file("checking-v1.ofx", &bytes);
    h.run();
    for (i, payee) in ["Employer Payroll", "City Water", "Corner Grocery"]
        .iter()
        .enumerate()
    {
        assert!(has(&h, &format!("Row {} {payee}: Already imported", i + 1)));
    }
    assert!(has(&h, "Already imported: 3"));
}

#[test]
fn app_desktop_at11_always_use_this_creates_rule() {
    let (mut h, _book) = harness_with_chart();
    let qif = b"!Type:Bank\nD10/01/2026\nT-12.00\nPCorner Bakery\n^\n";
    cmd(&mut h, "import.list", json!({}));
    h.state_mut().import_file("bakery.qif", qif);
    h.run();
    click(&mut h, "Account for section 1");
    click(&mut h, "Assets:Checking");
    // Tick "Always" first, then pick: the choice applies at once (no Use button).
    click(&mut h, "Always use this for Corner Bakery");
    click(&mut h, "Category for row 1");
    type_into(&mut h, "Search categories for row 1", "groc");
    click(&mut h, "Expenses:Groceries");
    let rules = cmd(&mut h, "rule.list", json!({}));
    assert_eq!(rules.as_array().unwrap().len(), 1, "{rules}");
    assert_eq!(rules[0]["conditions"][0]["value"], "CORNER BAKERY");
    // The row now proposes the chosen category.
    assert!(!has(&h, "Search categories for row 1"), "picker closed");
    assert_eq!(value(&h, "Category for row 1"), "Expenses:Groceries");
}

#[test]
fn app_desktop_at12_reconcile_flow() {
    let (mut h, _book) = harness_with_chart();
    opening(&mut h, "1000.00");
    for (d, amt) in [("2026-10-02", "50.00"), ("2026-10-05", "25.00")] {
        cmd(
            &mut h,
            "txn.create",
            json!({"date": d, "payee": "Shop", "splits": [
            {"account": "Expenses:Groceries", "value": amt}, {"account": "Assets:Checking", "value": format!("-{amt}")}]}),
        );
    }
    open_register(&mut h, "Assets:Checking");
    click(&mut h, "Reconcile…");
    // The date defaults to today; replace it.
    h.get_by_label("Statement date").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_label("Statement date").type_text("2026-10-31");
    h.run();
    type_into(&mut h, "Statement balance", "925.00");
    click(&mut h, "Start reconciling");
    assert!(
        has(&h, "Difference 925.00"),
        "{:?}",
        labels_containing(&h, "Difference")
    );
    assert!(disabled(&h, "Finish"));
    click(&mut h, "2026-10-01 Opening balance 1,000.00");
    assert!(has(&h, "Difference -75.00"), "difference updates live");
    assert!(disabled(&h, "Finish"));
    click(&mut h, "2026-10-02 Shop -50.00");
    click(&mut h, "2026-10-05 Shop -25.00");
    assert!(has(&h, "Balanced"));
    assert!(!disabled(&h, "Finish"));
    click(&mut h, "Finish");
    assert!(has_contains(&h, "Reconciliation finished"));
    // Filled circles in the register.
    open_register(&mut h, "Assets:Checking");
    assert_eq!(labels_containing(&h, "status reconciled").len(), 3);
    assert_eq!(h.query_all_by_label("reconciled").count(), 3);
}

#[test]
fn app_desktop_at13_settings_features() {
    let (app, _book) = new_book_app();
    let mut h = harness(app);
    click(&mut h, "Settings");
    click(&mut h, "Estimates");
    assert_eq!(
        cmd(
            &mut h,
            "setting.get",
            json!({"module": "estimates", "key": "enabled"})
        )["value"],
        true
    );
    click(&mut h, "Estimates");
    assert_eq!(
        cmd(
            &mut h,
            "setting.get",
            json!({"module": "estimates", "key": "enabled"})
        )["value"],
        false
    );
    click(&mut h, "Progress invoicing");
    assert_eq!(
        cmd(
            &mut h,
            "setting.get",
            json!({"module": "estimates", "key": "enabled"})
        )["value"],
        true,
        "requirement enabled too"
    );
    click(&mut h, "Estimates");
    assert!(has_contains(
        &h,
        "estimates is required by enabled module(s): progress-invoicing"
    ));
    assert_eq!(
        cmd(
            &mut h,
            "setting.get",
            json!({"module": "estimates", "key": "enabled"})
        )["value"],
        true
    );
}

#[test]
fn app_desktop_at14_sidebar_groups_and_net_worth() {
    let (mut h, _book) = harness_with_chart();
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Savings", "type": "asset", "subtype": "bank", "parent": "Assets"}),
    );
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Car Loan", "type": "liability", "subtype": "loan"}),
    );
    opening(&mut h, "1000.00");
    for (debit, credit, amt) in [
        ("Assets:Savings", "Opening Balances", "500.00"),
        ("Expenses:Groceries", "Liabilities:Visa", "300.00"),
        ("Assets:Checking", "Car Loan", "2000.00"),
    ] {
        cmd(
            &mut h,
            "txn.create",
            json!({"date": "2026-10-03", "splits": [
            {"account": debit, "value": amt}, {"account": credit, "value": format!("-{amt}")}]}),
        );
    }
    h.state_mut().navigate(mc_ui::View::Home);
    h.run();
    assert!(
        has(&h, "Cash & bank  3,500.00"),
        "{:?}",
        labels_containing(&h, "  ")
    );
    assert!(has(&h, "Credit cards  300.00"));
    assert!(has(&h, "Loans & other debts  2,000.00"));
    // Assets 3,500.00 − liabilities 2,300.00.
    assert!(
        has(&h, "Net worth 1,200.00 USD"),
        "{:?}",
        labels_containing(&h, "Net worth")
    );
}

#[test]
fn app_desktop_at15_busy_book_message() {
    let (app, book) = new_book_app();
    let mut h = harness(app);
    let mut other = mc_commands::Session::open(&book.path, "other").unwrap();
    // Hold the write lock from another connection while the app writes.
    std::thread::scope(|scope| {
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            let _ = other.hold_write_lock_for_tests(|| {
                locked_tx.send(()).unwrap();
                done_rx.recv().unwrap();
            });
        });
        locked_rx.recv().unwrap();
        click(&mut h, "Settings");
        click(&mut h, "Estimates");
        done_tx.send(()).unwrap();
    });
    h.run();
    assert!(
        has_contains(&h, "The book is busy"),
        "{:?}",
        labels_containing(&h, "busy")
    );
}

#[test]
fn app_desktop_at16_no_direct_sqlite() {
    // The UI crates never depend on rusqlite or mc-store; xtask layering enforces
    // it and this test checks the manifests directly.
    for manifest in ["Cargo.toml", "../../apps/moneykeep-app/Cargo.toml"] {
        let path = format!("{}/{manifest}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap();
        let deps = text.split("[dev-dependencies]").next().unwrap();
        assert!(!deps.contains("rusqlite"), "{manifest} depends on rusqlite");
        assert!(!deps.contains("mc-store"), "{manifest} depends on mc-store");
    }
    let layering = std::fs::read_to_string(format!(
        "{}/../../xtask/src/layering.rs",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert!(layering.contains("(\"mc-ui\", &[\"mc-core\"])"));
    assert!(layering.contains("(\"rusqlite\", &[\"mc-store\"])"));
}

#[test]
fn app_desktop_at17_watch_cli_uses_mc_watch() {
    // The CLI's watch tests (apps/moneykeep-cli/tests/cli.rs:
    // import_pipeline_at10_watch_folder) run against mc-watch; here we check the CLI
    // uses the shared crate and the app's background loop is the same code.
    let cli = std::fs::read_to_string(format!(
        "{}/../../apps/moneykeep-cli/src/main.rs",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert!(cli.contains("use mc_watch as watch;"));
    let app = std::fs::read_to_string(format!(
        "{}/../../apps/moneykeep-app/src/main.rs",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert!(app.contains("mc_watch::watch_book"));
}
