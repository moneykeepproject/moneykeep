//! saved-transactions.md on the screens (ST15–ST19): picking a saved transaction in the
//! New transaction pop-up, the split editor, the Saved tab and its form, Save for reuse…
//! and the register's Saved… list, and that they fit and work by keyboard.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_views::testing::{Key, Modifiers, Role, vec2};
use serde_json::{Value, json};

type H = mk_views::testing::Harness;

fn book() -> (H, TestBook) {
    let (app, b) = new_book_app_with(ascending(iso_config()));
    let mut h = harness(app);
    h.set_size(vec2(1280.0, 1100.0));
    for (name, kind, subtype) in [
        ("Checking", "asset", "bank"),
        ("Visa", "liability", "credit-card"),
        ("Mortgage Loan", "liability", "loan"),
        ("Escrow", "asset", "other-asset"),
        ("Mortgage Interest", "expense", ""),
        ("Phone", "expense", ""),
        ("Office Phone", "expense", ""),
        ("Salary", "income", ""),
        ("Federal Tax", "expense", ""),
    ] {
        let mut a = json!({"name": name, "type": kind});
        if !subtype.is_empty() {
            a["subtype"] = json!(subtype);
        }
        cmd(&mut h, "account.create", a);
    }
    h.state_mut().set_today("2027-01-05");
    h.run();
    (h, b)
}

fn mortgage(h: &mut H) -> Value {
    cmd(
        h,
        "saved_txn.create",
        json!({"name": "Mortgage", "payee": "Hometown Mortgage", "account": "Checking",
               "memo": "Monthly payment", "amounts": "fixed", "lines": [
            {"account": "Mortgage Interest", "amount": "900.00"},
            {"account": "Mortgage Loan", "amount": "350.00"},
            {"account": "Escrow", "amount": "200.00"}]}),
    )
}

fn phone(h: &mut H) -> Value {
    cmd(
        h,
        "saved_txn.create",
        json!({"name": "Phone bill", "payee": "Example Telecom", "amounts": "percent", "lines": [
            {"account": "Office Phone", "percent": "60"}, {"account": "Phone", "percent": "40"}]}),
    )
}

fn txns(h: &mut H) -> Vec<Value> {
    cmd(h, "txn.list", json!({})).as_array().unwrap().clone()
}

/// A transaction's splits as "account value", sorted.
fn splits(t: &Value, h: &mut H) -> Vec<String> {
    let t = cmd(h, "txn.get", json!({"id": t["id"]}));
    let mut v: Vec<String> = t["splits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            format!(
                "{} {}",
                s["account_name"].as_str().unwrap(),
                s["value"].as_str().unwrap()
            )
        })
        .collect();
    v.sort();
    v
}

fn retype(h: &mut H, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.get_by_label(label).type_text(text);
    h.run();
}

fn choose(h: &mut H, combo: &str, option: &str) {
    click(h, combo);
    h.get_by_role_and_label(Role::Button, option).click();
    h.run();
}

const M_ROW: &str = "Payee suggestion Hometown Mortgage — saved, 3 lines, 1,450.00";
const T_ROW: &str = "Payee suggestion Example Telecom — saved, 2 lines";

/// New transaction in Checking with the phone bill picked.
fn phone_picked(h: &mut H) {
    open_register(h, "Checking");
    open_new(h);
    type_into(h, "New payee", "exam");
    click(h, T_ROW);
}

fn lines(h: &mut H) -> [String; 2] {
    click(h, "Edit splits…");
    let v = [value(h, "Line 1 amount"), value(h, "Line 2 amount")];
    click(h, "Cancel split");
    v
}

#[test]
fn st15_pick_a_saved_transaction() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    open_register(&mut h, "Checking");
    open_new(&mut h);
    fill_new(
        &mut h,
        &[("date", "2027-01-02"), ("no.", "12"), ("payee", "home")],
    );
    click(&mut h, M_ROW);
    assert_eq!(value(&h, "New payee"), "Hometown Mortgage");
    assert!(has(&h, "Split (3)"));
    assert_eq!(value(&h, "New spent"), "1450.00");
    assert_eq!(value(&h, "New received"), "");
    assert_eq!(value(&h, "New date"), "2027-01-02");
    assert_eq!(value(&h, "New no."), "12");
    assert_eq!(value(&h, "New memo"), "Monthly payment");
    assert!(h.get_by_label("New spent").is_focused());
    assert!(txns(&mut h).is_empty(), "nothing is posted before Save");
    click(&mut h, "Save");
    let all = txns(&mut h);
    assert_eq!(all.len(), 1);
    assert_eq!(
        splits(&all[0], &mut h),
        [
            "Checking -1450.00",
            "Escrow 200.00",
            "Mortgage Interest 900.00",
            "Mortgage Loan 350.00"
        ]
    );
    assert_eq!(all[0]["date"], "2027-01-02");
}

#[test]
fn st15_by_keyboard_and_money_in() {
    let (mut h, _b) = book();
    cmd(
        &mut h,
        "saved_txn.create",
        json!({"name": "Paycheck", "payee": "Sample Employer", "account": "Checking",
               "direction": "in", "amounts": "fixed", "lines": [
            {"account": "Salary", "amount": "3200"}, {"account": "Federal Tax", "amount": "-480"}]}),
    );
    open_register(&mut h, "Checking");
    open_new(&mut h);
    type_into(&mut h, "New payee", "samp");
    // Esc closes the list and keeps what was typed; typing on brings it back.
    key(&mut h, Key::Escape);
    assert!(!has_contains(&h, "— saved"));
    assert_eq!(value(&h, "New payee"), "samp");
    h.get_by_label("New payee").type_text("l");
    h.run();
    key(&mut h, Key::Enter);
    assert!(txns(&mut h).is_empty(), "Enter took the suggestion");
    assert_eq!(value(&h, "New received"), "2720.00");
    key(&mut h, Key::Enter);
    let all = txns(&mut h);
    assert_eq!(
        splits(&all[0], &mut h),
        ["Checking 2720.00", "Federal Tax 480.00", "Salary -3200.00"]
    );
}

#[test]
fn st16_percent_lines_follow_the_total() {
    let (mut h, _b) = book();
    phone(&mut h);
    phone_picked(&mut h);
    assert!(has(&h, "Split (2)"));
    assert_eq!(value(&h, "New spent"), "");
    assert_eq!(lines(&mut h), ["", ""]);
    type_into(&mut h, "New spent", "85.25");
    assert_eq!(lines(&mut h), ["51.15", "34.10"]);
    retype(&mut h, "New spent", "100.00");
    assert_eq!(lines(&mut h), ["60.00", "40.00"]);
    // In the split editor too, until a line is changed there.
    click(&mut h, "Edit splits…");
    retype(&mut h, "Spent", "50.00");
    assert_eq!(value(&h, "Line 1 amount"), "30.00");
    retype(&mut h, "Line 1 amount", "35.00");
    retype(&mut h, "Spent", "55.00");
    assert_eq!(value(&h, "Line 1 amount"), "35.00");
    assert_eq!(value(&h, "Line 2 amount"), "20.00");
    assert!(has(&h, "Left to assign 0.00"));
    click(&mut h, "Save split");
    let all = txns(&mut h);
    assert_eq!(
        splits(&all[0], &mut h),
        ["Checking -55.00", "Office Phone 35.00", "Phone 20.00"]
    );
}

#[test]
fn st16_a_total_typed_first_and_a_cent() {
    let (mut h, _b) = book();
    phone(&mut h);
    open_register(&mut h, "Visa");
    open_new(&mut h);
    type_into(&mut h, "New charge", "0.01");
    type_into(&mut h, "New payee", "exam");
    click(&mut h, T_ROW);
    assert_eq!(value(&h, "New charge"), "0.01");
    assert!(
        has(&h, "Split (1)"),
        "the line that rounds to nothing is left out"
    );
    retype(&mut h, "New charge", "10.00");
    assert!(has(&h, "Split (2)"));
    // A total that isn't one yet has no amounts, and keeps its lines.
    retype(&mut h, "New charge", "10.005");
    assert_eq!(lines(&mut h), ["", ""]);
    retype(&mut h, "New charge", "10.00");
    click(&mut h, "Save");
    let all = txns(&mut h);
    assert_eq!(
        splits(&all[0], &mut h),
        ["Office Phone 6.00", "Phone 4.00", "Visa -10.00"]
    );
}

#[test]
fn st16_fixed_lines_do_not_follow() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    open_register(&mut h, "Checking");
    open_new(&mut h);
    type_into(&mut h, "New payee", "home");
    click(&mut h, M_ROW);
    retype(&mut h, "New spent", "1500.00");
    click(&mut h, "Edit splits…");
    assert!(has(&h, "Left to assign 50.00"));
    assert!(disabled(&h, "Save split"));
}

#[test]
fn a_single_line_fills_in_the_category() {
    let (mut h, _b) = book();
    cmd(
        &mut h,
        "saved_txn.create",
        json!({"name": "Plan", "payee": "Example Telecom", "amounts": "fixed",
               "lines": [{"account": "Phone", "amount": "40", "memo": "Handset"}]}),
    );
    open_register(&mut h, "Checking");
    open_new(&mut h);
    type_into(&mut h, "New payee", "plan");
    click(
        &mut h,
        "Payee suggestion Example Telecom — saved, 1 line, 40.00",
    );
    assert_eq!(value(&h, "New category"), "Phone");
    retype(&mut h, "New spent", "42.50");
    click(&mut h, "Save");
    let all = txns(&mut h);
    assert_eq!(splits(&all[0], &mut h), ["Checking -42.50", "Phone 42.50"]);
    let t = cmd(&mut h, "txn.get", json!({"id": all[0]["id"]}));
    assert!(t.to_string().contains("\"memo\":\"Handset\""));
}

#[test]
fn st17_a_typed_memo_is_kept_and_edit_offers_none() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    open_register(&mut h, "Checking");
    open_new(&mut h);
    fill_new(&mut h, &[("memo", "January"), ("payee", "home")]);
    click(&mut h, M_ROW);
    assert_eq!(value(&h, "New memo"), "January");
    click(&mut h, "Save");
    h.get_by_label("January").click();
    h.run();
    assert!(has(&h, "Edit transaction"));
    retype(&mut h, "Edit payee", "home");
    assert!(has(&h, "Payee suggestion Hometown Mortgage"));
    assert!(!has_contains(&h, "— saved"));
}

#[test]
fn an_ordinary_suggestion_replaces_a_saved_one() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    cmd(
        &mut h,
        "txn.create",
        json!({"date": "2027-01-01", "payee": "Sample Shop", "splits": [
            {"account": "Phone", "value": "9.00"}, {"account": "Checking", "value": "-9.00"}]}),
    );
    open_register(&mut h, "Checking");
    open_new(&mut h);
    type_into(&mut h, "New payee", "home");
    click(&mut h, M_ROW);
    retype(&mut h, "New payee", "samp");
    click(&mut h, "Payee suggestion Sample Shop");
    assert_eq!(value(&h, "New category"), "Phone");
    assert_eq!(value(&h, "New spent"), "9.00");
}

#[test]
fn one_that_cannot_be_used_says_why() {
    let (mut h, _b) = book();
    phone(&mut h);
    cmd(&mut h, "account.archive", json!({"account": "Phone"}));
    phone_picked(&mut h);
    assert!(has(&h, "Line 2: Phone is archived."));
    assert_eq!(value(&h, "New payee"), "exam");
    assert!(!has_contains(&h, "Split ("));
}

fn tagged(h: &mut H) {
    cmd(h, "module.enable", json!({"module": "classes"}));
    cmd(h, "class.create", json!({"name": "Office"}));
    cmd(
        h,
        "saved_txn.create",
        json!({"name": "Phone bill", "payee": "Example Telecom", "amounts": "percent", "lines": [
            {"account": "Office Phone", "percent": "60", "class": "Office"},
            {"account": "Phone", "percent": "40", "class": "Office"}]}),
    );
}

#[test]
fn st18_line_tags() {
    let (mut h, _b) = book();
    tagged(&mut h);
    phone_picked(&mut h);
    type_into(&mut h, "New spent", "10.00");
    click(&mut h, "Edit splits…");
    assert_eq!(h.query_all_by_label("Office").count(), 2);
    retype(&mut h, "Line 2 category", "Escrow");
    assert_eq!(h.query_all_by_label("Office").count(), 1);
    click(&mut h, "Save split");
    let all = txns(&mut h);
    let t = cmd(&mut h, "txn.get", json!({"id": all[0]["id"]}));
    for s in t["splits"].as_array().unwrap() {
        let class = &s["tag_names"]["class"];
        if s["account_name"] == "Office Phone" {
            assert_eq!(class, "Office", "{t}");
        } else {
            assert!(class.is_null(), "{t}");
        }
    }
    // With classes required, a line without one is refused.
    cmd(
        &mut h,
        "module.set_setting",
        json!({"key": "classes.required", "value": true}),
    );
    phone_picked(&mut h);
    type_into(&mut h, "New spent", "10.00");
    click(&mut h, "Edit splits…");
    retype(&mut h, "Line 2 category", "Federal Tax");
    click(&mut h, "Save split");
    assert!(has_contains(&h, "needs a class"));
    assert_eq!(txns(&mut h).len(), 1);
}

#[test]
fn st18_tags_left_out_are_named() {
    let (mut h, _b) = book();
    tagged(&mut h);
    cmd(&mut h, "module.disable", json!({"module": "classes"}));
    phone_picked(&mut h);
    assert!(has(
        &h,
        "Line 1: class Office is left out, because classes are turned off."
    ));
}

fn open_saved_tab(h: &mut H) {
    click(h, "Scheduled");
    h.get_by_role_and_label(Role::Tab, "Saved").click();
    h.run();
}

#[test]
fn st19_create_in_the_form_and_use() {
    let (mut h, _b) = book();
    open_register(&mut h, "Visa");
    assert!(!has(&h, "Saved…"), "no button while there are none");
    open_saved_tab(&mut h);
    assert!(has(
        &h,
        "Nothing saved yet. Save one here, or choose Save for reuse… on a transaction."
    ));
    assert!(!has(&h, "New schedule…"));
    click(&mut h, "New saved transaction…");
    assert!(disabled(&h, "Save"));
    type_into(&mut h, "Saved name", "Phone bill");
    type_into(&mut h, "Saved payee", "Example Telecom");
    click(&mut h, "Type the total, then divide it");
    choose(&mut h, "Line 1 category", "Office Phone");
    type_into(&mut h, "Line 1 percent", "60");
    assert!(has(&h, "Left to assign 40 %"));
    assert!(disabled(&h, "Save"));
    click(&mut h, "Add line");
    choose(&mut h, "Line 2 category", "Phone");
    type_into(&mut h, "Line 2 percent", "40");
    assert!(has(&h, "Left to assign 0 %"));
    click(&mut h, "Save");
    let s = cmd(&mut h, "saved_txn.get", json!({"saved_txn": "Phone bill"}));
    assert_eq!(s["account"], Value::Null);
    assert_eq!(s["amounts"], "percent");
    assert_eq!(s["lines"][0]["percent"], "60");
    assert!(txns(&mut h).is_empty());
    for text in ["Any account", "Split (2)", "Asks for the total"] {
        assert!(has(&h, text), "{text}");
    }
    click(&mut h, "Use Phone bill");
    // It starts with the last register used.
    assert_eq!(value(&h, "Use in account"), "Visa");
    choose(&mut h, "Use in account", "Checking");
    choose(&mut h, "Use in account", "Visa");
    click(&mut h, "Continue");
    assert!(has(&h, "New transaction"));
    assert_eq!(value(&h, "New payee"), "Example Telecom");
    type_into(&mut h, "New charge", "85.25");
    click(&mut h, "Save");
    let all = txns(&mut h);
    assert_eq!(
        splits(&all[0], &mut h),
        ["Office Phone 51.15", "Phone 34.10", "Visa -85.25"]
    );
}

#[test]
fn st19_edit_delete_and_errors() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    phone(&mut h);
    open_saved_tab(&mut h);
    assert!(has(&h, "1,450.00"));
    click(&mut h, "Edit Mortgage");
    assert_eq!(value(&h, "Line 2 amount"), "350.00");
    assert!(has(&h, "Total 1,450.00"));
    retype(&mut h, "Saved name", "phone BILL");
    click(&mut h, "Save");
    assert!(has(
        &h,
        "There is already a saved transaction named phone BILL."
    ));
    retype(&mut h, "Saved name", "Home loan");
    // Amounts become percents; a negative line rules that out.
    click(&mut h, "Type the total, then divide it");
    assert_eq!(value(&h, "Line 1 percent"), "62.07");
    assert_eq!(value(&h, "Line 2 percent"), "24.14");
    assert_eq!(value(&h, "Line 3 percent"), "13.79");
    click(&mut h, "The same each time");
    retype(&mut h, "Line 3 amount", "-200");
    assert!(disabled(&h, "Type the total, then divide it"));
    assert!(has(
        &h,
        "A total can't be divided while a line is negative."
    ));
    click(&mut h, "Save");
    let s = cmd(&mut h, "saved_txn.get", json!({"saved_txn": "Home loan"}));
    assert_eq!(s["total"], "1050.00");
    assert_eq!(s["memo"], "Monthly payment");
    click(&mut h, "Delete Home loan");
    assert!(has(
        &h,
        "Transactions already entered from it stay in the books."
    ));
    click(&mut h, "Delete saved transaction");
    let left = cmd(&mut h, "saved_txn.list", json!({}));
    assert_eq!(left.as_array().unwrap().len(), 1);
}

#[test]
fn st19_needs_attention_and_unreadable() {
    let (mut h, b) = book();
    phone(&mut h);
    cmd(&mut h, "account.archive", json!({"account": "Phone"}));
    drop(h);
    let mut store = mk_store::Store::open(&b.path).unwrap();
    store
        .write(|tx| tx.set_setting("book", "saved_txn.svt_x", &json!("?"), "test"))
        .unwrap();
    drop(store);
    let mut app = mk_ui::ctl::App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        iso_config(),
    );
    app.set_today("2027-01-05");
    app.open_book(b.path.to_str().unwrap());
    let mut h = harness(app);
    h.set_size(vec2(1280.0, 1100.0));
    h.run();
    open_saved_tab(&mut h);
    assert!(has(&h, "Needs attention"));
    assert!(has(&h, "Can't be read"));
    assert!(!has(&h, "Use Can't be read"));
    assert!(!has(&h, "Edit Can't be read"));
    click(&mut h, "Delete Can't be read");
    click(&mut h, "Delete saved transaction");
    assert!(!has(&h, "Can't be read"));
}

#[test]
fn st19_a_filter_from_ten_rows() {
    let (mut h, _b) = book();
    for i in 0..10 {
        if i == 9 {
            open_saved_tab(&mut h);
            assert!(!has(&h, "Find a saved transaction"));
        }
        cmd(
            &mut h,
            "saved_txn.create",
            json!({"name": format!("Plan {i}"), "amounts": "fixed",
                   "lines": [{"account": "Phone", "amount": "5"}]}),
        );
    }
    click(&mut h, "Accounts");
    open_saved_tab(&mut h);
    type_into(&mut h, "Find a saved transaction", "plan 7");
    assert!(has(&h, "Use Plan 7"));
    assert!(!has(&h, "Use Plan 6"));
}

fn open_menu(h: &mut H, row: &str) {
    h.get_by_label(row).click_secondary();
    h.run();
}

#[test]
fn st19_save_for_reuse() {
    let (mut h, _b) = book();
    cmd(
        &mut h,
        "txn.create",
        json!({"date": "2027-01-03", "payee": "Sample Shop", "memo": "Supplies", "splits": [
            {"account": "Phone", "value": "9.00", "memo": "Case"}, {"account": "Checking", "value": "-9.00"}]}),
    );
    let void = cmd(
        &mut h,
        "txn.create",
        json!({"date": "2027-01-04", "payee": "Old Shop", "memo": "Void one", "splits": [
            {"account": "Phone", "value": "9.00"}, {"account": "Checking", "value": "-9.00"}]}),
    );
    cmd(&mut h, "txn.void", json!({"id": void["id"]}));
    open_register(&mut h, "Checking");
    open_menu(&mut h, "Void one");
    assert!(has(&h, "Repeat this…"));
    assert!(!has(&h, "Save for reuse…"));
    click(&mut h, "Copy as text");
    open_menu(&mut h, "Supplies");
    let audit = cmd(&mut h, "audit.list", json!({"limit": 100}));
    click(&mut h, "Save for reuse…");
    assert!(has(&h, "New saved transaction"));
    assert_eq!(value(&h, "Saved name"), "Sample Shop");
    assert_eq!(value(&h, "Saved account"), "Checking");
    assert_eq!(value(&h, "Line 1 category"), "Phone");
    assert_eq!(value(&h, "Line 1 memo"), "Case");
    assert_eq!(value(&h, "Line 1 amount"), "9.00");
    click(&mut h, "Cancel");
    assert_eq!(cmd(&mut h, "saved_txn.list", json!({})), json!([]));
    assert_eq!(cmd(&mut h, "audit.list", json!({"limit": 100})), audit);
    open_menu(&mut h, "Supplies");
    click(&mut h, "Save for reuse…");
    click(&mut h, "Save");
    let all = cmd(&mut h, "saved_txn.list", json!({}));
    assert_eq!(all[0]["total"], "9.00");
    assert_eq!(all[0]["memo"], "Supplies");
}

#[test]
fn st19_the_saved_list_in_a_register() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    phone(&mut h);
    open_register(&mut h, "Visa");
    click(&mut h, "Saved…");
    let used = labels_containing(&h, "Use ");
    assert_eq!(
        used,
        [
            "Use Phone bill: Example Telecom, 2 lines",
            "Use Mortgage: Hometown Mortgage, in Checking, 3 lines, 1,450.00"
        ],
        "this account's and any account's first"
    );
    type_into(&mut h, "Filter saved", "phone");
    assert_eq!(labels_containing(&h, "Use ").len(), 1);
    key(&mut h, Key::Escape);
    assert!(!has(&h, "Filter saved"));
    click(&mut h, "Saved…");
    click(
        &mut h,
        "Use Mortgage: Hometown Mortgage, in Checking, 3 lines, 1,450.00",
    );
    // It opens the register of its own account.
    assert_eq!(value(&h, "New spent"), "1450.00");
    click(&mut h, "Save");
    let all = txns(&mut h);
    assert!(splits(&all[0], &mut h).contains(&"Checking -1450.00".to_owned()));
}

// ----- text sizes, narrow windows, keyboard, names ---------------------------------------

/// Text size, window width and height.
const SIZES: [(u32, f32, f32); 3] = [
    (100, 1000.0, 1600.0),
    (150, 1000.0, 2400.0),
    (200, 1400.0, 3200.0),
];

#[allow(clippy::float_arithmetic)]
fn fits(h: &H, labels: &[&str]) {
    let w = h.window_rect();
    for l in labels {
        let n = h
            .query_all_by_label(l)
            .next()
            .unwrap_or_else(|| panic!("no {l:?}"));
        let r = n.rect();
        assert!(
            r.left() >= w.left() - 0.5 && r.right() <= w.right() + 0.5 && r.width() > 0.0,
            "{l} at {r:?} is outside {w:?}"
        );
    }
}

fn every_control_has_a_name(h: &H) {
    for role in [
        Role::Button,
        Role::TextInput,
        Role::ComboBox,
        Role::CheckBox,
    ] {
        for n in h.query_all_by_role(role) {
            let label = n.label().unwrap_or_default();
            assert!(!label.trim().is_empty(), "{role:?} {}", n.item_id());
        }
    }
}

#[test]
fn the_screens_fit() {
    for (percent, w, height) in SIZES {
        let (mut h, _b) = book();
        for m in ["classes", "locations", "funds", "projects", "invoicing"] {
            cmd(&mut h, "module.enable", json!({"module": m}));
        }
        mortgage(&mut h);
        phone(&mut h);
        h.set_size(vec2(w, height));
        h.run();
        while h.state().text_size() < percent {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
            h.run();
        }
        open_saved_tab(&mut h);
        fits(
            &h,
            &[
                "New saved transaction…",
                "Use Mortgage",
                "Edit Mortgage",
                "Delete Mortgage",
                "Asks for the total",
            ],
        );
        every_control_has_a_name(&h);
        click(&mut h, "Edit Mortgage");
        fits(
            &h,
            &[
                "Saved name",
                "Type the total, then divide it",
                "Line 1 category",
                "Line 1 amount",
                "Remove line 1",
                "Line 1 class",
                "Line 1 project",
                "Offer this when I type the payee",
                "Save",
            ],
        );
        every_control_has_a_name(&h);
        click(&mut h, "Cancel");
        open_register(&mut h, "Checking");
        fits(&h, &["Saved…", "+ New"]);
        click(&mut h, "Saved…");
        fits(
            &h,
            &[
                "Filter saved",
                "Use Mortgage: Hometown Mortgage, 3 lines, 1,450.00",
            ],
        );
        every_control_has_a_name(&h);
        key(&mut h, Key::Escape);
        open_new(&mut h);
        type_into(&mut h, "New payee", "home");
        fits(&h, &[M_ROW]);
    }
}

/// Press Tab `n` times from the field `from`, then `k`.
fn tab_then(h: &mut H, from: &str, n: usize, k: Key) {
    h.get_by_label(from).focus();
    h.run();
    for _ in 0..n {
        key(h, Key::Tab);
    }
    key(h, k);
}

#[test]
fn the_keyboard_reaches_everything() {
    let (mut h, _b) = book();
    mortgage(&mut h);
    open_saved_tab(&mut h);
    // From the last rail tab: New…, then the row's Use and Edit.
    rail_tab(&h, "Categories").focus();
    h.run();
    for _ in 0..3 {
        key(&mut h, Key::Tab);
    }
    key(&mut h, Key::Space);
    assert!(has(&h, "Edit saved transaction"));
    // Out of the last line's amount: its Remove button, then Add line.
    tab_then(&mut h, "Line 3 amount", 1, Key::Space);
    assert!(!has(&h, "Line 3 amount"));
    tab_then(&mut h, "Line 2 amount", 2, Key::Space);
    assert!(has(&h, "Line 3 amount"));
    // Remove, Add line, Offer this…, Cancel, Save (the empty line is left out).
    tab_then(&mut h, "Line 3 amount", 3, Key::Space);
    tab_then(&mut h, "Line 3 amount", 5, Key::Space);
    assert!(!has(&h, "Edit saved transaction"), "saved");
    let s = cmd(&mut h, "saved_txn.get", json!({"saved_txn": "Mortgage"}));
    assert_eq!(s["total"], "1250.00");
    assert_eq!(s["suggest"], false);
    open_register(&mut h, "Checking");
    // Show scheduled, then Saved….
    tab_then(&mut h, "To date", 2, Key::Space);
    assert!(has(&h, "Filter saved"));
    tab_then(&mut h, "Filter saved", 1, Key::Enter);
    assert_eq!(value(&h, "New spent"), "1250.00");
}
