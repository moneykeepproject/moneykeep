//! retirement-accounts.md RA17: the Tax summary's Retirement accounts section, its
//! Check these accounts row, and the switch in New account and Edit account.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_ui::View;
use mk_views::testing::{Harness, Role};
use serde_json::json;

const NOTE: &str = "Interest, dividends and gains stay out of your tax figures. Withdrawals are listed in the Tax summary.";
const SWITCH: &str = "Retirement account (IRA, 401(k), Roth and similar)";

fn choose(h: &mut Harness, combo: &str, option: &str) {
    click(h, combo);
    h.get_by_role_and_label(Role::Button, option).click();
    h.run();
}

#[test]
fn retirement_ra17_tax_summary_check_row_opens_edit_account() {
    let (app, _book) = new_book_app();
    let mut h = harness(app);
    h.state_mut().set_today("2026-11-04");
    cmd(&mut h, "module.enable", json!({"module": "investments"}));
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Traditional IRA", "type": "asset", "subtype": "brokerage"}),
    );
    cmd(
        &mut h,
        "inv.interest",
        json!({"account": "Traditional IRA", "date": "2025-03-02", "amount": "12.34"}),
    );
    cmd(
        &mut h,
        "account.update",
        json!({"account": "Interest", "tax_line": "1040 L2b"}),
    );
    h.state_mut().navigate(View::Reports);
    h.run();
    click(&mut h, "Tax summary");
    assert!(has(&h, "Total 1040 L2b"));
    assert!(has(&h, "Check these accounts"));
    assert!(!has(&h, "Left out of the figures above"));
    // The row opens Edit account.
    click(&mut h, "Traditional IRA");
    assert!(has(&h, "Edit account"));
    assert!(has(&h, NOTE));
    click(&mut h, SWITCH);
    click(&mut h, "Save");
    assert_eq!(
        cmd(&mut h, "account.get", json!({"account": "Traditional IRA"}))["retirement"],
        true
    );
    h.state_mut().navigate(View::Reports);
    h.run();
    assert!(has(&h, "Left out of the figures above"));
    assert!(!has(&h, "Total 1040 L2b"));
    assert!(!has(&h, "Check these accounts"));
}

#[test]
fn retirement_new_account_dialog_has_the_switch() {
    let (app, _book) = new_book_app();
    let mut h = harness(app);
    h.state_mut().navigate(View::Accounts);
    h.run();
    click(&mut h, "New account…");
    assert!(!has(&h, SWITCH), "bank accounts have no switch");
    type_into(&mut h, "Account name", "Rollover");
    choose(&mut h, "Account kind", "Brokerage account");
    assert!(has(&h, NOTE));
    click(&mut h, SWITCH);
    click(&mut h, "Create account");
    assert_eq!(
        cmd(&mut h, "account.get", json!({"account": "Rollover"}))["retirement"],
        true
    );
}
