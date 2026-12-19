//! connectivity-brokerage.md revision 5, acceptance tests 31–49: option trades from
//! SnapTrade (a scripted server; no network).

use super::*;

const DAY: i64 = 86_400;

/// A contract as an activity names it (`option_symbol`).
fn contract(under: &str, right: &str, strike: &str, exp: &str, mini: bool) -> Value {
    let letter = if right == "CALL" { 'C' } else { 'P' };
    let thousandths = (dec(strike) * mk_core::Decimal::ONE_THOUSAND).normalize();
    let ticker = format!(
        "{under:<6}{}{letter}{:0>8}",
        exp.replace('-', "").get(2..).unwrap(),
        thousandths.to_string()
    );
    let text = format!(
        r#"{{"id": "o-{under}-{strike}", "ticker": "{ticker}", "option_type": "{right}", "strike_price": {strike},
            "expiration_date": "{exp}", "is_mini_option": {mini}}}"#
    );
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["underlying_symbol"] = stock(under);
    v
}

fn stock(ticker: &str) -> Value {
    json!({"id": format!("s-{ticker}"), "symbol": ticker, "raw_symbol": ticker,
           "description": format!("{ticker} Inc"),
           "currency": {"id": "c-usd", "code": "USD", "name": "US Dollar"}, "figi_code": null,
           "type": {"code": "cs", "description": "Common Stock"}})
}

fn aapl() -> Value {
    contract("AAPL", "CALL", "200", "2026-12-18", false)
}

fn put() -> Value {
    contract("XYZ", "PUT", "50", "2026-12-18", false)
}

/// An activity of a contract; `v` is units, price, amount and fee.
fn opt(id: &str, kind: &str, side: &str, date: &str, v: [&str; 4], c: &Value) -> Value {
    let mut a = act(id, kind, date, v[0], v[1], v[2], v[3]);
    a["symbol"] = Value::Null;
    a["option_symbol"] = c.clone();
    a["option_type"] = json!(side);
    a["description"] = json!(format!("{kind} {side}"));
    a
}

/// A share trade of `ticker`; `v` is units, price, amount and fee.
fn shares(id: &str, kind: &str, date: &str, v: [&str; 4], ticker: &str) -> Value {
    let mut a = act(id, kind, date, v[0], v[1], v[2], v[3]);
    a["symbol"] = stock(ticker);
    a["description"] = json!(format!("{kind} {ticker}"));
    a
}

fn feed(p: &Snap, acts: Vec<Value>) {
    p.fake.with(|s| s.activities.insert("acct-1".into(), acts));
}

/// A connected book whose provider has these activities and nothing else.
fn start(acts: Vec<Value>) -> Snap {
    let mut p = snap_book();
    p.fake.with(|s| {
        s.balances.insert("acct-1".into(), Vec::new());
        s.positions.insert("acct-1".into(), Vec::new());
    });
    feed(&p, acts);
    snap_connect(&mut p);
    p
}

fn stage(p: &mut Snap) -> Value {
    let r = snap_sync(p);
    assert!(r["batch"].is_string(), "{r}");
    assert!(r["committed"].is_null(), "{r}");
    snap_batch(p, &r)
}

/// The rows the review shows.
fn visible(batch: &Value) -> Vec<Value> {
    inv_rows(batch)
        .into_iter()
        .filter(|r| r["class"] != "paired")
        .collect()
}

fn clean(batch: &Value) {
    for r in inv_rows(batch) {
        assert_eq!(r["needs_review"], false, "{r}");
    }
}

fn action<'a>(rows: &'a [Value], word: &str) -> &'a Value {
    rows.iter()
        .find(|r| r["inv_action"] == word)
        .unwrap_or_else(|| panic!("no {word} row in {rows:?}"))
}

fn notes(r: &Value) -> String {
    r["notes"].to_string()
}

fn gains(p: &mut Snap) -> Vec<Value> {
    let r = p.b.run(
        "report.realized_gains",
        json!({"from": "2026-01-01", "to": "2027-12-31"}),
    );
    r["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["rows"].as_array().unwrap().clone())
        .collect()
}

fn basis(p: &mut Snap, symbol: &str) -> String {
    p.b.run(
        "account.balance",
        json!({"account": format!("Assets:Brokerage:{symbol}")}),
    )["value"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Units of a security in the brokerage account ("0" when it has no account yet).
fn units(p: &mut Snap, symbol: &str) -> String {
    let account = format!("Assets:Brokerage:{symbol}");
    if p.b
        .try_run("account.balance", json!({"account": account}))
        .is_err()
    {
        return "0".into();
    }
    match p.b.shown(&account, symbol).as_str() {
        "absent" => "0".into(),
        x => x.to_owned(),
    }
}

fn cash(p: &mut Snap) -> mk_core::Decimal {
    p.b.shown("Assets:Brokerage", "USD")
        .parse()
        .unwrap_or_default()
}

fn dec(s: &str) -> mk_core::Decimal {
    s.parse().unwrap()
}

/// The next sync brings nothing but duplicates, and posts nothing.
fn all_duplicates(p: &mut Snap, days: i64) {
    let known: Vec<Value> = batches(p);
    let n = p.b.txn_count();
    set_now(&mut p.b, NOW + days * DAY);
    let r = snap_sync(p);
    assert!(r["committed"].is_null(), "{r}");
    let new: Vec<Value> = batches(p)
        .into_iter()
        .filter(|id| !known.contains(id))
        .collect();
    assert_eq!(new.len(), 1, "{r}");
    let rows = inv_rows(&p.b.run("import.get", json!({"batch": new[0]})));
    assert!(!rows.is_empty());
    for r in rows {
        assert_eq!(r["class"], "duplicate", "{r}");
    }
    assert_eq!(p.b.txn_count(), n);
}

/// Ids of every import, whatever its status.
fn batches(p: &mut Snap) -> Vec<Value> {
    ["staged", "committed", "discarded"]
        .iter()
        .flat_map(|s| {
            p.b.run("import.list", json!({"status": s}))
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b["id"].clone())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn set_row(p: &mut Snap, row: &Value, args: Value) -> Value {
    let mut a = json!({"batch": row["batch"], "row": row["id"]});
    for (k, v) in args.as_object().unwrap() {
        a[k] = v.clone();
    }
    p.b.run("import.set_inv_row", a)
}

fn get(p: &mut Snap, batch: &Value) -> Value {
    p.b.run("import.get", json!({"batch": batch["id"]}))
}

fn auto(p: &mut Snap) {
    let c = conn_of(p);
    p.b.run(
        "connect.link_account",
        json!({"connection": c["id"], "remote_account": "acct-1",
               "account": "Assets:Brokerage", "auto_commit": true}),
    );
}

fn round_trip() -> Vec<Value> {
    vec![
        opt(
            "o1",
            "BUY",
            "BUY_TO_OPEN",
            "2026-09-02",
            ["2", "5.10", "-1021.30", "1.30"],
            &aapl(),
        ),
        opt(
            "o2",
            "SELL",
            "SELL_TO_CLOSE",
            "2026-09-10",
            ["-2", "7.00", "1398.70", "1.30"],
            &aapl(),
        ),
    ]
}

fn sold_put(date: &str) -> Value {
    opt(
        "p1",
        "SELL",
        "SELL_TO_OPEN",
        date,
        ["-1", "2.00", "199.35", "0.65"],
        &put(),
    )
}

fn assigned(date: &str) -> Value {
    opt(
        "e1",
        "OPTIONASSIGNMENT",
        "",
        date,
        ["1", "0", "0", "0"],
        &put(),
    )
}

fn put_shares(id: &str, date: &str, n: &str, amount: &str) -> Value {
    shares(id, "BUY", date, [n, "50.00", amount, "0"], "XYZ")
}

/// A position of a contract (`instrument` of kind `option`).
fn position(symbol: &str, c: &Value, n: &str, price: &str) -> Value {
    let mut v: Value = serde_json::from_str(&format!(
        r#"{{"units": {n}, "price": {price}, "cost_basis": null, "currency": "USD", "cash_equivalent": false}}"#
    ))
    .unwrap();
    let mut i = c.clone();
    i["kind"] = json!("option");
    i["symbol"] = json!(symbol);
    i["currency"] = json!("USD");
    i.as_object_mut().unwrap().remove("ticker");
    v["instrument"] = i;
    v
}

#[test]
fn rev5_test31_bought_and_sold() {
    let mut p = start(round_trip());
    let batch = stage(&mut p);
    clean(&batch);
    let rows = inv_rows(&batch);
    assert_eq!(rows.len(), 2);
    assert_eq!(action(&rows, "option_buy")["amount"], "1021.30");
    assert_eq!(action(&rows, "option_sell")["amount"], "1398.70");
    assert_eq!(action(&rows, "option_buy")["symbol"], "AAPL 261218 C200");
    p.b.commit(&batch);
    let s =
        p.b.run("security.get", json!({"security": "AAPL 261218 C200"}));
    assert_eq!(s["option"]["multiplier"], "100");
    assert_eq!(
        p.b.run("security.get", json!({"security": "AAPL"}))["kind"],
        "stock"
    );
    let g = gains(&mut p);
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0]["gain"], "377.40");
    assert_eq!(g[0]["term"], "short");
    assert_eq!(cash(&mut p), dec("377.40"));
    assert!(unrecorded(&mut p, false).is_empty());
    all_duplicates(&mut p, 1);
    assert_eq!(units(&mut p, "AAPL 261218 C200"), "0");
}

#[test]
fn rev5_test32_written_and_bought_back() {
    let mut p = start(vec![
        sold_put("2026-09-02"),
        opt(
            "p2",
            "BUY",
            "BUY_TO_CLOSE",
            "2026-09-10",
            ["1", "0.50", "-50.65", "0.65"],
            &put(),
        ),
    ]);
    let batch = stage(&mut p);
    clean(&batch);
    p.b.commit(&batch);
    let g = gains(&mut p);
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0]["gain"], "148.70");
    assert_eq!(g[0]["term"], "short");
    assert_eq!(units(&mut p, "XYZ 261218 P50"), "0");
}

#[test]
fn rev5_test33_order_within_one_day() {
    let mut p = start(vec![
        opt(
            "a-first",
            "BUY",
            "BUY_TO_CLOSE",
            "2026-09-02",
            ["1", "0.50", "-50.65", "0.65"],
            &put(),
        ),
        sold_put("2026-09-02"),
    ]);
    let batch = stage(&mut p);
    clean(&batch);
    p.b.commit(&batch);
    assert_eq!(gains(&mut p)[0]["gain"], "148.70");
    assert_eq!(units(&mut p, "XYZ 261218 P50"), "0");
}

fn by_hand(p: &mut Snap) {
    p.b.run(
        "security.create",
        json!({"kind": "option", "underlying": "AAPL", "right": "call", "strike": "200",
               "expiration": "2026-12-18"}),
    );
}

#[test]
fn rev5_test34_option_made_by_hand_is_used() {
    let mut p = start(vec![round_trip().remove(0)]);
    by_hand(&mut p);
    // The position writes the same contract without padding.
    p.fake.with(|s| {
        s.positions.insert(
            "acct-1".into(),
            vec![position("AAPL261218C00200000", &aapl(), "2", "6.00")],
        )
    });
    let r = snap_sync(&mut p);
    assert_eq!(r["holdings"][0]["agree"], true, "{r}");
    let batch = snap_batch(&mut p, &r);
    clean(&batch);
    let opts: Vec<Value> = batch["sections"][0]["securities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["key"].as_str().unwrap().starts_with("OCC:"))
        .cloned()
        .collect();
    assert_eq!(opts.len(), 1, "{opts:?}");
    assert!(opts[0]["proposed"].is_null(), "{opts:?}");
    let count = |p: &mut Snap| {
        p.b.run("security.list", json!({}))
            .as_array()
            .unwrap()
            .len()
    };
    let before = count(&mut p);
    p.b.commit(&batch);
    assert_eq!(count(&mut p), before);
}

#[test]
fn rev5_test35_plain_sell() {
    let sell = |n: &str, amount: &str| {
        opt(
            "s1",
            "SELL",
            "",
            "2026-09-10",
            [n, "7.00", amount, "0"],
            &aapl(),
        )
    };
    let hold = opt(
        "b1",
        "BUY",
        "BUY_TO_OPEN",
        "2026-09-02",
        ["1", "5.00", "-500.00", "0"],
        &aapl(),
    );
    let mut p = start(vec![hold.clone(), sell("-1", "700.00")]);
    let b = stage(&mut p);
    clean(&b);
    action(&inv_rows(&b), "option_sell");
    let mut p = start(vec![sell("-1", "700.00")]);
    let b = stage(&mut p);
    clean(&b);
    action(&inv_rows(&b), "option_write");
    let mut p = start(vec![hold, sell("-2", "1400.00")]);
    let b = stage(&mut p);
    let rows = inv_rows(&b);
    assert!(
        rows.iter()
            .any(|r| r["row"]["external_id"] == "s1" && r["needs_review"] == true),
        "{rows:?}"
    );
}

#[test]
fn rev5_test36_mini_option() {
    let buy = |mini| {
        opt(
            "m1",
            "BUY",
            "BUY_TO_OPEN",
            "2026-09-02",
            ["1", "3.00", "-30.00", "0"],
            &contract("AAPL", "CALL", "200", "2026-12-18", mini),
        )
    };
    let mut p = start(vec![buy(true)]);
    let b = stage(&mut p);
    clean(&b);
    p.b.commit(&b);
    let s =
        p.b.run("security.get", json!({"security": "AAPL 261218 C200"}));
    assert_eq!(s["option"]["multiplier"], "10");
    let mut p = start(vec![buy(false)]);
    let b = stage(&mut p);
    assert_eq!(inv_rows(&b)[0]["needs_review"], true);
}

#[test]
fn rev5_test37_expired() {
    for n in ["1", "-1", "0"] {
        let mut p = start(vec![
            sold_put("2026-12-01"),
            opt(
                "x1",
                "OPTIONEXPIRATION",
                "",
                "2026-12-21",
                [n, "0", "0", "0"],
                &put(),
            ),
        ]);
        set_now(&mut p.b, NOW + 85 * DAY);
        let b = stage(&mut p);
        clean(&b);
        assert_eq!(
            action(&inv_rows(&b), "option_expire")["date"],
            "2026-12-18",
            "units {n}"
        );
        p.b.commit(&b);
        let g = gains(&mut p);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0]["gain"], "199.35");
        assert_eq!(g[0]["term"], "short");
        assert_eq!(units(&mut p, "XYZ 261218 P50"), "0");
    }
}

#[test]
fn rev5_test38_assigned_with_its_share_trade() {
    let mut p = start(vec![sold_put("2026-09-27")]);
    let b = stage(&mut p);
    p.b.commit(&b);
    assert_eq!(cash(&mut p), dec("199.35"));
    feed(
        &p,
        vec![
            sold_put("2026-09-27"),
            assigned("2026-09-29"),
            put_shares("t1", "2026-09-30", "100", "-5000.00"),
        ],
    );
    set_now(&mut p.b, NOW + DAY);
    let b = stage(&mut p);
    clean(&b);
    let rows: Vec<Value> = visible(&b)
        .into_iter()
        .filter(|r| r["class"] == "new")
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let e = action(&rows, "option_assigned");
    assert_eq!(e["summary"], "Assigned: 100 sh. XYZ at 50");
    assert_eq!(e["amount"], "5000.00");
    assert_eq!(e["raws"].as_array().unwrap().len(), 2);
    assert_eq!(b["counts"]["new"], 1, "{}", b["counts"]);
    let n = p.b.txn_count();
    p.b.commit(&b);
    assert_eq!(p.b.txn_count(), n + 1);
    assert_eq!(units(&mut p, "XYZ"), "100");
    assert_eq!(basis(&mut p, "XYZ"), "4800.65");
    assert_eq!(units(&mut p, "XYZ 261218 P50"), "0");
    assert_eq!(cash(&mut p), dec("-4800.65"), "5,000.00 less");
    all_duplicates(&mut p, 2);
}

#[test]
fn rev5_test39_held_call_exercised() {
    let c = contract("XYZ", "CALL", "100", "2026-12-18", false);
    let mut p = start(vec![
        opt(
            "c1",
            "BUY",
            "BUY_TO_OPEN",
            "2026-09-02",
            ["1", "3.00", "-300.00", "0"],
            &c,
        ),
        opt(
            "e1",
            "OPTIONEXERCISE",
            "",
            "2026-09-18",
            ["-1", "0", "0", "0"],
            &c,
        ),
        shares(
            "t1",
            "BUY",
            "2026-09-18",
            ["100", "100.00", "-10005.00", "5.00"],
            "XYZ",
        ),
    ]);
    let b = stage(&mut p);
    clean(&b);
    let rows = visible(&b);
    assert_eq!(action(&rows, "option_exercise")["commission"], "5.00");
    p.b.commit(&b);
    assert_eq!(units(&mut p, "XYZ"), "100");
    assert_eq!(basis(&mut p, "XYZ"), "10305.00");
}

#[test]
fn rev5_test40_share_trade_arrives_later() {
    let with_shares = || {
        vec![
            sold_put("2026-09-25"),
            assigned("2026-09-28"),
            put_shares("t1", "2026-09-29", "100", "-5000.00"),
        ]
    };
    // (a) Both come in the next sync's batch, as one row.
    let mut p = start(vec![sold_put("2026-09-25")]);
    let b = stage(&mut p);
    p.b.commit(&b);
    auto(&mut p);
    feed(&p, vec![sold_put("2026-09-25"), assigned("2026-09-28")]);
    set_now(&mut p.b, NOW + DAY);
    let b = stage(&mut p);
    let rows = inv_rows(&b);
    let e = action(&rows, "option_assigned");
    assert_eq!(e["needs_review"], true);
    assert!(notes(e).contains("has not arrived yet"), "{e}");
    feed(&p, with_shares());
    set_now(&mut p.b, NOW + 2 * DAY);
    let b = stage(&mut p);
    let rows: Vec<Value> = visible(&b)
        .into_iter()
        .filter(|r| r["class"] == "new")
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["needs_review"], false, "{rows:?}");
    p.b.commit(&b);
    assert_eq!(basis(&mut p, "XYZ"), "4800.65");

    // (b) The event was added first.
    let mut p = start(vec![sold_put("2026-09-25"), assigned("2026-09-28")]);
    let b = stage(&mut p);
    p.b.commit(&b);
    assert_eq!(basis(&mut p, "XYZ"), "4800.65");
    feed(&p, with_shares());
    set_now(&mut p.b, NOW + DAY);
    let b = stage(&mut p);
    let rows = inv_rows(&b);
    let t = rows
        .iter()
        .find(|r| r["row"]["external_id"] == "t1")
        .unwrap();
    assert_eq!(t["class"], "match", "{t}");
    let n = p.b.txn_count();
    p.b.commit(&b);
    assert_eq!(p.b.txn_count(), n);
    assert_eq!(units(&mut p, "XYZ"), "100");
    all_duplicates(&mut p, 2);
}

/// The share trade is in the books as a plain purchase; the assignment comes after.
fn plain_first() -> Snap {
    let mut p = start(vec![
        sold_put("2026-09-25"),
        put_shares("t1", "2026-09-29", "100", "-5000.00"),
    ]);
    let b = stage(&mut p);
    p.b.commit(&b);
    assert_eq!(basis(&mut p, "XYZ"), "5000.00");
    feed(
        &p,
        vec![
            sold_put("2026-09-25"),
            put_shares("t1", "2026-09-29", "100", "-5000.00"),
            assigned("2026-09-28"),
        ],
    );
    set_now(&mut p.b, NOW + DAY);
    p
}

#[test]
fn rev5_test41_replaces_a_plain_purchase() {
    let mut p = plain_first();
    let b = stage(&mut p);
    let e = action(&inv_rows(&b), "option_assigned").clone();
    assert_eq!(e["needs_review"], true);
    assert!(notes(&e).contains("Replace the share trade"), "{e}");
    let before = p.b.state();
    set_row(&mut p, &e, json!({"replace": true}));
    let b = get(&mut p, &b);
    clean(&b);
    p.b.commit(&b);
    assert_eq!(units(&mut p, "XYZ"), "100");
    assert_eq!(basis(&mut p, "XYZ"), "4800.65");
    assert_eq!(cash(&mut p), dec("-4800.65"));
    p.b.run("history.undo", json!({}));
    assert_eq!(p.b.state(), before);
    assert_eq!(basis(&mut p, "XYZ"), "5000.00");
    p.b.commit(&b);
    all_duplicates(&mut p, 2);
}

/// The purchase was typed in by hand, and both activities arrive together.
#[test]
fn rev5_test41_replaces_a_purchase_entered_by_hand() {
    let mut p = start(vec![sold_put("2026-09-25")]);
    let b = stage(&mut p);
    p.b.commit(&b);
    p.b.run(
        "inv.buy",
        json!({"account": "Assets:Brokerage", "security": "XYZ", "date": "2026-09-29",
               "quantity": "100", "price": "50.00"}),
    );
    feed(
        &p,
        vec![
            sold_put("2026-09-25"),
            assigned("2026-09-28"),
            put_shares("t1", "2026-09-29", "100", "-5000.00"),
        ],
    );
    set_now(&mut p.b, NOW + DAY);
    let b = stage(&mut p);
    let e = action(&inv_rows(&b), "option_assigned").clone();
    assert!(notes(&e).contains("Replace the share trade"), "{e}");
    set_row(&mut p, &e, json!({"replace": true}));
    p.b.commit(&b);
    assert_eq!(units(&mut p, "XYZ"), "100");
    assert_eq!(basis(&mut p, "XYZ"), "4800.65");
    all_duplicates(&mut p, 2);
}

#[test]
fn rev5_test41_not_when_reconciled() {
    let mut p = plain_first();
    let list = p.b.run("txn.list", json!({}));
    let t = list
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["date"] == "2026-09-29")
        .unwrap();
    let splits: Vec<Value> = (0..t["splits"].as_array().unwrap().len())
        .map(|i| json!({"id": t["id"], "split": i, "state": "r"}))
        .collect();
    p.b.run("txn.set_reconcile", json!({"splits": splits}));
    let b = stage(&mut p);
    let e = action(&inv_rows(&b), "option_assigned").clone();
    assert_eq!(e["needs_review"], true);
    assert!(notes(&e).contains("reconciled"), "{e}");
    set_row(&mut p, &e, json!({"replace": true}));
    let err = p.b.err("import.commit", json!({"batch": b["id"]}));
    assert!(err.to_string().contains("reconciled"), "{err}");
    assert_eq!(units(&mut p, "XYZ"), "100");
    assert_eq!(basis(&mut p, "XYZ"), "5000.00");
}

/// Three written puts assigned, with share trades of 100 and `second`.
fn three_assigned(second: &str, amount: &str) -> Snap {
    start(vec![
        opt(
            "p1",
            "SELL",
            "SELL_TO_OPEN",
            "2026-09-02",
            ["-3", "2.00", "599.35", "0.65"],
            &put(),
        ),
        opt(
            "e1",
            "OPTIONASSIGNMENT",
            "",
            "2026-09-18",
            ["3", "0", "0", "0"],
            &put(),
        ),
        put_shares("t1", "2026-09-19", "100", "-5000.00"),
        put_shares("t2", "2026-09-19", second, amount),
    ])
}

#[test]
fn rev5_test42_several_share_trades() {
    let mut p = three_assigned("200", "-10000.00");
    let b = stage(&mut p);
    clean(&b);
    let n = p.b.txn_count();
    p.b.commit(&b);
    assert_eq!(p.b.txn_count(), n + 3, "the write and two assignments");
    assert_eq!(units(&mut p, "XYZ"), "300");
    assert_eq!(units(&mut p, "XYZ 261218 P50"), "0");
    assert_eq!(basis(&mut p, "XYZ"), "14400.65");
    all_duplicates(&mut p, 1);

    let mut p = three_assigned("100", "-5000.00");
    let b = stage(&mut p);
    let rows = inv_rows(&b);
    assert_eq!(
        action(&rows, "option_assigned")["needs_review"],
        true,
        "{rows:?}"
    );
    assert!(rows.iter().all(|r| r["class"] != "paired"), "{rows:?}");
}

#[test]
fn rev5_test43_contracts_moved_in_first() {
    let mut p = start(vec![opt(
        "s1",
        "SELL",
        "SELL_TO_CLOSE",
        "2026-09-10",
        ["-1", "6.50", "650.00", "0"],
        &aapl(),
    )]);
    let b = stage(&mut p);
    let r = inv_rows(&b)[0].clone();
    assert_eq!(r["inv_action"], "option_sell");
    assert_eq!(r["needs_review"], true);
    assert_eq!(r["proposal"]["of"], "contracts", "{r}");
    set_row(
        &mut p,
        &r,
        json!({"move_in": true, "move_in_basis": "400.00"}),
    );
    p.b.commit(&b);
    let g = gains(&mut p);
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0]["gain"], "250.00");
}

#[test]
fn rev5_test44_entered_by_hand() {
    for (amount, price, matches) in [("1021.30", "5.10", true), ("1020.00", "5.0935", false)] {
        let mut p = start(vec![round_trip().remove(0)]);
        by_hand(&mut p);
        let made = p.b.run(
            "inv.option_buy",
            json!({"account": "Assets:Brokerage", "security": "AAPL 261218 C200",
                   "date": "2026-09-02", "quantity": "2", "price": price, "commission": "1.30"}),
        );
        assert_eq!(cash(&mut p), -dec(amount));
        let b = stage(&mut p);
        let r = inv_rows(&b)[0].clone();
        let n = p.b.txn_count();
        if matches {
            assert_eq!(r["class"], "match", "{r}");
        } else {
            assert_eq!(r["class"], "new", "{r}");
            assert_eq!(r["needs_review"], true);
            assert!(
                notes(&r)
                    .replace(",0", "0")
                    .contains("You may have entered this already: 2026-09-02, 1020.00"),
                "{r}"
            );
            set_row(
                &mut p,
                &r,
                json!({"entered": made["transaction"]["id"].clone()}),
            );
            assert_eq!(inv_rows(&get(&mut p, &b))[0]["class"], "match");
        }
        p.b.commit(&b);
        assert_eq!(p.b.txn_count(), n);
        assert_eq!(units(&mut p, "AAPL 261218 C200"), "2");
        all_duplicates(&mut p, 1);
    }
}

/// A committed batch with option activities as imports stored them before revision 5.
fn before_revision(acts: Vec<Value>) -> Snap {
    let mut p = start(acts);
    let b = stage(&mut p);
    let ids: Vec<String> = inv_rows(&b)
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect();
    let batch = b["id"].as_str().unwrap().to_owned();
    for r in inv_rows(&b) {
        set_row(&mut p, &r, json!({"skip": true}));
    }
    p.b.commit(&b);
    p.b.s
        .write(|tx| -> CommandResult<()> {
            use mk_store::DocTable;
            for id in &ids {
                let mut d = tx.get_doc(DocTable::InvImportRow, id)?.unwrap();
                d.json["row"]["action"] = json!("unsupported");
                d.json["row"]["unsupported"] = json!("Options are not supported yet");
                d.json["row"]["security"] = Value::Null;
                d.json["class"] = json!("unsupported");
                d.json["action"] = json!("skip");
                d.json["needs_review"] = json!(false);
                d.json["overrides"] = json!({});
                d.json.as_object_mut().unwrap().remove("plan");
                tx.put_doc(DocTable::InvImportRow, &d)?;
            }
            let mut d = tx.get_doc(DocTable::ImportBatch, &batch)?.unwrap();
            d.json["sections"][0]["securities"] = json!([]);
            tx.put_doc(DocTable::ImportBatch, &d)?;
            // The sync above already read them the new way.
            for mut d in tx.docs(DocTable::AccountLink, None)? {
                if let Some(r) = d.json["remote"].as_object_mut() {
                    r.remove("options_read");
                    // Later trades moved the usual start to 2026-09-23.
                    r.insert("last_trade".into(), json!("2026-10-03"));
                }
                tx.put_doc(DocTable::AccountLink, &d)?;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(unrecorded(&mut p, false).len(), ids.len());
    p
}

/// `startDate` of the latest activities request.
fn asked_from(p: &Snap) -> String {
    let url = p
        .fake
        .requests()
        .into_iter()
        .rev()
        .map(|r| r.0)
        .find(|u| u.contains("/activities"))
        .unwrap();
    let at = url.find("startDate=").unwrap() + "startDate=".len();
    url[at..at + 10].to_owned()
}

/// Test 31's trades, 60 days before today.
fn old_trades() -> Vec<Value> {
    let mut v = round_trip();
    v[0]["trade_date"] = json!("2026-08-05T00:00:00.000Z");
    v[1]["trade_date"] = json!("2026-08-12T00:00:00.000Z");
    v
}

#[test]
fn rev5_test45_earlier_option_activity_is_read_again() {
    let mut p = before_revision(old_trades());
    auto(&mut p);
    // A failed read is tried again.
    p.fake.with(|s| {
        s.fail.insert("activities".into(), (500, "{}".into()));
    });
    set_now(&mut p.b, NOW + DAY);
    snap_sync(&mut p);
    assert_eq!(asked_from(&p), "2026-08-05");
    assert_eq!(unrecorded(&mut p, false).len(), 2);
    p.fake.with(|s| s.fail.clear());
    set_now(&mut p.b, NOW + 2 * DAY);
    let b = stage(&mut p);
    assert_eq!(asked_from(&p), "2026-08-05");
    clean(&b);
    let rows = inv_rows(&b);
    action(&rows, "option_buy");
    action(&rows, "option_sell");
    assert!(unrecorded(&mut p, false).is_empty());
    // The next sync starts at the usual date, and does not add them by itself either.
    set_now(&mut p.b, NOW + 3 * DAY);
    let r = snap_sync(&mut p);
    assert!(r["committed"].is_null(), "{r}");
    assert_eq!(asked_from(&p), "2026-09-23");
    p.b.commit(&b);
    assert!(unrecorded(&mut p, false).is_empty());
    assert_eq!(gains(&mut p)[0]["gain"], "377.40");
    // Later option trades that need nothing are added by themselves.
    for b in staged(&mut p) {
        p.b.run("import.discard", json!({"batch": b["id"]}));
    }
    feed(
        &p,
        vec![opt(
            "n1",
            "BUY",
            "BUY_TO_OPEN",
            "2026-10-06",
            ["1", "4.00", "-400.00", "0"],
            &aapl(),
        )],
    );
    set_now(&mut p.b, NOW + 4 * DAY);
    let r = snap_sync(&mut p);
    assert!(!r["committed"].is_null(), "{r}");
    assert_eq!(units(&mut p, "AAPL 261218 C200"), "1");
}

#[test]
fn rev5_test45_skipped_returns_to_not_recorded() {
    let mut p = before_revision(old_trades());
    set_now(&mut p.b, NOW + DAY);
    let b = stage(&mut p);
    for r in inv_rows(&b) {
        set_row(&mut p, &r, json!({"skip": true}));
    }
    assert!(unrecorded(&mut p, false).is_empty());
    p.b.commit(&b);
    let list = unrecorded(&mut p, false);
    assert_eq!(list.len(), 2, "{list:?}");
    for u in &list {
        assert_eq!(u["reason"], "Skipped in the import");
        assert_eq!(u["symbol"], "AAPL 261218 C200");
    }
}

#[test]
fn rev5_test46_ignored_and_recorded_ones() {
    let mut acts = old_trades();
    acts.push(opt(
        "o3",
        "BUY",
        "BUY_TO_OPEN",
        "2026-08-20",
        ["1", "2.00", "-200.00", "0"],
        &put(),
    ));
    let mut p = before_revision(acts);
    let list = unrecorded(&mut p, false);
    let on = |d: &str| list.iter().find(|u| u["date"] == d).unwrap()["row"].clone();
    p.b.run(
        "inv.ignore_row",
        json!({"row": on("2026-08-05"), "ignored": true}),
    );
    p.b.run(
        "inv.record_row",
        json!({"row": on("2026-08-12"), "action": "cash",
               "args": {"amount": "1398.70", "other_account": "Expenses:Groceries"}}),
    );
    set_now(&mut p.b, NOW + DAY);
    let b = stage(&mut p);
    assert_eq!(asked_from(&p), "2026-08-20");
    let rows = inv_rows(&b);
    let of = |id: &str| {
        rows.iter()
            .find(|r| r["row"]["external_id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(of("o1")["action"], "skip", "{}", of("o1"));
    assert!(notes(&of("o1")).contains("You ignored this earlier"));
    assert_eq!(of("o2")["class"], "duplicate");
    assert_eq!(of("o3")["action"], "create");
}

#[test]
fn rev5_test47_what_stays_unsupported() {
    let mut unnamed = opt(
        "u1",
        "OPTIONEXPIRATION",
        "",
        "2026-09-02",
        ["1", "0", "0", "0"],
        &aapl(),
    );
    unnamed["option_symbol"] = Value::Null;
    let mut index = contract("SPX", "CALL", "6000", "2026-12-18", false);
    index["underlying_symbol"]["type"] = json!({"code": "index", "description": "Index"});
    let trade = |id: &str, kind: &str, n: &str, c: &Value| {
        opt(
            id,
            kind,
            "BUY_TO_OPEN",
            "2026-09-03",
            [n, "1.00", "-100.00", "0"],
            c,
        )
    };
    let mut p = start(vec![
        unnamed,
        trade("u2", "BUY", "1", &index),
        trade("u3", "BUY", "0.5", &aapl()),
        trade("u4", "TRANSFER", "1", &aapl()),
    ]);
    let b = stage(&mut p);
    for r in inv_rows(&b) {
        assert_eq!(r["class"], "unsupported", "{r}");
    }
    p.b.commit(&b);
    let reasons: Vec<String> = unrecorded(&mut p, false)
        .iter()
        .map(|u| u["reason"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(reasons.len(), 4, "{reasons:?}");
    for want in [
        "The brokerage did not say which option this is",
        "Options on this kind of security are not supported yet",
        "Part of a contract is not supported",
        "This option activity is not supported yet (TRANSFER)",
    ] {
        assert!(reasons.iter().any(|r| r == want), "{want}: {reasons:?}");
    }
}

fn holds_written_put(p: &Snap) {
    p.fake.with(|s| {
        s.positions.insert(
            "acct-1".into(),
            vec![position("XYZ   261218P00050000", &put(), "-1", "1.75")],
        )
    });
}

#[test]
fn rev5_test48_written_contracts_in_the_holdings_check() {
    let mut p = start(vec![sold_put("2026-09-02")]);
    holds_written_put(&p);
    let r = snap_sync(&mut p);
    assert_eq!(r["holdings"][0]["agree"], true, "{r}");
    let b = snap_batch(&mut p, &r);
    p.b.commit(&b);
    set_now(&mut p.b, NOW + DAY);
    snap_sync(&mut p);
    let prices = p.b.run("price.list", json!({"security": "XYZ 261218 P50"}));
    assert!(prices.to_string().contains("1.75"), "{prices}");

    // Nothing of it in the book: written contracts moved in.
    let mut p = start(Vec::new());
    holds_written_put(&p);
    let r = snap_sync(&mut p);
    assert_eq!(r["holdings"][0]["agree"], false, "{r}");
    assert!(
        r.to_string()
            .contains("holds \u{2212}1 XYZ 261218 P50 (written)"),
        "{r}"
    );
    let b = snap_batch(&mut p, &r);
    p.b.run(
        "import.add_holding_row",
        json!({"batch": b["id"], "security": "OCC:XYZ261218P00050000"}),
    );
    let b = get(&mut p, &b);
    let row = action(&inv_rows(&b), "written_in").clone();
    assert_eq!(row["needs_review"], true);
    set_row(&mut p, &row, json!({"basis": "199.35"}));
    p.b.commit(&b);
    assert_eq!(units(&mut p, "XYZ 261218 P50"), "-1");
}

#[test]
fn rev5_test48_assignment_in_the_holdings_check() {
    let mut p = start(vec![sold_put("2026-09-02")]);
    let b = stage(&mut p);
    p.b.commit(&b);
    feed(
        &p,
        vec![
            assigned("2026-09-30"),
            put_shares("t1", "2026-10-01", "100", "-5000.00"),
        ],
    );
    p.fake.with(|s| {
        s.positions.insert(
            "acct-1".into(),
            vec![
                serde_json::from_str(
                    r#"{"instrument": {"kind": "stock", "symbol": "XYZ", "raw_symbol": "XYZ", "description": "XYZ Inc",
                        "currency": "USD"}, "units": 100, "price": 48.00, "currency": "USD", "cash_equivalent": false}"#,
                )
                .unwrap(),
            ],
        );
        s.balances.insert(
            "acct-1".into(),
            vec![
                serde_json::from_str(r#"{"currency": {"code": "USD"}, "cash": -4800.65}"#).unwrap(),
            ],
        );
    });
    set_now(&mut p.b, NOW + DAY);
    let r = snap_sync(&mut p);
    assert_eq!(r["holdings"][0]["agree"], true, "{r}");
}

#[test]
fn rev5_test49_contracts_traded_alike() {
    let buy = |id: &str, strike: &str| {
        opt(
            id,
            "BUY",
            "BUY_TO_OPEN",
            "2026-10-01",
            ["1", "2.00", "-200.00", "0"],
            &contract("AAPL", "CALL", strike, "2026-12-18", false),
        )
    };
    let mut p = start(vec![buy("a1", "200"), buy("a2", "210")]);
    let b = stage(&mut p);
    clean(&b);
    assert_eq!(visible(&b).len(), 2);
    p.b.commit(&b);
    assert_eq!(units(&mut p, "AAPL 261218 C200"), "1");
    assert_eq!(units(&mut p, "AAPL 261218 C210"), "1");
    // The same trade under a new id.
    feed(&p, vec![buy("b1", "200"), buy("a2", "210")]);
    all_duplicates(&mut p, 1);
}
