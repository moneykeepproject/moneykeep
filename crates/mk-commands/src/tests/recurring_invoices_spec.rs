//! recurring-invoices.md acceptance tests RI1–RI20 (RI21 and RI22, the screens, are in
//! `mk-views/tests/ui/recurring_invoices.rs`).

use super::*;

/// The book format of 0.1.12, which recurring invoices must not change.
const SCHEMA_0_1_12: i64 = 21;

/// business-sales.md's setup with the feature on.
fn book() -> Book {
    let mut b = sales_spec::book();
    b.run("module.enable", json!({"module": "recurring-invoices"}));
    b
}

fn invoice_of(create_as: &str) -> Value {
    json!({"customer": "Acme LLC", "create_as": create_as, "lines": [
        {"item": "Consulting", "quantity": "10"},
        {"item": "Widget", "quantity": "3"},
    ]})
}

fn monthly(start: &str, invoice: Value) -> Value {
    json!({"creates": "invoice", "invoice": invoice, "start": start,
           "recurrence": {"frequency": "monthly"}})
}

/// Schedule A; returns its id.
fn a(b: &mut Book, create_as: &str) -> String {
    id(&b.run(
        "schedule.create",
        monthly("2027-01-01", invoice_of(create_as)),
    ))
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

fn enter(b: &mut Book, s: &str, date: &str) -> Value {
    b.run("schedule.enter", json!({"schedule": s, "date": date}))
}

fn get(b: &mut Book, s: &str) -> Value {
    b.run("schedule.get", json!({"schedule": s}))
}

fn invoices(b: &mut Book) -> Vec<Value> {
    let mut v = b.run("invoice.list", json!({})).as_array().unwrap().clone();
    v.sort_by_key(|i| i["number"].as_str().unwrap().to_owned());
    v
}

fn next_number(b: &mut Book) -> Value {
    let s = b.run("module.settings", json!({"module": "invoicing"}));
    s["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["key"] == "invoicing.next_number")
        .unwrap()["value"]
        .clone()
}

fn splits(b: &mut Book, txn: &Value) -> Vec<(String, String)> {
    let t = b.run("txn.get", json!({"id": txn}));
    let mut v: Vec<(String, String)> = t["splits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["account_name"].as_str().unwrap().to_owned(),
                s["value"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn ri1_saving_posts_nothing() {
    let mut b = book();
    let txns = b.txn_count();
    let s = a(&mut b, "remind");
    let v = get(&mut b, &s);
    assert_eq!(b.txn_count(), txns);
    assert!(invoices(&mut b).is_empty());
    assert_eq!(v["name"], "Acme LLC");
    assert_eq!(v["total"], "1314.32");
    assert_eq!(v["summary"], "Monthly on the 1st");
    assert_eq!(v["customer_name"], "Acme LLC");
    assert_eq!(v["create_as"], "remind");
    assert_eq!(v["auto_enter"], false);
    assert_eq!(v["problem"], Value::Null);
    assert_eq!(v["account"]["full_name"], "Accounts Receivable");
    assert_eq!(next_number(&mut b), 1001);

    let mut off = sales_spec::book();
    let args = monthly("2027-01-01", invoice_of("remind"));
    let e = off.err("schedule.create", args);
    assert_eq!(e.code(), "module_disabled");
}

#[test]
fn ri2_entering_creates_a_linked_draft() {
    let mut b = book();
    let s = a(&mut b, "remind");
    let i = enter(&mut b, &s, "2027-01-01");
    assert_eq!(i["number"], "INV-1001");
    assert_eq!(i["status"], "draft");
    assert_eq!(i["date"], "2027-01-01");
    assert_eq!(i["due_date"], "2027-01-31");
    assert_eq!(i["totals"]["total"], "1314.32");
    assert_eq!(i["txn"], Value::Null);
    let got = b.run("invoice.get", json!({"invoice": "INV-1001"}));
    assert_eq!(got["schedule"], json!({"id": s, "name": "Acme LLC"}));
    assert_eq!(got["occurrence"], "2027-01-01");
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-02-01");
    let e = b.err(
        "schedule.enter",
        json!({"schedule": s, "date": "2027-01-01"}),
    );
    assert_eq!(e.code(), "conflict");
    assert_eq!(next_number(&mut b), 1002);

    b.run("history.undo", json!({}));
    assert!(invoices(&mut b).is_empty());
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-01-01");
    assert_eq!(next_number(&mut b), 1001);
    b.run("history.redo", json!({}));
    assert_eq!(invoices(&mut b).len(), 1);
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-02-01");
}

#[test]
fn ri3_open_posts_as_any_invoice() {
    let mut b = book();
    let s = a(&mut b, "open");
    let i = enter(&mut b, &s, "2027-01-01");
    assert_eq!(i["status"], "open");
    let want: Vec<(String, String)> = [
        ("Accounts Receivable", "1314.32"),
        ("Consulting Income", "-1250"),
        ("Product Sales", "-59.97"),
        ("Sales Tax Payable", "-0.75"),
        ("Sales Tax Payable", "-3.60"),
    ]
    .iter()
    .map(|(a, v)| ((*a).to_owned(), (*v).to_owned()))
    .collect();
    assert_eq!(splits(&mut b, &i["txn"]), want);
    let t = b.run("txn.get", json!({"id": i["txn"]}));
    assert_eq!(t["date"], "2027-01-01");
    assert_eq!(t["schedule"], json!(s));
    assert_eq!(t["occurrence"], "2027-01-01");

    // create_as overrides once; a later invoice follows the schedule again.
    let i = b.run(
        "schedule.enter",
        json!({"schedule": s, "create_as": "draft", "entry_date": "2027-02-03", "memo": "Early"}),
    );
    assert_eq!(i["status"], "draft");
    assert_eq!(i["date"], "2027-02-03");
    assert_eq!(i["memo"], "Early");
    assert_eq!(enter(&mut b, &s, "2027-03-01")["status"], "open");
    for (key, v) in [
        ("payee", json!("X")),
        ("number", json!("7")),
        ("splits", json!([])),
        ("create_as", json!("remind")),
    ] {
        let e = b.err("schedule.enter", json!({"schedule": s, key: v}));
        assert_eq!(e.code(), "invalid_args", "{key}");
    }
}

#[test]
fn ri6_prices_follow_the_item_unless_typed() {
    let mut b = book();
    let s = a(&mut b, "remind");
    let mut typed = invoice_of("remind");
    typed["lines"][1]["rate"] = json!("19.99");
    let t = b.run("schedule.create", monthly("2027-01-01", typed));
    let t = id(&t);
    enter(&mut b, &s, "2027-01-01");
    b.run("item.update", json!({"item": "Widget", "price": "24.99"}));
    let feb = enter(&mut b, &s, "2027-02-01");
    assert_eq!(feb["totals"]["lines"][1]["amount"], "74.97");
    let jan = b.run("invoice.get", json!({"invoice": "INV-1001"}));
    assert_eq!(jan["totals"]["lines"][1]["amount"], "59.97");
    let feb = enter(&mut b, &t, "2027-02-01");
    assert_eq!(feb["totals"]["lines"][1]["amount"], "59.97");
}

#[test]
fn ri7_tax_is_what_is_true_then() {
    let mut b = book();
    let s = a(&mut b, "remind");
    b.run(
        "tax_rate.update",
        json!({"tax_rate": "State", "rate": "6.50"}),
    );
    let feb = enter(&mut b, &s, "2027-02-01");
    // 59.97 at 6.50 % and 1.25 %.
    assert_eq!(feb["totals"]["tax"][0]["amount"], "3.90");
    assert_eq!(feb["totals"]["tax_total"], "4.65");
    b.run(
        "party.update",
        json!({"party": "Acme LLC", "tax_exempt": true}),
    );
    let mar = enter(&mut b, &s, "2027-03-01");
    assert_eq!(mar["totals"]["tax_total"], "0.00");
    assert_eq!(mar["totals"]["total"], "1309.97");
}

#[test]
fn ri8_placeholders() {
    let mut b = book();
    b.run(
        "item.create",
        json!({"name": "Hosting", "kind": "service", "price": "20.00",
               "description": "Hosting {month}", "income_account": "Consulting Income"}),
    );
    let s = b.run(
        "schedule.create",
        monthly(
            "2027-01-01",
            json!({"customer": "Acme LLC", "memo": "{previous_month}", "message": "For {year}",
                   "lines": [
                {"item": "Hosting", "description": "Hosting for {month}, billed {date}; {other}"},
                {"item": "Hosting"},
            ]}),
        ),
    );
    let s = id(&s);
    let args = b.run(
        "schedule.invoice_args",
        json!({"schedule": s, "date": "2027-02-01"}),
    );
    assert_eq!(args["status"], "draft");
    assert_eq!(
        args["from_schedule"],
        json!({"schedule": s, "date": "2027-02-01"})
    );
    let feb = enter(&mut b, &s, "2027-02-01");
    let text = |i: &Value, n: usize| i["totals"]["lines"][n]["description"].clone();
    assert_eq!(
        text(&feb, 0),
        "Hosting for February 2027, billed 2027-02-01; {other}"
    );
    assert_eq!(text(&feb, 1), "Hosting {month}");
    assert_eq!(feb["message"], "For 2027");
    assert_eq!(enter(&mut b, &s, "2027-01-01")["memo"], "December 2026");

    // Too long only once the month is filled in: the normal error, nothing created.
    let long = format!("{}{{month}}", "x".repeat(993));
    let s = b.run(
        "schedule.create",
        monthly(
            "2027-01-01",
            json!({"customer": "Acme LLC", "memo": long, "lines": [{"item": "Hosting"}]}),
        ),
    );
    let n = invoices(&mut b).len();
    let e = b.err("schedule.enter", json!({"schedule": s["id"]}));
    assert_eq!(e.code(), "invalid_args");
    assert_eq!(invoices(&mut b).len(), n);
}

#[test]
fn ri9_a_weekend_move_keeps_the_month() {
    for (rule, nominal, date, month) in [
        ("after", "2027-05-01", "2027-05-03", "May 2027"),
        ("before", "2027-08-01", "2027-07-30", "August 2027"),
    ] {
        let mut b = book();
        let mut inv = invoice_of("remind");
        inv["memo"] = json!("{month}");
        let mut args = monthly("2027-01-01", inv);
        args["weekend"] = json!(rule);
        let s = id(&b.run("schedule.create", args));
        let i = enter(&mut b, &s, nominal);
        assert_eq!(i["date"], date);
        assert_eq!(i["memo"], month);
        assert_eq!(i["occurrence"], nominal);
    }
}

#[test]
fn ri10_a_changed_invoice_enters_the_occurrence() {
    let mut b = book();
    let s = a(&mut b, "remind");
    let mut args = b.run("schedule.invoice_args", json!({"schedule": s}));
    args["lines"][0]["quantity"] = json!("12");
    args["status"] = json!("open");
    let preview = b.run("invoice.preview", args.clone());
    assert_eq!(preview["totals"]["lines"][0]["amount"], "1500.00");
    let i = b.run("invoice.create", args.clone());
    assert_eq!(i["status"], "open");
    assert_eq!(i["schedule"]["id"], json!(s));
    assert_eq!(i["occurrence"], "2027-01-01");
    let v = get(&mut b, &s);
    assert_eq!(v["entered"], 1);
    assert_eq!(v["invoice"]["lines"][0]["quantity"], "10");
    assert_eq!(b.err("invoice.create", args.clone()).code(), "conflict");
    // Only invoice.create takes it, and only for a recurring invoice.
    args["from_schedule"]["date"] = json!("2027-02-01");
    assert_eq!(b.err("estimate.create", args).code(), "invalid_args");
    // Edited to another date, it stays linked.
    b.run(
        "invoice.update",
        json!({"invoice": "INV-1001", "date": "2027-01-09"}),
    );
    let got = b.run("invoice.get", json!({"invoice": "INV-1001"}));
    assert_eq!(got["occurrence"], "2027-01-01");
}

#[test]
fn ri14_refused_when_saving() {
    let mut b = book();
    b.account(json!({"name": "Refunds", "type": "income"}));
    b.run("module.enable", json!({"module": "bills"}));
    b.run(
        "party.create",
        json!({"name": "Example Supply", "roles": ["vendor"]}),
    );
    let base = || monthly("2027-01-01", invoice_of("remind"));
    let with = |path: &str, v: Value| {
        let mut a = base();
        *a.pointer_mut(path).unwrap() = v;
        a
    };
    let add = |key: &str, v: Value| {
        let mut a = base();
        a[key] = v;
        a
    };
    let two = json!({"splits": [
        {"account": "Assets:Checking", "value": "-1.00"},
        {"account": "Expenses:Groceries", "value": "1.00"}]});
    let mut billable = base();
    billable["invoice"]["lines"][0]["billable_items"] = json!(["x"]);
    for (what, args) in [
        ("splits", add("template", two)),
        ("auto_enter", add("auto_enter", json!(true))),
        ("auto_enter false", add("auto_enter", json!(false))),
        ("estimate", add("amount_kind", json!("estimate"))),
        ("billable", billable),
        ("vendor", with("/invoice/customer", json!("Example Supply"))),
        (
            "below zero",
            with(
                "/invoice/lines",
                json!([{"account": "Refunds", "rate": "-5.00"}]),
            ),
        ),
        ("no lines", with("/invoice/lines", json!([]))),
        ("no invoice", with("/invoice", Value::Null)),
        ("creates", add("creates", json!("estimate"))),
    ] {
        let e = b.err("schedule.create", args);
        assert_eq!(e.code(), "invalid_args", "{what}: {e}");
    }
    let e = b.err("schedule.create", add("auto_enter", json!(true)));
    assert!(e.to_string().contains("Use create_as."), "{e}");
    // Zero is allowed.
    b.run(
        "schedule.create",
        with(
            "/invoice/lines",
            json!([{"account": "Refunds", "rate": "0.00"}]),
        ),
    );
    // What it creates is for good.
    let s = a(&mut b, "remind");
    let plain = b.run(
        "schedule.create",
        json!({"name": "Rent", "start": "2027-01-01", "recurrence": {"frequency": "monthly"},
               "template": {"splits": [
                   {"account": "Assets:Checking", "value": "-1.00"},
                   {"account": "Expenses:Groceries", "value": "1.00"}]}}),
    );
    for (s, v) in [(json!(s), "bill"), (plain["id"].clone(), "invoice")] {
        let e = b.err("schedule.update", json!({"schedule": s, "creates": v}));
        assert_eq!(e.code(), "invalid_args");
    }
    b.run(
        "schedule.update",
        json!({"schedule": s, "creates": "invoice", "name": "Acme hosting"}),
    );
    assert_eq!(get(&mut b, &s)["name"], "Acme hosting");
    let e = b.err(
        "schedule.update",
        json!({"schedule": plain["id"], "invoice": invoice_of("draft")}),
    );
    assert_eq!(e.code(), "invalid_args");
    let e = b.err(
        "schedule.enter",
        json!({"schedule": plain["id"], "create_as": "draft"}),
    );
    assert_eq!(e.code(), "invalid_args");
}

#[test]
fn names_are_stored_as_ids() {
    let mut b = book();
    let mut inv = invoice_of("remind");
    inv["tax_rate"] = json!("County");
    inv["message"] = json!("");
    let s = id(&b.run("schedule.create", monthly("2027-01-01", inv)));
    b.run(
        "party.update",
        json!({"party": "Acme LLC", "name": "Acme Group"}),
    );
    b.run("item.update", json!({"item": "Widget", "name": "Gadget"}));
    b.run(
        "tax_rate.update",
        json!({"tax_rate": "County", "name": "Everywhere"}),
    );
    b.run(
        "module.set_setting",
        json!({"key": "invoicing.default_message", "value": "Thank you"}),
    );
    let v = get(&mut b, &s);
    assert_eq!(v["total"], "1314.32");
    assert_eq!(v["customer_name"], "Acme Group");
    let i = enter(&mut b, &s, "2027-01-01");
    assert_eq!(i["totals"]["total"], "1314.32");
    assert_eq!(i["message"], Value::Null, "an empty message means none");
    let other = a_for(&mut b, "Acme Group", "Gadget");
    assert_eq!(enter(&mut b, &other, "2027-01-01")["message"], "Thank you");
}

fn a_for(b: &mut Book, customer: &str, item: &str) -> String {
    id(&b.run(
        "schedule.create",
        monthly(
            "2027-01-01",
            json!({"customer": customer, "create_as": "draft", "lines": [{"item": item}]}),
        ),
    ))
}

#[test]
fn ri16_from_an_invoice() {
    let mut b = book();
    b.run("module.enable", json!({"module": "classes"}));
    b.run("class.create", json!({"name": "North"}));
    let t = b.run("template.create", json!({"name": "Plain"}));
    let i = b.run(
        "invoice.create",
        json!({"customer": "Acme LLC", "date": "2027-01-15", "status": "draft",
               "terms": {"type": "net", "days": 15}, "tax_rate": "State", "class": "North",
               "message": "Thanks", "memo": "Note", "template": "Plain",
               "lines": invoice_of("remind")["lines"]}),
    );
    assert_eq!(i["number"], "INV-1001");
    let s = b.run(
        "schedule.from_invoice",
        json!({"invoice": "INV-1001", "recurrence": {"frequency": "monthly"}, "create_as": "draft"}),
    );
    assert_eq!(s["start"], "2027-02-15");
    assert_eq!(s["create_as"], "draft");
    assert_eq!(s["invoice"]["template"], t["id"]);
    let n = enter(&mut b, &id(&s), "2027-02-15");
    for key in ["terms", "tax_rate", "message", "memo", "tag_names"] {
        assert_eq!(n[key], i[key], "{key}");
    }
    assert_eq!(n["totals"], i["totals"]);

    // The no-drift rule: an invoice of the 31st repeats on the 31st.
    b.run(
        "invoice.create",
        json!({"customer": "Acme LLC", "date": "2027-01-31", "lines": [{"item": "Widget"}]}),
    );
    let s = b.run(
        "schedule.from_invoice",
        json!({"invoice": "INV-1003", "recurrence": {"frequency": "monthly"}}),
    );
    assert_eq!(s["start"], "2027-02-28");
    let s = id(&s);
    enter(&mut b, &s, "2027-02-28");
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-03-31");
}

#[test]
fn ri16_billable_costs_stay_with_the_first_invoice() {
    let mut b = book();
    b.run("module.enable", json!({"module": "projects"}));
    b.run(
        "project.create",
        json!({"name": "Site", "customer": "Acme LLC", "billable": true}),
    );
    b.run(
        "txn.create",
        json!({"date": "2027-01-02", "splits": [
            {"account": "Assets:Checking", "value": "-40.00"},
            {"account": "Expenses:Groceries", "value": "40.00", "project": "Site", "billable": true}]}),
    );
    let u = b.run("project.unbilled", json!({"project": "Site"}));
    let key = u["projects"][0]["items"][0]["key"].clone();
    assert!(key.is_string(), "{u}");
    b.run(
        "invoice.create",
        json!({"customer": "Acme LLC", "date": "2027-01-15", "lines": [
            {"item": "Consulting", "billable_items": [key]}]}),
    );
    let s = b.run(
        "schedule.from_invoice",
        json!({"invoice": "INV-1001", "recurrence": {"frequency": "monthly"}}),
    );
    assert_eq!(s["invoice"]["lines"][0].get("billable_items"), None);
}

#[test]
fn ri18_ends_after_three() {
    let mut b = book();
    let mut args = monthly("2027-01-01", invoice_of("remind"));
    args["end"] = json!({"after": 3});
    let s = id(&b.run("schedule.create", args));
    enter(&mut b, &s, "2027-01-01");
    b.run("schedule.skip", json!({"schedule": s}));
    assert_eq!(get(&mut b, &s)["ended"], false);
    b.run("schedule.enter", json!({"schedule": s}));
    let v = get(&mut b, &s);
    assert_eq!(v["ended"], true);
    assert_eq!(v["next_due"], Value::Null);
    assert_eq!(invoices(&mut b).len(), 2);
}

#[test]
fn ri19_forecasts_leave_it_out() {
    let mut b = book();
    // Accounts Receivable exists once an invoice posted.
    sales_spec::invoice(&mut b);
    let f = |b: &mut Book, account: &str| {
        b.run(
            "schedule.forecast",
            json!({"account": account, "to": "2027-06-30", "today": "2027-01-01"}),
        )
    };
    let before = [
        f(&mut b, "Assets:Checking"),
        f(&mut b, "Accounts Receivable"),
    ];
    a(&mut b, "open");
    let after = [
        f(&mut b, "Assets:Checking"),
        f(&mut b, "Accounts Receivable"),
    ];
    assert_eq!(before, after);
}

#[test]
fn lists_show_customer_total_and_account() {
    let mut b = book();
    sales_spec::invoice(&mut b);
    let s = a(&mut b, "open");
    let up = b.run(
        "schedule.upcoming",
        json!({"today": "2027-01-01", "to": "2027-01-31", "account": "Accounts Receivable"}),
    );
    let o = &up["occurrences"][0];
    assert_eq!(o["schedule"], json!(s));
    assert_eq!(o["payee"], "Acme LLC");
    assert_eq!(o["amount"], "1314.32");
    assert_eq!(o["creates"], "invoice");
    assert_eq!(o["create_as"], "open");
    assert_eq!(o["money"]["account"]["full_name"], "Accounts Receivable");
    assert_eq!(o["category"], "Split (2)");
    let n = |b: &mut Book, c: &str| {
        b.run("schedule.list", json!({"creates": c}))
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(n(&mut b, "invoice"), 1);
    assert_eq!(n(&mut b, "transaction"), 0);
    assert_eq!(n(&mut b, "bill"), 0);
    // A total that can't be worked out says why.
    b.run("module.disable", json!({"module": "items"}));
    let v = get(&mut b, &s);
    assert_eq!(v["total"], Value::Null);
    assert!(v["problem"].as_str().unwrap().contains("items are off"));
}

#[test]
fn ri20_same_format_and_a_record_without_details() {
    let mut b = book();
    let s = a(&mut b, "draft");
    let plain = b.run(
        "schedule.create",
        json!({"name": "Rent", "start": "2027-01-01", "auto_enter": true,
               "recurrence": {"frequency": "once"},
               "template": {"splits": [
                   {"account": "Assets:Checking", "value": "-1.00"},
                   {"account": "Expenses:Groceries", "value": "1.00"}]}}),
    );
    assert_eq!(crate::latest_schema_version(), SCHEMA_0_1_12);
    // As an older version writes it back.
    b.s.write(|tx| -> CommandResult<()> {
        let mut d = tx.get_doc(mk_store::DocTable::Schedule, &s)?.unwrap();
        assert_eq!(d.json["auto_enter"], false);
        d.json.as_object_mut().unwrap().remove("invoice");
        tx.put_doc(mk_store::DocTable::Schedule, &d)?;
        Ok(())
    })
    .unwrap();
    let v = get(&mut b, &s);
    assert_eq!(v["problem"], crate::recurring::MISSING);
    let run = b.run("schedule.run_due", json!({"today": "2027-01-10"}));
    assert_eq!(run["entered"].as_array().unwrap().len(), 1);
    assert_eq!(run["entered"][0]["schedule"], plain["id"]);
    assert_eq!(run["failed"], json!([]));
    assert!(invoices(&mut b).is_empty());
    for c in ["schedule.enter", "schedule.invoice_args"] {
        let e = b.err(c, json!({"schedule": s}));
        assert_eq!(e.to_string(), crate::recurring::MISSING);
    }
    b.run("schedule.pause", json!({"schedule": s}));
    b.run("schedule.resume", json!({"schedule": s}));
    // Entering the details again brings it back.
    b.run(
        "schedule.update",
        json!({"schedule": s, "invoice": invoice_of("draft")}),
    );
    assert_eq!(get(&mut b, &s)["total"], "1314.32");
}

/// The newest History rows: title and details.
fn history(b: &mut Book, n: usize) -> Vec<(String, String)> {
    let p = b.run("history.page", json!({"limit": n}));
    p["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let text = |v: &Value| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (text(&e["title"]), text(&e["details"]))
        })
        .collect()
}

#[test]
fn history_titles_and_details() {
    let mut b = book();
    let s = a(&mut b, "draft");
    b.run(
        "schedule.update",
        json!({"schedule": s, "invoice": invoice_of("open")}),
    );
    b.run("schedule.pause", json!({"schedule": s}));
    b.run("schedule.resume", json!({"schedule": s}));
    enter(&mut b, &s, "2027-01-01");
    b.run("schedule.delete", json!({"schedule": s}));
    let h = history(&mut b, 6);
    let titles: Vec<&str> = h.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Deleted recurring invoice",
            "Entered scheduled transaction",
            "Resumed recurring invoice",
            "Paused recurring invoice",
            "Changed recurring invoice",
            "Added recurring invoice",
        ]
    );
    assert!(h[5].1.contains("1,314.32"), "{}", h[5].1);
    assert!(h[4].1.contains("Create and finalise"), "{}", h[4].1);
    assert!(h[1].1.contains("INV-1001"), "{}", h[1].1);
}

// ----- run_due, deletion and the feature off ------------------------------------------

fn run_due(b: &mut Book, today: &str) -> Value {
    b.run("schedule.run_due", json!({"today": today}))
}

#[test]
fn ri4_run_due_creates_the_last_31_days() {
    let mut b = book();
    let s = a(&mut b, "draft");
    let n = b.audit_len();
    let r = run_due(&mut b, "2027-02-10");
    assert_eq!(r["entered"].as_array().unwrap().len(), 1);
    assert_eq!(r["entered"][0]["due"], "2027-02-01");
    assert_eq!(r["entered"][0]["number"], "INV-1001");
    assert_eq!(r["entered"][0]["status"], "draft");
    assert!(r["entered"][0]["invoice"].is_string());
    assert_eq!(
        r["held"],
        json!([{"schedule": s, "name": "Acme LLC", "nominal": "2027-01-01", "due": "2027-01-01"}])
    );
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-01-01");
    let up = b.run("schedule.upcoming", json!({"today": "2027-02-10"}));
    assert_eq!(up["occurrences"][0]["when"], "overdue");
    assert_eq!(b.audit_len(), n + 1);
    // Held ones alone write nothing.
    let r = run_due(&mut b, "2027-02-10");
    assert_eq!(r["entered"], json!([]));
    assert_eq!(r["held"].as_array().unwrap().len(), 1);
    assert_eq!(b.audit_len(), n + 1);

    let mut b = book();
    let s = a(&mut b, "draft");
    let n = b.audit_len();
    let r = run_due(&mut b, "2027-02-01");
    assert_eq!(r["held"], json!([]));
    let got: Vec<(Value, Value)> = invoices(&mut b)
        .iter()
        .map(|i| (i["number"].clone(), i["date"].clone()))
        .collect();
    assert_eq!(
        got,
        [
            (json!("INV-1001"), json!("2027-01-01")),
            (json!("INV-1002"), json!("2027-02-01")),
        ]
    );
    assert_eq!(b.audit_len(), n + 1);
    assert_eq!(b.s.audit_entries(1).unwrap()[0].actor, "schedule");
    run_due(&mut b, "2027-02-01");
    assert_eq!(b.audit_len(), n + 1);
    let h = history(&mut b, 1);
    assert!(h[0].1.contains("INV-1001, INV-1002"), "{}", h[0].1);

    // One undo takes the run back; the next opening creates them again.
    // (Undo is per actor: a run belongs to the scheduler.)
    b.as_actor("schedule", "history.undo", json!({}));
    assert!(invoices(&mut b).is_empty());
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-01-01");
    assert_eq!(next_number(&mut b), 1001);
    let r = run_due(&mut b, "2027-02-01");
    assert_eq!(r["entered"].as_array().unwrap().len(), 2);
}

#[test]
fn ri5_remind_creates_nothing() {
    let mut b = book();
    a(&mut b, "remind");
    let n = b.audit_len();
    let r = run_due(&mut b, "2027-03-10");
    assert_eq!(r["entered"], json!([]));
    assert_eq!(r["held"], json!([]));
    assert!(invoices(&mut b).is_empty());
    assert_eq!(b.audit_len(), n);
}

#[test]
fn ri11_deleting_and_voiding() {
    let mut b = book();
    let s = a(&mut b, "remind");
    enter(&mut b, &s, "2027-01-01");
    b.run("invoice.delete", json!({"invoice": "INV-1001"}));
    let v = get(&mut b, &s);
    assert_eq!(v["next_due"]["nominal"], "2027-01-01");
    assert_eq!(v["skipped"], 0);

    let s = a(&mut b, "draft");
    let r = run_due(&mut b, "2027-01-05");
    let number = r["entered"][0]["number"].clone();
    b.run("invoice.delete", json!({"invoice": number}));
    let v = get(&mut b, &s);
    assert_eq!(v["skipped"], 1);
    assert_eq!(v["entered"], 0);
    assert_eq!(run_due(&mut b, "2027-01-06")["entered"], json!([]));
    // Undoing the deletion links it again.
    b.run("history.undo", json!({}));
    let i = b.run("invoice.get", json!({"invoice": number}));
    assert_eq!(i["schedule"]["id"], json!(s));

    let s = a(&mut b, "open");
    let i = enter(&mut b, &s, "2027-01-01");
    b.run("invoice.void", json!({"invoice": i["number"]}));
    let v = get(&mut b, &s);
    assert_eq!(v["entered"], 1);
    assert_eq!(v["next_due"]["nominal"], "2027-02-01");
}

#[test]
fn ri12_deleting_the_schedule_keeps_invoices() {
    let mut b = book();
    let s = a(&mut b, "draft");
    enter(&mut b, &s, "2027-01-01");
    b.run("schedule.delete", json!({"schedule": s}));
    let i = b.run("invoice.get", json!({"invoice": "INV-1001"}));
    assert_eq!(i.get("schedule"), None);
    assert_eq!(i.get("occurrence"), None);
}

#[test]
fn ri13_what_a_schedule_uses_cannot_be_deleted() {
    let mut b = book();
    let s = a(&mut b, "remind");
    for (command, args, text) in [
        (
            "party.delete",
            json!({"party": "Acme LLC"}),
            "Acme LLC has documents or payments; make it inactive instead",
        ),
        (
            "item.delete",
            json!({"item": "Widget"}),
            "Widget is used on documents; make it inactive instead",
        ),
        (
            "tax_rate.delete",
            json!({"tax_rate": "County"}),
            "County is used; make it inactive instead",
        ),
    ] {
        assert_eq!(b.err(command, args).to_string(), text);
    }
    // Also while the feature is off: turning it on brings the schedule back.
    b.run("module.disable", json!({"module": "recurring-invoices"}));
    let e = b.err("item.delete", json!({"item": "Widget"}));
    assert_eq!(e.code(), "rejected");
    b.run("module.enable", json!({"module": "recurring-invoices"}));
    b.run("schedule.delete", json!({"schedule": s}));
    b.run("item.delete", json!({"item": "Widget"}));
    b.run("party.delete", json!({"party": "Acme LLC"}));
    b.run("tax_rate.delete", json!({"tax_rate": "County"}));

    // A bill schedule's vendor and item (named, not by id).
    b.run("module.enable", json!({"module": "bills"}));
    b.run(
        "party.create",
        json!({"name": "Example Supply", "roles": ["vendor"]}),
    );
    b.run(
        "item.create",
        json!({"name": "Paper", "kind": "product", "price": "5.00", "income_account": "Product Sales",
               "expense_account": "Expenses:Groceries"}),
    );
    let s = b.run(
        "schedule.create",
        json!({"creates": "bill", "start": "2027-01-01", "recurrence": {"frequency": "monthly"},
               "bill": {"vendor": "Example Supply",
                        "lines": [{"item": "Paper", "quantity": "2", "cost": "3.00"}]}}),
    );
    for (c, args) in [
        ("party.delete", json!({"party": "Example Supply"})),
        ("item.delete", json!({"item": "Paper"})),
    ] {
        assert_eq!(b.err(c, args.clone()).code(), "rejected", "{c}");
    }
    b.run("schedule.delete", json!({"schedule": s["id"]}));
    b.run("party.delete", json!({"party": "Example Supply"}));
    b.run("item.delete", json!({"item": "Paper"}));
}

#[test]
fn ri15_one_failure_does_not_stop_the_rest() {
    let mut b = book();
    let s = a(&mut b, "open");
    b.run("party.create", json!({"name": "Sample Studio"}));
    b.run(
        "schedule.create",
        monthly(
            "2027-01-02",
            json!({"customer": "Sample Studio", "create_as": "draft", "lines": [{"item": "Consulting"}]}),
        ),
    );
    b.run(
        "party.set_active",
        json!({"party": "Acme LLC", "active": false}),
    );
    let n = b.audit_len();
    let r = run_due(&mut b, "2027-01-05");
    assert_eq!(r["failed"].as_array().unwrap().len(), 1);
    assert_eq!(r["failed"][0]["schedule"], json!(s));
    assert_eq!(r["failed"][0]["error"]["message"], "Acme LLC is inactive.");
    assert_eq!(r["entered"].as_array().unwrap().len(), 1);
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-01-01");
    // The failed one took no number.
    assert_eq!(r["entered"][0]["number"], "INV-1001");
    assert_eq!(b.audit_len(), n + 1);
    // Entering it by hand says the same.
    let e = b.err("schedule.enter", json!({"schedule": s}));
    assert_eq!(e.to_string(), "Acme LLC is inactive.");
}

#[test]
fn a_failed_posting_leaves_nothing() {
    let mut b = book();
    let s = a(&mut b, "open");
    b.run("book.set_closing_date", json!({"date": "2027-01-31"}));
    let n = b.audit_len();
    let before = b.state();
    let r = run_due(&mut b, "2027-01-20");
    assert_eq!(r["failed"].as_array().unwrap().len(), 1);
    assert_eq!(r["entered"], json!([]));
    // No number taken, no Accounts Receivable made, no audit entry.
    assert_eq!(b.state(), before);
    assert_eq!(b.audit_len(), n);
    assert_eq!(get(&mut b, &s)["next_due"]["nominal"], "2027-01-01");
}

#[test]
fn ri17_the_feature_off_hides_and_keeps() {
    let mut b = book();
    let s = a(&mut b, "draft");
    let before = get(&mut b, &s);
    for off in ["recurring-invoices", "invoicing"] {
        if off == "invoicing" {
            b.run("module.disable", json!({"module": "recurring-invoices"}));
            b.run("module.disable", json!({"module": "estimates"}));
        }
        b.run("module.disable", json!({"module": off}));
        assert_eq!(b.run("schedule.list", json!({})), json!([]));
        let up = b.run("schedule.upcoming", json!({"today": "2027-01-05"}));
        assert_eq!(up["occurrences"], json!([]));
        let r = run_due(&mut b, "2027-01-05");
        assert_eq!(r["entered"], json!([]));
        assert_eq!(r["held"], json!([]));
        for c in ["get", "enter", "skip", "pause", "delete", "update"] {
            for by in [json!(s), json!("Acme LLC")] {
                let e = b.err(&format!("schedule.{c}"), json!({"schedule": by}));
                assert_eq!(e.code(), "module_disabled", "{c}");
            }
        }
        b.run("module.enable", json!({"module": "recurring-invoices"}));
        assert_eq!(get(&mut b, &s), before);
    }
}

#[test]
fn a_deleted_template_gives_the_default_one() {
    let mut b = book();
    let t = b.run("template.create", json!({"name": "Plain"}));
    let mut inv = invoice_of("draft");
    inv["template"] = json!("Plain");
    let s = id(&b.run("schedule.create", monthly("2027-01-01", inv)));
    b.run("template.delete", json!({"template": "Plain"}));
    let r = run_due(&mut b, "2027-01-05");
    assert_eq!(r["failed"], json!([]));
    assert_eq!(enter(&mut b, &s, "2027-02-01")["template"], Value::Null);
    // The form sends the stored one back; a name that never existed is still refused.
    let mut inv = get(&mut b, &s)["invoice"].clone();
    assert_eq!(inv["template"], t["id"]);
    b.run("schedule.update", json!({"schedule": s, "invoice": inv}));
    inv["template"] = json!("Fancy");
    b.err("schedule.update", json!({"schedule": s, "invoice": inv}));
}
