//! investments-options-bonds-crypto.md in the desktop window: the brokerage view's
//! Option…, Bond… and Crypto… forms (plain questions, preview of the transaction and
//! gain), the expired-option dialog from Home → Attention and the holdings Details.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_views::testing::Role;
use serde_json::json;

type H = mk_views::testing::Harness;

fn book() -> (H, TestBook) {
    let (mut h, b) = harness_with_chart();
    h.state_mut().set_today("2026-11-06");
    cmd(&mut h, "module.enable", json!({"module": "investments"}));
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Brokerage", "type": "asset", "subtype": "brokerage", "parent": "Assets"}),
    );
    cmd(
        &mut h,
        "txn.create",
        json!({"date": "2026-01-02", "splits": [
            {"account": "Assets:Brokerage", "value": "10000.00"},
            {"account": "Assets:Checking", "value": "-10000.00"}]}),
    );
    cmd(
        &mut h,
        "security.create",
        json!({"kind": "option", "underlying": "XYZ", "right": "put", "strike": "50",
               "expiration": "2026-12-18"}),
    );
    h.run();
    (h, b)
}

/// The Option… form writes a put in plain words, with the preview before saving.
#[test]
fn option_form_writes_a_put_with_preview() {
    let (mut h, _b) = book();
    open_register(&mut h, "Assets:Brokerage");
    click(&mut h, "More…");
    click(&mut h, "Option…");
    click(&mut h, "What happened");
    click(&mut h, "I sold contracts");
    assert!(has(&h, "Opening: I wrote them (sell to open)"));
    click(&mut h, "Opening: I wrote them (sell to open)");
    click(&mut h, "Option field");
    click(&mut h, "XYZ Dec 18 2026 50 Put");
    type_into(&mut h, "Contracts field", "1");
    type_into(&mut h, "Price per share field", "2.00");
    type_into(&mut h, "Commission field", "0.65");
    h.run();
    assert!(
        has(&h, "This will record"),
        "{:?}",
        labels_containing(&h, "")
    );
    assert!(has_contains(&h, "Preview: Assets:Brokerage 199.35"));
    assert!(has(&h, "-199.35"));
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(2);
    let lots = cmd(
        &mut h,
        "inv.lots",
        json!({"account": "Assets:Brokerage", "security": "XYZ 261218 P50",
               "as_of": "2026-11-06"}),
    );
    assert_eq!(lots["lots"][0]["quantity"], "-1");
    assert_eq!(lots["lots"][0]["premium"], "199.35");
    // Holdings show the terms, a written position and its value as a liability.
    h.run_steps(2);
    assert!(has(&h, "Details"), "{:?}", labels_containing(&h, ""));
    assert!(has_contains(&h, "42 days left · written"));
}

/// Home → Attention: an open option past its expiration opens the dialog; Expired
/// worthless records `inv.option_expire` (OP7).
#[test]
fn expired_option_dialog_from_attention() {
    let (mut h, _b) = book();
    cmd(
        &mut h,
        "security.create",
        json!({"kind": "option", "underlying": "XYZ", "right": "call", "strike": "60",
               "expiration": "2026-10-16"}),
    );
    cmd(
        &mut h,
        "inv.option_buy",
        json!({"account": "Assets:Brokerage", "security": "XYZ 261016 C60",
               "date": "2026-03-02", "quantity": "1", "price": "1.50"}),
    );
    h.state_mut().open_view_spec("home");
    h.run_steps(3);
    let label = "XYZ Oct 16 2026 60 Call expired — record what happened";
    assert!(has_contains(&h, label), "{:?}", labels_containing(&h, ""));
    click(&mut h, label);
    h.run_steps(2);
    assert!(has(&h, "An option has expired"));
    assert!(has(&h, "Expired worthless"));
    assert!(has(&h, "Closed earlier (sold or bought back)"));
    assert!(disabled(&h, "Assigned"), "a held option is not assigned");
    assert!(
        has_contains(&h, "loss 150.00"),
        "{:?}",
        labels_containing(&h, "")
    );
    click(&mut h, "Record");
    h.run_steps(2);
    let bal = cmd(
        &mut h,
        "account.balance",
        json!({"account": "Assets:Brokerage:XYZ 261016 C60"}),
    );
    assert_eq!(bal["value"], "0.00");
    h.run_steps(2);
    assert!(!has_contains(&h, label));
}

/// The Bond… form buys with accrued interest and adds coupon reminders.
#[test]
fn bond_form_buys_with_accrued_interest() {
    let (mut h, _b) = book();
    cmd(
        &mut h,
        "security.create",
        json!({"symbol": "T27", "name": "Treasury 4.25% 2027", "kind": "bond",
               "coupon_rate": "4.25", "maturity": "2027-08-15"}),
    );
    open_register(&mut h, "Assets:Brokerage");
    click(&mut h, "More…");
    click(&mut h, "Bond…");
    click(&mut h, "Bond field");
    click(&mut h, "Treasury 4.25% 2027");
    type_into(&mut h, "Bonds field", "5");
    type_into(&mut h, "Price (% of face) field", "98.50");
    type_into(&mut h, "Accrued interest paid field", "42.10");
    type_into(&mut h, "Commission field", "5.00");
    h.run();
    assert!(has(&h, "-4,972.10"), "{:?}", labels_containing(&h, ""));
    assert!(has(&h, "4,930.00"));
    assert!(has(&h, "42.10"));
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(2);
    assert!(
        has_contains(&h, "with 2 coupon reminders"),
        "{:?}",
        labels_containing(&h, "")
    );
    let up = cmd(
        &mut h,
        "schedule.upcoming",
        json!({"today": "2026-11-06", "to": "2028-01-01"}),
    );
    assert_eq!(up["occurrences"].as_array().unwrap().len(), 2);
}
