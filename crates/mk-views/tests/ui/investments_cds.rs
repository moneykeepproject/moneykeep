//! investments-cds.md in the desktop window (CD21, CD22): a CD's details in Edit
//! security and Holdings, and its redemption from Home → Attention.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_ui::View;
use mk_views::testing::{Harness, Role};
use serde_json::json;

fn choose(h: &mut Harness, combo: &str, option: &str) {
    click(h, combo);
    h.get_by_role_and_label(Role::Button, option).click();
    h.run();
}

/// The Test CD: 25,000 face bought at 99.20 on 2026-10-15.
fn book(today: &str) -> (Harness, TestBook) {
    let (mut h, b) = harness_with_chart();
    h.state_mut().set_today(today);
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
            {"account": "Assets:Brokerage", "value": "50000.00"},
            {"account": "Assets:Checking", "value": "-50000.00"}]}),
    );
    cmd(
        &mut h,
        "security.create",
        json!({"symbol": "CD1", "name": "Harbor CD", "kind": "cd", "coupon_rate": "4.35",
               "maturity": "2027-04-15", "payments_per_year": 2}),
    );
    cmd(
        &mut h,
        "inv.bond_buy",
        json!({"account": "Assets:Brokerage", "security": "CD1", "date": "2026-10-15",
               "units": "25000", "price": "99.20"}),
    );
    h.run();
    (h, b)
}

#[test]
fn cd21_details_and_value_it_at() {
    let (mut h, _b) = book("2026-12-24");
    cmd(
        &mut h,
        "price.set",
        json!({"security": "CD1", "date": "2026-12-24", "price": "98.50"}),
    );
    open_register(&mut h, "Assets:Brokerage");
    h.run();
    let all = labels_containing(&h, "");
    assert!(has(&h, "4.35% · face 25,000.00 · 2027-04-15"), "{all:?}");
    assert!(has(&h, "Market 24,625.00 on 2026-12-24"), "{all:?}");
    assert!(has_contains(&h, "market value 24800.00"), "{all:?}");

    h.state_mut().navigate(View::Securities);
    h.run();
    h.get_by_label_contains("Security CD1").click();
    h.run();
    click(&mut h, "Edit…");
    assert_eq!(value(&h, "CD rate"), "4.35");
    assert_eq!(value(&h, "CD maturity"), "2027-04-15");
    assert!(has_contains(&h, "Market price moves with interest rates."));
    choose(&mut h, "Value it at", "Face value");
    click(&mut h, "Save security");
    h.run();
    let s = cmd(&mut h, "security.get", json!({"security": "CD1"}));
    assert_eq!(s["hold_at"], "face", "{s}");
    assert_eq!(s["cd"]["payments_per_year"], 2, "{s}");
    open_register(&mut h, "Assets:Brokerage");
    h.run();
    let all = labels_containing(&h, "");
    assert!(has_contains(&h, "market value 25000.00"), "{all:?}");
    assert!(has(&h, "Market 24,625.00 on 2026-12-24"), "{all:?}");

    cmd(&mut h, "history.undo", json!({}));
    h.run_steps(2);
    assert!(has_contains(&h, "market value 24800.00"));
}

#[test]
fn cd22_redemption_from_attention() {
    let (mut h, _b) = book("2027-04-15");
    h.state_mut().open_view_spec("home");
    h.run_steps(3);
    let label = "Harbor CD matured — record the redemption";
    assert!(has_contains(&h, label), "{:?}", labels_containing(&h, ""));
    click(&mut h, label);
    h.run_steps(2);
    assert_eq!(value(&h, "Face amount field"), "25,000");
    assert_eq!(value(&h, "Price (% of face) field"), "100");
    assert_eq!(value(&h, "Date field"), "2027-04-15");
    assert!(has_contains(&h, "gain 200.00"));
    assert!(has(
        &h,
        "Your tax form may report this as interest. Compare it with your 1099."
    ));
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(3);
    assert!(!has_contains(&h, label));
}

/// The Bond or CD… form creates a CD, asks for its face amount and adds the interest
/// reminders.
#[test]
fn cd_form_buys_a_new_cd_with_reminders() {
    let (mut h, _b) = book("2026-10-16");
    open_register(&mut h, "Assets:Brokerage");
    click(&mut h, "More…");
    click(&mut h, "Bond or CD…");
    click(&mut h, "New…");
    click(&mut h, "CD");
    type_into(&mut h, "Symbol or CUSIP field", "CD2");
    type_into(&mut h, "Bond name", "Second CD");
    type_into(&mut h, "Rate % field", "4");
    type_into(&mut h, "Maturity field", "2027-04-16");
    choose(&mut h, "Interest paid", "Twice a year");
    click(&mut h, "Create");
    h.run();
    type_into(&mut h, "Face amount field", "10,000");
    type_into(&mut h, "Price (% of face) field", "100");
    h.run();
    assert!(
        has(&h, "Add interest reminders"),
        "{:?}",
        labels_containing(&h, "")
    );
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(2);
    assert!(
        has_contains(&h, "CD recorded, with 1 interest reminder."),
        "{:?}",
        labels_containing(&h, "")
    );
}
