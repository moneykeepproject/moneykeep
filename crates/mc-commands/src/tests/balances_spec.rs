//! ledger-balances.md acceptance tests (AT-n). AT-5 is in `props.rs`.

use super::*;

fn opened(b: &mut Book) -> String {
    b.standard();
    b.transfer(
        "2026-07-01",
        "Assets:Checking",
        "Opening Balances",
        "1000.00",
    );
    b.transfer(
        "2026-07-10",
        "Expenses:Groceries",
        "Assets:Checking",
        "50.00",
    )
}

#[test]
fn at1_balances_and_trial_balance() {
    let mut b = Book::new();
    opened(&mut b);
    assert_eq!(b.shown("Assets:Checking", "USD"), "950");
    assert_eq!(b.shown("Expenses:Groceries", "USD"), "50");
    assert_eq!(b.shown("Opening Balances", "USD"), "1000");
    let ob = b.run("account.balance", json!({"account": "Opening Balances"}));
    assert_eq!(ob["raw"]["USD"], "-1000");
    let tb = b.run("report.trial_balance", json!({}));
    assert_eq!(tb["balanced"], true);
    assert_eq!(tb["value_totals"], json!({"USD": "0"}));
    assert_eq!(tb["accounts"].as_array().unwrap().len(), 3);
    assert_eq!(tb["equation"]["holds"], true);
    assert_eq!(tb["equation"]["assets"], "950");
}

#[test]
fn at2_as_of_day_before() {
    let mut b = Book::new();
    opened(&mut b);
    let bal = b.run(
        "account.balance",
        json!({"account": "Assets:Checking", "as_of": "2026-07-09"}),
    );
    assert_eq!(bal["display"]["USD"], "1000");
    let before_all = b.run(
        "account.balance",
        json!({"account": "Assets:Checking", "as_of": "2026-06-30"}),
    );
    assert_eq!(before_all["display"], json!({}));
    assert_eq!(before_all["shown"], json!({"USD": "0"}));
    let tb = b.run("report.trial_balance", json!({"as_of": "2026-07-09"}));
    assert_eq!(tb["accounts"].as_array().unwrap().len(), 2);
}

#[test]
fn at3_voiding_restores() {
    let mut b = Book::new();
    let purchase = opened(&mut b);
    b.run("txn.void", json!({"id": purchase}));
    assert_eq!(b.shown("Assets:Checking", "USD"), "1000");
}

#[test]
fn at4_cleared_basis() {
    let mut b = Book::new();
    let purchase = opened(&mut b);
    // Clear the purchase's Checking split only.
    let t = b.run("txn.get", json!({"id": purchase}));
    let idx = t["splits"]
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["account_name"] == "Assets:Checking")
        .unwrap();
    b.run(
        "txn.set_reconcile",
        json!({"splits": [{"id": purchase, "split": idx, "state": "c"}]}),
    );
    let cleared = b.run(
        "account.balance",
        json!({"account": "Assets:Checking", "basis": "cleared"}),
    );
    assert_eq!(cleared["display"]["USD"], "-50");
    let rec = b.run(
        "account.balance",
        json!({"account": "Assets:Checking", "basis": "reconciled"}),
    );
    assert_eq!(rec["display"], json!({}));
    let all = b.run("account.balance", json!({"account": "Assets:Checking"}));
    assert_eq!(all["display"]["USD"], "950");
}

#[test]
fn include_children_rolls_up() {
    let mut b = Book::new();
    opened(&mut b);
    let parent = b.run(
        "account.balance",
        json!({"account": "Assets", "include_children": true}),
    );
    assert_eq!(parent["display"]["USD"], "950");
    let alone = b.run("account.balance", json!({"account": "Assets"}));
    assert_eq!(alone["display"], json!({}));
}
