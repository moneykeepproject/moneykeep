//! retirement-accounts.md acceptance tests RA1–RA16 (RA14's chart seed part is in
//! `chart/tests.rs`; RA17 is a desktop test in mk-views).

use super::*;

const Y: (&str, &str) = ("2026-01-01", "2026-12-31");

fn act(b: &mut Book, account: &str, cmd: &str, args: Value) -> Value {
    let mut a = json!({"account": account});
    for (k, v) in args.as_object().unwrap() {
        a[k] = v.clone();
    }
    b.run(cmd, a)
}

fn security(b: &mut Book, symbol: &str) {
    b.run(
        "security.create",
        json!({"symbol": symbol, "name": symbol, "kind": "stock"}),
    );
}

fn round_trip(b: &mut Book, account: &str, symbol: &str, sold_at: &str) {
    act(
        b,
        account,
        "inv.buy",
        json!({"security": symbol, "date": "2026-02-02", "quantity": "10", "price": "100.00"}),
    );
    act(
        b,
        account,
        "inv.sell",
        json!({"security": symbol, "date": "2026-05-04", "quantity": "10", "price": sold_at}),
    );
}

/// The common book of the spec.
fn book() -> Book {
    let mut b = Book::new();
    b.account(json!({"name": "Checking", "type": "asset", "subtype": "bank"}));
    b.run("module.enable", json!({"module": "investments"}));
    b.account(json!({"name": "Brokerage", "type": "asset", "subtype": "brokerage"}));
    b.account(
        json!({"name": "Rollover", "type": "asset", "subtype": "brokerage",
                     "retirement": true}),
    );
    b.account(json!({"name": "Tax Withheld", "type": "expense", "tax_line": "1040 L25b"}));
    for a in ["Brokerage", "Rollover"] {
        b.run(
            "opening.apply",
            json!({"account": a, "amount": "5000.00", "date": "2026-01-02"}),
        );
    }
    for s in ["AAA", "BBB", "CCC"] {
        security(&mut b, s);
    }
    for (a, interest, dividend, symbol, price) in [
        ("Brokerage", "100.00", "40.00", "AAA", "130.00"),
        ("Rollover", "250.00", "60.00", "BBB", "150.00"),
    ] {
        act(
            &mut b,
            a,
            "inv.interest",
            json!({"date": "2026-03-02", "amount": interest}),
        );
        act(
            &mut b,
            a,
            "inv.dividend",
            json!({"security": symbol, "date": "2026-03-03", "amount": dividend, "kind": "ordinary"}),
        );
        round_trip(&mut b, a, symbol, price);
    }
    act(
        &mut b,
        "Rollover",
        "inv.fee",
        json!({"date": "2026-04-01", "amount": "25.00"}),
    );
    for (a, t) in [
        ("Interest", "1040 L2b"),
        ("Dividends", "1040 L3b"),
        ("Realized Gains", "Sch D → 1040 L7a"),
    ] {
        b.run("account.update", json!({"account": a, "tax_line": t}));
    }
    txn(
        &mut b,
        "2026-06-15",
        &[
            ("Checking", "900.00"),
            ("Tax Withheld", "100.00"),
            ("Rollover", "-1000.00"),
        ],
    );
    b
}

fn txn(b: &mut Book, date: &str, splits: &[(&str, &str)]) {
    let splits: Vec<Value> = splits
        .iter()
        .map(|(a, v)| json!({"account": a, "value": v}))
        .collect();
    b.run("txn.create", json!({"date": date, "splits": splits}));
}

fn report(b: &mut Book, name: &str) -> Value {
    b.run(name, json!({"from": Y.0, "to": Y.1}))
}

fn tax(b: &mut Book) -> Value {
    report(b, "report.tax_summary")
}

fn line(t: &Value, tag: &str) -> String {
    t["activity"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["tax_line"] == tag)
        .map_or("-", |g| g["total"].as_str().unwrap())
        .to_owned()
}

fn rows(part: &Value) -> Vec<Value> {
    part["rows"].as_array().cloned().unwrap_or_default()
}

fn untagged(t: &Value, account: &str) -> Option<String> {
    t["untagged"]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["full_name"] == account)
        .map(|r| r["amount"].as_str().unwrap().to_owned())
}

fn left(t: &Value, account: &str) -> Option<String> {
    rows(&t["retirement"]["left_out"])
        .iter()
        .find(|r| r["full_name"] == account)
        .map(|r| r["amount"].as_str().unwrap().to_owned())
}

fn withdrawn(t: &Value) -> Vec<String> {
    rows(&t["retirement"]["withdrawals"])
        .iter()
        .map(|r| r["amount"].as_str().unwrap().to_owned())
        .collect()
}

fn assert_ra1(t: &Value) {
    assert_eq!(line(t, "1040 L2b"), "100.00", "{t}");
    assert_eq!(line(t, "1040 L3b"), "40.00");
    assert_eq!(line(t, "Sch D → 1040 L7a"), "300.00");
    assert_eq!(line(t, "1040 L25b"), "100.00");
    assert_eq!(untagged(t, "Investment Fees"), None);
}

fn assert_ra2(t: &Value) {
    for (a, v) in [
        ("Interest", "250.00"),
        ("Dividends", "60.00"),
        ("Realized Gains", "500.00"),
        ("Investment Fees", "25.00"),
    ] {
        assert_eq!(left(t, a).as_deref(), Some(v), "{a}: {t}");
    }
    assert_eq!(withdrawn(t), ["1000.00"]);
    let w = &t["retirement"]["withdrawals"];
    assert_eq!(w["total"], "1000.00");
    assert_eq!(w["rows"][0]["to"], "Checking, Tax Withheld");
    assert_eq!(w["subtotals"][0]["total"], "1000.00");
    assert!(t["retirement"]["still_counted"].is_null(), "{t}");
    assert!(t["retirement"]["check"].is_null());
}

#[test]
fn ra1_ra2_left_out_and_withdrawals() {
    let mut b = book();
    let t = tax(&mut b);
    assert_ra1(&t);
    assert_ra2(&t);
    let inc = rows(&t["investment_income"]);
    let get = |k: &str| inc.iter().find(|r| r["key"] == k);
    assert_eq!(get("realized_short").unwrap()["amount"], "300.00");
    assert!(get("fees").is_none());
}

#[test]
fn ra3_mark_off_and_undo() {
    let mut b = book();
    b.run(
        "account.update",
        json!({"account": "Rollover", "retirement": false}),
    );
    let t = tax(&mut b);
    assert_eq!(line(&t, "1040 L2b"), "350.00");
    assert_eq!(line(&t, "1040 L3b"), "100.00");
    assert_eq!(line(&t, "Sch D → 1040 L7a"), "800.00");
    assert_eq!(untagged(&t, "Investment Fees").as_deref(), Some("25.00"));
    assert!(t["retirement"].is_null(), "{t}");
    b.run("history.undo", json!({}));
    assert_ra1(&tax(&mut b));
}

#[test]
fn ra4_other_reports_do_not_change() {
    let mut b = book();
    let all = |b: &mut Book| {
        vec![
            b.run("report.net_worth", json!({"from": Y.0, "to": Y.1})),
            b.run("inv.holdings", json!({"as_of": Y.1})),
            b.run("report.performance", json!({"from": Y.0, "to": Y.1})),
            b.run("report.income_expense", json!({"from": Y.0, "to": Y.1})),
        ]
    };
    let on = all(&mut b);
    b.run(
        "account.update",
        json!({"account": "Rollover", "retirement": false}),
    );
    assert_eq!(on, all(&mut b));
}

#[test]
fn ra5_realized_gains() {
    let mut b = book();
    let r = report(&mut b, "report.realized_gains");
    assert_eq!(r["sections"][0]["gain"], "300.00");
    assert_eq!(r["total"]["gain"], "300.00");
    let ret = r["retirement"].clone();
    assert_eq!(ret["gain"], "500.00");
    assert_eq!(rows(&ret).len(), 1);
    assert_eq!(ret["rows"][0]["symbol"], "BBB");
    assert!(ret["rows"][0].get("adjustment_code").is_none());
    let one = b.run(
        "report.realized_gains",
        json!({"from": Y.0, "to": Y.1, "accounts": ["Rollover"]}),
    );
    assert_eq!(one["total"]["gain"], "0.00");
    assert_eq!(one["retirement"], ret);
}

#[test]
fn ra6_investment_income() {
    let mut b = book();
    let r = report(&mut b, "report.investment_income");
    let get = |k: &str| rows(&r).into_iter().find(|x| x["key"] == k).unwrap();
    assert_eq!(get("total")["total"], "1225.00");
    assert_eq!(get("retirement_total")["total"], "785.00");
    assert_eq!(
        get("retirement_total")["label"],
        "Of this, in retirement accounts"
    );
}

#[test]
fn ra7_ra8_ra9_ordinary_transactions() {
    let mut b = book();
    txn(
        &mut b,
        "2026-07-01",
        &[("Rollover", "10.00"), ("Interest", "-10.00")],
    );
    let t = tax(&mut b);
    assert_eq!(left(&t, "Interest").as_deref(), Some("260.00"));
    assert_eq!(line(&t, "1040 L2b"), "100.00");
    // RA8.
    b.account(json!({"name": "Salary", "type": "income", "tax_line": "1040 L1a"}));
    b.account(json!({"name": "Taxes", "type": "expense"}));
    txn(
        &mut b,
        "2026-07-02",
        &[
            ("Checking", "2000.00"),
            ("Rollover", "500.00"),
            ("Taxes", "500.00"),
            ("Salary", "-3000.00"),
        ],
    );
    let t = tax(&mut b);
    assert_eq!(line(&t, "1040 L1a"), "3000.00");
    assert_eq!(withdrawn(&t), ["1000.00"]);
    // RA9.
    b.account(json!({"name": "Employer Match", "type": "income"}));
    txn(
        &mut b,
        "2026-07-03",
        &[("Rollover", "200.00"), ("Employer Match", "-200.00")],
    );
    let t = tax(&mut b);
    assert_eq!(untagged(&t, "Employer Match").as_deref(), Some("200.00"));
    let still = rows(&t["retirement"]["still_counted"]);
    assert_eq!(still.len(), 1, "{t}");
    assert_eq!(still[0]["full_name"], "Employer Match");
    assert_eq!(still[0]["amount"], "200.00");
    // Investment income that also touches another account counts, and is listed.
    txn(
        &mut b,
        "2026-07-04",
        &[
            ("Rollover", "3.00"),
            ("Checking", "4.00"),
            ("Interest", "-7.00"),
        ],
    );
    let t = tax(&mut b);
    assert_eq!(line(&t, "1040 L2b"), "107.00");
    assert!(
        rows(&t["retirement"]["still_counted"])
            .iter()
            .any(|r| r["full_name"] == "Interest" && r["amount"] == "7.00")
    );
}

#[test]
fn ra10_moves_between_retirement_accounts() {
    let mut b = book();
    b.account(
        json!({"name": "Second", "type": "asset", "subtype": "brokerage",
                     "retirement": true}),
    );
    b.transfer("2026-08-03", "Second", "Rollover", "300.00");
    assert_eq!(withdrawn(&tax(&mut b)), ["1000.00"]);
}

fn hold_ccc(b: &mut Book) {
    act(
        b,
        "Rollover",
        "inv.shares_in",
        json!({"security": "CCC", "date": "2026-02-03", "quantity": "10",
               "lots": [{"acquired": "2026-02-03", "quantity": "10", "basis": "400.00"}]}),
    );
}

#[test]
fn ra11_holdings_taken_out() {
    for price in [true, false] {
        let mut b = book();
        hold_ccc(&mut b);
        if price {
            b.run(
                "price.set",
                json!({"security": "CCC", "date": "2026-08-01", "price": "60.00"}),
            );
        }
        act(
            &mut b,
            "Rollover",
            "inv.transfer_lots",
            json!({"security": "CCC", "date": "2026-08-03", "quantity": "10",
                   "to_account": "Brokerage"}),
        );
        let t = tax(&mut b);
        let r = rows(&t["retirement"]["withdrawals"]);
        assert_eq!(r.len(), 2, "{t}");
        assert_eq!(r[1]["amount"], if price { "600.00" } else { "400.00" });
        assert_eq!(r[1]["security"], "CCC");
        assert_eq!(r[1]["to"], "Brokerage");
        if price {
            assert!(r[1]["note"].is_null());
        } else {
            assert_eq!(r[1]["note"], "valued at cost");
        }
    }
    // Shares out of the account, not marked opening.
    let mut b = book();
    hold_ccc(&mut b);
    act(
        &mut b,
        "Rollover",
        "inv.shares_out",
        json!({"security": "CCC", "date": "2026-08-03", "quantity": "10"}),
    );
    assert_eq!(withdrawn(&tax(&mut b)), ["1000.00", "400.00"]);
}

#[test]
fn ra12_wash_sales() {
    for (sell, rebuy, flagged) in [
        ("Rollover", "Rollover", false),
        ("Brokerage", "Rollover", true),
    ] {
        let mut b = book();
        security(&mut b, "WWW");
        act(
            &mut b,
            sell,
            "inv.buy",
            json!({"security": "WWW", "date": "2026-07-01", "quantity": "10", "price": "50.00"}),
        );
        act(
            &mut b,
            sell,
            "inv.sell",
            json!({"security": "WWW", "date": "2026-09-01", "quantity": "10", "price": "30.00"}),
        );
        act(
            &mut b,
            rebuy,
            "inv.buy",
            json!({"security": "WWW", "date": "2026-09-11", "quantity": "10", "price": "31.00"}),
        );
        let r = report(&mut b, "report.realized_gains");
        assert_eq!(
            r["total"]["disallowed"],
            if flagged { "200.00" } else { "0.00" },
            "{r}"
        );
        if flagged {
            let row = rows(&r["sections"][0])
                .into_iter()
                .find(|x| x["symbol"] == "WWW")
                .unwrap();
            assert_eq!(row["adjustment_code"], "W");
            assert!(row["note"].as_str().unwrap().contains("permanently"));
        }
        let w = b.run(
            "inv.wash_check",
            json!({"security": "WWW", "date": "2026-09-01", "account": sell}),
        );
        assert_eq!(w["applies"], flagged);
    }
}

#[test]
fn ra13_unmarked_accounts_are_pointed_out() {
    let mut b = book();
    for name in ["Traditional IRA", "Miranda"] {
        b.account(json!({"name": name, "type": "asset", "subtype": "brokerage"}));
        act(
            &mut b,
            name,
            "inv.interest",
            json!({"date": "2026-03-02", "amount": "5.00"}),
        );
    }
    let t = tax(&mut b);
    assert_eq!(line(&t, "1040 L2b"), "110.00");
    let check = rows(&t["retirement"]["check"]);
    assert_eq!(check.len(), 1, "{t}");
    assert_eq!(check[0]["full_name"], "Traditional IRA");
    // Not without activity in the period.
    let t = b.run(
        "report.tax_summary",
        json!({"from": "2025-01-01", "to": "2025-12-31"}),
    );
    assert!(t["retirement"].is_null());
}

#[test]
fn ra14_only_brokerage_accounts() {
    let mut b = Book::new();
    let e = b.err(
        "account.create",
        json!({"name": "Bank IRA", "type": "asset", "subtype": "bank", "retirement": true}),
    );
    assert!(matches!(e, CommandError::Rejected(_)), "{e:?}");
    // A new book from the shipped chart has 1420 Retirement Account marked.
    b.run("chart.add", json!({"preset": "personal_1040"}));
    b.run("module.enable", json!({"module": "investments"}));
    assert_eq!(
        b.run("account.get", json!({"account": "1420"}))["retirement"],
        true
    );
    assert!(
        b.run("account.get", json!({"account": "1410"}))
            .get("retirement")
            .is_none()
    );
}

fn export(b: &mut Book, report: &str, format: &str) -> Value {
    b.run(
        "report.export",
        json!({"report": report, "format": format, "args": {"from": Y.0, "to": Y.1}}),
    )
}

#[test]
fn ra15_exports() {
    let mut b = book();
    let c = export(&mut b, "report.tax_summary", "csv");
    let c = c["content"].as_str().unwrap();
    for w in [
        "Retirement accounts: left out,1040 L2b,Rollover — Interest,,250.00",
        "Retirement accounts: left out,,Rollover — Investment Fees,,25.00",
        "2026-06-15 Rollover — Checking, Tax Withheld",
        "Retirement accounts: withdrawals,,Total,,1000.00",
    ] {
        assert!(c.contains(w), "missing {w}\n{c}");
    }
    let pdf = export(&mut b, "tax_summary", "pdf");
    let pdf = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        pdf["content_base64"].as_str().unwrap(),
    )
    .unwrap();
    let pdf = String::from_utf8_lossy(&pdf).into_owned();
    for w in ["Retirement accounts", "Withdrawals", "1,000.00", "250.00"] {
        assert!(pdf.contains(w), "missing {w} in the PDF");
    }
    let g = export(&mut b, "report.realized_gains", "csv");
    let g = g["content"].as_str().unwrap();
    let (above, below) = g.split_once("Disallowed").unwrap();
    assert!(!above.contains("BBB"), "{g}");
    assert!(below.contains("Retirement accounts (not in the totals above)"));
    assert!(below.contains("BBB"));
    assert!(
        below.contains("Total retirement accounts,,,,,1500.00,1000.00,500.00"),
        "{g}"
    );
}

#[test]
fn ra16_without_the_investments_module() {
    let mut b = book();
    b.run("module.disable", json!({"module": "investments"}));
    let t = tax(&mut b);
    assert_ra1(&t);
    assert_ra2(&t);
    assert!(t["investment_income"].is_null());
}
