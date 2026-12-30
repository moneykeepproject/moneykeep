//! general-ledger.md acceptance tests (GLn). The screens' tests are in `mk-views`.

use super::*;

/// The acceptance-test book. `role`: whether 3200 Retained Earnings exists and holds
/// the `retained_earnings` role.
pub(super) fn gl_book(role: bool) -> Book {
    let mut b = Book::new();
    for a in [
        json!({"code": "1000", "name": "Checking", "type": "asset", "subtype": "bank"}),
        json!({"code": "2100", "name": "Card", "type": "liability", "subtype": "credit-card"}),
        json!({"code": "4000", "name": "Sales", "type": "income"}),
        json!({"code": "6000", "name": "Supplies", "type": "expense"}),
        json!({"code": "6100", "name": "Rent", "type": "expense"}),
    ] {
        b.account(a);
    }
    if b.try_run(
        "account.update",
        json!({"account": "Opening Balances", "code": "3900"}),
    )
    .is_err()
    {
        b.account(json!({"code": "3900", "name": "Opening Balances", "type": "equity"}));
    }
    if role {
        let id = b.account(json!({"code": "3200", "name": "Retained Earnings", "type": "equity"}));
        give_role(&mut b, &id);
    }
    b.transfer("2025-01-05", "Checking", "Opening Balances", "1000.00");
    b.transfer("2025-06-10", "Checking", "Sales", "700.00");
    b.transfer("2025-09-15", "Rent", "Checking", "400.00");
    b.transfer("2026-02-03", "Checking", "Sales", "900.00");
    b.transfer("2026-03-10", "Supplies", "Card", "120.00");
    b.run(
        "txn.create",
        json!({"date": "2026-03-20", "splits": [
            {"account": "Checking", "value": "-350.00"},
            {"account": "Rent", "value": "300.00"},
            {"account": "Supplies", "value": "50.00"},
        ]}),
    );
    let void = b.transfer("2026-03-25", "Supplies", "Checking", "999.00");
    b.run("txn.void", json!({"id": void}));
    b.transfer("2026-04-02", "Card", "Supplies", "20.00");
    b.transfer("2026-04-15", "Card", "Checking", "100.00");
    b
}

/// Give an account the `retained_earnings` role, as a chart preset does.
fn give_role(b: &mut Book, id: &str) {
    let id = id.parse().unwrap();
    let actor = b.a.clone();
    b.s.write(|tx| -> CommandResult<()> {
        let ctx = Ctx::new(tx, &actor);
        crate::chart::roles::give(&ctx, id, crate::chart::roles::RETAINED_EARNINGS)
    })
    .unwrap();
}

/// (account, debit, credit) of each row.
fn columns(fiscal: &Value) -> Vec<(String, String, String)> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    fiscal["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (text(&r["full_name"]), text(&r["debit"]), text(&r["credit"])))
        .collect()
}

fn row(a: &str, d: &str, c: &str) -> (String, String, String) {
    (a.into(), d.into(), c.into())
}

#[test]
fn gl1_trial_balance_by_fiscal_year() {
    let mut b = gl_book(true);
    let before = b.audit_len();
    let d = b.run(
        "report.trial_balance",
        json!({"as_of": "2026-12-31", "by_fiscal_year": true}),
    );
    let f = &d["fiscal"];
    assert_eq!(f["fiscal_year_start"], "2026-01-01");
    let mut got = columns(f);
    got.sort();
    let mut want = vec![
        row("Checking", "1750.00", ""),
        row("Supplies", "150.00", ""),
        row("Rent", "300.00", ""),
        row("Retained Earnings", "", "300.00"),
        row("Opening Balances", "", "1000.00"),
        row("Sales", "", "900.00"),
    ];
    want.sort();
    assert_eq!(got, want, "Card has a zero balance and is not listed");
    assert_eq!(f["total_debit"], "2200.00");
    assert_eq!(f["total_credit"], "2200.00");
    assert_eq!(f["foreign_currency_splits_excluded"], 0);
    // The order is account.list's.
    let order: Vec<String> = b
        .run("account.list", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["full_name"].as_str().unwrap().to_owned())
        .filter(|n| got.iter().any(|g| g.0 == *n))
        .collect();
    let shown: Vec<String> = columns(f).into_iter().map(|r| r.0).collect();
    assert_eq!(shown, order);
    assert_eq!(b.audit_len(), before, "a report writes no audit entry");
}

#[test]
fn gl1_without_a_role_holder_the_line_is_computed() {
    let mut b = gl_book(false);
    let d = b.run(
        "report.trial_balance",
        json!({"as_of": "2026-12-31", "by_fiscal_year": true}),
    );
    let rows = d["fiscal"]["rows"].as_array().unwrap();
    let i = rows.iter().position(|r| r["computed"] == true).unwrap();
    assert_eq!(rows[i]["account"], Value::Null);
    assert_eq!(rows[i]["full_name"], "Retained earnings");
    assert_eq!(rows[i]["type"], "equity");
    assert_eq!(rows[i]["credit"], "300.00");
    // Last among equity.
    assert!(
        rows[..i]
            .iter()
            .any(|r| r["full_name"] == "Opening Balances")
    );
    assert!(rows[i + 1..].iter().all(|r| r["type"] != "equity"));
    assert_eq!(d["fiscal"]["total_credit"], "2200.00");
}

#[test]
fn gl1_agrees_with_the_balance_sheet() {
    for role in [true, false] {
        let mut b = gl_book(role);
        for fy in ["01-01", "07-01", "03-15"] {
            b.run(
                "module.set_setting",
                json!({"key": "book.fiscal_year_start", "value": fy}),
            );
            for day in ["2024-06-01", "2025-12-31", "2026-03-20", "2026-12-31"] {
                let t = b.run(
                    "report.trial_balance",
                    json!({"as_of": day, "by_fiscal_year": true}),
                );
                let s = b.run("report.balance_sheet", json!({"as_of": day}));
                assert_eq!(s["balanced"], true);
                assert_eq!(t["fiscal"]["fiscal_year_start"], s["fiscal_year_start"]);
                let rows = t["fiscal"]["rows"].as_array().unwrap();
                for key in ["assets", "liabilities", "equity"] {
                    for line in s[key].as_array().unwrap() {
                        if line["name"] == "Net income" {
                            continue;
                        }
                        let r = rows
                            .iter()
                            .find(|r| r["full_name"] == line["full_name"])
                            .unwrap_or_else(|| panic!("{} on {day}", line["full_name"]));
                        let side = if key == "assets" { "debit" } else { "credit" };
                        assert_eq!(r[side], line["balance"], "{day} {fy}");
                    }
                }
            }
        }
    }
}

#[test]
fn gl2_trial_balance_is_unchanged_without_the_argument() {
    let mut b = gl_book(true);
    let plain = b.run("report.trial_balance", json!({"as_of": "2026-12-31"}));
    let keys: Vec<&String> = plain.as_object().unwrap().keys().collect();
    let mut sorted: Vec<&str> = keys.iter().map(|k| k.as_str()).collect();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        ["accounts", "as_of", "balanced", "equation", "value_totals"]
    );
    // Every account with activity, over all years, as before.
    let sales = plain["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["full_name"] == "Sales")
        .unwrap();
    assert_eq!(sales["raw"]["USD"], "-1600.00");
    assert_eq!(
        b.run(
            "report.trial_balance",
            json!({"as_of": "2026-12-31", "by_fiscal_year": false})
        ),
        plain
    );
    let mut fiscal = b.run(
        "report.trial_balance",
        json!({"as_of": "2026-12-31", "by_fiscal_year": true}),
    );
    fiscal.as_object_mut().unwrap().remove("fiscal");
    assert_eq!(fiscal, plain, "the rest of the result is the same");
    // Left out, `as_of` stays null; with the argument it means today.
    assert_eq!(
        b.run("report.trial_balance", json!({}))["as_of"],
        Value::Null
    );
    assert!(b.run("report.trial_balance", json!({"by_fiscal_year": true}))["as_of"].is_string());
}

#[test]
fn gl_trial_balance_csv_and_empty_book() {
    let mut b = gl_book(true);
    let e = b.run(
        "report.export",
        json!({"report": "trial_balance", "args": {"as_of": "2026-12-31"}}),
    );
    assert_eq!(e["file_name"], "trial-balance-2026-12-31.csv");
    let csv = e["content"].as_str().unwrap();
    assert!(csv.starts_with("Account number,Account,Debit,Credit\r\n"));
    assert!(csv.contains("1000,Checking,1750.00,\r\n"));
    assert!(csv.contains("3200,Retained Earnings,,300.00\r\n"));
    assert!(csv.ends_with("Total,,2200.00,2200.00\r\n"));
    let mut b = Book::new();
    let d = b.run(
        "report.trial_balance",
        json!({"as_of": "2026-12-31", "by_fiscal_year": true}),
    );
    assert_eq!(d["fiscal"]["rows"], json!([]));
    assert_eq!(d["fiscal"]["total_debit"], "0.00");
}

// ----- report.general_ledger ------------------------------------------------------------

const GL: &str = "report.general_ledger";

fn part(d: &Value, name: &str) -> Value {
    d["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["full_name"] == name)
        .unwrap_or_else(|| panic!("{name} is not in {d}"))
        .clone()
}

fn names_of(d: &Value) -> Vec<String> {
    d["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["full_name"].as_str().unwrap().to_owned())
        .collect()
}

/// (name, opening, debits, credits, closing).
fn figures(d: &Value, name: &str) -> [String; 4] {
    let p = part(d, name);
    [
        "opening_balance",
        "total_debit",
        "total_credit",
        "closing_balance",
    ]
    .map(|k| p[k].as_str().unwrap().to_owned())
}

fn y2026() -> Value {
    json!({"from": "2026-01-01", "to": "2026-12-31"})
}

fn with(mut a: Value, extra: Value) -> Value {
    a.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    a
}

const GL3: [(&str, [&str; 4]); 7] = [
    ("Checking", ["1300.00", "900.00", "450.00", "1750.00"]),
    ("Card", ["0.00", "120.00", "120.00", "0.00"]),
    ("Retained Earnings", ["300.00", "0.00", "0.00", "300.00"]),
    ("Opening Balances", ["1000.00", "0.00", "0.00", "1000.00"]),
    ("Sales", ["0.00", "0.00", "900.00", "900.00"]),
    ("Supplies", ["0.00", "170.00", "20.00", "150.00"]),
    ("Rent", ["0.00", "300.00", "0.00", "300.00"]),
];

#[test]
fn gl3_one_fiscal_year() {
    let mut b = gl_book(true);
    let before = b.audit_len();
    let d = b.run(GL, y2026());
    for (name, want) in GL3 {
        assert_eq!(figures(&d, name), want, "{name}");
    }
    assert_eq!(names_of(&d).len(), 7);
    assert_eq!(d["total_debit"], "1490.00");
    assert_eq!(d["total_credit"], "1490.00");
    assert_eq!(d["partial"], false);
    assert_eq!(d["filters"], json!({}));
    assert_eq!(d["foreign_currency_splits_excluded"], 0);
    assert!(
        part(&d, "Checking").get("rows").is_none(),
        "summary has no rows"
    );
    let full = b.run(GL, with(y2026(), json!({"detail": "full"})));
    assert!(
        !full.to_string().contains("999.00"),
        "the voided entry is absent"
    );
    let rows = part(&full, "Checking")["rows"].clone();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["other"], json!({"kind": "split", "count": 2}));
    assert_eq!(rows[1]["credit"], "350.00");
    assert_eq!(rows[1]["debit"], Value::Null);
    assert_eq!(rows[2]["other"]["full_name"], "Card");
    assert!(
        rows[0].get("class").is_none(),
        "no tag columns while modules are off"
    );
    // Entries agree with the account's register.
    let reg = b.run(
        "account.register",
        json!({"account": "Checking", "from": "2026-01-01", "include_voided": false}),
    );
    for (r, g) in reg["rows"].as_array().unwrap().iter().zip(rows) {
        for k in ["txn", "split", "date", "number", "payee", "memo", "balance"] {
            assert_eq!(r[k], g[k], "{k}");
        }
        assert_eq!(r["other"], g["other"]);
    }
    assert_eq!(b.audit_len(), before, "a report writes no audit entry");
}

/// Every account opens, changes and closes consistently, and unfiltered totals match.
fn check_sums(d: &Value) {
    use mk_core::Decimal;
    let n = |v: &Value| -> Decimal { v.as_str().map_or(Decimal::ZERO, |s| s.parse().unwrap()) };
    for p in d["accounts"].as_array().unwrap() {
        let sign = match p["type"].as_str().unwrap() {
            "asset" | "expense" => Decimal::ONE,
            _ => -Decimal::ONE,
        };
        let mut b = n(&p["opening_balance"]);
        let (mut dr, mut cr) = (Decimal::ZERO, Decimal::ZERO);
        for r in p["rows"].as_array().unwrap() {
            b += sign * (n(&r["debit"]) - n(&r["credit"]));
            dr += n(&r["debit"]);
            cr += n(&r["credit"]);
            assert_eq!(b, n(&r["balance"]), "{p}");
        }
        assert_eq!(b, n(&p["closing_balance"]), "{p}");
        assert_eq!(dr, n(&p["total_debit"]));
        assert_eq!(cr, n(&p["total_credit"]));
    }
}

#[test]
fn gl4_across_a_fiscal_year_start() {
    let mut b = gl_book(true);
    let a = json!({"from": "2025-07-01", "to": "2026-03-31", "detail": "full"});
    let d = b.run(GL, a);
    check_sums(&d);
    let sales = part(&d, "Sales");
    assert_eq!(sales["opening_balance"], "700.00");
    assert_eq!(sales["closing_balance"], "900.00");
    let carry = &sales["rows"][0];
    assert_eq!(carry["kind"], "carry");
    assert_eq!(carry["date"], "2026-01-01");
    assert_eq!(carry["debit"], "700.00");
    assert_eq!(carry["txn"], Value::Null);
    assert_eq!(carry["split"], Value::Null);
    assert_eq!(carry["memo"], "Year-end carry to retained earnings");
    assert_eq!(sales["net_change"], "900.00", "without the carry");
    let rent = part(&d, "Rent");
    assert_eq!(rent["opening_balance"], "0.00");
    let moves: Vec<(&Value, &Value, &Value)> = rent["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (&r["kind"], &r["debit"], &r["credit"]))
        .collect();
    assert_eq!(
        moves,
        [
            (&json!("entry"), &json!("400.00"), &Value::Null),
            (&json!("carry"), &Value::Null, &json!("400.00")),
            (&json!("entry"), &json!("300.00"), &Value::Null),
        ]
    );
    assert_eq!(rent["closing_balance"], "300.00");
    let re = part(&d, "Retained Earnings");
    assert_eq!(re["row_count"], 1);
    assert_eq!(re["rows"][0]["credit"], "300.00");
    assert_eq!(re["closing_balance"], "300.00");
    assert_eq!(figures(&d, "Checking")[0], "1700.00");
    assert_eq!(figures(&d, "Checking")[3], "1850.00");
    assert_eq!(d["total_debit"], "2470.00");
    assert_eq!(d["total_credit"], "2470.00");
    // Retained earnings alone shows the same figures (Part D relies on it).
    let alone = b.run(
        GL,
        json!({"from": "2025-07-01", "to": "2026-03-31", "accounts": ["Retained Earnings"]}),
    );
    assert_eq!(names_of(&alone), ["Retained Earnings"]);
    assert_eq!(
        part(&alone, "Retained Earnings")["closing_balance"],
        "300.00"
    );
    // Two fiscal years: a carry at each start.
    b.run(
        "module.set_setting",
        json!({"key": "book.fiscal_year_start", "value": "07-01"}),
    );
    let d = b.run(
        GL,
        json!({"from": "2025-01-01", "to": "2026-12-31", "detail": "full"}),
    );
    check_sums(&d);
    let dates: Vec<Value> = part(&d, "Retained Earnings")["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["date"].clone())
        .collect();
    assert_eq!(dates, ["2025-07-01", "2026-07-01"]);
}

#[test]
fn gl5_without_a_role_holder() {
    let mut b = gl_book(false);
    let d = b.run(GL, y2026());
    let line = part(&d, "Retained earnings");
    assert_eq!(line["computed"], true);
    assert_eq!(line["account"], Value::Null);
    assert_eq!(line["closing_balance"], "300.00");
    let parts = d["accounts"].as_array().unwrap();
    let i = parts.iter().position(|p| p["computed"] == true).unwrap();
    assert!(parts[i + 1..].iter().all(|p| p["type"] != "equity"));
    assert!(parts[..i].iter().any(|p| p["type"] == "equity"));
    assert_eq!(d["total_debit"], "1490.00");
    assert_eq!(d["total_credit"], "1490.00");
    // With accounts chosen, the line belongs to none of them.
    let d = b.run(GL, with(y2026(), json!({"accounts": ["Opening Balances"]})));
    assert_eq!(names_of(&d), ["Opening Balances"]);
}

#[test]
fn gl6_hand_posted_closing_entries() {
    let mut b = gl_book(true);
    let a = json!({"from": "2025-07-01", "to": "2026-03-31", "detail": "full"});
    let short = json!({"from": "2025-07-01", "to": "2026-03-31"});
    let before = b.run(GL, short.clone());
    b.run(
        "txn.create",
        json!({"date": "2025-12-31", "splits": [
            {"account": "Sales", "value": "700.00"},
            {"account": "Rent", "value": "-400.00"},
            {"account": "Retained Earnings", "value": "-300.00"},
        ]}),
    );
    let d = b.run(GL, a);
    check_sums(&d);
    assert!(
        !d.to_string().contains("\"carry\""),
        "nothing left to carry"
    );
    let d = b.run(GL, short);
    for (name, _) in GL3 {
        assert_eq!(figures(&d, name)[3], figures(&before, name)[3], "{name}");
    }
}

#[test]
fn gl7_another_fiscal_year_start() {
    let mut b = gl_book(true);
    b.run(
        "module.set_setting",
        json!({"key": "book.fiscal_year_start", "value": "07-01"}),
    );
    let d = b.run(GL, json!({"from": "2026-01-01", "to": "2026-03-31"}));
    assert_eq!(figures(&d, "Rent")[0], "400.00");
    assert_eq!(figures(&d, "Sales")[0], "0.00");
    assert_eq!(figures(&d, "Retained Earnings")[0], "700.00");
    assert_eq!(d["total_debit"], d["total_credit"]);
}

/// Tag every split of the account `account` in the transaction dated `date`.
fn tag(b: &mut Book, date: &str, account: &str, tags: Value) {
    let t = b.run("txn.list", json!({"from": date, "to": date}))[0].clone();
    let splits: Vec<Value> = t["splits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let mut out = json!({"account": s["account"], "value": s["value"]});
            if s["account_name"] == account {
                out = with(out, tags.clone());
            }
            out
        })
        .collect();
    b.run(
        "txn.update",
        json!({"id": t["id"], "date": date, "splits": splits}),
    );
}

/// Give the transaction dated `date` a payee.
fn set_payee(b: &mut Book, date: &str, payee: &str) {
    let t = b.run("txn.list", json!({"from": date, "to": date}))[0].clone();
    let splits: Vec<Value> = t["splits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| json!({"account": s["account"], "value": s["value"]}))
        .collect();
    b.run(
        "txn.update",
        json!({"id": t["id"], "date": date, "payee": payee, "splits": splits}),
    );
}

#[test]
fn gl8_filters() {
    let mut b = gl_book(true);
    b.run("module.enable", json!({"module": "classes"}));
    b.run("class.create", json!({"name": "Shop"}));
    b.run("class.create", json!({"name": "Shop:Online"}));
    tag(&mut b, "2026-03-10", "Supplies", json!({"class": "Shop"}));
    let d = b.run(GL, with(y2026(), json!({"class": "Shop"})));
    assert_eq!(names_of(&d), ["Supplies"]);
    assert_eq!(
        figures(&d, "Supplies"),
        ["0.00", "120.00", "0.00", "120.00"]
    );
    assert_eq!(d["partial"], true);
    assert_eq!(d["filters"]["class"]["name"], "Shop");
    // Records under it count too.
    tag(
        &mut b,
        "2026-04-02",
        "Supplies",
        json!({"class": "Shop:Online"}),
    );
    let d = b.run(GL, with(y2026(), json!({"class": "shop"})));
    assert_eq!(
        figures(&d, "Supplies"),
        ["0.00", "120.00", "20.00", "100.00"]
    );
    // Unless `exact` leaves them out.
    let exact = json!({"class": {"id": "Shop", "exact": true}});
    let d = b.run(GL, with(y2026(), exact));
    assert_eq!(figures(&d, "Supplies")[3], "120.00");
    assert_eq!(d["filters"]["class"]["exact"], true);
    // Splits without a class.
    let d = b.run(
        GL,
        with(y2026(), json!({"class": "unset", "accounts": ["Supplies"]})),
    );
    assert_eq!(figures(&d, "Supplies")[1], "50.00");
    // Class names are given while the module is on.
    let d = b.run(
        GL,
        with(y2026(), json!({"class": "Shop", "detail": "full"})),
    );
    assert_eq!(part(&d, "Supplies")["rows"][0]["class"], "Shop");
    // Payee: anywhere, ignoring case.
    set_payee(&mut b, "2026-02-03", "Élan Books");
    let d = b.run(GL, with(y2026(), json!({"payee": "ÉLAN b"})));
    assert_eq!(names_of(&d), ["Checking", "Sales"]);
    assert_eq!(d["filters"], json!({"payee": "ÉLAN b"}));
}

#[test]
fn gl8_funds_and_projects() {
    let mut b = gl_book(true);
    b.run("module.enable", json!({"module": "funds"}));
    b.run("module.enable", json!({"module": "projects"}));
    b.run("fund.create", json!({"name": "Building"}));
    b.run("project.create", json!({"name": "Roof"}));
    tag(
        &mut b,
        "2026-03-10",
        "Supplies",
        json!({"fund": "Building", "project": "Roof"}),
    );
    let d = b.run(GL, with(y2026(), json!({"fund": "Building"})));
    assert_eq!(figures(&d, "Supplies")[1], "120.00");
    // Splits without a fund belong to General.
    let a = json!({"fund": "General", "accounts": ["Supplies"], "detail": "full"});
    let d = b.run(GL, with(y2026(), a));
    assert_eq!(figures(&d, "Supplies")[1], "50.00");
    assert_eq!(part(&d, "Supplies")["rows"][0]["fund"], "General");
    let d = b.run(GL, with(y2026(), json!({"project": "roof"})));
    assert_eq!(names_of(&d), ["Supplies"]);
}

#[test]
fn gl9_accounts() {
    let mut b = Book::new();
    b.standard();
    b.account(json!({"name": "Salary", "type": "income"}));
    b.transfer("2026-07-01", "Assets:Checking", "Salary", "100.00");
    let d = b.run(GL, with(y2026(), json!({"accounts": ["Assets"]})));
    assert_eq!(names_of(&d), ["Assets:Checking"]);
    assert_eq!(d["partial"], true);
    let d = b.run(
        GL,
        with(
            y2026(),
            json!({"accounts": ["Assets"], "include_children": false}),
        ),
    );
    assert_eq!(names_of(&d), Vec::<String>::new());
    // Accounts without activity, when asked for; never placeholders.
    let d = b.run(GL, with(y2026(), json!({"include_inactive": true})));
    let names = names_of(&d);
    assert!(names.contains(&"Expenses:Groceries".to_owned()));
    assert!(!names.contains(&"Assets".to_owned()));
    assert_eq!(d["partial"], false);
    // A tag argument needs its module.
    for dim in ["class", "location", "fund", "project"] {
        let e = b.err(GL, with(y2026(), json!({dim: "unset"})));
        assert_eq!(e.code(), "module_disabled", "{dim}");
    }
    assert_eq!(
        b.err(GL, with(y2026(), json!({"accounts": ["Nowhere"]})))
            .code(),
        "not_found"
    );
}

#[test]
fn gl10_paging() {
    let mut b = gl_book(true);
    let supplies = with(y2026(), json!({"accounts": ["Supplies"], "detail": "full"}));
    let balances = |d: &Value| -> Vec<String> {
        d["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| p["rows"].as_array().unwrap().clone())
            .map(|r| r["balance"].as_str().unwrap().to_owned())
            .collect()
    };
    let all = b.run(GL, supplies.clone());
    assert_eq!(balances(&all), ["120.00", "170.00", "150.00"]);
    for (i, want) in ["120.00", "170.00", "150.00"].iter().enumerate() {
        let d = b.run(GL, with(supplies.clone(), json!({"offset": i, "limit": 1})));
        assert_eq!(balances(&d), [*want]);
        assert_eq!(d["total_rows"], 3);
        assert_eq!(part(&d, "Supplies")["closing_balance"], "150.00");
        assert_eq!(part(&d, "Supplies")["row_count"], 3);
    }
    // Pages run across accounts, and hold only accounts with rows on them.
    let whole = b.run(GL, with(y2026(), json!({"detail": "full"})));
    let mut paged = Vec::new();
    for offset in (0..12).step_by(5) {
        let d = b.run(
            GL,
            with(
                y2026(),
                json!({"detail": "full", "offset": offset, "limit": 5}),
            ),
        );
        assert_eq!(d["total_debit"], "1490.00");
        for p in d["accounts"].as_array().unwrap() {
            assert!(!p["rows"].as_array().unwrap().is_empty());
        }
        paged.extend(balances(&d));
    }
    assert_eq!(paged, balances(&whole));
    assert_eq!(whole["total_rows"], paged.len());
    let past = with(y2026(), json!({"detail": "full", "offset": 99}));
    assert_eq!(b.run(GL, past)["accounts"], json!([]));
    let e = b.err(GL, with(y2026(), json!({"limit": 5001})));
    assert_eq!(e.code(), "invalid_args");
}

#[test]
fn gl_edge_cases() {
    let mut b = Book::new();
    let d = b.run(GL, y2026());
    assert_eq!(d["accounts"], json!([]));
    assert_eq!(d["total_debit"], "0.00");
    assert_eq!(d["total_rows"], 0);
    // Before the first entry and in the future.
    let mut b = gl_book(true);
    let d = b.run(GL, json!({"from": "2030-01-01", "to": "2030-12-31"}));
    let c = figures(&d, "Checking");
    assert_eq!(c, ["1750.00", "0.00", "0.00", "1750.00"]);
    let d = b.run(GL, json!({"from": "2020-01-01", "to": "2020-12-31"}));
    assert_eq!(d["accounts"], json!([]));
    // Two splits in one account are two rows; a zero value has neither side.
    b.run(
        "txn.create",
        json!({"date": "2026-05-01", "splits": [
            {"account": "Rent", "value": "10.00"},
            {"account": "Rent", "value": "15.00"},
            {"account": "Checking", "value": "-25.00"},
        ]}),
    );
    let a = json!({"from": "2026-05-01", "to": "2026-05-01", "detail": "full"});
    let d = b.run(GL, a);
    let rent = part(&d, "Rent");
    assert_eq!(rent["row_count"], 2);
    assert_eq!(rent["rows"][0]["other"]["full_name"], "Checking");
}

fn number(v: &Value) -> mk_core::Decimal {
    v.as_str().unwrap().parse().unwrap()
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 40, ..Default::default() })]

    #[test]
    fn gl11_unfiltered_ledgers_balance(
        entries in proptest::collection::vec(
            (0i32..1400, 0usize..7, 0usize..7, 1i64..100_000), 1..25),
        role in proptest::prelude::any::<bool>(),
        fiscal in (1u8..=12, 1u8..=28),
        from in 0i32..1400,
        length in 0i32..1000,
    ) {
        let mut b = Book::new();
        for (name, kind) in [
            ("Bank", "asset"), ("Card", "liability"), ("Capital", "equity"),
            ("Sales", "income"), ("Fees", "income"), ("Rent", "expense"),
        ] {
            b.account(json!({"name": name, "type": kind}));
        }
        let re = b.account(json!({"name": "Kept", "type": "equity"}));
        if role {
            give_role(&mut b, &re);
        }
        let names = ["Bank", "Card", "Capital", "Sales", "Fees", "Rent", "Kept"];
        let day = |n: i32| -> String {
            "2023-01-01".parse::<mk_core::Date>().unwrap().add_days(n).unwrap().to_string()
        };
        for (d, x, y, cents) in entries {
            if x != y {
                let v = mk_core::Decimal::new(cents, 2).to_string();
                b.transfer(&day(d), names[x], names[y], &v);
            }
        }
        b.run("module.set_setting", json!({"key": "book.fiscal_year_start",
            "value": format!("{:02}-{:02}", fiscal.0, fiscal.1)}));
        let to = day(from + length);
        let d = b.run(GL, json!({"from": day(from), "to": to, "detail": "full", "limit": 5000}));
        assert_eq!(d["total_debit"], d["total_credit"]);
        check_sums(&d);
        // A page of `full` leaves out accounts without rows, so compare the summary.
        let d = b.run(GL, json!({"from": day(from), "to": to}));
        let s = b.run("report.balance_sheet", json!({"as_of": to}));
        let mut net = mk_core::Decimal::ZERO;
        for p in d["accounts"].as_array().unwrap() {
            let closing = number(&p["closing_balance"]);
            match p["type"].as_str().unwrap() {
                "income" => net += closing,
                "expense" => net -= closing,
                kind => {
                    let key = match kind { "asset" => "assets", "liability" => "liabilities", _ => "equity" };
                    let line = s[key].as_array().unwrap().iter()
                        .find(|l| l["full_name"] == p["full_name"]);
                    assert_eq!(closing, line.map_or(mk_core::Decimal::ZERO, |l| number(&l["balance"])),
                        "{p}");
                }
            }
        }
        assert_eq!(net, number(&s["net_income"]));
        // Nothing on the balance sheet is missing from the ledger.
        for key in ["assets", "liabilities", "equity"] {
            for l in s[key].as_array().unwrap() {
                assert!(l["name"] == "Net income"
                    || d["accounts"].as_array().unwrap().iter().any(|p| p["full_name"] == l["full_name"]));
            }
        }
    }
}

#[test]
fn gl12_csv() {
    let mut b = gl_book(true);
    set_payee(&mut b, "2026-02-03", "=1+1");
    // Paging arguments don't shorten an export.
    let args = with(y2026(), json!({"offset": 3, "limit": 1}));
    let e = b.run(
        "report.export",
        json!({"report": "general_ledger", "args": args, "format": "csv"}),
    );
    assert_eq!(
        e["file_name"],
        "general-ledger-2026-01-01-to-2026-12-31.csv"
    );
    let csv = e["content"].as_str().unwrap();
    assert!(csv.ends_with("\r\n"));
    assert_eq!(csv.matches('\n').count(), csv.matches("\r\n").count());
    let lines: Vec<&str> = csv.split_terminator("\r\n").collect();
    assert_eq!(
        lines[0],
        "Type,Account number,Account,Date,Number,Payee,Memo,Other account,Debit,Credit,Balance"
    );
    let checking: Vec<&&str> = lines
        .iter()
        .filter(|l| l.contains(",1000,Checking,"))
        .collect();
    assert_eq!(
        checking,
        [
            &"Opening,1000,Checking,2026-01-01,,,,,,,1300.00",
            &"Entry,1000,Checking,2026-02-03,,'=1+1,,Sales,900.00,,2200.00",
            &"Entry,1000,Checking,2026-03-20,,,,Split (2),,350.00,1850.00",
            &"Entry,1000,Checking,2026-04-15,,,,Card,,100.00,1750.00",
            &"Closing,1000,Checking,2026-12-31,,,,,,,1750.00",
        ]
    );
    assert_eq!(*lines.last().unwrap(), "Total,,,,,,,,1490.00,1490.00,");
    b.run("module.enable", json!({"module": "classes"}));
    let e = b.run(
        "report.export",
        json!({"report": "general_ledger", "args": {"from": "2025-07-01", "to": "2026-03-31"}}),
    );
    let csv = e["content"].as_str().unwrap();
    assert!(csv.lines().next().unwrap().ends_with("Balance,Class"));
    assert!(csv.contains("Carry,4000,Sales,2026-01-01,,,Year-end carry to retained earnings,"));
}

/// `n` two-split transactions, 300 a day from 2026-01-01, put in place directly.
fn bulk(b: &mut Book, n: u32) {
    b.s.write(|tx| -> CommandResult<()> {
        let a = Actor("perf".into());
        let ctx = Ctx::new(tx, &a);
        let chart = crate::accounts::Chart::load(&ctx)?;
        let chk = chart.resolve("Checking")?.id;
        let sup = chart.resolve("Supplies")?.id;
        let split = |account, value| mk_core::Split {
            account,
            value,
            quantity: value,
            memo: None,
            reconcile: mk_core::Reconcile::New,
            fingerprint: None,
            tags: Default::default(),
        };
        for i in 0..n {
            let v = mk_core::Decimal::new(i64::from(i % 997) + 1, 2);
            tx.put_transaction(&mk_core::Transaction {
                id: mk_core::TransactionId::new(),
                date: "2026-01-01"
                    .parse::<mk_core::Date>()?
                    .add_days(i32::try_from(i / 300).unwrap_or(0))
                    .unwrap(),
                currency: CommodityCode::new("USD")?,
                payee: Some(format!("Payee {}", i % 50)),
                number: None,
                memo: None,
                status: mk_core::TxnStatus::Posted,
                void_reason: None,
                reverses: None,
                opening: false,
                entered_at: format!("{i:010}"),
                splits: vec![split(sup, v), split(chk, -v)],
            })?;
        }
        Ok(())
    })
    .unwrap();
}

fn pdf(e: &Value) -> (Vec<u8>, String) {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(e["content_base64"].as_str().unwrap())
        .unwrap();
    let text = bytes.iter().map(|b| char::from(*b)).collect();
    (bytes, text)
}

#[test]
fn gl13_pdf() {
    let mut b = gl_book(true);
    let args = json!({"report": "general_ledger", "args": y2026(), "format": "pdf"});
    let e = b.run("report.export", args.clone());
    assert_eq!(
        e["file_name"],
        "general-ledger-2026-01-01-to-2026-12-31.pdf"
    );
    assert_eq!(e["warnings"], json!([]));
    let (bytes, text) = pdf(&e);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    assert!(text.contains("<< /Producer (MoneyKeep) >>"));
    for s in [
        "Retained Earnings",
        "1,490.00",
        "Test",
        "General ledger",
        "Page 1 of 1",
    ] {
        assert!(text.contains(s), "missing {s}");
    }
    for k in [
        "/JavaScript",
        "/JS",
        "/AA",
        "/OpenAction",
        "/Launch",
        "/URI",
        "/EmbeddedFile",
        "/AcroForm",
        "/Annots",
        "/FontFile",
    ] {
        assert!(!text.contains(k), "contains {k}");
    }
    let mut filtered = args.clone();
    filtered["args"]["accounts"] = json!(["Supplies"]);
    let (_, text) = pdf(&b.run("report.export", filtered));
    assert!(text.contains("Accounts: Supplies"));
    assert!(text.contains("Filtered: balances and totals cover only the entries shown."));
    // 5,000 transactions are 10,000 rows, with the book's 12 already there.
    bulk(&mut b, 4994);
    let count = b.run(GL, y2026())["total_rows"].as_u64().unwrap();
    assert!(count <= 10_000, "{count}");
    let (_, text) = pdf(&b.run("report.export", args.clone()));
    assert!(
        text.contains("1000  Checking \\(continued\\)"),
        "name repeated"
    );
    let mut b = gl_book(true);
    let have = u32::try_from(b.run(GL, y2026())["total_rows"].as_u64().unwrap()).unwrap();
    // One entry too many: an odd count needs a three-split entry.
    let missing = 10_001 - have;
    if missing % 2 == 1 {
        b.run(
            "txn.create",
            json!({"date": "2026-06-01", "splits": [
                {"account": "Rent", "value": "1.00"},
                {"account": "Supplies", "value": "1.00"},
                {"account": "Checking", "value": "-2.00"},
            ]}),
        );
        bulk(&mut b, (missing - 3) / 2);
    } else {
        bulk(&mut b, missing / 2);
    }
    assert_eq!(b.run(GL, y2026())["total_rows"], 10_001);
    let err = b.err("report.export", args);
    assert_eq!(
        err.to_string(),
        "This ledger has 10,001 entries, too many for a PDF. Choose a shorter period or \
         fewer accounts, or export CSV."
    );
    let e = b.run(
        "report.export",
        json!({"report": "general_ledger", "args": y2026(), "format": "csv"}),
    );
    let entries = e["content"].as_str().unwrap().matches("\r\nEntry,").count();
    assert_eq!(entries, 10_001);
}

/// Run with `cargo test --release -p mk-commands -- --ignored gl19`.
#[test]
#[ignore = "release-build performance test; not run in CI debug builds"]
fn gl19_speed() {
    let mut b = gl_book(true);
    bulk(&mut b, 50_000);
    for args in [
        json!({"from": "2026-01-01", "to": "2026-12-31"}),
        json!({"from": "2026-03-01", "to": "2026-12-31", "payee": "payee 7"}),
        json!({"from": "2026-01-01", "to": "2026-12-31", "detail": "full", "offset": 70_000}),
    ] {
        let t = std::time::Instant::now();
        b.run(GL, args.clone());
        let took = t.elapsed();
        assert!(took.as_millis() < 1000, "{args} took {took:?}");
    }
}
