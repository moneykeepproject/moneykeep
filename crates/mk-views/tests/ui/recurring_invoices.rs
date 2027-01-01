//! recurring-invoices.md on the screens (RI21, RI22): the Recurring tab and its form,
//! Create and Make recurring…, the Scheduled and Home rows, what opening a book says,
//! the feature's switch, and that the tab and the form fit and work by keyboard.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_ui::View;
use mk_views::testing::{Key, Modifiers, Role, vec2};
use serde_json::{Value, json};

type H = mk_views::testing::Harness;

/// business-sales.md's setup with recurring invoices on.
fn book() -> (H, TestBook) {
    let (mut h, b) = harness_with_chart();
    h.set_size(vec2(1280.0, 1500.0));
    for m in ["invoicing", "items", "sales-tax", "recurring-invoices"] {
        cmd(&mut h, "module.enable", json!({"module": m}));
    }
    for (command, args) in [
        (
            "account.create",
            json!({"name": "Consulting Income", "type": "income"}),
        ),
        (
            "account.create",
            json!({"name": "Product Sales", "type": "income"}),
        ),
        (
            "item.create",
            json!({"name": "Consulting", "kind": "service", "price": "125.00",
                   "income_account": "Consulting Income"}),
        ),
        (
            "item.create",
            json!({"name": "Widget", "kind": "product", "price": "19.99",
                   "income_account": "Product Sales"}),
        ),
        ("tax_rate.create", json!({"name": "State", "rate": "6.00"})),
        (
            "tax_rate.create",
            json!({"name": "County Rate", "rate": "1.25"}),
        ),
        (
            "tax_rate.create",
            json!({"kind": "group", "name": "County", "members": ["State", "County Rate"]}),
        ),
        (
            "party.create",
            json!({"name": "Acme LLC", "terms": {"type": "net", "days": 30}, "tax_rate": "County"}),
        ),
    ] {
        cmd(&mut h, command, args);
    }
    h.state_mut().set_today("2027-01-05");
    h.run();
    (h, b)
}

fn schedule(h: &mut H, name: &str, start: &str, create_as: &str) -> Value {
    cmd(
        h,
        "schedule.create",
        json!({"creates": "invoice", "name": name, "start": start,
               "recurrence": {"frequency": "monthly"},
               "invoice": {"customer": "Acme LLC", "create_as": create_as,
                   "message": "Thank you for {month}", "lines": [
                       {"item": "Consulting", "quantity": "10"},
                       {"item": "Widget", "quantity": "3"}]}}),
    )
}

fn open_tab(h: &mut H, tab: &str) {
    open_feature(h, "Sales");
    h.get_by_role_and_label(Role::Tab, tab).click();
    h.run();
}

fn choose(h: &mut H, combo: &str, option: &str) {
    click(h, combo);
    h.get_by_role_and_label(Role::Button, option).click();
    h.run();
}

fn retype(h: &mut H, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.get_by_label(label).type_text(text);
    h.run();
}

fn invoices(h: &mut H) -> usize {
    cmd(h, "invoice.list", json!({})).as_array().unwrap().len()
}

fn reopened(h: H, b: &TestBook, today: &str) -> H {
    drop(h);
    let mut app = mk_ui::ctl::App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        iso_config(),
    );
    app.set_today(today);
    app.open_book(b.path.to_str().unwrap());
    let mut h = harness(app);
    h.set_size(vec2(1280.0, 1500.0));
    h.run();
    h
}

#[test]
fn ri21_create_one_in_the_form() {
    let (mut h, _b) = book();
    open_tab(&mut h, "Recurring");
    assert!(has_contains(&h, "Nothing repeats yet."));
    click(&mut h, "New recurring invoice…");
    for gone in ["Number", "Date", "Due date", "Save draft", "PDF…"] {
        assert!(!has(&h, gone), "{gone}");
    }
    choose(&mut h, "Customer", "Acme LLC");
    choose(&mut h, "Line 1 item", "Consulting");
    type_into(&mut h, "Line 1 quantity", "10");
    click(&mut h, "Add line");
    choose(&mut h, "Line 2 item", "Widget");
    type_into(&mut h, "Line 2 quantity", "3");
    retype(&mut h, "First invoice", "2027-02-01");
    assert!(has(&h, "Total 1,314.32"));
    assert!(has(
        &h,
        "Next invoices: 2027-02-01, 2027-03-01 and 2027-04-01"
    ));
    let rate = h.get_by_label("Line 1 rate").placeholder();
    assert_eq!(rate.as_deref(), Some("125"), "the item's price");
    // The choice that posts says so.
    assert!(!has_contains(&h, "Posts to Accounts Receivable"));
    click(&mut h, "Create and finalise it");
    assert!(has_contains(
        &h,
        "Posts to Accounts Receivable without asking."
    ));
    click(&mut h, "Create a draft for me to check");
    assert!(has(&h, "MoneyKeep creates them when you open this book."));
    // Placeholders show as the next invoice will have them.
    assert!(!has(&h, "The next invoice will say"));
    type_into(&mut h, "Line 1 description", "Hosting for {month}");
    assert!(has(&h, "Hosting for February 2027"));
    click(&mut h, "Save");
    let all = cmd(&mut h, "schedule.list", json!({"creates": "invoice"}));
    assert_eq!(all[0]["name"], "Acme LLC");
    assert_eq!(all[0]["create_as"], "draft");
    assert_eq!(all[0]["total"], "1314.32");
    assert_eq!(all[0]["invoice"]["lines"][0].get("rate"), None);
    assert_eq!(all[0]["invoice"].get("message"), None);
    assert_eq!(invoices(&mut h), 0);
    // Back in the list.
    for text in [
        "1,314.32",
        "Monthly on the 1st",
        "2027-02-01",
        "Draft",
        "Active",
    ] {
        assert!(has(&h, text), "{text}");
    }
}

#[test]
fn ri21_create_opens_the_editor() {
    let (mut h, _b) = book();
    let s = schedule(&mut h, "Acme hosting", "2027-02-01", "open");
    open_tab(&mut h, "Recurring");
    click(&mut h, "Create Acme hosting due 2027-02-01");
    assert!(has(&h, "New invoice"));
    assert!(has(&h, "Total 1,314.32"));
    assert_eq!(value(&h, "Date"), "2027-02-01");
    assert_eq!(value(&h, "Message"), "Thank you for February 2027");
    // Leaving it saves nothing.
    click(&mut h, "< Back");
    assert_eq!(invoices(&mut h), 0);
    open_tab(&mut h, "Recurring");
    click(&mut h, "Create Acme hosting due 2027-02-01");
    click(&mut h, "Save draft");
    let i = cmd(&mut h, "invoice.get", json!({"invoice": "INV-1001"}));
    assert_eq!(i["status"], "draft");
    assert_eq!(i["schedule"]["id"], s["id"]);
    assert_eq!(i["occurrence"], "2027-02-01");
    // The saved invoice links back.
    click(&mut h, "From recurring invoice Acme hosting, 2027-02-01");
    assert!(has(&h, "Recurring invoice"));
    assert_eq!(value(&h, "Name"), "Acme hosting");
    assert!(has(
        &h,
        "Next invoices: 2027-03-01, 2027-04-01 and 2027-05-01"
    ));
}

#[test]
fn ri21_edit_pause_skip_and_delete() {
    let (mut h, _b) = book();
    let s = schedule(&mut h, "Acme hosting", "2027-01-01", "remind");
    let get = |h: &mut H| cmd(h, "schedule.get", json!({"schedule": s["id"]}));
    open_tab(&mut h, "Recurring");
    assert!(has(&h, "Overdue 2027-01-01"), "in words");
    click(&mut h, "Skip Acme hosting due 2027-01-01");
    assert_eq!(get(&mut h)["next_due"]["nominal"], "2027-02-01");
    click(&mut h, "Acme hosting");
    assert_eq!(value(&h, "Message"), "Thank you for {month}");
    retype(&mut h, "Line 1 quantity", "11");
    click(&mut h, "Save");
    let v = get(&mut h);
    assert_eq!(v["invoice"]["lines"][0]["quantity"], "11");
    assert_eq!(v["invoice"]["message"], "Thank you for {month}");
    click(&mut h, "Acme hosting");
    click(&mut h, "Pause");
    assert_eq!(get(&mut h)["status"], "paused");
    click(&mut h, "Resume");
    assert_eq!(get(&mut h)["status"], "active");
    click(&mut h, "Delete…");
    assert!(has_contains(&h, "The invoices already created stay."));
    click(&mut h, "Delete recurring invoice");
    assert_eq!(cmd(&mut h, "schedule.list", json!({})), json!([]));
    assert!(has_contains(&h, "Nothing repeats yet."));
}

#[test]
fn ri21_make_recurring() {
    let (mut h, _b) = book();
    cmd(
        &mut h,
        "invoice.create",
        json!({"customer": "Acme LLC", "date": "2027-01-15", "status": "draft",
               "terms": {"type": "net", "days": 20}, "message": "Thanks",
               "lines": [{"item": "Consulting", "quantity": "10"}, {"item": "Widget", "quantity": "3"}]}),
    );
    open_tab(&mut h, "Invoices");
    click(&mut h, "INV-1001");
    click(&mut h, "Make recurring…");
    assert_eq!(value(&h, "First invoice"), "2027-02-15");
    assert_eq!(value(&h, "Name"), "Acme LLC");
    assert_eq!(value(&h, "Message"), "Thanks");
    assert!(has(&h, "Total 1,314.32"));
    click(&mut h, "Save");
    let all = cmd(&mut h, "schedule.list", json!({}));
    assert_eq!(all[0]["start"], "2027-02-15");
    assert_eq!(all[0]["create_as"], "remind");
    assert_eq!(
        all[0]["invoice"]["terms"],
        json!({"type": "net", "days": 20}),
        "terms the list doesn't offer are kept"
    );
}

#[test]
fn ri21_scheduled_and_home() {
    let (mut h, _b) = book();
    schedule(&mut h, "Acme hosting", "2027-01-01", "remind");
    click(&mut h, "Scheduled");
    // January and February, each with the badge.
    assert_eq!(h.query_all_by_label("Invoice").count(), 2);
    click(&mut h, "Edit Acme LLC due 2027-01-01");
    assert!(has(&h, "Recurring invoice"));
    click(&mut h, "Scheduled");
    click(&mut h, "Create Acme LLC due 2027-01-01");
    assert_eq!(value(&h, "Date"), "2027-01-01");
    assert_eq!(invoices(&mut h), 0);
    h.state_mut().navigate(View::Home);
    h.run();
    assert!(has_contains(&h, "1 scheduled transaction overdue"));
    click(&mut h, "Create Acme LLC due 2027-01-01");
    assert_eq!(value(&h, "Date"), "2027-01-01");
    click(&mut h, "Save and finalise");
    assert_eq!(cmd(&mut h, "invoice.list", json!({}))[0]["status"], "open");
}

#[test]
fn ri21_opening_a_book() {
    let (mut h, b) = book();
    schedule(&mut h, "Acme hosting", "2027-02-01", "draft");
    let mut h = reopened(h, &b, "2027-02-03");
    assert!(has(&h, "Created 1 invoice draft"));
    click(&mut h, "Show");
    assert!(has(&h, "INV-1001"));
    assert!(
        h.get_by_role_and_label(Role::Tab, "Invoices")
            .is_selected()
            .unwrap()
    );
    // Months later: the last 31 days are created, older ones wait.
    let mut h = reopened(h, &b, "2027-06-10");
    assert!(has(
        &h,
        "Created 1 invoice draft. 3 recurring invoices are more than 31 days old and were not created"
    ));
    click(&mut h, "Open Recurring");
    assert!(has(&h, "Overdue 2027-03-01"));
}

#[test]
fn a_record_without_details_says_so() {
    let (mut h, b) = book();
    let s = schedule(&mut h, "Acme hosting", "2027-02-01", "draft");
    drop(h);
    let mut store = mk_store::Store::open(&b.path).unwrap();
    store
        .write(|tx| -> Result<(), mk_store::StoreError> {
            let id = s["id"].as_str().unwrap();
            let mut d = tx.get_doc(mk_store::DocTable::Schedule, id)?.unwrap();
            d.json.as_object_mut().unwrap().remove("invoice");
            tx.put_doc(mk_store::DocTable::Schedule, &d)
        })
        .unwrap();
    drop(store);
    let (spare, _b2) = book();
    let mut h = reopened(spare, &b, "2027-02-03");
    const MISSING: &str = "Its invoice details are missing. Edit it to enter them again.";
    open_tab(&mut h, "Recurring");
    assert!(has(&h, MISSING));
    assert!(disabled(&h, "Create Acme hosting due 2027-02-01"));
    click(&mut h, "Acme hosting");
    assert!(has(&h, MISSING));
    choose(&mut h, "Customer", "Acme LLC");
    choose(&mut h, "Line 1 item", "Consulting");
    click(&mut h, "Save");
    assert!(!has(&h, MISSING));
}

#[test]
fn ri22_the_feature_switch() {
    let (mut h, _b) = harness_with_chart();
    h.set_size(vec2(1280.0, 4000.0));
    click(&mut h, "Settings");
    settings_section(&mut h, "Features");
    assert_eq!(h.query_all_by_label("Planned").count(), 4);
    assert!(!disabled(&h, "Recurring invoices"));
    let on = |h: &mut H| {
        cmd(h, "module.list", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "recurring-invoices" && m["enabled"] == true)
    };
    click(&mut h, "Recurring invoices");
    assert!(on(&mut h));
    open_feature(&mut h, "Sales");
    assert!(
        h.query_by_role_and_label(Role::Tab, "Recurring").is_some(),
        "a tab while it is on"
    );
    click(&mut h, "Settings");
    settings_section(&mut h, "Features");
    click(&mut h, "Recurring invoices");
    assert!(!on(&mut h));
    open_feature(&mut h, "Sales");
    assert!(h.query_by_role_and_label(Role::Tab, "Recurring").is_none());
}

// ----- text sizes, narrow windows, keyboard, names ---------------------------------------

/// Text size, window width and height.
const SIZES: [(u32, f32, f32); 3] = [
    (100, 1000.0, 2400.0),
    (150, 1000.0, 4200.0),
    (200, 1400.0, 5600.0),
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

fn resize(h: &mut H, percent: u32, w: f32, height: f32) {
    h.set_size(vec2(w, height));
    h.run();
    while h.state().text_size() < percent {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
        h.run();
    }
}

#[test]
fn the_tab_and_the_form_fit() {
    for (percent, w, height) in SIZES {
        let (mut h, _b) = book();
        schedule(&mut h, "Acme hosting", "2027-02-01", "open");
        resize(&mut h, percent, w, height);
        open_tab(&mut h, "Recurring");
        fits(
            &h,
            &[
                "New recurring invoice…",
                "Acme hosting",
                "Create Acme hosting due 2027-02-01",
                "Skip Acme hosting due 2027-02-01",
            ],
        );
        click(&mut h, "Acme hosting");
        fits(
            &h,
            &[
                "Name",
                "First invoice",
                "Create and finalise it",
                "Remind me days before",
                "Line 1 rate",
                "Line 1 amount",
                "Message",
                "Save",
                "Pause",
                "Delete…",
            ],
        );
    }
}

fn tab_to(h: &mut H, label: &str) {
    for _ in 0..120 {
        let there = h.query_all_by_label(label).any(|n| n.is_focused());
        if there {
            return;
        }
        key(h, Key::Tab);
    }
    panic!("Tab never reaches {label}");
}

#[test]
fn every_control_has_a_name_and_the_keyboard_reaches_it() {
    let (mut h, _b) = book();
    schedule(&mut h, "Acme hosting", "2027-02-01", "open");
    open_tab(&mut h, "Recurring");
    let named = |h: &H| {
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
    };
    named(&h);
    // Tab reaches the row's buttons (Create, Skip), then the row; Enter opens it.
    let row = "Open recurring invoice Acme hosting";
    tab_to(&mut h, row);
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
        h.run();
    }
    key(&mut h, Key::Space);
    assert!(has(&h, "New invoice"));
    open_tab(&mut h, "Recurring");
    tab_to(&mut h, row);
    key(&mut h, Key::Enter);
    assert!(has(&h, "First invoice"));
    named(&h);
    retype(&mut h, "Name", "Acme yearly");
    // Save comes after the last field.
    h.get_by_label("Memo (not printed)").focus();
    h.run();
    key(&mut h, Key::Tab);
    key(&mut h, Key::Space);
    assert!(has(&h, "Acme yearly"), "saved and back in the list");
}
