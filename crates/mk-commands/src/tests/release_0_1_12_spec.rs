//! release-0.1.12.md acceptance tests at the command level (TF1–TF5, TF7–TF15, TF17,
//! TF18); the screens' own (TF6, TF13, TF16) are in `mk-views/tests/ui/release_0_1_12.rs`.

use super::*;
use crate::modules::CATALOG;

const KEYS: [&str; 6] = [
    "nec",
    "rents",
    "royalties",
    "other_income",
    "medical",
    "attorney_gross_proceeds",
];

/// The book format of 0.1.11, which 0.1.12 must not change.
const SCHEMA_0_1_11: i64 = 21;

const PLANNED: [&str; 5] = [
    "progress-invoicing",
    "sales-orders",
    "recurring-invoices",
    "inventory",
    "time",
];

fn vendors() -> Book {
    let mut b = Book::new();
    b.standard();
    b.run("module.enable", json!({"module": "1099"}));
    for (name, form, misc) in [
        ("Example Law LLP", "misc", Some("attorney_gross_proceeds")),
        ("Sample Design", "nec", None),
        ("Sample Realty", "misc", Some("rents")),
    ] {
        b.run(
            "party.create",
            json!({"name": name, "roles": ["vendor"], "tracks_1099": true, "form_1099": form,
                   "misc_box": misc, "tin_on_file": true}),
        );
    }
    b
}

/// A bill paid in full by check on the same day.
fn paid(b: &mut Book, vendor: &str, date: &str, amount: &str, check: u32) {
    b.run(
        "bill.create",
        json!({"vendor": vendor, "date": date,
               "lines": [{"account": "Expenses:Groceries", "amount": amount}]}),
    );
    b.run(
        "bill.pay",
        json!({"vendor": vendor, "date": date, "amount": amount,
               "from_account": "Assets:Checking", "check_number": check}),
    );
}

fn report(b: &mut Book, year: i32) -> Value {
    b.run(
        "report.1099",
        json!({"year": year, "include_below_threshold": true}),
    )
}

fn row(r: &Value, vendor: &str) -> Value {
    r["vendors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["vendor_name"] == vendor)
        .unwrap()
        .clone()
}

fn set_thresholds(b: &mut Book, v: Value) {
    b.run(
        "module.set_setting",
        json!({"key": "1099.thresholds", "value": v}),
    );
}

#[test]
fn tf1_published_amounts() {
    let mut b = vendors();
    for (year, published, general) in [
        (2024, 2025, "600.00"),
        (2025, 2025, "600.00"),
        (2026, 2026, "2000.00"),
        (2027, 2027, "2100.00"),
        (2028, 2027, "2100.00"),
    ] {
        let r = report(&mut b, year);
        assert_eq!(r["published_year"], published, "{year}");
        for k in KEYS {
            let want = match k {
                "royalties" => "10.00",
                "attorney_gross_proceeds" => "600.00",
                _ => general,
            };
            assert_eq!(r["published_thresholds"][k], want, "{year} {k}");
            assert_eq!(r["thresholds"][k], want, "{year} {k}");
        }
        assert_eq!(r["thresholds"].as_object().unwrap().len(), KEYS.len());
    }
}

#[test]
fn tf2_attorney_box_10() {
    for (amount, file) in [("650.00", true), ("599.99", false), ("600.00", true)] {
        let mut b = vendors();
        paid(&mut b, "Example Law LLP", "2026-04-01", amount, 101);
        let v = row(&report(&mut b, 2026), "Example Law LLP");
        assert_eq!(v["total"], amount);
        assert_eq!(v["file"], file, "{amount}");
        assert_eq!(v["box"], "10");
        assert_eq!(v["threshold"], "600.00");
    }
}

#[test]
fn tf3_nec_2026_and_2027() {
    let mut b = vendors();
    paid(&mut b, "Sample Design", "2026-04-01", "2050.00", 101);
    paid(&mut b, "Sample Design", "2027-04-01", "2050.00", 102);
    assert_eq!(row(&report(&mut b, 2026), "Sample Design")["file"], true);
    assert_eq!(row(&report(&mut b, 2027), "Sample Design")["file"], false);
    paid(&mut b, "Sample Design", "2027-05-01", "50.00", 103);
    let v = row(&report(&mut b, 2027), "Sample Design");
    assert_eq!(v["total"], "2100.00");
    assert_eq!(v["file"], true);
}

#[test]
fn tf4_nec_box_name() {
    let mut b = vendors();
    for (year, name, check) in [(2025, "1", 101), (2026, "1a", 102), (2027, "1a", 103)] {
        paid(
            &mut b,
            "Sample Design",
            &format!("{year}-04-01"),
            "3000.00",
            check,
        );
        assert_eq!(row(&report(&mut b, year), "Sample Design")["box"], name);
        let csv = b.run(
            "report.export",
            json!({"report": "report.1099", "args": {"year": year}}),
        );
        let line = format!("Sample Design,1099-NEC,{name},3000.00");
        assert!(csv["content"].as_str().unwrap().contains(&line), "{csv}");
    }
}

#[test]
fn tf5_own_amounts_and_later_years() {
    let mut b = vendors();
    let rents = |b: &mut Book, y| report(b, y)["thresholds"]["rents"].clone();
    set_thresholds(&mut b, json!({"2026": {"rents": "1500"}}));
    assert_eq!(rents(&mut b, 2026), "1500.00");
    assert_eq!(rents(&mut b, 2027), "2100.00");
    set_thresholds(
        &mut b,
        json!({"2026": {"rents": "1500"}, "2027": {"rents": "1800"}}),
    );
    for (year, want, inherited) in [
        (2025, "600.00", "600.00"),
        (2026, "1500.00", "2000.00"),
        (2027, "1800.00", "2100.00"),
        (2028, "1800.00", "1800.00"),
    ] {
        assert_eq!(rents(&mut b, year), want, "{year}");
        let r = report(&mut b, year);
        assert_eq!(r["inherited_thresholds"]["rents"], inherited, "{year}");
    }
}

/// A box whose published amount never changed keeps the user's amount from any
/// earlier year.
#[test]
fn a_box_10_amount_carries_forward() {
    let mut b = vendors();
    set_thresholds(
        &mut b,
        json!({"2025": {"attorney_gross_proceeds": "500", "rents": "500"}}),
    );
    let r = report(&mut b, 2028);
    assert_eq!(r["thresholds"]["attorney_gross_proceeds"], "500.00");
    assert_eq!(r["thresholds"]["rents"], "2100.00");
}

#[test]
fn tf8_note() {
    let mut b = vendors();
    let plain = "MoneyKeep keeps records only; it does not file 1099 forms.";
    assert_eq!(report(&mut b, 2027)["note"], plain);
    assert_eq!(report(&mut b, 2025)["note"], plain);
    assert_eq!(
        report(&mut b, 2028)["note"],
        format!(
            "{plain} The IRS amounts for 2028 are not in this version; 2027's are used. Check them before you file."
        )
    );
}

// ----- mileage --------------------------------------------------------------------------

fn miles() -> Book {
    let mut b = Book::new();
    b.standard();
    b.run("module.enable", json!({"module": "mileage"}));
    b.run("vehicle.create", json!({"name": "Van"}));
    b
}

fn trip(b: &mut Book, date: &str, kind: &str) -> Value {
    b.run(
        "trip.create",
        json!({"date": date, "miles": "100", "purpose_kind": kind,
               "purpose": "Sample visit", "to_place": "Sample place",
               "allow_duplicate": true}),
    )
}

fn rates(b: &mut Book) -> Vec<Value> {
    b.run("mileage_rate.list", json!({}))["rates"]
        .as_array()
        .unwrap()
        .clone()
}

fn built_in(b: &mut Book) -> Vec<String> {
    rates(b)
        .iter()
        .filter(|r| r["built_in"] == true)
        .map(|r| r["kind"].as_str().unwrap().to_owned())
        .collect()
}

fn built_in_id(b: &mut Book, kind: &str) -> String {
    rates(b)
        .iter()
        .find(|r| r["built_in"] == true && r["kind"] == kind)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn tf9_rates_need_no_change_to_the_book() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.moneykeep");
    let mut s = Session::create(&path, "Sample Books", "USD", "test").unwrap();
    s.invoke("module.enable", json!({"module": "mileage"}))
        .unwrap();
    let log = |s: &mut Session| s.with_store(|_, st| st.audit_entries(100).unwrap().len());
    let before = log(&mut s);
    drop(s);
    let mut s = Session::open(&path, "test").unwrap();
    let r = s.invoke("mileage_rate.list", json!({})).unwrap();
    let r = r["rates"].as_array().unwrap();
    assert_eq!(r.len(), 16);
    assert_eq!(r.iter().filter(|x| x["built_in"] == false).count(), 12);
    assert_eq!(r.iter().filter(|x| x["built_in"] == true).count(), 4);
    assert_eq!(log(&mut s), before);
    // The rows in the book are still the twelve of 0.1.11, in its format.
    let info = s.invoke("book.info", json!({})).unwrap();
    assert_eq!(info["schema_version"], SCHEMA_0_1_11);
    assert_eq!(mk_store::latest_schema_version(), SCHEMA_0_1_11);
}

#[test]
fn tf10_values_on_each_side_of_the_new_year() {
    let mut b = miles();
    for (date, kind, amount) in [
        ("2026-12-31", "business", "76.00"),
        ("2027-01-01", "business", "76.50"),
        ("2027-01-01", "medical", "22.50"),
        ("2027-01-01", "charity", "14.00"),
        ("2028-03-01", "business", "76.50"),
    ] {
        assert_eq!(trip(&mut b, date, kind)["amount"], amount, "{date} {kind}");
    }
}

#[test]
fn tf11_the_users_own_rate_wins() {
    let mut b = miles();
    b.run(
        "mileage_rate.set",
        json!({"kind": "business", "from": "2027-01-01", "cents": "80"}),
    );
    assert_eq!(built_in(&mut b), ["medical", "moving", "charity"]);
    assert_eq!(rates(&mut b).len(), 16);
    let t = trip(&mut b, "2027-01-05", "business");
    assert_eq!(t["rate_cents"], "80.0");
    // A rate that starts earlier applies until the built-in one does.
    b.run(
        "mileage_rate.set",
        json!({"kind": "medical", "from": "2026-12-15", "cents": "30"}),
    );
    let t = trip(&mut b, "2026-12-31", "medical");
    assert_eq!(t["rate_cents"], "30.0");
    let t = trip(&mut b, "2027-01-01", "medical");
    assert_eq!(t["rate_cents"], "22.5");
}

#[test]
fn tf12_changing_a_built_in_rate() {
    let mut b = miles();
    let id = built_in_id(&mut b, "business");
    let n = b.audit_len();
    let set = json!({"rate": id, "kind": "business", "from": "2027-01-01", "cents": "70"});
    let row = b.run("mileage_rate.set", set.clone());
    assert_eq!(b.audit_len(), n + 1);
    assert_eq!(row["built_in"], false);
    assert_ne!(row["id"], json!(id));
    assert_eq!(rates(&mut b).len(), 16);
    assert_eq!(trip(&mut b, "2027-02-01", "business")["rate_cents"], "70.0");
    b.run("history.undo", json!({}));
    b.run("history.undo", json!({}));
    assert_eq!(built_in(&mut b).len(), 4);
    assert_eq!(trip(&mut b, "2027-02-01", "business")["rate_cents"], "76.5");
    let row = b.run("mileage_rate.set", set);
    b.run("mileage_rate.delete", json!({"rate": row["id"]}));
    assert_eq!(built_in_id(&mut b, "business"), id);
    // Refused: deleting it, or moving it to another date or kind.
    let n = b.audit_len();
    assert_eq!(
        b.err("mileage_rate.delete", json!({"rate": id}))
            .to_string(),
        "This rate comes with MoneyKeep. Change its amount instead."
    );
    for (kind, from) in [("business", "2027-02-01"), ("medical", "2027-01-01")] {
        let e = b.err(
            "mileage_rate.set",
            json!({"rate": id, "kind": kind, "from": from, "cents": "70"}),
        );
        assert_eq!(e.to_string(), "To use another date, add a rate.");
    }
    assert_eq!(b.audit_len(), n);
}

#[test]
fn tf13_trips_saved_at_the_old_rate() {
    let mut b = miles();
    let none = b.run("mileage.rate_check", json!({}));
    assert_eq!(
        none,
        json!({"trips": 0, "from": null, "to": null, "difference": "0.00"})
    );
    // As 0.1.11 saved them: at 2026's rates.
    for (kind, old) in [("business", "76"), ("medical", "23.5")] {
        let r = b.run(
            "mileage_rate.set",
            json!({"kind": kind, "from": "2027-01-01", "cents": old}),
        );
        trip(&mut b, "2027-01-02", kind);
        b.run("mileage_rate.delete", json!({"rate": r["id"]}));
    }
    // A 2026 trip whose rate the user changed afterwards is never counted.
    trip(&mut b, "2026-08-01", "business");
    let row = rates(&mut b)
        .into_iter()
        .find(|r| r["kind"] == "business" && r["from"] == "2026-07-01")
        .unwrap();
    b.run(
        "mileage_rate.set",
        json!({"rate": row["id"], "kind": "business", "from": "2026-07-01", "cents": "79"}),
    );
    // Nor is a personal one.
    trip(&mut b, "2027-01-03", "personal");
    let n = b.audit_len();
    let c = b.run("mileage.rate_check", json!({}));
    assert_eq!(
        c,
        json!({"trips": 2, "from": "2027-01-02", "to": "2027-01-02", "difference": "-0.50"})
    );
    assert_eq!(b.audit_len(), n, "reading changes nothing");
    let period = json!({"from": c["from"], "to": c["to"]});
    let done = b.run("mileage.reapply_rates", period);
    assert_eq!(done["trips"], 2);
    assert_eq!(done["difference"], c["difference"]);
    assert_eq!(b.run("mileage.rate_check", json!({}))["trips"], 0);
}

/// The lists phones receive are checked in `mk-capture-tests` (`m13…`).
#[test]
fn tf14_a_trip_from_a_phone() {
    let mut b = miles();
    let vehicle = b.run("vehicle.list", json!({}))[0]["id"].clone();
    let actor = Actor("test".into());
    let out =
        b.s.write(|tx| -> CommandResult<_> {
            let p = crate::mileage::PhoneTrip {
                client_id: "phone-1".into(),
                date: Some("2027-01-01".into()),
                vehicle_id: vehicle.as_str().map(str::to_owned),
                purpose_kind: Some("business".into()),
                purpose: Some("Sample visit".into()),
                to_place: Some("Sample place".into()),
                miles: Some("100".into()),
                ..Default::default()
            };
            let today = "2027-01-02".parse().unwrap();
            crate::mileage::create_from_phone(&Ctx::new(tx, &actor), &p, today)
        })
        .unwrap();
    let t = b.run("trip.get", json!({"trip": out.id}));
    assert_eq!(t["rate_cents"], "76.5");
    assert_eq!(t["amount"], "76.50");
}

// ----- features -------------------------------------------------------------------------

#[test]
fn tf15_planned_modules_cannot_be_turned_on() {
    let mut b = Book::new();
    let list = b.run("module.list", json!({}));
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), CATALOG.len());
    let mut planned: Vec<&str> = list
        .iter()
        .filter(|m| m["available"] == false)
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    planned.sort_unstable();
    let mut want = PLANNED;
    want.sort_unstable();
    assert_eq!(planned, want);
    let before = b.state();
    for (m, text) in [
        ("progress-invoicing", "Progress invoicing is"),
        ("sales-orders", "Sales orders are"),
        ("recurring-invoices", "Recurring invoices are"),
        ("inventory", "Inventory is"),
        ("time", "Time is"),
    ] {
        let e = b.err("module.enable", json!({"module": m}));
        assert_eq!(e.code(), "rejected");
        assert_eq!(
            e.to_string(),
            format!("{text} planned and not available yet.")
        );
    }
    assert_eq!(b.state(), before, "no setting, not even of a requirement");
    assert_eq!(b.audit_len(), 0);
}

/// Turn a planned module on as an older version did.
fn turn_on(b: &mut Book, module: &str) {
    b.s.write(|tx| tx.set_setting(module, ENABLED_KEY, &json!(true), "test"))
        .unwrap();
}

#[test]
fn a_planned_module_that_is_on_stays_on_until_turned_off() {
    let mut b = Book::new();
    b.run("module.enable", json!({"module": "estimates"}));
    turn_on(&mut b, "progress-invoicing");
    let on = b.run("module.enable", json!({"module": "progress-invoicing"}));
    assert_eq!(on["newly_enabled"], json!([]));
    assert_eq!(
        b.err("module.disable", json!({"module": "estimates"}))
            .code(),
        "rejected"
    );
    b.run("module.disable", json!({"module": "progress-invoicing"}));
    b.run("module.disable", json!({"module": "estimates"}));
    b.run("history.undo", json!({}));
    b.run("history.undo", json!({}));
    let list = b.run("module.list", json!({}));
    let on = |m: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == m && x["enabled"] == true)
    };
    assert!(on("progress-invoicing") && on("estimates"));
    b.run("history.redo", json!({}));
    assert!(
        b.err("module.enable", json!({"module": "progress-invoicing"}))
            .to_string()
            .contains("planned")
    );
}

/// Every available module can still be turned on and off by itself (TF18).
#[test]
fn tf18_available_modules_turn_on() {
    for m in CATALOG.iter().filter(|m| m.available) {
        let mut b = Book::new();
        let out = b.run("module.enable", json!({"module": m.name}));
        assert!(
            out["enabled"].as_array().unwrap().contains(&json!(m.name)),
            "{}",
            m.name
        );
        if crate::module_settings::has_settings(m.name) {
            b.run("module.settings", json!({"module": m.name}));
        }
        b.run("module.disable", json!({"module": m.name}));
    }
}
