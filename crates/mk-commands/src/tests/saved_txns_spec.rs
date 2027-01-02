//! saved-transactions.md acceptance tests ST1–ST14 and ST20's titles (ST15–ST19, the
//! screens, are in `mk-views/tests/ui/saved_transactions.rs`).

use super::*;

/// The book format of 0.1.13, which saved transactions must not change.
const SCHEMA_0_1_13: i64 = 21;

pub(super) fn book() -> Book {
    let mut b = Book::new();
    for (name, kind, subtype) in [
        ("Checking", "asset", "bank"),
        ("Visa", "liability", "credit-card"),
        ("Mortgage Loan", "liability", "loan"),
        ("Escrow", "asset", "other-asset"),
        ("Mortgage Interest", "expense", ""),
        ("Phone", "expense", ""),
        ("Office Phone", "expense", ""),
        ("Federal Tax", "expense", ""),
        ("Health Insurance", "expense", ""),
        ("Retirement Plan", "asset", "other-asset"),
        ("Salary", "income", ""),
    ] {
        let mut a = json!({"name": name, "type": kind});
        if !subtype.is_empty() {
            a["subtype"] = json!(subtype);
        }
        b.account(a);
    }
    b
}

fn mortgage() -> Value {
    json!({"name": "Mortgage", "payee": "Hometown Mortgage", "account": "Checking",
           "amounts": "fixed", "lines": [
        {"account": "Mortgage Interest", "amount": "900.00"},
        {"account": "Mortgage Loan", "amount": "350.00"},
        {"account": "Escrow", "amount": "200.00"},
    ]})
}

fn paycheck() -> Value {
    json!({"name": "Paycheck", "payee": "Sample Employer", "account": "Checking",
           "direction": "in", "amounts": "fixed", "lines": [
        {"account": "Salary", "amount": "3200.00"},
        {"account": "Federal Tax", "amount": "-480.00"},
        {"account": "Health Insurance", "amount": "-120.00"},
        {"account": "Retirement Plan", "amount": "-200.00"},
    ]})
}

fn phone() -> Value {
    json!({"name": "Phone bill", "payee": "Example Telecom", "amounts": "percent", "lines": [
        {"account": "Office Phone", "percent": "60"},
        {"account": "Phone", "percent": "40"},
    ]})
}

fn with(mut v: Value, changes: Value) -> Value {
    for (k, x) in changes.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

/// A transaction's or `fill`'s splits as "account value".
fn splits(b: &mut Book, v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for s in v["splits"].as_array().unwrap() {
        let a = b.run("account.get", json!({"account": s["account"]}));
        out.push(format!(
            "{} {}",
            a["full_name"].as_str().unwrap(),
            s["value"].as_str().unwrap()
        ));
    }
    out.sort();
    out
}

fn sorted(mut v: Vec<&str>) -> Vec<String> {
    v.sort_unstable();
    v.into_iter().map(str::to_owned).collect()
}

fn fill_splits(b: &mut Book, args: Value) -> Vec<String> {
    let f = b.run("saved_txn.fill", args);
    splits(b, &f["args"])
}

fn message(b: &mut Book, cmd: &str, args: Value) -> String {
    b.err(cmd, args).to_string()
}

fn put_setting(b: &mut Book, key: &str, v: &Value) {
    b.s.write(|tx| -> CommandResult<()> {
        tx.set_setting("book", key, v, "test")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn st1_saving_posts_nothing() {
    let mut b = book();
    let m = b.run("saved_txn.create", mortgage());
    let p = b.run("saved_txn.create", paycheck());
    let t = b.run("saved_txn.create", phone());
    assert_eq!(b.txn_count(), 0);
    assert_eq!(m["total"], "1450.00");
    assert_eq!(p["total"], "2400.00");
    assert_eq!(t["total"], Value::Null);
    assert_eq!(m["account"]["full_name"], "Checking");
    assert_eq!(m["direction"], "out");
    assert_eq!(m["suggest"], true);
    assert_eq!(m["category"], "Split (3)");
    assert_eq!(m["lines"][1]["account_name"], "Mortgage Loan");
    assert_eq!(m["problems"], json!([]));
    assert_eq!(t["account"], Value::Null);
    let list = b.run("saved_txn.list", json!({}));
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Mortgage", "Paycheck", "Phone bill"]);
    // By id or name, and the name defaults to the payee.
    assert_eq!(b.run("saved_txn.get", json!({"saved_txn": "mortgage"})), m);
    assert_eq!(b.run("saved_txn.get", json!({"saved_txn": m["id"]})), m);
    let mut unnamed = phone();
    unnamed.as_object_mut().unwrap().remove("name");
    assert_eq!(
        b.run("saved_txn.create", unnamed)["name"],
        "Example Telecom"
    );
}

#[test]
fn st5_refused_when_filling_in() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    b.run("saved_txn.create", phone());
    let msg = |b: &mut Book, a: Value| message(b, "saved_txn.fill", a);
    assert_eq!(
        msg(
            &mut b,
            json!({"saved_txn": "Phone bill", "account": "Checking"})
        ),
        "Enter the total."
    );
    assert_eq!(
        msg(
            &mut b,
            json!({"saved_txn": "Phone bill", "amount": "85.25"})
        ),
        "Choose the account."
    );
    assert_eq!(
        msg(
            &mut b,
            json!({"saved_txn": "Mortgage", "amount": "1500.00"})
        ),
        "Its amounts are fixed and add up to 1,450.00."
    );
    assert_eq!(
        msg(&mut b, json!({"saved_txn": "Mortgage", "account": "Visa"})),
        "Mortgage can only be used in Checking."
    );
    // Its own total and its own account are fine.
    let own = json!({"saved_txn": "Mortgage", "account": "Checking", "amount": "1450"});
    assert_eq!(fill_splits(&mut b, own).len(), 4);
    // Any account means a money account, and not one of the lines.
    for account in ["Salary", "Phone"] {
        let a = json!({"saved_txn": "Phone bill", "account": account, "amount": "5"});
        assert!(msg(&mut b, a).contains("not an asset or a liability"));
    }
    for amount in ["0", "-5", "10.005"] {
        let a = json!({"saved_txn": "Phone bill", "account": "Checking", "amount": amount});
        msg(&mut b, a);
    }
    assert_eq!(b.txn_count(), 0);
}

#[test]
fn st5_a_single_fixed_line_takes_the_amount() {
    let mut b = book();
    b.run(
        "saved_txn.create",
        json!({"name": "Basic plan", "payee": "Example Telecom", "memo": "Plan", "amounts": "fixed",
               "lines": [{"account": "Phone", "amount": "40"}]}),
    );
    let a = json!({"saved_txn": "Basic plan", "account": "Checking"});
    assert_eq!(
        fill_splits(&mut b, a.clone()),
        ["Checking -40.00", "Phone 40.00"]
    );
    let other = with(
        a,
        json!({"amount": "42.5", "date": "2027-02-03", "number": "17"}),
    );
    let f = b.run("saved_txn.fill", other.clone());
    assert_eq!(
        splits(&mut b, &f["args"]),
        ["Checking -42.50", "Phone 42.50"]
    );
    assert_eq!(f["args"]["date"], "2027-02-03");
    assert_eq!(f["args"]["number"], "17");
    assert_eq!(f["args"]["memo"], "Plan");
    assert_eq!(f["total"], "42.50");
    let f = b.run("saved_txn.fill", with(other, json!({"memo": "Mine"})));
    assert_eq!(f["args"]["memo"], "Mine");
}

#[test]
fn st6_the_rounding_cent_goes_to_the_first_line() {
    let mut b = book();
    let half = |p: &str| json!({"account": p, "percent": "50"});
    b.run(
        "saved_txn.create",
        with(
            phone(),
            json!({"lines": [half("Office Phone"), half("Phone")]}),
        ),
    );
    let a =
        |amount: &str| json!({"saved_txn": "Phone bill", "account": "Checking", "amount": amount});
    assert_eq!(
        fill_splits(&mut b, a("10.01")),
        ["Checking -10.01", "Office Phone 5.01", "Phone 5.00"]
    );
    assert_eq!(
        fill_splits(&mut b, a("0.01")),
        ["Checking -0.01", "Office Phone 0.01"]
    );
    // Thirds are allowed.
    b.run(
        "saved_txn.update",
        json!({"saved_txn": "Phone bill", "total": "100", "lines": [
            {"account": "Office Phone", "percent": "33.33"},
            {"account": "Phone", "percent": "33.33"},
            {"account": "Escrow", "percent": "33.34"}]}),
    );
    let usual = json!({"saved_txn": "Phone bill", "account": "Checking"});
    assert_eq!(
        fill_splits(&mut b, usual),
        [
            "Checking -100.00",
            "Escrow 33.34",
            "Office Phone 33.33",
            "Phone 33.33"
        ]
    );
}

#[test]
fn st6_zero_decimal_currencies_use_whole_units() {
    let mut b = Book::with_currency("JPY");
    for (n, t) in [("Bank", "asset"), ("A", "expense"), ("B", "expense")] {
        b.account(json!({"name": n, "type": t}));
    }
    b.run(
        "saved_txn.create",
        json!({"name": "Half", "amounts": "percent", "lines": [
            {"account": "A", "percent": "50"}, {"account": "B", "percent": "50"}]}),
    );
    let a = json!({"saved_txn": "Half", "account": "Bank", "amount": "101"});
    assert_eq!(fill_splits(&mut b, a), ["A 51", "B 50", "Bank -101"]);
    let bad = with(
        mortgage(),
        json!({"account": "Bank", "payee": "X", "lines": [
        {"account": "A", "amount": "1.5"}]}),
    );
    assert!(message(&mut b, "saved_txn.create", bad).contains("decimal places"));
}

#[test]
fn st7_refused_when_saving() {
    let mut b = book();
    b.account(json!({"name": "House", "type": "expense", "placeholder": true}));
    b.account(json!({"name": "Accounts Receivable", "type": "asset", "subtype": "receivable"}));
    b.account(json!({"name": "Accounts Payable", "type": "liability", "subtype": "payable"}));
    b.run("saved_txn.create", mortgage());
    let lines = |v: Value| with(mortgage(), json!({"name": "New", "lines": v}));
    let percents = |x: &str, y: &str| {
        with(
            phone(),
            json!({"lines": [{"account": "Office Phone", "percent": x}, {"account": "Phone", "percent": y}]}),
        )
    };
    let one = |account: &str| lines(json!([{"account": account, "amount": "5"}]));
    let cases = [
        (percents("60", "39.99"), "99.99, not 100"),
        (percents("100", "0"), "Line 2: enter a percent above 0."),
        (
            lines(
                json!([{"account": "Phone", "amount": "5"}, {"account": "Escrow", "amount": "-5"}]),
            ),
            "more than zero",
        ),
        (
            lines(json!([{"account": "Phone", "amount": "-5"}])),
            "more than zero",
        ),
        (
            lines(json!([{"account": "Phone", "amount": "0"}])),
            "Line 1: enter an amount.",
        ),
        (one("Checking"), "Line 1: Checking is the account itself."),
        (one("House"), "Line 1: House is a placeholder."),
        (one("Accounts Receivable"), "belongs to invoices"),
        (one("Accounts Payable"), "belongs to bills"),
        (one("Nowhere"), "Line 1: there is no account"),
        (
            with(mortgage(), json!({"name": "MORTGAGE"})),
            "already a saved transaction named MORTGAGE",
        ),
        (lines(json!([])), "at least one line"),
        (
            with(mortgage(), json!({"name": "New", "account": "Salary"})),
            "not an asset or a liability",
        ),
        (
            with(mortgage(), json!({"name": "New", "total": "5"})),
            "sum of the lines",
        ),
        (with(phone(), json!({"total": "0"})), "above zero"),
        (
            with(mortgage(), json!({"name": "x".repeat(61)})),
            "at most 60",
        ),
        (
            with(mortgage(), json!({"name": "New", "payee": "x".repeat(201)})),
            "at most 200",
        ),
    ];
    for (args, text) in cases {
        let m = message(&mut b, "saved_txn.create", args.clone());
        assert!(m.contains(text), "{args}\n{m}");
    }
    let many: Vec<Value> = (0..101)
        .map(|_| json!({"account": "Phone", "amount": "1"}))
        .collect();
    assert!(message(&mut b, "saved_txn.create", lines(json!(many))).contains("at most 100"));
    assert_eq!(
        b.run("saved_txn.list", json!({})).as_array().unwrap().len(),
        1
    );
}

#[test]
fn st7_at_most_500() {
    let mut b = book();
    let m = b.run("saved_txn.create", mortgage());
    let stored =
        b.s.get_setting("book", &format!("saved_txn.{}", id(&m)))
            .unwrap()
            .unwrap();
    for i in 1..500 {
        let key = format!("svt_{i}");
        let v = with(
            stored.clone(),
            json!({"id": key, "name": format!("Copy {i}")}),
        );
        put_setting(&mut b, &format!("saved_txn.{key}"), &v);
    }
    let m = message(&mut b, "saved_txn.create", paycheck());
    assert!(m.contains("at most 500"), "{m}");
    b.run("saved_txn.delete", json!({"saved_txn": "Copy 7"}));
    b.run("saved_txn.create", paycheck());
}

#[test]
fn st10_an_archived_or_deleted_category() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    b.run("saved_txn.create", phone());
    b.run("account.archive", json!({"account": "Phone"}));
    let list = b.run("saved_txn.list", json!({}));
    assert_eq!(list[0]["problems"], json!([]));
    assert_eq!(list[1]["problems"], json!(["Line 2: Phone is archived."]));
    let a = json!({"saved_txn": "Phone bill", "account": "Checking", "amount": "85.25"});
    assert_eq!(
        message(&mut b, "saved_txn.fill", a.clone()),
        "Line 2: Phone is archived."
    );
    assert_eq!(
        fill_splits(&mut b, json!({"saved_txn": "Mortgage"})).len(),
        4
    );
    // An account only saved transactions use can be deleted.
    b.run("account.unarchive", json!({"account": "Phone"}));
    b.run("account.delete", json!({"account": "Phone"}));
    assert_eq!(
        message(&mut b, "saved_txn.fill", a),
        "Line 2: its category no longer exists."
    );
    b.run("account.delete", json!({"account": "Checking"}));
    let m = b.run("saved_txn.get", json!({"saved_txn": "Mortgage"}));
    assert_eq!(m["problems"], json!(["Its account no longer exists."]));
    assert_eq!(
        message(&mut b, "saved_txn.fill", json!({"saved_txn": "Mortgage"})),
        "Its account no longer exists."
    );
}

fn tagged(b: &mut Book) {
    for m in ["classes", "projects"] {
        b.run("module.enable", json!({"module": m}));
    }
    b.run("class.create", json!({"name": "Office"}));
    b.run("project.create", json!({"name": "Move"}));
    b.run(
        "saved_txn.create",
        with(
            phone(),
            json!({"lines": [
            {"account": "Office Phone", "percent": "60", "class": "office", "project": "move"},
            {"account": "Phone", "percent": "40"}]}),
        ),
    );
}

#[test]
fn st11_tags_on_lines() {
    let mut b = book();
    tagged(&mut b);
    let s = b.run("saved_txn.get", json!({"saved_txn": "Phone bill"}));
    assert_eq!(s["lines"][0]["tag_names"]["class"], "Office");
    assert_eq!(s["lines"][0]["tag_names"]["project"], "Move");
    let class = s["lines"][0]["class"].clone();
    let a = json!({"saved_txn": "Phone bill", "account": "Checking", "amount": "10"});
    let f = b.run("saved_txn.fill", a.clone());
    assert_eq!(f["args"]["splits"][1]["class"], class);
    assert_eq!(f["warnings"], json!([]));

    for (cmd, args) in [
        ("class.delete", json!({"class": "Office"})),
        ("project.delete", json!({"project": "Move"})),
    ] {
        let m = message(&mut b, cmd, args);
        assert!(
            m.contains("is in use") || m.contains("is used on 1 document"),
            "{m}"
        );
    }

    b.run("module.disable", json!({"module": "classes"}));
    let f = b.run("saved_txn.fill", a.clone());
    assert_eq!(f["args"]["splits"][1].get("class"), None);
    assert_eq!(
        f["warnings"],
        json!(["Line 1: class Office is left out, because classes are turned off."])
    );
    // Renaming it meanwhile keeps the hidden tag.
    b.run(
        "saved_txn.update",
        json!({"saved_txn": "Phone bill", "name": "Telephone"}),
    );
    b.run("module.enable", json!({"module": "classes"}));
    let a = with(a, json!({"saved_txn": "Telephone"}));
    assert_eq!(
        b.run("saved_txn.fill", a.clone())["args"]["splits"][1]["class"],
        class
    );

    b.run(
        "class.set_active",
        json!({"class": "Office", "active": false}),
    );
    b.run(
        "project.set_status",
        json!({"project": "Move", "status": "completed"}),
    );
    let f = b.run("saved_txn.fill", a);
    assert_eq!(f["warnings"].as_array().unwrap().len(), 2, "{f}");
    b.run("saved_txn.delete", json!({"saved_txn": "Telephone"}));
    b.run("class.delete", json!({"class": "Office"}));
    b.run("project.delete", json!({"project": "Move"}));
}

#[test]
fn st14_storage() {
    let mut b = book();
    assert_eq!(latest_schema_version(), SCHEMA_0_1_13);
    let m = id(&b.run("saved_txn.create", mortgage()));
    let key = format!("saved_txn.{m}");
    let mut stored = b.s.get_setting("book", &key).unwrap().unwrap();
    stored["colour"] = json!("green");
    stored["lines"][1]["later"] = json!({"x": 1});
    put_setting(&mut b, &key, &stored);
    for (k, v) in [
        ("saved_txn.svt_text", json!("?")),
        (
            "saved_txn.svt_kind",
            json!({"id": "svt_kind", "name": "A", "amounts": "formula", "lines": []}),
        ),
        (
            "saved_txn.svt_none",
            json!({"id": "svt_none", "name": "B", "amounts": "fixed",
                                      "lines": [{"account": "x"}]}),
        ),
    ] {
        put_setting(&mut b, k, &v);
    }
    let list = b.run("saved_txn.list", json!({}));
    assert_eq!(list.as_array().unwrap().len(), 4);
    assert_eq!(list[0]["name"], "Mortgage");
    for i in 1..4 {
        assert_eq!(list[i]["name"], "Can't be read");
        assert_eq!(list[i]["unreadable"], true);
        let id = list[i]["id"].clone();
        b.run("saved_txn.get", json!({"saved_txn": id}));
        let e = b.err(
            "saved_txn.fill",
            json!({"saved_txn": id, "account": "Checking"}),
        );
        assert!(e.to_string().contains("can't be read"));
        b.run("saved_txn.delete", json!({"saved_txn": id}));
    }
    b.run("history.undo", json!({}));
    assert_eq!(
        b.run("saved_txn.list", json!({})).as_array().unwrap().len(),
        2
    );
    assert_eq!(
        fill_splits(&mut b, json!({"saved_txn": "Mortgage"})).len(),
        4
    );

    b.run(
        "saved_txn.update",
        with(
            json!({"saved_txn": "Mortgage"}),
            json!({"memo": "Monthly", "lines": mortgage()["lines"]}),
        ),
    );
    let after = b.s.get_setting("book", &key).unwrap().unwrap();
    assert_eq!(after["colour"], "green");
    assert_eq!(after["lines"][1]["later"], json!({"x": 1}));
    assert_eq!(after["memo"], "Monthly");
    b.run(
        "saved_txn.update",
        json!({"saved_txn": "Mortgage", "memo": null, "account": null}),
    );
    let after = b.s.get_setting("book", &key).unwrap().unwrap();
    assert_eq!(after.get("memo"), None);
    assert_eq!(after.get("account"), None);
}

fn txn_splits(b: &mut Book, v: &Value) -> Vec<String> {
    let t = b.run("txn.get", json!({"id": v["id"]}));
    splits(b, &t)
}

#[test]
fn st2_entering_posts_one_transaction() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    let audit = b.audit_len();
    let t = b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Mortgage", "date": "2027-01-05"}),
    );
    assert_eq!(b.audit_len(), audit + 1);
    assert_eq!(
        txn_splits(&mut b, &t),
        sorted(vec![
            "Checking -1450.00",
            "Mortgage Interest 900.00",
            "Mortgage Loan 350.00",
            "Escrow 200.00",
        ])
    );
    assert_eq!(t["payee"], "Hometown Mortgage");
    assert_eq!(t["date"], "2027-01-05");
    assert_eq!(t.get("warnings"), None);
    b.run("history.undo", json!({}));
    assert_eq!(b.txn_count(), 0);
    assert_eq!(
        b.run("saved_txn.list", json!({})).as_array().unwrap().len(),
        1
    );
    // The date defaults to today.
    let t = b.run("saved_txn.enter", json!({"saved_txn": "Mortgage"}));
    assert_eq!(t["date"], json!(mk_store::today_utc().unwrap()));
}

#[test]
fn st3_money_in() {
    let mut b = book();
    b.run("saved_txn.create", paycheck());
    let t = b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Paycheck", "date": "2027-01-15"}),
    );
    assert_eq!(
        txn_splits(&mut b, &t),
        sorted(vec![
            "Checking 2400.00",
            "Salary -3200.00",
            "Federal Tax 480.00",
            "Health Insurance 120.00",
            "Retirement Plan 200.00",
        ])
    );
}

#[test]
fn st4_percents_in_two_accounts() {
    let mut b = book();
    b.run("saved_txn.create", phone());
    for account in ["Checking", "Visa"] {
        let a = json!({"saved_txn": "Phone bill", "account": account, "amount": "85.25"});
        let t = b.run("saved_txn.enter", a);
        let money = format!("{account} -85.25");
        assert_eq!(
            txn_splits(&mut b, &t),
            sorted(vec![&money, "Office Phone 51.15", "Phone 34.10"])
        );
    }
    let r = b.run("account.register", json!({"account": "Visa"}));
    assert_eq!(r["rows"][0]["amount"], "85.25");
    assert_eq!(r["rows"][0]["increase"], true);
}

#[test]
fn st8_saving_one_from_a_transaction() {
    let mut b = book();
    let m = b.run("saved_txn.create", mortgage());
    let t = b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Mortgage", "date": "2027-01-05"}),
    );
    let a = json!({"txn": t["id"], "account": "Checking"});
    let audit = b.audit_len();
    let seen = b.run(
        "saved_txn.from_txn",
        with(a.clone(), json!({"preview": true})),
    );
    assert_eq!(b.audit_len(), audit);
    assert_eq!(
        b.run("saved_txn.list", json!({})).as_array().unwrap().len(),
        1
    );
    assert_eq!(seen["name"], "Hometown Mortgage");

    let s = b.run("saved_txn.from_txn", a.clone());
    assert_eq!(s["name"], "Hometown Mortgage");
    let line = |v: &Value| {
        let mut l: Vec<String> = v["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| format!("{} {}", l["account"], l["amount"]))
            .collect();
        l.sort();
        l
    };
    assert_eq!(line(&s), line(&m));
    assert_eq!(line(&s), line(&seen));
    for k in ["direction", "total", "account", "payee", "amounts"] {
        assert_eq!(s[k], m[k], "{k}");
    }
    assert_eq!(
        b.run("saved_txn.from_txn", a)["name"],
        "Hometown Mortgage (2)"
    );
}

#[test]
fn st8_memos_tags_and_repeated_splits_are_copied() {
    let mut b = book();
    b.run("module.enable", json!({"module": "classes"}));
    b.run("class.create", json!({"name": "Office"}));
    let t = b.run(
        "txn.create",
        json!({"date": "2027-01-05", "payee": "Sample Shop", "memo": "All", "splits": [
            {"account": "Checking", "value": "-7.00"},
            {"account": "Checking", "value": "-3.00"},
            {"account": "Phone", "value": "12.00", "memo": "Handset", "class": "Office"},
            {"account": "Office Phone", "value": "-2.00"}]}),
    );
    let s = b.run(
        "saved_txn.from_txn",
        json!({"txn": t["id"], "account": "Checking", "name": "Shop"}),
    );
    assert_eq!(s["name"], "Shop");
    assert_eq!(s["memo"], "All");
    assert_eq!(s["total"], "10.00");
    let phone = s["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["account_name"] == "Phone")
        .unwrap();
    assert_eq!(phone["memo"], "Handset");
    assert_eq!(phone["tag_names"]["class"], "Office");
    // Seen from a category there is no money account.
    b.err(
        "saved_txn.from_txn",
        json!({"txn": t["id"], "account": "Phone"}),
    );
    // No payee: the preview has no name, and saving needs one.
    let t = json!(b.transfer("2027-01-06", "Phone", "Checking", "5"));
    let a = json!({"txn": t, "account": "Checking"});
    assert_eq!(
        b.run(
            "saved_txn.from_txn",
            with(a.clone(), json!({"preview": true}))
        )["name"],
        ""
    );
    assert_eq!(message(&mut b, "saved_txn.from_txn", a), "Give it a name.");
}

#[test]
fn st8_transactions_that_are_refused() {
    let mut b = book();
    b.account(json!({"name": "Accounts Payable", "type": "liability", "subtype": "payable"}));
    b.account(
        json!({"name": "Fund X", "type": "asset", "subtype": "security", "commodity": "FNDX"}),
    );
    let make = |b: &mut Book, splits: Value| {
        b.run(
            "txn.create",
            json!({"date": "2027-01-05", "payee": "P", "splits": splits}),
        )["id"]
            .clone()
    };
    let good = make(
        &mut b,
        json!([{"account": "Checking", "value": "-5"}, {"account": "Phone", "value": "5"}]),
    );
    let void = make(
        &mut b,
        json!([{"account": "Checking", "value": "-5"}, {"account": "Phone", "value": "5"}]),
    );
    b.run("txn.void", json!({"id": void}));
    let payable = make(
        &mut b,
        json!([{"account": "Checking", "value": "-5"}, {"account": "Accounts Payable", "value": "5"}]),
    );
    let security = make(
        &mut b,
        json!([{"account": "Checking", "value": "-5"},
        {"account": "Fund X", "value": "5", "quantity": "1"}]),
    );
    let nothing = make(
        &mut b,
        json!([{"account": "Checking", "value": "-5"}, {"account": "Checking", "value": "5"},
        {"account": "Phone", "value": "5"}, {"account": "Office Phone", "value": "-5"}]),
    );
    b.run(
        "opening.apply",
        json!({"account": "Checking", "balance": "100", "as_of": "2026-12-31"}),
    );
    let all = b.run("txn.list", json!({}));
    let opening = all
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["opening"] == true)
        .unwrap()["id"]
        .clone();
    let refused = [void, payable, security, nothing, opening];
    for t in &refused {
        for preview in [true, false] {
            b.err(
                "saved_txn.from_txn",
                json!({"txn": t, "account": "Checking", "preview": preview}),
            );
        }
    }
    let mut txns = refused.to_vec();
    txns.push(good.clone());
    let can = b.run(
        "saved_txn.can_save",
        json!({"account": "Checking", "txns": txns}),
    );
    assert_eq!(can["txns"], json!([good]));
    assert_eq!(b.run("saved_txn.list", json!({})), json!([]));
}

#[test]
fn st9_in_the_payee_list() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Mortgage", "date": "2027-01-05"}),
    );
    let ask = |b: &mut Book, account: &str, saved: Value| {
        let mut a = json!({"prefix": "home", "account": account});
        if !saved.is_null() {
            a["saved"] = saved;
        }
        b.run("payee.suggest", a)
    };
    let plain = ask(&mut b, "Checking", Value::Null);
    let t = b.run("txn.list", json!({}))[0]["id"].clone();
    // The answer of 0.1.13, byte for byte.
    assert_eq!(
        plain.to_string(),
        format!(
            r#"[{{"amount":null,"from_account":true,"last_date":"2027-01-05","last_txn":{t},"other":null,"payee":"Hometown Mortgage"}}]"#
        )
    );
    assert_eq!(
        ask(&mut b, "Checking", json!(false)).to_string(),
        plain.to_string()
    );
    let with_saved = ask(&mut b, "Checking", json!(true));
    let rows = with_saved.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["payee"], "Hometown Mortgage");
    let saved = &rows[0]["saved"];
    assert_eq!(saved["name"], "Mortgage");
    assert_eq!(saved["lines"], 3);
    assert_eq!(saved["total"], "1450.00");
    assert_eq!(saved["amounts"], "fixed");
    assert_eq!(saved["direction"], "out");
    assert_eq!(rows[1], plain[0]);
    let visa = ask(&mut b, "Visa", json!(true));
    assert_eq!(
        visa.to_string(),
        ask(&mut b, "Visa", Value::Null).to_string()
    );
    // Its name matches too; "gage" is not the start of a word.
    for (prefix, n) in [("mort", 2), ("gage", 0)] {
        let a = json!({"prefix": prefix, "account": "Checking", "saved": true});
        assert_eq!(
            b.run("payee.suggest", a).as_array().unwrap().len(),
            n,
            "{prefix}"
        );
    }
    b.run(
        "saved_txn.update",
        json!({"saved_txn": "Mortgage", "suggest": false}),
    );
    assert_eq!(ask(&mut b, "Checking", json!(true)), plain);
}

#[test]
fn st9_at_most_three_inside_the_limit() {
    let mut b = book();
    for i in 0..5 {
        let v = with(
            phone(),
            json!({"name": format!("Plan {i}"), "payee": "Example Telecom"}),
        );
        b.run("saved_txn.create", v);
    }
    b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Plan 0", "account": "Visa", "amount": "5"}),
    );
    let mut rows = |limit: u64| {
        let a = json!({"prefix": "exam", "account": "Checking", "saved": true, "limit": limit});
        b.run("payee.suggest", a).as_array().unwrap().clone()
    };
    let all = rows(8);
    assert_eq!(all.len(), 4);
    assert!(all[3].get("saved").is_none());
    assert_eq!(rows(2).len(), 2);
    assert_eq!(rows(3).len(), 3);
}

#[test]
fn st12_the_closed_period() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    b.run("book.set_closing_date", json!({"date": "2026-12-31"}));
    let a = json!({"saved_txn": "Mortgage", "date": "2026-12-15"});
    let args = b.run("saved_txn.fill", a.clone())["args"].clone();
    let plain = b.err("txn.create", args);
    let e = b.err("saved_txn.enter", a);
    assert_eq!((e.code(), e.to_string()), (plain.code(), plain.to_string()));
    assert_eq!(b.txn_count(), 0);
}

#[test]
fn st13_entered_transactions_keep_their_amounts() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    let t = b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Mortgage", "date": "2027-01-05"}),
    );
    let before = b.run("txn.get", json!({"id": t["id"]}));
    let mut lines = mortgage()["lines"].clone();
    lines[0]["amount"] = json!("890.00");
    let m = b.run(
        "saved_txn.update",
        json!({"saved_txn": "Mortgage", "lines": lines}),
    );
    assert_eq!(m["total"], "1440.00");
    assert_eq!(b.run("txn.get", json!({"id": t["id"]})), before);
}

#[test]
fn st11_a_warning_when_entering_and_required_tags() {
    let mut b = book();
    tagged(&mut b);
    b.run("module.disable", json!({"module": "classes"}));
    let a = json!({"saved_txn": "Phone bill", "account": "Checking", "amount": "10"});
    let t = b.run("saved_txn.enter", a.clone());
    assert_eq!(t["warnings"].as_array().unwrap().len(), 1);
    b.run("module.enable", json!({"module": "classes"}));
    b.run(
        "module.set_setting",
        json!({"key": "classes.required", "value": true}),
    );
    assert!(message(&mut b, "saved_txn.enter", a).contains("needs a class"));
}

#[test]
fn st20_titles_undo_and_redo() {
    let mut b = book();
    b.run("saved_txn.create", mortgage());
    b.run(
        "saved_txn.update",
        json!({"saved_txn": "Mortgage", "memo": "Monthly"}),
    );
    let t = b.run(
        "saved_txn.enter",
        json!({"saved_txn": "Mortgage", "date": "2027-01-05"}),
    );
    b.run(
        "saved_txn.from_txn",
        json!({"txn": t["id"], "account": "Checking"}),
    );
    b.run("saved_txn.delete", json!({"saved_txn": "Mortgage"}));
    b.run("history.undo", json!({}));
    b.run("history.redo", json!({}));
    b.run("history.undo", json!({}));
    b.run("saved_txn.get", json!({"saved_txn": "Mortgage"}));
    let p = b.run("history.page", json!({"limit": 8}));
    let titles: Vec<String> = p["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("{} | {}", e["title"].as_str().unwrap(), e["details"]))
        .collect();
    for (row, title, name) in [
        (0, "Undid: Deleted saved transaction", "Mortgage"),
        (1, "Redid: Deleted saved transaction", "Mortgage"),
        (2, "Undid: Deleted saved transaction", "Mortgage"),
        (3, "Deleted saved transaction", "Mortgage"),
        (4, "Added saved transaction", "Hometown Mortgage"),
        (5, "Added transaction", "Hometown Mortgage"),
        (6, "Changed saved transaction", "Mortgage"),
        (7, "Added saved transaction", "Mortgage"),
    ] {
        assert!(titles[row].starts_with(title), "{titles:#?}");
        assert!(titles[row].contains(name), "{titles:#?}");
    }
}
