//! release-0.1.12.md on the screens: the 1099 thresholds with the IRS amounts beside
//! them (TF6, TF7), the Rates table and the trips saved at an old rate (TF12, TF13),
//! the planned features (TF16), and that these screens fit.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_ui::View;
use mk_views::testing::{Key, Modifiers, Role, vec2};
use serde_json::{Value, json};

type H = mk_views::testing::Harness;

const BOX_10: &str = "MISC Box 10 Gross proceeds to an attorney";
const WARNING: &str = "The threshold for MISC Box 10 Gross proceeds to an attorney is \
    2,000.00; the IRS amount for 2026 is 600.00. Check it below.";

/// A book in which 0.1.11's editor saved all six amounts for 2026.
fn law_book() -> (H, TestBook) {
    let (mut h, b) = harness_with_chart();
    h.set_size(vec2(1280.0, 1400.0));
    cmd(&mut h, "module.enable", json!({"module": "1099"}));
    cmd(
        &mut h,
        "party.create",
        json!({"name": "Example Law LLP", "roles": ["vendor"], "tracks_1099": true,
               "form_1099": "misc", "misc_box": "attorney_gross_proceeds", "tin_on_file": true,
               "billing_address": ["1 Sample St", "Sampletown"]}),
    );
    cmd(
        &mut h,
        "bill.create",
        json!({"vendor": "Example Law LLP", "date": "2026-04-01",
               "lines": [{"account": "Expenses:Groceries", "amount": "650.00"}]}),
    );
    cmd(
        &mut h,
        "bill.pay",
        json!({"vendor": "Example Law LLP", "date": "2026-04-01", "amount": "650.00",
               "from_account": "Assets:Checking", "check_number": 101}),
    );
    cmd(
        &mut h,
        "module.set_setting",
        json!({"key": "1099.thresholds", "value": {"2026": {
            "nec": "2000", "rents": "2000", "royalties": "10", "other_income": "2000",
            "medical": "2000", "attorney_gross_proceeds": "2000"}}}),
    );
    h.state_mut().set_today("2026-12-31");
    h.run();
    (h, b)
}

fn open_1099(h: &mut H) {
    open_feature(h, "Purchases");
    h.get_by_role_and_label(Role::Tab, "1099").click();
    h.run();
}

fn thresholds(h: &mut H) -> Value {
    cmd(h, "module.settings", json!({"module": "1099"}))["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["key"] == "1099.thresholds")
        .unwrap()["value"]
        .clone()
}

fn retype(h: &mut H, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.get_by_label(label).type_text(text);
    h.run();
}

#[test]
fn tf6_amounts_saved_by_the_old_editor() {
    let (mut h, _b) = law_book();
    open_1099(&mut h);
    let field = format!("Threshold {BOX_10}");
    let button = format!("Use IRS amount for {BOX_10}");
    assert!(has(&h, WARNING), "{:?}", labels_containing(&h, "threshold"));
    assert_eq!(
        labels_containing(&h, "the IRS amount for 2026").len(),
        1,
        "one line, for the one box that is higher"
    );
    assert!(has(&h, "IRS amount: 600.00"));
    assert_eq!(value(&h, &field), "2000.00");
    assert!(!has_contains(&h, "Example Law LLP paid"));
    // The button fills the field and nothing more.
    let stored = thresholds(&mut h);
    click(&mut h, &button);
    assert_eq!(value(&h, &field), "600.00");
    assert!(!has(&h, &button) && !has(&h, "IRS amount: 600.00"));
    assert_eq!(thresholds(&mut h), stored);
    assert!(has(&h, WARNING), "still in use until saved");
    click(&mut h, "Save thresholds");
    assert!(
        thresholds(&mut h)["2026"]["attorney_gross_proceeds"].is_null(),
        "nothing of 2026 differs from the IRS amounts"
    );
    assert!(!has(&h, WARNING));
    assert!(has(
        &h,
        "Example Law LLP paid 650.00, card payments excluded 0.00, flagged to file"
    ));
    // One undo restores the row, and the field shows it.
    cmd(&mut h, "history.undo", json!({}));
    h.run();
    h.state_mut().set_today("2026-12-30");
    h.run();
    assert_eq!(thresholds(&mut h), stored);
    assert!(has(&h, WARNING));
    assert_eq!(value(&h, &field), "2000.00");
}

#[test]
fn tf7_only_what_differs_is_saved() {
    let (mut h, _b) = law_book();
    cmd(
        &mut h,
        "module.set_setting",
        json!({"key": "1099.thresholds", "value": {"2024": {"nec": "550"}}}),
    );
    open_1099(&mut h);
    retype(&mut h, "Threshold MISC Box 1 Rents", "1,500");
    assert!(has(&h, "IRS amount: 2,000.00"));
    click(&mut h, "Save thresholds");
    let want = json!({"2024": {"nec": "550.00"}, "2026": {"rents": "1500.00"}});
    assert_eq!(thresholds(&mut h), want, "other years stay as they are");
    // A lower amount of the user's own isn't warned about.
    assert!(!has_contains(&h, "Check it below."));
    // An amount that can't be read is refused, not dropped.
    retype(&mut h, "Threshold MISC Box 1 Rents", "abc");
    click(&mut h, "Save thresholds");
    assert!(has_contains(&h, "an amount of zero or more"));
    assert_eq!(thresholds(&mut h), want);
}

fn trips_book() -> (H, TestBook) {
    let (mut h, b) = harness_with_chart();
    h.set_size(vec2(1280.0, 1400.0));
    cmd(&mut h, "module.enable", json!({"module": "mileage"}));
    cmd(&mut h, "vehicle.create", json!({"name": "Van"}));
    // As 0.1.11 saved them: at 2026's rates.
    for (kind, old) in [("business", "76"), ("medical", "23.5")] {
        let r = cmd(
            &mut h,
            "mileage_rate.set",
            json!({"kind": kind, "from": "2027-01-01", "cents": old}),
        );
        cmd(
            &mut h,
            "trip.create",
            json!({"date": "2027-01-02", "miles": "100", "purpose_kind": kind,
                   "purpose": "Sample visit", "to_place": "Sample place",
               "allow_duplicate": true}),
        );
        cmd(&mut h, "mileage_rate.delete", json!({"rate": r["id"]}));
    }
    h.state_mut().set_today("2027-01-05");
    h.run();
    (h, b)
}

const OLD_RATES: &str =
    "2 trips were saved with a different standard rate than the one for their date.";

#[test]
fn tf13_mileage_offers_to_reapply_rates() {
    let (mut h, _b) = trips_book();
    open_feature(&mut h, "Mileage");
    assert!(has(&h, OLD_RATES));
    click(&mut h, "Re-apply rates…");
    assert_eq!(value(&h, "Re-apply from"), "2027-01-02");
    assert_eq!(value(&h, "Re-apply to"), "2027-01-02");
    click(&mut h, "Preview");
    assert!(has(&h, "2 trips change; total difference -0.50."));
    assert_eq!(
        cmd(&mut h, "mileage.rate_check", json!({}))["trips"],
        2,
        "a preview changes nothing"
    );
    click(&mut h, "Apply");
    assert!(!has(&h, OLD_RATES));
    assert_eq!(cmd(&mut h, "mileage.rate_check", json!({}))["trips"], 0);
}

fn open_rates(h: &mut H) {
    h.state_mut().navigate(View::Settings);
    h.run();
    settings_section(h, "Mileage");
}

#[test]
fn tf12_rates_table_shows_built_in_rates() {
    let (mut h, _b) = trips_book();
    open_rates(&mut h);
    assert_eq!(h.query_all_by_label("IRS rate").count(), 4);
    assert!(!has(&h, "Delete rate Business from 2027-01-01"));
    assert!(has(&h, "Delete rate Business from 2026-07-01"));
    assert!(has_contains(&h, "does not download new ones"));
    click(&mut h, "Edit rate Business from 2027-01-01");
    retype(&mut h, "Cents per mile", "71");
    click(&mut h, "Save");
    assert!(has(&h, "71.0¢") && !has(&h, "76.5¢"));
    assert_eq!(h.query_all_by_label("IRS rate").count(), 3);
    click(&mut h, "Delete rate Business from 2027-01-01");
    assert!(has(&h, "76.5¢"));
    assert_eq!(h.query_all_by_label("IRS rate").count(), 4);
}

fn features(h: &mut H) {
    h.set_size(vec2(1280.0, 4000.0));
    click(h, "Settings");
    settings_section(h, "Features");
}

fn enabled(h: &mut H, module: &str) -> bool {
    cmd(h, "module.list", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["name"] == module && m["enabled"] == true)
}

const NOT_YET: &str = "Not available yet. You can turn this off.";

#[test]
fn tf16_planned_features() {
    let (mut h, _b) = harness_with_chart();
    features(&mut h);
    assert!(has_contains(
        &h,
        "Features marked Planned are not available yet."
    ));
    assert_eq!(h.query_all_by_label("Planned").count(), 5);
    let before = cmd(&mut h, "module.list", json!({}));
    for title in [
        "Progress invoicing",
        "Sales orders",
        "Recurring invoices",
        "Inventory",
        "Time",
    ] {
        let name = format!("{title}, planned, not available yet");
        assert!(disabled(&h, &name), "{name}");
        let at = h.get_by_label(&name).rect().center();
        h.click_at(at);
        h.run();
        h.get_by_label(&name).focus();
        h.run();
        h.key_press(Key::Space);
        h.run();
    }
    assert_eq!(cmd(&mut h, "module.list", json!({})), before);
    assert!(!has(&h, NOT_YET));
    assert!(!disabled(&h, "Estimates"));
}

/// Turn a planned feature on in the book's file, as an older version did.
fn turned_on(module: &str) -> (H, TestBook) {
    let (mut h, b) = harness_with_chart();
    for m in ["estimates", "1099"] {
        cmd(&mut h, "module.enable", json!({"module": m}));
    }
    drop(h);
    let mut s = mk_store::Store::open(&b.path).unwrap();
    s.write(|tx| tx.set_setting(module, "enabled", &json!(true), "test"))
        .unwrap();
    drop(s);
    let mut app = mk_ui::ctl::App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        iso_config(),
    );
    app.open_book(b.path.to_str().unwrap());
    (harness(app), b)
}

#[test]
fn tf16_a_planned_feature_that_is_on() {
    let (mut h, _b) = turned_on("progress-invoicing");
    features(&mut h);
    assert!(has(&h, NOT_YET));
    assert!(!disabled(&h, "Progress invoicing"));
    click(&mut h, "Estimates");
    assert!(has_contains(
        &h,
        "estimates is required by enabled module(s): progress-invoicing"
    ));
    click(&mut h, "Progress invoicing");
    assert!(!enabled(&mut h, "progress-invoicing"));
    assert!(!has(&h, NOT_YET));
    assert!(disabled(
        &h,
        "Progress invoicing, planned, not available yet"
    ));
    click(&mut h, "Estimates");
    assert!(!enabled(&mut h, "estimates"));
    cmd(&mut h, "history.undo", json!({}));
    cmd(&mut h, "history.undo", json!({}));
    assert!(enabled(&mut h, "progress-invoicing"));
}

// ----- text sizes and narrow windows ----------------------------------------------------

/// Text size, and a window as narrow as the other screens are checked at, tall enough
/// for the whole page.
const SIZES: [(u32, f32, f32); 3] = [
    (100, 900.0, 2400.0),
    (150, 1000.0, 3600.0),
    (200, 1400.0, 4800.0),
];

#[allow(clippy::float_arithmetic)]
fn fits(h: &H, labels: &[&str]) {
    let w = h.window_rect();
    for l in labels {
        let n = h.query_all_by_label(l).next().unwrap_or_else(|| {
            panic!(
                "no {l:?} at {w:?}: {:?}",
                h.query_all_by_label_contains("2027-01-01")
                    .map(|n| (n.label(), n.rect()))
                    .collect::<Vec<_>>()
            )
        });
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
fn the_screens_fit() {
    for (percent, w, height) in SIZES {
        let (mut h, _b) = law_book();
        resize(&mut h, percent, w, height);
        open_1099(&mut h);
        fits(
            &h,
            &[
                WARNING,
                "IRS amount: 600.00",
                &format!("Use IRS amount for {BOX_10}"),
            ],
        );
        let (mut h, _b) = trips_book();
        resize(&mut h, percent, w, height);
        open_feature(&mut h, "Mileage");
        fits(&h, &[OLD_RATES, "Re-apply rates…"]);
        // Beside the Settings list the rate table needs a little more room.
        let room = f32::from(u8::try_from((percent - 100) * 2).unwrap());
        let (mut h, _b) = trips_book();
        resize(&mut h, percent, w + room, height);
        open_rates(&mut h);
        fits(
            &h,
            &[
                "IRS rate",
                "Edit rate Charity from 2027-01-01",
                "Delete rate Charity from 2026-07-01",
            ],
        );
        let (mut h, _b) = turned_on("progress-invoicing");
        resize(&mut h, percent, w, height);
        click(&mut h, "Settings");
        settings_section(&mut h, "Features");
        fits(&h, &["Planned", NOT_YET]);
    }
}
