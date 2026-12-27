//! app-desktop.md revision 44 (tests 241–249): each import review shows its own
//! batch; reconcile offers, hints and Continue reconciling; managing brokerage
//! activity. The feeds are the registry's scripted SimpleFIN and SnapTrade servers;
//! nothing touches the network. (The screenshots of test 250 are the `r44_screens`
//! example.)
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use crate::common::*;
use mk_commands::Session;
use mk_commands::connect::{Connector, FakeSimplefin, Fetcher, MemorySecrets};
use mk_commands::snap_conn::FakeSnaptrade;
use mk_ui::ctl::App;
use mk_views::testing::Role;
use serde_json::{Value, json};

type H = mk_views::testing::Harness;

/// 2026-10-01 00:00 UTC.
const OCT1: i64 = 1_790_812_800;
const DAY: i64 = 86_400;

fn app_with(fetcher: Arc<dyn Fetcher>) -> (H, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("books.moneykeep");
    let mut s = Session::create(&path, "Test Books", "USD", "app").unwrap();
    s.set_connector(Connector {
        fetcher,
        secrets: Box::new(MemorySecrets::new(true)),
        utc_offset_secs: 0,
        now: Some(OCT1),
        host: None,
    });
    for (c, a) in [
        ("module.enable", json!({"module": "bank-feeds"})),
        ("module.enable", json!({"module": "investments"})),
        (
            "account.create",
            json!({"name": "Assets", "type": "asset", "placeholder": true}),
        ),
        (
            "account.create",
            json!({"name": "Checking", "type": "asset", "subtype": "bank", "parent": "Assets"}),
        ),
        (
            "account.create",
            json!({"name": "Brokerage", "type": "asset", "subtype": "brokerage", "parent": "Assets"}),
        ),
        (
            "account.create",
            json!({"name": "Expenses", "type": "expense", "placeholder": true}),
        ),
        (
            "account.create",
            json!({"name": "Groceries", "type": "expense", "parent": "Expenses"}),
        ),
        (
            "account.create",
            json!({"name": "Travel", "type": "expense", "parent": "Expenses"}),
        ),
    ] {
        s.invoke(c, a).unwrap();
    }
    let app = App::new(
        Box::new(LocalBackend {
            session: Some(s),
            name: Some("Test Books".into()),
        }),
        iso_config(),
    );
    let mut h = harness(app);
    h.state_mut().set_today("2026-10-01");
    h.run();
    (h, dir)
}

fn bank(ids: &[&str]) -> String {
    let all = [
        ("t1", 6, "Alpha"),
        ("t2", 5, "Bravo"),
        ("t3", 4, "Charlie"),
        ("t4", 3, "Delta"),
        ("t5", 2, "Echo"),
    ];
    let txns: Vec<Value> = all
        .iter()
        .filter(|(id, ..)| ids.contains(id))
        .map(|(id, ago, payee)| {
            json!({"id": id, "posted": OCT1 - ago * DAY, "amount": "-10.00",
                   "description": payee})
        })
        .collect();
    json!({"errlist": [], "connections": [{"conn_id": "c1", "name": "First Bank"}],
        "accounts": [{"id": "a1", "name": "Everyday", "conn_id": "c1", "currency": "USD",
            "balance": "1200.50", "balance-date": OCT1, "transactions": txns}]})
    .to_string()
}

/// Two overlapping syncs of one bank connection: their batches' ids.
fn two_batches() -> (H, tempfile::TempDir, String, String) {
    let fake = FakeSimplefin::new(&bank(&["t1", "t2", "t3"]));
    let (mut h, d) = app_with(Arc::new(fake.clone()));
    let c = cmd(
        &mut h,
        "connect.add",
        json!({"setup_input": FakeSimplefin::token("r44"), "label": "My bank", "confirm": true}),
    );
    cmd(
        &mut h,
        "connect.link_account",
        json!({"connection": c["id"], "remote_account": "a1", "account": "Assets:Checking",
               "sync_from": "2026-09-01"}),
    );
    let sync = |h: &mut H| {
        let out = cmd(h, "connect.sync", json!({"now": true}));
        out["connections"][0]["batch"].as_str().unwrap().to_owned()
    };
    let a = sync(&mut h);
    fake.set_accounts(&bank(&["t3", "t4", "t5"]));
    let b = sync(&mut h);
    (h, d, a, b)
}

fn home(h: &mut H) {
    h.state_mut().open_view_spec("home");
    h.run_steps(3);
}

/// Tests 241, 243 and 244: after the first of two overlapping batches is added, the
/// second opens as its own review, with what it really has left; then nothing.
#[test]
fn t241_t243_t244_each_batch_shows_itself() {
    let (mut h, _d, _, b) = two_batches();
    home(&mut h);
    assert!(
        has(&h, "SimpleFIN: 5 new transactions to review"),
        "{:?}",
        labels_containing(&h, "")
    );
    assert_eq!(
        h.query_all_by_label_contains("to review").count(),
        1,
        "{:?}",
        labels_containing(&h, "to review")
    );
    click(&mut h, "SimpleFIN: 5 new transactions to review");
    assert!(
        has(&h, "Row 1 Alpha: New"),
        "{:?}",
        labels_containing(&h, "Row")
    );
    click(&mut h, "Add to books");
    assert!(has_contains(&h, "Added to books: 3 new"));
    assert!(
        has(&h, "2 more transactions to review"),
        "{:?}",
        labels_containing(&h, "")
    );
    // From Attention: the second's own rows, not the first's result.
    home(&mut h);
    click(&mut h, "SimpleFIN: 2 new transactions to review");
    assert!(!has_contains(&h, "Added to books"));
    assert!(has(&h, "Row 1 Charlie: Already imported"));
    assert!(has(&h, "Row 2 Delta: New"));
    assert!(!disabled(&h, "Add to books"));
    let got = cmd(&mut h, "import.get", json!({"batch": b}));
    assert_eq!(got["stale"], false);
    click(&mut h, "Add to books");
    assert!(has_contains(&h, "Added to books: 2 new"));
    assert!(!has_contains(&h, "more transaction"));
    home(&mut h);
    assert!(
        !has_contains(&h, "to review"),
        "{:?}",
        labels_containing(&h, "to review")
    );
}

/// Test 243: Review next opens the second batch from the first's result.
#[test]
fn t243_review_next() {
    let (mut h, _d, a, _) = two_batches();
    h.state_mut().open_view_spec(&format!("import:{a}"));
    h.run_steps(3);
    click(&mut h, "Add to books");
    click(&mut h, "Review next");
    assert!(!has_contains(&h, "Added to books"));
    assert!(has(&h, "Row 1 Charlie: Already imported"));
}

/// Revision 44: a batch with everything in the books says so and can be closed.
#[test]
fn r44_everything_already_imported_can_be_closed() {
    let (mut h, _d) = harness_with_chart();
    let qif = b"!Type:Bank\nD10/01/2026\nT-12.00\nPCorner Bakery\n^\n";
    let mut batch = String::new();
    for _ in 0..2 {
        use base64::Engine;
        let content = base64::engine::general_purpose::STANDARD.encode(qif);
        let b = cmd(
            &mut h,
            "import.stage",
            json!({"name": "bakery.qif", "content_base64": content, "account": "Assets:Checking"}),
        );
        batch = b["id"].as_str().unwrap().to_owned();
        if b["rows"][0]["class"] == "new" {
            cmd(&mut h, "import.commit", json!({"batch": batch}));
        }
    }
    h.state_mut().open_view_spec(&format!("import:{batch}"));
    h.run_steps(3);
    assert!(
        has(&h, "Everything here is already in your books"),
        "{:?}",
        labels_containing(&h, "")
    );
    click(&mut h, "Close this import");
    let got = cmd(&mut h, "import.get", json!({"batch": batch}));
    assert_eq!(got["status"], "discarded");
}

/// An OFX card or bank statement with one row and a closing balance.
fn statement(card: bool, id: &str, amount: &str, balance: &str, date: &str) -> Vec<u8> {
    let rows = format!(
        "<BANKTRANLIST><DTSTART>{date}<DTEND>{date}<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>{date}\
         <TRNAMT>{amount}<FITID>{id}<NAME>Shop {id}</STMTTRN></BANKTRANLIST>\
         <LEDGERBAL><BALAMT>{balance}<DTASOF>{date}</LEDGERBAL>"
    );
    let body = if card {
        format!(
            "<CREDITCARDMSGSRSV1><CCSTMTTRNRS><CCSTMTRS><CURDEF>USD<CCACCTFROM><ACCTID>4111\
             </CCACCTFROM>{rows}</CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1>"
        )
    } else {
        format!(
            "<BANKMSGSRSV1><STMTTRNRS><STMTRS><CURDEF>USD<BANKACCTFROM><BANKID>1<ACCTID>6789\
             <ACCTTYPE>CHECKING</BANKACCTFROM>{rows}</STMTRS></STMTTRNRS></BANKMSGSRSV1>"
        )
    };
    format!("OFXHEADER:100\nDATA:OFXSGML\nVERSION:102\n\n<OFX>{body}</OFX>").into_bytes()
}

fn stage(h: &mut H, name: &str, bytes: &[u8], account: &str) -> String {
    use base64::Engine;
    let content = base64::engine::general_purpose::STANDARD.encode(bytes);
    let b = cmd(
        h,
        "import.stage",
        json!({"name": name, "content_base64": content, "account": account}),
    );
    b["id"].as_str().unwrap().to_owned()
}

/// Test 242: opening the second batch shows its own account in the picker.
#[test]
fn t242_each_batch_has_its_own_account() {
    let (mut h, _d) = harness_with_chart();
    let a = stage(
        &mut h,
        "bank.ofx",
        &statement(false, "b1", "-5.00", "95.00", "20261005"),
        "Assets:Checking",
    );
    let b = stage(
        &mut h,
        "card.ofx",
        &statement(true, "c1", "-5.00", "-5.00", "20261005"),
        "Liabilities:Visa",
    );
    let picked = |h: &mut H, batch: &str| {
        h.state_mut().open_view_spec(&format!("import:{batch}"));
        h.run_steps(3);
        value(h, "Account for section 1")
    };
    assert_eq!(picked(&mut h, &a), "Assets:Checking");
    assert_eq!(picked(&mut h, &b), "Liabilities:Visa");
}

/// Tests 245 and 246: a card's offer shows what is owed without a minus sign, and
/// with a reconciliation open the button continues it.
#[test]
fn t245_t246_offers_and_continue() {
    let (mut h, _d) = harness_with_chart();
    let batch = stage(
        &mut h,
        "card.ofx",
        &statement(true, "c1", "-927.36", "-927.36", "20261005"),
        "Liabilities:Visa",
    );
    h.state_mut().open_view_spec(&format!("import:{batch}"));
    h.run_steps(3);
    click(&mut h, "Add to books");
    assert!(
        has(
            &h,
            "Liabilities:Visa — statement balance 927.36 on 2026-10-05"
        ),
        "{:?}",
        labels_containing(&h, "statement balance")
    );
    click(&mut h, "Reconcile Liabilities:Visa now");
    assert!(has(&h, "Statement balance 927.36"));
    h.state_mut().open_view_spec(&format!("import:{batch}"));
    h.run_steps(3);
    assert!(!has(&h, "Reconcile Liabilities:Visa now"));
    click(&mut h, "Continue reconciling Liabilities:Visa");
    assert!(has(&h, "Statement balance 927.36"));
    assert!(
        h.state()
            .message_for_tests()
            .is_none_or(|(_, error)| !error),
        "no error: {:?}",
        h.state().message_for_tests()
    );
}

/// Test 247: both hints show with their buttons, and go at difference zero.
#[test]
fn t247_hints() {
    let (mut h, _d) = harness_with_chart();
    let first = stage(
        &mut h,
        "card.ofx",
        &statement(true, "c1", "-20.00", "-120.00", "20261005"),
        "Liabilities:Visa",
    );
    cmd(&mut h, "import.commit", json!({"batch": first}));
    let waiting = stage(
        &mut h,
        "more.ofx",
        &statement(true, "c2", "-5.00", "-125.00", "20261004"),
        "Liabilities:Visa",
    );
    cmd(
        &mut h,
        "reconcile.start",
        json!({"account": "Liabilities:Visa", "statement_date": "2026-10-05", "statement_balance": "120.00"}),
    );
    let open = |h: &mut H| {
        h.state_mut().open_view_spec("reconcile:Liabilities:Visa");
        h.run_steps(3);
    };
    open(&mut h);
    assert!(
        has(&h, "This account has no opening balance."),
        "{:?}",
        labels_containing(&h, "")
    );
    assert!(has(&h, "1 transaction up to this date waits for review."));
    click(&mut h, "Review");
    assert!(has(&h, "Row 1 Shop c2: New"));
    open(&mut h);
    click(&mut h, "Set opening balance…");
    assert!(
        has_contains(&h, "Opening balance"),
        "{:?}",
        labels_containing(&h, "pening")
    );
    let _ = waiting;
    // The same account balanced: no hints.
    cmd(
        &mut h,
        "reconcile.cancel",
        json!({"account": "Liabilities:Visa"}),
    );
    cmd(
        &mut h,
        "reconcile.start",
        json!({"account": "Liabilities:Visa", "statement_date": "2026-10-05", "statement_balance": "20.00"}),
    );
    home(&mut h);
    open(&mut h);
    assert!(has(&h, "Balanced"), "{:?}", labels_containing(&h, ""));
    assert!(!has(&h, "This account has no opening balance."));
    assert!(!has_contains(&h, "for review."));
}

// ----- Activity --------------------------------------------------------------------

/// A brokerage connection whose only activity is an adjustment of −12.34, synced.
fn brokerage() -> (H, tempfile::TempDir, String) {
    brokerage_with(vec![
        serde_json::from_str(
            r#"{"id": "x1", "type": "ADJUSTMENT", "trade_date": "2026-09-05T00:00:00.000Z",
                "units": 0, "price": 0, "amount": -12.34, "fee": 0, "currency": {"code": "USD"},
                "description": "ADR fee", "option_symbol": null, "symbol": null}"#,
        )
        .unwrap(),
    ])
}

/// A brokerage connection with these activities, synced: its batch.
fn brokerage_with(acts: Vec<Value>) -> (H, tempfile::TempDir, String) {
    let (mut h, d) = brokerage_linked(acts);
    let batch = sync_batch(&mut h);
    (h, d, batch)
}

fn sync_batch(h: &mut H) -> String {
    let out = cmd(h, "connect.sync", json!({"now": true}));
    out["connections"][0]["batch"]
        .as_str()
        .unwrap_or_else(|| panic!("{out}"))
        .to_owned()
}

fn brokerage_linked(acts: Vec<Value>) -> (H, tempfile::TempDir) {
    let fake = FakeSnaptrade::standard();
    fake.with(|s| s.activities.insert("acct-1".into(), acts));
    let (mut h, d) = app_with(Arc::new(fake));
    let c = cmd(
        &mut h,
        "connect.add",
        json!({"provider": "snaptrade", "client_id": "TESTCLIENT", "consumer_key": "test-consumer-key", "label": "Brokerages"}),
    );
    cmd(
        &mut h,
        "connect.link_account",
        json!({"connection": c["id"], "remote_account": "acct-1", "account": "Assets:Brokerage"}),
    );
    (h, d)
}

fn activity(h: &mut H) {
    h.state_mut().open_view_spec("register:Assets:Brokerage");
    h.run_steps(3);
    click(h, "Activity");
}

fn transfer(h: &mut H, date: &str, amount: &str) -> String {
    cmd(
        h,
        "txn.create",
        json!({"date": date, "payee": "Broker", "splits": [
            {"account": "Assets:Brokerage", "value": format!("-{amount}")},
            {"account": "Expenses:Groceries", "value": amount}]}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Test 248: a cash row opens its form; Void, Restore and Delete are in the menu.
#[test]
fn t248_cash_rows_are_managed() {
    let (mut h, _d, _) = brokerage();
    let txn = transfer(&mut h, "2026-09-10", "25.00");
    activity(&mut h);
    click(&mut h, "Cash and transfers");
    h.get_by_label_contains("Activity 2026-09-10").click();
    h.run();
    assert!(
        has(&h, "Edit transaction"),
        "{:?}",
        labels_containing(&h, "")
    );
    assert_eq!(value(&h, "Category or account"), "Expenses:Groceries");
    click(&mut h, "Category or account");
    type_into(&mut h, "Search categories and accounts", "trav");
    click(&mut h, "Expenses:Travel");
    click(&mut h, "Save");
    assert!(
        !has(&h, "Edit transaction"),
        "{:?}",
        labels_containing(&h, "")
    );
    let t = cmd(&mut h, "txn.get", json!({"id": txn}));
    assert!(t.to_string().contains("Expenses:Travel"), "{t}");
    assert_eq!(t["payee"], "Broker");

    let menu = |h: &mut H, entry: &str| {
        let name = labels_containing(h, "Actions for 2026-09-10")
            .first()
            .cloned()
            .unwrap();
        click(h, &name);
        h.get_by_role_and_label(Role::Button, entry).click();
        h.run();
    };
    menu(&mut h, "Void…");
    let status = |h: &mut H| cmd(h, "txn.get", json!({"id": txn}))["status"].clone();
    assert_eq!(status(&mut h), "posted", "asked first");
    h.get_by_role_and_label(Role::Button, "Void transaction")
        .click();
    h.run();
    assert_eq!(status(&mut h), "voided");
    menu(&mut h, "Restore");
    assert_eq!(status(&mut h), "posted");
    menu(&mut h, "Delete…");
    h.get_by_role_and_label(Role::Button, "Delete transaction")
        .click();
    h.run();
    let all = cmd(&mut h, "txn.list", json!({"include_voided": true}));
    assert!(!all.to_string().contains(&txn));
}

/// Test 249: from Attention to Not recorded, and recorded as a fee.
#[test]
fn t249_not_recorded_becomes_a_fee() {
    let (mut h, _d, batch) = brokerage();
    cmd(&mut h, "import.commit", json!({"batch": batch}));
    home(&mut h);
    click(
        &mut h,
        "Assets:Brokerage: 1 brokerage transaction not recorded",
    );
    assert!(
        has(&h, "Not recorded (1)"),
        "{:?}",
        labels_containing(&h, "")
    );
    assert!(has(&h, "Unknown activity: ADJUSTMENT"));
    click(&mut h, "Record 2026-09-05 -12.34 as…");
    h.get_by_role_and_label(Role::Button, "Fee").click();
    h.run();
    assert!(has(&h, "Record a fee"), "{:?}", labels_containing(&h, ""));
    assert_eq!(value(&h, "Amount field"), "12.34");
    click(&mut h, "Save");
    assert!(!has(&h, "Record a fee"), "{:?}", labels_containing(&h, ""));
    assert!(!has_contains(&h, "Not recorded ("));
    click(&mut h, "Income and fees");
    assert!(
        has_contains(&h, "Activity 2026-09-05 Fee"),
        "{:?}",
        labels_containing(&h, "Activity")
    );
}

/// Ignore and Bring back, It's already entered…, and the same actions on the import
/// review's "Not supported" rows.
#[test]
fn r44_ignore_link_and_import_review() {
    let (mut h, _d, batch) = brokerage();
    let txn = transfer(&mut h, "2026-09-05", "12.34");
    h.state_mut().open_view_spec(&format!("import:{batch}"));
    h.run_steps(3);
    assert!(
        has(&h, "Not supported: 1"),
        "{:?}",
        labels_containing(&h, "")
    );
    click(&mut h, "Ignore 2026-09-05 -12.34");
    assert!(has(&h, "Bring back 2026-09-05 -12.34"));
    activity(&mut h);
    click(&mut h, "Not recorded (0)");
    click(&mut h, "Show ignored");
    click(&mut h, "Bring back 2026-09-05 -12.34");
    click(&mut h, "Show ignored");
    click(&mut h, "2026-09-05 -12.34 is already entered…");
    h.get_by_label_contains("2026-09-05  Broker").click();
    h.run();
    click(&mut h, "Use this transaction");
    assert!(!has_contains(&h, "Not recorded ("));
    let t = cmd(&mut h, "txn.get", json!({"id": txn}));
    assert!(t.to_string().contains("x1"), "{t}");
}

// ----- connectivity-brokerage.md revision 5: options in the import review -----------------

fn stock(ticker: &str) -> Value {
    json!({"id": ticker, "symbol": ticker, "raw_symbol": ticker, "description": format!("{ticker} Inc"),
           "currency": {"code": "USD"}, "type": {"code": "cs", "description": "Common Stock"}})
}

/// An activity with `v` as units, price, amount and fee, of XYZ or of its 50 put.
fn trade(id: &str, kind: &str, side: &str, date: &str, v: [&str; 4], option: bool) -> Value {
    let mut a: Value = serde_json::from_str(&format!(
        r#"{{"id": "{id}", "type": "{kind}", "option_type": "{side}", "trade_date": "{date}T00:00:00.000Z",
            "units": {}, "price": {}, "amount": {}, "fee": {}, "currency": {{"code": "USD"}},
            "description": "{id} {kind}", "option_symbol": null, "symbol": null}}"#,
        v[0], v[1], v[2], v[3]
    ))
    .unwrap();
    if option {
        a["option_symbol"] = json!({"id": "o1", "ticker": "XYZ   261218P00050000", "option_type": "PUT",
            "strike_price": 50, "expiration_date": "2026-12-18", "is_mini_option": false,
            "underlying_symbol": stock("XYZ")});
    } else {
        a["symbol"] = stock("XYZ");
    }
    a
}

fn written() -> Value {
    let v = ["-1", "2.00", "199.35", "0.65"];
    trade("p1", "SELL", "SELL_TO_OPEN", "2026-09-02", v, true)
}

fn assignment() -> Value {
    let v = ["1", "0", "0", "0"];
    trade("e1", "OPTIONASSIGNMENT", "", "2026-09-18", v, true)
}

fn purchase() -> Value {
    let v = ["100", "50.00", "-5000.00", "0"];
    trade("t1", "BUY", "", "2026-09-19", v, false)
}

fn review(h: &mut H, batch: &str) {
    h.state_mut().open_view_spec(&format!("import:{batch}"));
    h.run_steps(3);
}

#[test]
fn options_rev5_an_assignment_is_one_row() {
    let (mut h, _d, batch) = brokerage_with(vec![written(), assignment(), purchase()]);
    review(&mut h, &batch);
    let rows = labels_containing(&h, "Investment row");
    assert!(
        rows.iter()
            .any(|r| r.contains("Sell to open XYZ 261218 P50")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r.contains("Assigned 100 sh. XYZ at 50 5,000.00: New")),
        "{rows:?}"
    );
    assert!(!rows.iter().any(|r| r.contains(": Buy")), "{rows:?}");
    assert!(has(&h, "New option"), "{:?}", labels_containing(&h, "New"));
    cmd(&mut h, "import.commit", json!({"batch": batch}));
    let b = cmd(
        &mut h,
        "account.balance",
        json!({"account": "Assets:Brokerage:XYZ"}),
    );
    assert_eq!(b["value"], "4800.65", "{b}");
}

#[test]
fn options_rev5_contracts_moved_in_first() {
    let v = ["1", "0.50", "-50.65", "0.65"];
    let cover = trade("c1", "BUY", "BUY_TO_CLOSE", "2026-09-10", v, true);
    let (mut h, _d, batch) = brokerage_with(vec![cover]);
    review(&mut h, &batch);
    click(&mut h, "Move contracts in first… (1 contract)");
    assert!(
        has(&h, "Premium received"),
        "{:?}",
        labels_containing(&h, "")
    );
    type_into(&mut h, "Premium received", "199.35");
    click(&mut h, "Save");
    assert!(
        has(&h, "Move contracts in first: accepted (change…)"),
        "{:?}",
        labels_containing(&h, "")
    );
    cmd(&mut h, "import.commit", json!({"batch": batch}));
    let b = cmd(
        &mut h,
        "account.balance",
        json!({"account": "Assets:Brokerage"}),
    );
    // Only what the purchase cost: the premium came in before.
    assert_eq!(b["display"]["USD"], "-50.65", "{b}");
}

#[test]
fn options_rev5_replace_and_already_entered() {
    let (mut h, _d) = brokerage_linked(vec![written(), assignment(), purchase()]);
    for (c, a) in [
        (
            "security.create",
            json!({"kind": "option", "underlying": "XYZ", "right": "put", "strike": "50",
                   "expiration": "2026-12-18"}),
        ),
        (
            "inv.option_write",
            json!({"account": "Assets:Brokerage", "security": "XYZ 261218 P50", "date": "2026-09-02",
                   "quantity": "1", "price": "2.00"}),
        ),
        (
            "inv.buy",
            json!({"account": "Assets:Brokerage", "security": "XYZ", "date": "2026-09-19",
                   "quantity": "100", "price": "50.00"}),
        ),
    ] {
        cmd(&mut h, c, a);
    }
    let batch = sync_batch(&mut h);
    review(&mut h, &batch);
    click(&mut h, "It's already entered…");
    assert!(!has(&h, "It's already entered…"));
    click(&mut h, "Replace the share trade");
    assert!(
        has(&h, "Replace the share trade: accepted"),
        "{:?}",
        labels_containing(&h, "")
    );
    cmd(&mut h, "import.commit", json!({"batch": batch}));
    let b = cmd(
        &mut h,
        "account.balance",
        json!({"account": "Assets:Brokerage:XYZ"}),
    );
    assert_eq!(b["display"]["XYZ"], "100", "{b}");
    assert_eq!(b["value"], "4800.00", "{b}");
}

// ----- investments-cds.md part C in the window ---------------------------------------

const HARBOR: &str = "HARBOR BANK 4.35%27CD FDIC INS DUE 04/15/27US";

/// A purchase of the Test CD: units, price and amount as the feed sends them.
fn cd_bought(units: &str, price: &str, amount: &str) -> Value {
    serde_json::from_str(&format!(
        r#"{{"id": "cd1", "type": "BUY", "trade_date": "2026-09-16T00:00:00.000Z",
            "units": {units}, "price": {price}, "amount": {amount}, "fee": 0,
            "currency": {{"code": "USD"}}, "description": "BUY {HARBOR}", "option_symbol": null,
            "symbol": {{"id": "s-cd", "symbol": "12345AB13", "raw_symbol": "12345AB13",
                "description": "{HARBOR}", "currency": {{"code": "USD"}}, "type": null}}}}"#
    ))
    .unwrap()
}

fn cd_position() -> Value {
    serde_json::from_str(&format!(
        r#"{{"instrument": {{"kind": "bond", "symbol": "12345AB13", "raw_symbol": "12345AB13",
            "description": "{HARBOR}", "currency": "USD"}}, "units": 25000, "price": 98.50,
            "cost_basis": 99.20, "currency": "USD", "cash_equivalent": false}}"#
    ))
    .unwrap()
}

fn cd_feed(act: Vec<Value>) -> (H, tempfile::TempDir) {
    let fake = FakeSnaptrade::standard();
    fake.with(|s| {
        s.activities.insert("acct-1".into(), act);
        s.positions.insert("acct-1".into(), vec![cd_position()]);
        s.balances.insert("acct-1".into(), Vec::new());
    });
    let (mut h, d) = app_with(Arc::new(fake));
    let c = cmd(
        &mut h,
        "connect.add",
        json!({"provider": "snaptrade", "client_id": "TESTCLIENT", "consumer_key": "test-consumer-key", "label": "Brokerages"}),
    );
    cmd(
        &mut h,
        "connect.link_account",
        json!({"connection": c["id"], "remote_account": "acct-1", "account": "Assets:Brokerage"}),
    );
    (h, d)
}

/// The review of a CD whose units can't be read: its rate and maturity come from the
/// description, and the face amount and price are asked for.
#[test]
fn cds_review_asks_for_the_face_amount() {
    let (mut h, _d) = cd_feed(vec![cd_bought("25000", "99.20", "-1.00")]);
    let batch = sync_batch(&mut h);
    review(&mut h, &batch);
    let all = labels_containing(&h, "");
    assert!(has(&h, "from the description"), "{all:?}");
    let sec = cmd(&mut h, "import.get", json!({"batch": batch}));
    let key = sec["sections"][0]["securities"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(value(&h, &format!("Rate for {key}")), "4.35");
    assert_eq!(value(&h, &format!("Maturity for {key}")), "2027-04-15");
    click(&mut h, "Enter face amount…");
    type_into(&mut h, "Row face amount", "25,000");
    type_into(&mut h, "Row price", "99.20");
    click(&mut h, "Save");
    h.run_steps(2);
    assert!(!has(&h, "Enter face amount"), "the dialog closed");
    cmd(&mut h, "import.commit", json!({"batch": batch}));
    let s = cmd(&mut h, "security.get", json!({"security": "12345AB13"}));
    assert_eq!(s["kind"], "cd", "{s}");
    assert_eq!(s["cd"]["maturity"], "2027-04-15", "{s}");
}

/// A CD recorded as Stock: the line on Home opens Edit security filled in, with what to
/// correct first.
#[test]
fn cds_recorded_as_stock_opens_edit_security() {
    let (mut h, _d) = cd_feed(Vec::new());
    cmd(
        &mut h,
        "security.create",
        json!({"symbol": "12345AB13", "name": "Harbor CD", "kind": "stock"}),
    );
    cmd(
        &mut h,
        "inv.buy",
        json!({"account": "Assets:Brokerage", "security": "12345AB13", "date": "2026-09-16",
               "quantity": "25", "amount": "24800.00"}),
    );
    cmd(&mut h, "connect.sync", json!({"now": true}));
    h.state_mut().open_view_spec("home");
    h.run_steps(3);
    let label = "Harbor CD looks like a CD but is recorded as Stock";
    assert!(has_contains(&h, label), "{:?}", labels_containing(&h, ""));
    click(&mut h, label);
    h.run_steps(2);
    assert_eq!(value(&h, "CD rate"), "4.35");
    assert_eq!(value(&h, "CD maturity"), "2027-04-15");
    assert!(has_contains(&h, "suggest a face amount of 25,000"));
    click(&mut h, "Save security");
    h.run_steps(2);
    let s = cmd(&mut h, "security.get", json!({"security": "12345AB13"}));
    assert_eq!(s["kind"], "cd", "{s}");
}

/// An activity of a type MoneyKeep doesn't know, on a CD's maturity date: recording the
/// redemption is offered first and opens filled in (C5).
#[test]
fn cds_activity_at_maturity_offers_the_redemption() {
    let mut a = cd_bought("-25000", "0", "25000.00");
    a["type"] = json!("MATURITY");
    let (mut h, _d) = cd_feed(vec![a]);
    cmd(
        &mut h,
        "security.create",
        json!({"symbol": "12345AB13", "name": "Harbor CD", "kind": "cd",
               "coupon_rate": "4.35", "maturity": "2026-09-16"}),
    );
    cmd(
        &mut h,
        "inv.bond_buy",
        json!({"account": "Assets:Brokerage", "security": "12345AB13", "date": "2026-03-16",
               "units": "25000", "price": "99.20"}),
    );
    cmd(&mut h, "connect.sync", json!({"now": true}));
    activity(&mut h);
    click(&mut h, "Not recorded (1)");
    let all = labels_containing(&h, "");
    let record = all
        .iter()
        .find(|l| l.starts_with("Record ") && l.ends_with(" as…"))
        .unwrap_or_else(|| panic!("{all:?}"))
        .clone();
    click(&mut h, &record);
    click(&mut h, "Matured: record the redemption");
    h.run_steps(2);
    assert_eq!(value(&h, "Face amount field"), "25,000");
    assert_eq!(value(&h, "Date field"), "2026-09-16");
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(2);
    let b = cmd(
        &mut h,
        "account.balance",
        json!({"account": "Assets:Brokerage:12345AB13"}),
    );
    assert_eq!(b["value"], "0.00", "{b}");
    let left = cmd(
        &mut h,
        "inv.unrecorded",
        json!({"account": "Assets:Brokerage"}),
    );
    assert!(!left.to_string().contains("MATURITY"), "{left}");
}
