//! investments-cds.md, acceptance tests CD11–CD20: bonds and CDs from SnapTrade (a
//! scripted server; no network).

use super::*;

const DAY: i64 = 86_400;
/// 2026-10-20: after the Test CD was bought.
const LATER: i64 = NOW + 16 * DAY;
const CUSIP: &str = "12345AB13";
const HARBOR: &str = "HARBOR BANK 4.35%27CD FDIC INS DUE 04/15/27US";
const TREASURY: &str = "US TREASURY 4.35% DUE 05/15/35";

/// A position of the `positions/all` shape.
fn position(kind: &str, ticker: &str, name: &str, units: &str, price: &str, cost: &str) -> Value {
    serde_json::from_str(&format!(
        r#"{{"instrument": {{"kind": "{kind}", "symbol": "{ticker}", "raw_symbol": "{ticker}",
            "description": "{name}", "currency": "USD"}}, "units": {units}, "price": {price},
            "cost_basis": {cost}, "currency": "USD", "cash_equivalent": false}}"#
    ))
    .unwrap()
}

/// An activity of `ticker`; `v` is units, price, amount and fee.
fn trade(id: &str, kind: &str, date: &str, v: [&str; 4], ticker: &str, name: &str) -> Value {
    let mut a = act(id, kind, date, v[0], v[1], v[2], v[3]);
    a["symbol"] = json!({"id": format!("s-{ticker}"), "symbol": ticker, "raw_symbol": ticker,
        "description": name, "currency": {"id": "c-usd", "code": "USD", "name": "US Dollar"},
        "figi_code": null, "type": null});
    a["description"] = json!(format!("{kind} {name}"));
    a
}

fn cd(id: &str, kind: &str, date: &str, v: [&str; 4]) -> Value {
    trade(id, kind, date, v, CUSIP, HARBOR)
}

fn feed(p: &Snap, acts: Vec<Value>, positions: Vec<Value>) {
    p.fake.with(|s| {
        s.activities.insert("acct-1".into(), acts);
        s.positions.insert("acct-1".into(), positions);
        s.balances.insert("acct-1".into(), Vec::new());
    });
}

fn connected(acts: Vec<Value>, positions: Vec<Value>) -> (Snap, Value) {
    let mut p = snap_book();
    set_now(&mut p.b, LATER);
    feed(&p, acts, positions);
    snap_connect(&mut p);
    let r = snap_sync(&mut p);
    (p, r)
}

/// How a source security of a batch resolves.
fn source(batch: &Value, ticker: &str) -> Value {
    batch["sections"][0]["securities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["ticker"] == ticker)
        .unwrap_or_else(|| panic!("no {ticker} in {batch}"))
        .clone()
}

fn prices(p: &mut Snap, security: &str) -> Vec<Value> {
    p.b.run("price.list", json!({"security": security}))
        .as_array()
        .unwrap()
        .clone()
}

fn only_row(p: &mut Snap, r: &Value) -> Value {
    let rows = inv_rows(&snap_batch(p, r));
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0].clone()
}

fn home(p: &mut Snap, today: &str) -> Vec<Value> {
    p.b.run(
        "dashboard.block_data",
        json!({"dashboard": "home", "block": "attention", "today": today}),
    )["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn hints(p: &mut Snap) -> Vec<Value> {
    home(p, "2026-10-21")
        .into_iter()
        .filter(|i| i["label"].as_str().unwrap().contains("looks like"))
        .collect()
}

#[test]
fn cd11_kinds_and_details() {
    let (mut p, r) = connected(
        Vec::new(),
        vec![
            position("bond", CUSIP, HARBOR, "25000", "98.50", "99.20"),
            position("bond", "912810AB1", TREASURY, "10000", "99.00", "99.00"),
            position("stock", "CDW", "CDW CORP", "10", "200.00", "190.00"),
        ],
    );
    let b = snap_batch(&mut p, &r);
    let s = source(&b, CUSIP);
    assert_eq!(s["proposed"]["kind"], "cd", "{s}");
    assert_eq!(s["proposed"]["coupon_rate"], "4.35");
    assert_eq!(s["proposed"]["maturity"], "2027-04-15");
    assert!(s["proposed"].get("payments_per_year").is_none(), "{s}");
    assert_eq!(s["from_description"], true);
    let t = source(&b, "912810AB1");
    assert_eq!(t["proposed"]["kind"], "bond", "{t}");
    assert_eq!(t["proposed"]["payments_per_year"], 2);
    assert_eq!(t["proposed"]["maturity"], "2035-05-15");
    let c = source(&b, "CDW");
    assert_eq!(c["proposed"]["kind"], "stock", "{c}");
    assert_eq!(c["from_description"], false);

    // The review can change them; another kind reads the description anew.
    let set = |p: &mut Snap, extra: Value| {
        let mut a = json!({"batch": b["id"], "key": format!("TICKER:{CUSIP}")});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        let v = p.b.run("import.set_security", a);
        source(&v, CUSIP)
    };
    let s = set(&mut p, json!({"coupon_rate": "4.5", "maturity": ""}));
    assert_eq!(s["proposed"]["coupon_rate"], "4.5", "{s}");
    assert!(s["proposed"].get("maturity").is_none(), "{s}");
    assert_eq!(s["from_description"], false);
    let s = set(&mut p, json!({"kind": "bond"}));
    assert_eq!(s["proposed"]["coupon_rate"], "4.35", "{s}");
    assert_eq!(s["proposed"]["payments_per_year"], 2);
    let s = set(&mut p, json!({"maturity": ""}));
    assert!(s["problem"].is_string(), "{s}");
}

#[test]
fn cd11_a_cusip_without_a_kind_is_checked() {
    let (mut p, r) = connected(
        vec![trade(
            "b1",
            "BUY",
            "2026-10-15",
            ["10000", "99.00", "-9900.00", "0"],
            "037833100",
            "EXAMPLE NOTES",
        )],
        Vec::new(),
    );
    let b = snap_batch(&mut p, &r);
    let s = source(&b, "037833100");
    assert_eq!(s["proposed"]["kind"], "bond", "{s}");
    assert_eq!(s["cusip"], "037833100");
    assert_eq!(only_row(&mut p, &r)["needs_review"], true);
}

#[test]
fn cd12_a_cd_of_kind_other_is_imported() {
    let (mut p, r) = connected(
        Vec::new(),
        vec![
            position("other", CUSIP, HARBOR, "25000", "98.50", "99.20"),
            position("other", "ZZZ", "SOMETHING ELSE", "1", "1.00", "1.00"),
        ],
    );
    let b = snap_batch(&mut p, &r);
    assert_eq!(source(&b, CUSIP)["proposed"]["kind"], "cd");
    assert_eq!(b["sections"][0]["securities"].as_array().unwrap().len(), 1);
    assert!(r["warnings"].to_string().contains("not imported"), "{r}");
}

#[test]
fn cd13_an_activity_takes_the_kind_of_its_position() {
    // The activity's own description does not say it.
    let (mut p, r) = connected(
        vec![trade(
            "b1",
            "BUY",
            "2026-10-15",
            ["25000", "99.20", "-24800.00", "0"],
            CUSIP,
            "HARBOR BANK",
        )],
        vec![position("bond", CUSIP, HARBOR, "25000", "98.50", "99.20")],
    );
    let b = snap_batch(&mut p, &r);
    let s = source(&b, CUSIP);
    assert_eq!(s["proposed"]["kind"], "cd", "{s}");
    assert_eq!(s["proposed"]["maturity"], "2027-04-15");
}

#[test]
fn cd14_five_ways_of_counting() {
    for (units, price) in [
        ("25000", "99.20"),
        ("25", "99.20"),
        ("25000", "0.992"),
        ("25", "992"),
        ("250", "99.20"),
    ] {
        let (mut p, r) = connected(
            vec![cd(
                "b1",
                "BUY",
                "2026-10-15",
                [units, price, "-24800.00", "0"],
            )],
            Vec::new(),
        );
        let row = only_row(&mut p, &r);
        assert_eq!(row["quantity"], "25000", "{units} at {price}: {row}");
        assert_eq!(row["price"], "99.2", "{units} at {price}: {row}");
        assert_eq!(row["amount"], "24800.00");
        assert_eq!(row["needs_review"], false, "{units} at {price}: {row}");
        let b = snap_batch(&mut p, &r);
        p.b.commit(&b);
        let h = p.b.run("inv.holdings", json!({"as_of": "2026-10-20"}));
        let h = &h["accounts"][0]["holdings"][0];
        assert_eq!(h["quantity"], "25000", "{h}");
        assert_eq!(h["basis"], "24800.00", "{h}");
    }
}

#[test]
fn cd15_differences_and_unreadable_rows() {
    let (mut p, r) = connected(
        vec![cd(
            "b1",
            "BUY",
            "2026-10-15",
            ["25000", "99.20", "-24950.00", "0"],
        )],
        Vec::new(),
    );
    let row = only_row(&mut p, &r);
    assert_eq!(row["needs_review"], true);
    assert_eq!(row["amount"], "24950.00");
    assert!(
        row["notes"].to_string().contains(
            "The amount differs from quantity × price by 150.00. It may include accrued interest."
        ),
        "{row}"
    );

    let (mut p, r) = connected(
        vec![cd(
            "b1",
            "BUY",
            "2026-10-15",
            ["25000", "99.20", "-1.00", "0"],
        )],
        Vec::new(),
    );
    let row = only_row(&mut p, &r);
    assert_eq!(row["needs_review"], true);
    let notes = row["notes"].to_string();
    assert!(
        notes.contains("can't tell how this bond or CD is counted"),
        "{row}"
    );
    assert!(
        notes.contains("25,000") && notes.contains("99.20") && notes.contains("1.00"),
        "{row}"
    );
    let batch = r["batch"].clone();
    let e = p.b.err("import.commit", json!({"batch": batch}));
    assert!(e.to_string().contains("face amount"), "{e}");
    // The review gives the face amount and the price.
    p.b.run(
        "import.set_inv_row",
        json!({"batch": batch, "row": row["id"], "face": "25000", "price": "99.20"}),
    );
    let row = only_row(&mut p, &r);
    assert_eq!(row["quantity"], "25000", "{row}");
    assert_eq!(row["needs_review"], false, "{row}");
}

#[test]
fn cd16_positions_use_the_remembered_way() {
    let (mut p, r) = connected(
        vec![cd(
            "b1",
            "BUY",
            "2026-10-15",
            ["25", "99.20", "-24800.00", "0"],
        )],
        Vec::new(),
    );
    let b = snap_batch(&mut p, &r);
    p.b.commit(&b);
    feed(
        &p,
        Vec::new(),
        vec![position("bond", CUSIP, HARBOR, "25", "98.50", "99.20")],
    );
    set_now(&mut p.b, LATER + DAY);
    let r = snap_sync(&mut p);
    let h = &r["holdings"][0];
    assert!(h["differences"].as_array().unwrap().is_empty(), "{r}");
    assert_eq!(h["positions"][0]["provider"], "25000", "{r}");
    let last = prices(&mut p, CUSIP).last().unwrap().clone();
    assert_eq!(last["price"], "98.50", "{last}");
    assert_eq!(last["date"], "2026-10-21");

    // A new connection with nothing in the book.
    let (mut p, r) = connected(
        Vec::new(),
        vec![position("bond", CUSIP, HARBOR, "25", "98.50", "99.20")],
    );
    let h = &r["holdings"][0];
    assert!(h["differences"].as_array().unwrap().is_empty(), "{r}");
    assert_eq!(
        h["positions"][0]["message"], "Can't compare: SnapTrade reports 25 at 98.50",
        "{r}"
    );
    p.b.run(
        "security.create",
        json!({"symbol": CUSIP, "name": "Harbor CD", "kind": "cd"}),
    );
    set_now(&mut p.b, LATER + DAY);
    let r = snap_sync(&mut p);
    assert_eq!(r["holdings"][0]["positions"][0]["unknown"], true, "{r}");
    assert!(prices(&mut p, CUSIP).is_empty());
}

#[test]
fn cd16_another_way_is_checked_and_remembered_at_commit() {
    let (mut p, r) = connected(
        vec![cd(
            "b1",
            "BUY",
            "2026-10-15",
            ["25", "99.20", "-24800.00", "0"],
        )],
        Vec::new(),
    );
    let b = snap_batch(&mut p, &r);
    p.b.commit(&b);
    feed(
        &p,
        vec![cd(
            "b2",
            "BUY",
            "2026-10-19",
            ["10000", "99.00", "-9900.00", "0"],
        )],
        Vec::new(),
    );
    set_now(&mut p.b, LATER + DAY);
    let r = snap_sync(&mut p);
    let row = only_row(&mut p, &r);
    assert_eq!(row["quantity"], "10000", "{row}");
    assert_eq!(row["needs_review"], true, "{row}");
    let b = snap_batch(&mut p, &r);
    p.b.commit(&b);
    feed(
        &p,
        Vec::new(),
        vec![position("bond", CUSIP, HARBOR, "35000", "98.50", "99.20")],
    );
    set_now(&mut p.b, LATER + 2 * DAY);
    let r = snap_sync(&mut p);
    assert_eq!(r["holdings"][0]["agree"], true, "{r}");
}

#[test]
fn cd17_the_cost_of_a_cd_moved_in() {
    for (cost, basis) in [
        ("99.20", Some("24800.00")),
        ("24800", Some("24800.00")),
        ("0", None),
    ] {
        let (mut p, r) = connected(
            vec![cd(
                "t1",
                "EXTERNAL_ASSET_TRANSFER_IN",
                "2026-10-15",
                ["25000", "98.50", "0", "0"],
            )],
            vec![position("bond", CUSIP, HARBOR, "25000", "98.50", cost)],
        );
        let row = only_row(&mut p, &r);
        assert_eq!(row["quantity"], "25000", "{row}");
        assert_eq!(row["needs_review"], basis.is_none(), "{cost}: {row}");
        let Some(basis) = basis else { continue };
        let b = snap_batch(&mut p, &r);
        p.b.commit(&b);
        let h = p.b.run("inv.holdings", json!({"as_of": "2026-10-20"}));
        assert_eq!(h["accounts"][0]["holdings"][0]["basis"], basis, "{h}");
    }
}

/// A broker that shows the face as quantity, the price per 100 with four decimals and
/// the cost as the holding's total.
#[test]
fn cd17_a_total_cost_with_the_price_per_hundred() {
    let (mut p, r) = connected(
        vec![cd(
            "t1",
            "EXTERNAL_ASSET_TRANSFER_IN",
            "2026-10-15",
            ["15000", "99.8765", "0", "0"],
        )],
        vec![position(
            "bond", CUSIP, HARBOR, "15000", "99.8765", "15000.00",
        )],
    );
    let b = snap_batch(&mut p, &r);
    p.b.commit(&b);
    let id = p.b.run("security.get", json!({"security": CUSIP}))["id"].clone();
    for (hold_at, value) in [("cost", "15000.00"), ("market", "14981.48")] {
        p.b.run(
            "security.update",
            json!({"security": id, "hold_at": hold_at}),
        );
        let h = p.b.run("inv.holdings", json!({"as_of": "2026-10-20"}));
        let row = &h["accounts"][0]["holdings"][0];
        assert_eq!(row["quantity"], "15000", "{row}");
        assert_eq!(row["basis"], "15000.00", "{row}");
        assert_eq!(row["market_value"], value, "{row}");
    }
}

#[test]
fn cd18_a_cd_recorded_as_stock() {
    let mut p = snap_book();
    set_now(&mut p.b, LATER);
    let id = p.b.run(
        "security.create",
        json!({"symbol": CUSIP, "name": "Harbor CD", "kind": "stock"}),
    )["id"]
        .clone();
    p.b.run(
        "inv.buy",
        json!({"account": "Assets:Brokerage", "security": CUSIP, "date": "2026-10-01",
               "quantity": "25", "amount": "24800.00"}),
    );
    feed(
        &p,
        Vec::new(),
        vec![position("bond", CUSIP, HARBOR, "25000", "98.50", "99.20")],
    );
    snap_connect(&mut p);
    let before = prices(&mut p, CUSIP);
    snap_sync(&mut p);
    assert_eq!(prices(&mut p, CUSIP), before);
    let s = p.b.run("security.get", json!({"security": CUSIP}));
    assert_eq!(s["kind"], "stock", "{s}");
    let h = hints(&mut p);
    assert_eq!(h.len(), 1, "{h:?}");
    assert_eq!(
        h[0]["label"],
        "Harbor CD looks like a CD but is recorded as Stock"
    );
    let t = &h[0]["target"];
    assert_eq!(t["screen"], "edit_security");
    assert_eq!(t["security"], id);
    assert_eq!(t["kind"], "cd");
    assert_eq!(t["coupon_rate"], "4.35");
    assert_eq!(t["maturity"], "2027-04-15");
    assert_eq!(
        t["warning"],
        "MoneyKeep has 25; SnapTrade's figures suggest a face amount of 25,000. Correct the purchase first."
    );
    // Dismissed for this security; undo brings it back.
    p.b.run("inv.dismiss_kind_hint", json!({"security": id}));
    set_now(&mut p.b, LATER + DAY);
    snap_sync(&mut p);
    assert!(hints(&mut p).is_empty());

    // Saved with the details: the next sync stores the price and shows no line.
    let s = p.b.run(
        "security.update",
        json!({"security": CUSIP, "kind": "cd", "coupon_rate": "4.35", "maturity": "2027-04-15"}),
    );
    assert_eq!(s["kind"], "cd", "{s}");
    assert_eq!(s["cd"]["maturity"], "2027-04-15", "{s}");
    set_now(&mut p.b, LATER + 2 * DAY);
    snap_sync(&mut p);
    let last = prices(&mut p, CUSIP).last().unwrap().clone();
    assert_eq!(last["price"], "98.50", "{last}");
    assert!(hints(&mut p).is_empty());
}

#[test]
fn cd19_a_sale_and_an_unknown_type_at_maturity() {
    // 2027-04-20.
    let after = LATER + 182 * DAY;
    let held = || {
        let (mut p, r) = connected(
            vec![cd(
                "b1",
                "BUY",
                "2026-10-15",
                ["25000", "99.20", "-24800.00", "0"],
            )],
            Vec::new(),
        );
        let b = snap_batch(&mut p, &r);
        p.b.commit(&b);
        set_now(&mut p.b, after);
        p
    };
    let mut p = held();
    feed(
        &p,
        vec![cd(
            "s1",
            "SELL",
            "2027-04-15",
            ["-25000", "0", "25000.00", "0"],
        )],
        Vec::new(),
    );
    let r = snap_sync(&mut p);
    let row = only_row(&mut p, &r);
    assert_eq!(row["price"], "100", "{row}");
    assert_eq!(row["needs_review"], false, "{row}");
    let b = snap_batch(&mut p, &r);
    p.b.commit(&b);
    let g = |p: &mut Snap| {
        p.b.run(
            "report.realized_gains",
            json!({"from": "2027-01-01", "to": "2027-12-31"}),
        )["total"]["gain"]
            .clone()
    };
    assert_eq!(g(&mut p), "200.00");

    let mut p = held();
    let acts = vec![cd(
        "m1",
        "MATURITY",
        "2027-04-15",
        ["-25000", "0", "25000.00", "0"],
    )];
    feed(&p, acts, Vec::new());
    snap_sync(&mut p);
    let u = unrecorded(&mut p, false);
    assert_eq!(u.len(), 1, "{u:?}");
    assert_eq!(u[0]["suggested"], "bond_redeem", "{u:?}");
    p.b.run(
        "inv.record_row",
        json!({"row": u[0]["row"], "action": "bond_redeem",
               "args": {"security": CUSIP, "date": "2027-04-15"}}),
    );
    assert!(unrecorded(&mut p, false).is_empty());
    assert_eq!(g(&mut p), "200.00");
    set_now(&mut p.b, after + DAY);
    let r = snap_sync(&mut p);
    assert_eq!(r["new"], 0, "{r}");
    if r["batch"].is_string() {
        assert_eq!(only_row(&mut p, &r)["class"], "duplicate", "{r}");
    }
    assert!(unrecorded(&mut p, false).is_empty());
}
