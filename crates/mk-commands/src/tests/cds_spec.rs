//! investments-cds.md acceptance tests CD1–CD10 and CD23 (CD11–CD20 are with the
//! SnapTrade tests in `brokerage_spec/cds.rs`; CD21 and CD22 are desktop tests).

use super::*;

fn act(b: &mut Book, account: &str, cmd: &str, args: Value) -> Value {
    let mut a = json!({"account": account});
    for (k, v) in args.as_object().unwrap() {
        a[k] = v.clone();
    }
    b.run(cmd, a)
}

fn book() -> Book {
    let mut b = Book::new();
    b.run("module.enable", json!({"module": "investments"}));
    for (name, retirement) in [("Brokerage", false), ("Rollover", true)] {
        b.account(
            json!({"name": name, "type": "asset", "subtype": "brokerage",
                         "retirement": retirement}),
        );
        b.run(
            "opening.apply",
            json!({"account": name, "amount": "50000.00", "date": "2026-10-01"}),
        );
    }
    b
}

/// The spec's test CD, without its purchase.
fn create(b: &mut Book) -> Value {
    b.run(
        "security.create",
        json!({"symbol": "CD1", "name": "Harbor CD", "kind": "cd", "coupon_rate": "4.35",
               "maturity": "2027-04-15", "payments_per_year": 2}),
    )
}

fn buy(b: &mut Book, account: &str) {
    act(
        b,
        account,
        "inv.bond_buy",
        json!({"security": "CD1", "date": "2026-10-15", "units": "25000", "price": "99.20"}),
    );
}

fn test_cd() -> Book {
    let mut b = book();
    create(&mut b);
    buy(&mut b, "Brokerage");
    b
}

fn holdings(b: &mut Book, as_of: &str) -> Value {
    b.run(
        "inv.holdings",
        json!({"accounts": ["Brokerage"], "as_of": as_of}),
    )
}

fn row(h: &Value, symbol: &str) -> Value {
    h["accounts"][0]["holdings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["symbol"] == symbol)
        .unwrap_or_else(|| panic!("no {symbol} in {h}"))
        .clone()
}

fn matured(b: &mut Book, today: &str) -> Vec<String> {
    b.run(
        "dashboard.block_data",
        json!({"dashboard": "home", "block": "attention", "today": today}),
    )["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .filter(|l| l.contains("matured"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn cd1_create_returns_the_details_and_refuses_bond_ones() {
    let mut b = book();
    let s = create(&mut b);
    assert_eq!(s["cd"]["coupon_rate"], "4.35");
    assert_eq!(s["cd"]["maturity"], "2027-04-15");
    assert_eq!(s["cd"]["payments_per_year"], 2);
    assert_eq!(s["cd"]["interest_account"], "Interest");
    assert_eq!(s["hold_at"], "cost");
    assert!(s["bond"].is_null());
    for (k, v) in [
        ("face_per_unit", json!("1000")),
        ("tax", json!("municipal")),
        ("issued", json!("2027-04-16")),
        ("first_payment", json!("2027-04-16")),
        ("coupon_rate", json!("4.12345")),
        ("payments_per_year", json!(3)),
    ] {
        let mut a = json!({"symbol": "CD2", "name": "Two", "kind": "cd", "maturity": "2027-04-15"});
        a[k] = v;
        b.err("security.create", a);
    }
    // Not known is not a guess, and only CDs have a way to be held.
    let s = b.run(
        "security.create",
        json!({"symbol": "CD2", "name": "Two", "kind": "cd"}),
    );
    assert!(s["cd"]["payments_per_year"].is_null());
    b.err(
        "security.create",
        json!({"symbol": "BD", "name": "Bond", "kind": "bond", "hold_at": "face"}),
    );
    b.err(
        "security.create",
        json!({"symbol": "ST", "name": "Stock", "kind": "stock", "coupon_rate": "4"}),
    );
}

#[test]
fn cd2_update_adds_details_to_a_used_cd() {
    let mut b = book();
    b.run(
        "security.create",
        json!({"symbol": "CD1", "name": "Harbor CD", "kind": "cd"}),
    );
    buy(&mut b, "Brokerage");
    let before = row(&holdings(&mut b, "2026-12-24"), "CD1");
    let n = b.txn_count();
    let s = b.run(
        "security.update",
        json!({"security": "CD1", "coupon_rate": "4.35", "maturity": "2027-04-15"}),
    );
    assert_eq!(s["cd"]["coupon_rate"], "4.35");
    let after = row(&holdings(&mut b, "2026-12-24"), "CD1");
    for k in ["quantity", "basis", "market_value"] {
        assert_eq!(before[k], after[k], "{k}");
    }
    assert_eq!(b.txn_count(), n);
    // An empty value clears a detail; how it is held can't be cleared away.
    let s = b.run(
        "security.update",
        json!({"security": "CD1", "coupon_rate": ""}),
    );
    assert!(s["cd"]["coupon_rate"].is_null());
    assert_eq!(s["cd"]["maturity"], "2027-04-15");
    b.run("history.undo", json!({}));
    b.run("history.undo", json!({}));
    let s = b.run("security.get", json!({"security": "CD1"}));
    assert!(
        s["cd"]["coupon_rate"].is_null() && s["cd"]["maturity"].is_null(),
        "{s}"
    );
    assert_eq!(s["hold_at"], "cost");
}

#[test]
fn cd3_interest_reminders() {
    let mut b = test_cd();
    let r = act(
        &mut b,
        "Brokerage",
        "inv.bond_reminders",
        json!({"security": "CD1", "today": "2026-10-16"}),
    );
    assert_eq!(r["dates"], json!(["2027-04-15"]));
    assert_eq!(r["amount"], "543.75");
    // Bought and issued that day: nothing is paid on the day itself, with the issue date
    // given or with only the lot to go by.
    for issued in [Some("2026-10-15"), None] {
        let mut b = test_cd();
        if let Some(d) = issued {
            b.run("security.update", json!({"security": "CD1", "issued": d}));
        }
        let r = act(
            &mut b,
            "Brokerage",
            "inv.bond_reminders",
            json!({"security": "CD1", "today": "2026-10-15"}),
        );
        assert_eq!(r["dates"], json!(["2027-04-15"]), "{issued:?}");
        assert_eq!(r["amount"], "543.75", "{issued:?}");
    }
    // All at maturity: 184 days at 4 %.
    b.run(
        "security.create",
        json!({"symbol": "CD2", "name": "Two", "kind": "cd", "coupon_rate": "4",
               "maturity": "2027-06-03", "payments_per_year": 0, "issued": "2026-12-01"}),
    );
    let args = json!({"security": "CD2", "today": "2026-12-02", "units": "10000"});
    let r = act(&mut b, "Brokerage", "inv.bond_reminders", args.clone());
    assert_eq!(r["amount"], "201.64", "{r}");
    assert_eq!(r["dates"], json!(["2027-06-03"]));
    // Without an issue date the days count from the lot.
    b.run("security.update", json!({"security": "CD2", "issued": ""}));
    act(
        &mut b,
        "Brokerage",
        "inv.bond_buy",
        json!({"security": "CD2", "date": "2026-12-01", "units": "10000", "price": "100"}),
    );
    let r = act(&mut b, "Brokerage", "inv.bond_reminders", args.clone());
    assert_eq!(r["amount"], "201.64");
    b.run(
        "security.update",
        json!({"security": "CD2", "payments_per_year": ""}),
    );
    let mut a = args;
    a["account"] = json!("Brokerage");
    let e = b.err("inv.bond_reminders", a).to_string();
    assert!(e.contains("how often it pays"), "{e}");
}

#[test]
fn cd4_maturity_line_and_redemption() {
    let mut b = test_cd();
    assert!(matured(&mut b, "2027-04-14").is_empty());
    assert_eq!(
        matured(&mut b, "2027-04-15"),
        ["Harbor CD matured — record the redemption"]
    );
    let cash = holdings(&mut b, "2027-04-15")["accounts"][0]["cash"].clone();
    assert_eq!(cash, "25200.00");
    let r = act(
        &mut b,
        "Brokerage",
        "inv.bond_redeem",
        json!({"security": "CD1"}),
    );
    assert_eq!(r["transaction"]["date"], "2027-04-15");
    let h = holdings(&mut b, "2027-04-15");
    assert_eq!(h["accounts"][0]["cash"], "50200.00");
    let g = b.run(
        "report.realized_gains",
        json!({"from": "2027-01-01", "to": "2027-12-31"}),
    );
    assert_eq!(g["total"]["gain"], "200.00", "{g}");
    assert!(matured(&mut b, "2027-04-15").is_empty());
}

#[test]
fn cd4_redemption_without_a_maturity_needs_a_date() {
    let mut b = book();
    b.run(
        "security.create",
        json!({"symbol": "CD1", "name": "Plain", "kind": "cd"}),
    );
    buy(&mut b, "Brokerage");
    b.err(
        "inv.bond_redeem",
        json!({"account": "Brokerage", "security": "CD1"}),
    );
    b.err(
        "inv.bond_sell",
        json!({"account": "Brokerage", "security": "CD1", "date": "2026-12-01",
               "units": "10.123", "price": "100"}),
    );
    // A partly redeemed CD keeps the rest at its remaining cost.
    act(
        &mut b,
        "Brokerage",
        "inv.bond_redeem",
        json!({"security": "CD1", "date": "2026-12-01", "units": "10000"}),
    );
    let r = row(&holdings(&mut b, "2026-12-24"), "CD1");
    assert_eq!(r["market_value"], "14880.00");
}

#[test]
fn cd5_terms_on_a_used_bond_change_no_value() {
    let mut b = book();
    b.run(
        "security.create",
        json!({"symbol": "BD", "name": "Bond", "kind": "bond"}),
    );
    act(
        &mut b,
        "Brokerage",
        "inv.buy",
        json!({"security": "BD", "date": "2026-10-15", "quantity": "10000", "price": "98"}),
    );
    b.run(
        "price.set",
        json!({"security": "BD", "date": "2026-10-15", "price": "98"}),
    );
    assert_eq!(
        row(&holdings(&mut b, "2026-12-24"), "BD")["market_value"],
        "9800.00"
    );
    b.err(
        "security.update",
        json!({"security": "BD", "maturity": "2030-05-15", "face_per_unit": "1000"}),
    );
    let s = b.run(
        "security.update",
        json!({"security": "BD", "coupon_rate": "4", "maturity": "2030-05-15"}),
    );
    assert_eq!(s["bond"]["face_per_unit"], "1.00");
    let r = row(&holdings(&mut b, "2026-12-24"), "BD");
    assert_eq!(r["market_value"], "9800.00");
    assert_eq!(r["face"], "10000.00");
    b.err(
        "security.update",
        json!({"security": "BD", "face_per_unit": "1000"}),
    );
    b.err("security.update", json!({"security": "BD", "maturity": ""}));
    b.err(
        "security.update",
        json!({"security": "BD", "hold_at": "cost"}),
    );
    // To a CD and back, the rate and maturity stay.
    let s = b.run("security.update", json!({"security": "BD", "kind": "cd"}));
    assert_eq!(s["cd"]["maturity"], "2030-05-15");
    assert_eq!(s["hold_at"], "cost");
    let s = b.run("security.update", json!({"security": "BD", "kind": "bond"}));
    assert_eq!(s["bond"]["coupon_rate"], "4");
    assert_eq!(s["bond"]["face_per_unit"], "1.00");
    assert!(s["cd"].is_null());
    // A bond counted in units of 1,000 can't become a CD once used.
    b.run(
        "security.create",
        json!({"symbol": "BK", "name": "Thousands", "kind": "bond", "maturity": "2030-05-15"}),
    );
    act(
        &mut b,
        "Brokerage",
        "inv.bond_buy",
        json!({"security": "BK", "date": "2026-10-15", "units": "5", "price": "98"}),
    );
    let e = b
        .err("security.update", json!({"security": "BK", "kind": "cd"}))
        .to_string();
    assert!(e.contains("counts bonds, not dollars"), "{e}");
}

#[test]
fn cd6_stock_changed_to_cd() {
    let mut b = book();
    b.run(
        "security.create",
        json!({"symbol": "CD1", "name": "Harbor CD", "kind": "stock"}),
    );
    act(
        &mut b,
        "Brokerage",
        "inv.buy",
        json!({"security": "CD1", "date": "2026-10-15", "quantity": "25000", "amount": "25000.00"}),
    );
    b.run(
        "price.set",
        json!({"security": "CD1", "date": "2026-10-15", "price": "100"}),
    );
    assert_eq!(
        row(&holdings(&mut b, "2026-12-24"), "CD1")["market_value"],
        "2500000.00"
    );
    let s = b.run("security.update", json!({"security": "CD1", "kind": "cd"}));
    assert_eq!(s["hold_at"], "cost");
    let r = row(&holdings(&mut b, "2026-12-24"), "CD1");
    assert_eq!(r["market_value"], "25000.00");
    assert_eq!(r["quoted_value"], "25000.00");
}

const CHOICES: [(&str, &str, &str); 3] = [
    ("cost", "24800.00", "0.00"),
    ("face", "25000.00", "200.00"),
    ("market", "24625.00", "-175.00"),
];

#[test]
fn cd7_cd8_value_by_choice_everywhere() {
    let mut b = test_cd();
    b.run(
        "price.set",
        json!({"security": "CD1", "date": "2026-12-24", "price": "98.50"}),
    );
    for (choice, value, gain) in CHOICES {
        b.run(
            "security.update",
            json!({"security": "CD1", "hold_at": choice}),
        );
        let h = holdings(&mut b, "2026-12-26");
        let r = row(&h, "CD1");
        assert_eq!(r["hold_at"], choice);
        assert_eq!(r["market_value"], value);
        assert_eq!(r["gain"], gain);
        assert_eq!(r["face_note"], "Bought below face by 200.00");
        if choice == "market" {
            assert!(r["quoted_value"].is_null() && r["price_note"].is_null());
            assert_eq!(r["price_date"], "2026-12-24");
        } else {
            assert_eq!(r["quoted_value"], "24625.00");
            assert_eq!(r["quoted_date"], "2026-12-24");
            let note = if choice == "cost" {
                "at cost"
            } else {
                "at face value"
            };
            assert_eq!(r["price_note"], note);
        }
        // The account: 25,200.00 cash.
        let total = |v: &str| {
            let v: mk_core::Decimal = v.parse().unwrap();
            (v + mk_core::Decimal::new(2_520_000, 2)).to_string()
        };
        let acc = &h["accounts"][0];
        assert_eq!(acc["total"], total(value).as_str());
        assert_eq!(acc["unpriced"], false);
        let l = act(
            &mut b,
            "Brokerage",
            "inv.lots",
            json!({"security": "CD1", "as_of": "2026-12-26"}),
        );
        assert_eq!(l["lots"][0]["unrealized_gain"], gain);
        let nw = b.run(
            "report.net_worth",
            json!({"from": "2026-12-01", "to": "2026-12-26", "today": "2026-12-26"}),
        );
        let worth: mk_core::Decimal = nw["net_worth"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        // The other account holds 50,000.00 in cash.
        assert_eq!(
            (worth - mk_core::Decimal::new(5_000_000, 2)).to_string(),
            total(value)
        );
        assert_eq!(nw["excluded"], json!([]));
        let p = b.run(
            "report.performance",
            json!({"from": "2026-11-01", "to": "2026-12-26", "accounts": ["Brokerage"]}),
        );
        let text = p.to_string();
        assert!(
            text.contains(&format!("\"end_value\":\"{}\"", total(value))),
            "{p}"
        );
        assert!(!text.contains("valued at cost"), "{p}");
        // The balance sheet adds up the ledger.
        let s = b.run("report.balance_sheet", json!({"as_of": "2026-12-26"}));
        let line = s["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["full_name"] == "Brokerage:CD1")
            .unwrap();
        assert_eq!(line["balance"], "24800.00");
        assert_eq!(s["balanced"], true);
    }
}

#[test]
fn cd9_a_cd_from_before_is_held_at_market() {
    // A record without `cd`, as earlier versions stored it.
    let old: crate::investments::Security = serde_json::from_value(json!({
        "id": "x", "symbol": "CD1", "name": "Old", "kind": "cd", "currency": "USD",
        "basis_method": "fifo", "methods": [], "created_at": "2026-01-01T00:00:00Z"}))
    .unwrap();
    let d = |s: &str| s.parse::<mk_core::Decimal>().unwrap();
    let v = |p: Option<&str>| {
        old.carried(d("25000"), d("24800"), p.map(d))
            .unwrap()
            .unwrap()
            .round_dp(2)
    };
    assert_eq!(old.json()["hold_at"], "market");
    assert_eq!(v(Some("98.50")), d("24625"));
    assert_eq!(v(None), d("25000"));
    // Saved again unchanged, it still has no record of its own.
    assert!(serde_json::to_value(&old).unwrap().get("cd").is_none());
}

#[test]
fn cd10_opening_wizard_records_a_cd_at_face() {
    let mut b = Book::new();
    b.run("module.enable", json!({"module": "investments"}));
    b.account(
        json!({"name": "Rollover", "type": "asset", "subtype": "brokerage", "retirement": true}),
    );
    let args = json!({"account": "Rollover", "today": "2026-12-26", "create_securities": true,
        "cash": {"amount": "0.00", "date": "2026-10-01"},
        "broker_total": "9800.00",
        "holdings": [{"symbol": "CD9", "name": "Bank CD", "kind": "cd", "shares": "10000",
                      "price": "98", "coupon_rate": "4", "maturity": "2027-04-15"}]});
    let p = b.run("opening.inv_plan", args.clone());
    assert_eq!(p["holdings"][0]["basis"], "10000.00", "{p}");
    assert_eq!(p["holdings"][0]["value"], "9800.00");
    assert_eq!(p["total"]["matches"], true, "{p}");
    b.run("opening.inv_apply", args);
    let s = b.run("security.get", json!({"security": "CD9"}));
    assert_eq!(s["cd"]["maturity"], "2027-04-15");
    act(
        &mut b,
        "Rollover",
        "inv.bond_redeem",
        json!({"security": "CD9"}),
    );
    let m = b.run(
        "inv.holdings",
        json!({"accounts": ["Rollover"], "as_of": "2027-04-15"}),
    );
    assert_eq!(m["accounts"][0]["cash"], "10000.00");
    let g = b.run(
        "report.investment_income",
        json!({"from": "2027-01-01", "to": "2027-12-31"}),
    );
    assert!(!g.to_string().contains("200.00"), "{g}");
}

#[test]
fn cd23_the_same_cd_in_a_retirement_and_a_taxable_account() {
    let mut b = test_cd();
    buy(&mut b, "Rollover");
    for a in ["Brokerage", "Rollover"] {
        act(
            &mut b,
            a,
            "inv.bond_interest",
            json!({"security": "CD1", "date": "2027-04-15", "amount": "543.75"}),
        );
        act(&mut b, a, "inv.bond_redeem", json!({"security": "CD1"}));
    }
    for (a, t) in [
        ("Interest", "1040 L2b"),
        ("Realized Gains", "Sch D → 1040 L7a"),
    ] {
        b.run("account.update", json!({"account": a, "tax_line": t}));
    }
    let t = b.run(
        "report.tax_summary",
        json!({"from": "2027-01-01", "to": "2027-12-31"}),
    );
    let line = |tag: &str| {
        t["activity"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["tax_line"] == tag)
            .map(|g| g["total"].clone())
    };
    assert_eq!(line("1040 L2b"), Some(json!("543.75")), "{t}");
    assert_eq!(line("Sch D → 1040 L7a"), Some(json!("200.00")));
    let left = t["retirement"]["left_out"].to_string();
    assert!(left.contains("543.75") && left.contains("200.00"), "{left}");
}
