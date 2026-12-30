//! history-page.md acceptance tests: `history.page` and `history.detail`. Every name,
//! number and amount is invented.

use mk_store::AuditRecord;

use super::*;

/// A typed value as the app would write it (dates left as ISO dates).
fn val(v: &Value) -> String {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    match v["type"].as_str().unwrap() {
        "none" => "none".into(),
        "text" | "number" => text("text"),
        "amount" => match v["currency"].as_str() {
            Some(c) => format!("{} {c}", text("text")),
            None => text("text"),
        },
        "date" => text("date"),
        "flag" => (if v["value"] == true { "Yes" } else { "No" }).into(),
        "at" => format!("{} at {}", val(&v["quantity"]), val(&v["price"])),
        "labelled" => format!("{} {}", text("label"), val(&v["value"])),
        "dates" => format!("{} to {}", text("from"), text("to")),
        "change" => format!(
            "{} {} → {}",
            text("field"),
            val(&v["before"]),
            val(&v["after"])
        )
        .trim()
        .to_owned(),
        t => panic!("unknown part {t}"),
    }
}

fn line(entry: &Value) -> String {
    let parts: Vec<String> = entry["details"]
        .as_array()
        .unwrap()
        .iter()
        .map(val)
        .collect();
    parts.join(" · ")
}

/// `(title, details)` of the newest `n` rows.
fn rows(b: &mut Book, n: usize) -> Vec<(String, String)> {
    let p = b.run("history.page", json!({"limit": n}));
    let all = p["entries"].as_array().unwrap().iter();
    all.map(|e| (e["title"].as_str().unwrap().to_owned(), line(e)))
        .collect()
}

fn newest(b: &mut Book) -> (String, String) {
    rows(b, 1).remove(0)
}

fn pair(title: &str, details: &str) -> (String, String) {
    (title.to_owned(), details.to_owned())
}

fn newest_detail(b: &mut Book) -> Value {
    let seq = b.run("history.page", json!({"limit": 1}))["entries"][0]["seq"].clone();
    b.run("history.detail", json!({"seq": seq}))
}

/// "label: before | after" of a record's fields.
fn field(record: &Value, label: &str) -> Option<(String, String)> {
    let all = record["fields"].as_array().unwrap().iter();
    all.clone()
        .find(|f| f["label"] == label)
        .map(|f| (val(&f["before"]), val(&f["after"])))
}

/// Everyday Checking, Savings, Groceries, Dining, Household and Salary.
fn home() -> Book {
    let mut b = Book::new();
    for (name, ty, sub) in [
        ("Everyday Checking", "asset", "bank"),
        ("Savings", "asset", "bank"),
        ("Groceries", "expense", "expense"),
        ("Dining", "expense", "expense"),
        ("Household", "expense", "expense"),
        ("Salary", "income", "income"),
    ] {
        b.account(json!({"name": name, "type": ty, "subtype": sub}));
    }
    b
}

fn purchase(payee: &str, date: &str, amount: &str, category: &str) -> Value {
    json!({"date": date, "payee": payee, "splits": [
        {"account": category, "value": amount},
        {"account": "Everyday Checking", "value": format!("-{amount}")}]})
}

fn change(b: &mut Book, id: &Value, mut to: Value) {
    to["id"] = id.clone();
    b.run("txn.update", to);
}

/// Write a record straight into the log.
fn log(b: &mut Book, actor: &str, command: &str, args: Value, before: Value, after: Value) {
    b.s.write(|tx| -> CommandResult<()> {
        tx.append_audit_record(&AuditRecord {
            actor,
            command,
            args,
            result: json!({}),
            before: (!before.is_null()).then_some(before),
            after: (!after.is_null()).then_some(after),
            undoes: None,
            redoes: None,
        })?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn at1_added_changed_and_deleted_say_what_and_how_much() {
    let mut b = home();
    let args = purchase("Corner Market", "2026-12-14", "45.20", "Groceries");
    let t = b.run("txn.create", args);
    change(
        &mut b,
        &t["id"],
        purchase("Corner Market", "2026-12-14", "52.40", "Groceries"),
    );
    b.run("txn.delete", json!({"id": t["id"]}));
    assert_eq!(
        rows(&mut b, 3),
        [
            pair(
                "Deleted transaction",
                "Corner Market · 52.40 · from Everyday Checking to Groceries · 2026-12-14"
            ),
            pair(
                "Changed transaction",
                "Corner Market · amount 45.20 → 52.40"
            ),
            pair(
                "Added transaction",
                "Corner Market · 45.20 · from Everyday Checking to Groceries · 2026-12-14"
            ),
        ]
    );
}

#[test]
fn at2_the_window_has_every_field_and_the_lines_before_and_after() {
    let mut b = home();
    let t = b.run(
        "txn.create",
        purchase("Corner Market", "2026-12-14", "45.20", "Groceries"),
    );
    change(
        &mut b,
        &t["id"],
        purchase("Corner Market", "2026-12-14", "52.40", "Groceries"),
    );
    let d = newest_detail(&mut b);
    assert_eq!(d["total_records"], 1);
    let r = &d["records"][0];
    assert_eq!(
        (&r["kind"], &r["heading"], &r["change"]),
        (
            &json!("Transaction"),
            &json!("Corner Market"),
            &json!("changed")
        )
    );
    assert_eq!(field(r, "Amount"), Some(("45.20".into(), "52.40".into())));
    let changed: Vec<&Value> = r["fields"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["changed"] == true)
        .map(|f| &f["label"])
        .collect();
    assert_eq!(changed, ["Amount"]);
    assert_eq!(
        field(r, "Payee"),
        Some(("Corner Market".into(), "Corner Market".into()))
    );
    assert_eq!(
        field(r, "Date"),
        Some(("2026-12-14".into(), "2026-12-14".into()))
    );
    let lines = |side: &str| -> Vec<String> {
        let rows = r["lines"][side].as_array().unwrap().iter();
        rows.map(|row| {
            let cells: Vec<String> = row.as_array().unwrap().iter().map(val).collect();
            cells.join("|")
        })
        .collect()
    };
    assert_eq!(r["lines"]["columns"], json!(["Account", "Memo", "Amount"]));
    assert_eq!(
        lines("before"),
        ["Groceries|none|45.20", "Everyday Checking|none|-45.20"]
    );
    assert_eq!(
        lines("after"),
        ["Groceries|none|52.40", "Everyday Checking|none|-52.40"]
    );
    assert_eq!(d["other_changed"], false);
    // It opens in the register of the bank account.
    assert_eq!(r["open"]["transaction"], t["id"]);
    let checking = b.run("account.get", json!({"account": "Everyday Checking"}));
    assert_eq!(r["open"]["account"], checking["id"]);

    b.run("txn.delete", json!({"id": t["id"]}));
    let d = newest_detail(&mut b);
    let r = &d["records"][0];
    assert_eq!(r["change"], "deleted");
    assert!(r["open"].is_null());
    let held: Vec<(&str, String)> = r["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["label"].as_str().unwrap(), val(&f["before"])))
        .collect();
    assert_eq!(
        held,
        [
            ("Date", "2026-12-14".to_owned()),
            ("Payee", "Corner Market".into()),
            ("Amount", "52.40".into()),
            ("Status", "Posted".into()),
            ("Cleared status", "Not cleared".into()),
        ]
    );
}

#[test]
fn at3_two_changes_are_named_and_the_rest_counted() {
    let mut b = home();
    let t = b.run(
        "txn.create",
        purchase("Corner Market", "2026-12-14", "45.20", "Groceries"),
    );
    let mut to = purchase("Corner Grill", "2026-12-15", "45.20", "Dining");
    to["memo"] = json!("Lunch");
    change(&mut b, &t["id"], to);
    assert_eq!(
        newest(&mut b).1,
        "Corner Grill · date 2026-12-14 → 2026-12-15 · payee Corner Market → Corner Grill · and 2 more changes"
    );
    let d = newest_detail(&mut b);
    let r = &d["records"][0];
    for label in ["Date", "Payee", "Memo"] {
        let (before, after) = field(r, label).unwrap();
        assert_ne!(before, after, "{label}");
    }
    assert_eq!(r["lines"]["changed"], true);
    assert_eq!(val(&r["lines"]["after"][0][0]), "Dining");
    // The other category is in the lines, not something left unsaid.
    assert_eq!(d["other_changed"], false);
    // One change is named on its own.
    change(
        &mut b,
        &t["id"],
        purchase("Corner Grill", "2026-12-15", "45.20", "Groceries"),
    );
    assert_eq!(
        newest(&mut b).1,
        "Corner Grill · category Dining → Groceries · memo Lunch → none"
    );
}

#[test]
fn at4_from_the_credited_account_to_the_debited_one() {
    let mut b = home();
    b.run(
        "txn.create",
        json!({"date": "2026-12-01", "payee": "Sample Employer", "splits": [
            {"account": "Everyday Checking", "value": "2000.00"},
            {"account": "Salary", "value": "-2000.00"}]}),
    );
    assert_eq!(
        newest(&mut b).1,
        "Sample Employer · 2,000.00 · from Salary to Everyday Checking · 2026-12-01"
    );
    b.run(
        "txn.create",
        json!({"date": "2026-12-02", "memo": "Big shop", "splits": [
            {"account": "Groceries", "value": "20"},
            {"account": "Dining", "value": "5"},
            {"account": "Household", "value": "5"},
            {"account": "Everyday Checking", "value": "-30"}]}),
    );
    assert_eq!(
        newest(&mut b).1,
        "Big shop · 30.00 · from Everyday Checking to 3 accounts · 2026-12-02"
    );
}

#[test]
fn at5_undo_and_redo_name_what_they_undid() {
    let mut b = home();
    let t = b.run(
        "txn.create",
        purchase("Corner Market", "2026-12-14", "52.40", "Groceries"),
    );
    b.run("txn.delete", json!({"id": t["id"]}));
    let what = "Corner Market · 52.40 · from Everyday Checking to Groceries · 2026-12-14";
    b.run("history.undo", json!({}));
    let undone = |b: &mut Book| -> Vec<bool> {
        let p = b.run("history.page", json!({"limit": 5}));
        let all = p["entries"].as_array().unwrap().iter();
        all.map(|e| e["undone"] == true).collect()
    };
    assert_eq!(newest(&mut b), pair("Undid: Deleted transaction", what));
    assert!(undone(&mut b)[1]);
    let d = newest_detail(&mut b);
    let deleted = b.run("history.page", json!({"limit": 2}))["entries"][1].clone();
    assert_eq!(d["original_at"], deleted["at"]);
    assert_eq!(d["records"][0]["change"], "added");
    let d = b.run("history.detail", json!({"seq": deleted["seq"]}));
    assert!(d["undone_at"].as_str().unwrap() > deleted["at"].as_str().unwrap());

    b.run("history.redo", json!({}));
    assert_eq!(newest(&mut b), pair("Redid: Deleted transaction", what));
    assert_eq!(undone(&mut b)[..3], [false, false, false]);
    // Undoing the redo undoes the change again.
    b.run("history.undo", json!({}));
    assert_eq!(newest(&mut b), pair("Undid: Deleted transaction", what));
    assert!(undone(&mut b)[3]);
}

#[test]
fn at6_names_are_the_ones_used_now_or_when_deleted() {
    let mut b = home();
    b.run(
        "txn.create",
        purchase("Corner Grill", "2026-12-14", "18.00", "Dining"),
    );
    b.run(
        "account.update",
        json!({"account": "Dining", "name": "Restaurants"}),
    );
    assert_eq!(
        rows(&mut b, 2),
        [
            pair("Changed account", "Restaurants · name Dining → Restaurants"),
            pair(
                "Added transaction",
                "Corner Grill · 18.00 · from Everyday Checking to Restaurants · 2026-12-14"
            ),
        ]
    );
    let p = b.run("history.page", json!({"limit": 2}));
    let older = b.run("history.detail", json!({"seq": p["entries"][1]["seq"]}));
    assert_eq!(older["names_now"], true);
    let rename = b.run("history.detail", json!({"seq": p["entries"][0]["seq"]}));
    assert_eq!(rename["names_now"], false);

    let parent = b.account(json!({"name": "Fun", "type": "expense", "placeholder": true}));
    b.account(json!({"name": "Hobby", "type": "expense", "parent": parent}));
    b.run(
        "txn.create",
        purchase("Craft Shop", "2026-12-15", "9.00", "Fun:Hobby"),
    );
    b.run("history.undo", json!({}));
    b.run("account.delete", json!({"account": "Fun:Hobby"}));
    b.run("account.delete", json!({"account": "Fun"}));
    let all = rows(&mut b, 4);
    assert_eq!(
        all[1],
        pair("Deleted account", "Fun:Hobby · Expense category")
    );
    let what = "Craft Shop · 9.00 · from Everyday Checking to Hobby · 2026-12-15";
    assert_eq!(all[2], pair("Undid: Added transaction", what));
    assert_eq!(all[3], pair("Added transaction", what));
    let p = b.run("history.page", json!({"limit": 4}));
    let d = b.run("history.detail", json!({"seq": p["entries"][3]["seq"]}));
    assert_eq!(val(&d["records"][0]["lines"]["after"][0][0]), "Fun:Hobby");
}

#[test]
fn two_accounts_with_one_name_show_their_full_names() {
    let mut b = home();
    for top in ["Bank Costs", "Card Costs"] {
        b.account(json!({"name": top, "type": "expense", "placeholder": true}));
        b.account(json!({"name": "Fees", "type": "expense", "parent": top}));
    }
    b.run(
        "txn.create",
        purchase("Sample Bank", "2026-12-15", "3.00", "Bank Costs:Fees"),
    );
    assert_eq!(
        newest(&mut b).1,
        "Sample Bank · 3.00 · from Everyday Checking to Bank Costs:Fees · 2026-12-15"
    );
}

#[test]
fn at8_every_changing_command_has_a_title() {
    let mut b = Book::new();
    let mut names: Vec<String> =
        b.r.specs()
            .iter()
            .filter(|s| s.mutates && !s.name.starts_with("history."))
            .map(|s| s.name.to_string())
            .collect();
    assert!(names.len() > 250, "{}", names.len());
    names.extend(
        [
            "book.create",
            "book.encrypted",
            "book.password_changed",
            "book.recovery_key_changed",
            "book.decrypted",
            "book.set_icon_image",
            crate::ai_access::CHANGED_RECORD,
            crate::ai_access::SESSION_ALLOWED_RECORD,
            "migration.billed_links",
            "migration.clean_text",
        ]
        .map(str::to_owned),
    );
    for n in &names {
        log(&mut b, "test", n, json!({}), Value::Null, Value::Null);
    }
    log(
        &mut b,
        "test",
        "later.command",
        json!({}),
        Value::Null,
        Value::Null,
    );
    let mut titles: Vec<String> = Vec::new();
    let mut before = Value::Null;
    loop {
        let p = b.run(
            "history.page",
            json!({"limit": 200, "small_steps": true, "before": before}),
        );
        for e in p["entries"].as_array().unwrap() {
            titles.push(e["title"].as_str().unwrap().to_owned());
        }
        before = p["next"].clone();
        if before.is_null() {
            break;
        }
    }
    assert_eq!(titles.remove(0), "Other change");
    titles.truncate(names.len());
    titles.reverse();
    for (command, title) in names.iter().zip(&titles) {
        assert_ne!(title, "Other change", "{command}");
        assert!(!title.contains(command.as_str()), "{command}: {title}");
        assert!(!title.contains(['_', '.']), "{command}: {title}");
    }
}

#[test]
fn at9_investments_and_opening_holdings() {
    let mut b = home();
    b.run("module.enable", json!({"module": "investments"}));
    b.account(json!({"name": "Sample Brokerage", "type": "asset", "subtype": "brokerage"}));
    b.run(
        "security.create",
        json!({"symbol": "XMPL", "name": "Example Fund", "kind": "stock"}),
    );
    b.run(
        "inv.buy",
        json!({"account": "Sample Brokerage", "security": "XMPL", "date": "2026-12-10",
            "quantity": "25", "price": "41.20"}),
    );
    assert_eq!(
        newest(&mut b),
        pair(
            "Bought investment",
            "XMPL · 25 at 41.20 · 1,030.00 · Sample Brokerage · 2026-12-10"
        )
    );
    let d = newest_detail(&mut b);
    let kinds: Vec<&Value> = d["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["kind"])
        .collect();
    assert!(kinds.contains(&&json!("Investment entry")), "{kinds:?}");
    assert!(kinds.contains(&&json!("Transaction")), "{kinds:?}");

    b.account(json!({"name": "Second Brokerage", "type": "asset", "subtype": "brokerage"}));
    b.run(
        "opening.inv_apply",
        json!({"account": "Second Brokerage", "create_securities": true, "today": "2026-12-20",
            "cash": {"as_of": "2026-12-20", "balance": "150.00"},
            "holdings": [
                {"symbol": "AAAX", "name": "Sample A", "kind": "stock", "shares": "10",
                    "price": "5", "basis": {"level": "total", "total": "40.00"}},
                {"symbol": "BBBX", "name": "Sample B", "kind": "stock", "shares": "4",
                    "price": "25", "basis": {"level": "total", "total": "90.00"}}]}),
    );
    let (title, details) = newest(&mut b);
    assert_eq!(title, "Set opening holdings");
    assert!(
        details.starts_with("Second Brokerage · 2 holdings · cash 150.00 · "),
        "{details}"
    );
}

const OFX: &str = "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\nSECURITY:NONE\r\nENCODING:USASCII\r\nCHARSET:1252\r\nCOMPRESSION:NONE\r\nOLDFILEUID:NONE\r\nNEWFILEUID:NONE\r\n\r\n<OFX><SIGNONMSGSRSV1><SONRS><STATUS><CODE>0<SEVERITY>INFO</STATUS><DTSERVER>20261220<LANGUAGE>ENG</SONRS></SIGNONMSGSRSV1><BANKMSGSRSV1><STMTTRNRS><TRNUID>1<STATUS><CODE>0<SEVERITY>INFO</STATUS><STMTRS><CURDEF>USD<BANKACCTFROM><BANKID>1<ACCTID>009988776655<ACCTTYPE>CHECKING</BANKACCTFROM><BANKTRANLIST><DTSTART>20261201<DTEND>20261220";

fn ofx(ids: std::ops::Range<u32>) -> String {
    let mut s = OFX.to_owned();
    for i in ids {
        s.push_str(&format!(
            "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>202612{:02}<TRNAMT>-{}.00<FITID>S{i}<NAME>Sample Shop {i}</STMTTRN>",
            i + 1,
            i + 10
        ));
    }
    s.push_str("</BANKTRANLIST><LEDGERBAL><BALAMT>100.00<DTASOF>20261220</LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>");
    s
}

fn import(b: &mut Book, name: &str, content: &str) -> Value {
    let batch = b.run(
        "import.stage",
        json!({"name": name, "content": content, "account": "Everyday Checking"}),
    );
    b.run("import.commit", json!({"batch": batch["id"]}));
    batch
}

#[test]
fn at10_an_import_says_what_was_added_and_shows_its_file() {
    let mut b = home();
    import(&mut b, "first.ofx", &ofx(1..3));
    let content = ofx(1..6);
    import(&mut b, "sample.ofx", &content);
    assert_eq!(
        rows(&mut b, 2),
        [
            pair("Added import to books", "sample.ofx · 3 added, 2 skipped"),
            pair("Read file for import", "sample.ofx · 3 new, 2 skipped"),
        ]
    );
    let d = newest_detail(&mut b);
    assert_eq!(d["file"], "sample.ofx");
    let sha = d["sha256"].as_str().unwrap();
    assert_eq!(sha.len(), 64);
    let transactions = d["records"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"] == "Transaction")
        .count();
    assert_eq!(transactions, 3);
    assert!(d["supporting"].as_u64().unwrap() > 0);
    // The bank account's number is in the file, and never in the result.
    assert!(!d.to_string().contains("009988776655"));
    assert!(!d.to_string().contains("fingerprint"));
    // The window pages.
    let part = b.run(
        "history.detail",
        json!({"seq": d["seq"], "offset": 1, "limit": 1}),
    );
    assert_eq!(part["records"][0], d["records"][1]);
    assert_eq!(part["total_records"], d["total_records"]);
}

#[test]
fn at11_small_steps_are_left_out_and_dont_shorten_a_page() {
    let mut b = home();
    let mut splits = Vec::new();
    for i in 1..=5 {
        let t = b.run(
            "txn.create",
            purchase(
                "Corner Market",
                &format!("2026-12-{i:02}"),
                "10.00",
                "Groceries",
            ),
        );
        splits.push(format!("{}:1", t["id"].as_str().unwrap()));
    }
    let on = json!({"account": "Everyday Checking"});
    b.run(
        "reconcile.start",
        json!({"account": "Everyday Checking", "statement_date": "2026-12-20", "statement_balance": "-50.00"}),
    );
    for s in &splits {
        b.run(
            "reconcile.select",
            json!({"account": "Everyday Checking", "splits": [s]}),
        );
    }
    b.run("reconcile.finish", on);
    assert_eq!(
        rows(&mut b, 3),
        [
            pair(
                "Finished reconciling",
                "Everyday Checking · 2026-12-20 · -50.00 · 5 transactions"
            ),
            pair(
                "Started reconciling",
                "Everyday Checking · 2026-12-20 · -50.00"
            ),
            pair(
                "Added transaction",
                "Corner Market · 10.00 · from Everyday Checking to Groceries · 2026-12-05"
            ),
        ]
    );
    let p = b.run("history.page", json!({"limit": 3, "small_steps": true}));
    assert_eq!(p["entries"][1]["title"], "Ticked while reconciling");
    assert_eq!(line(&p["entries"][1]), "Everyday Checking · 1 transaction");

    // A sync that found nothing, and one that failed.
    let sync = |c: Value| json!({"connections": [c]});
    for result in [
        sync(json!({"label": "Sample Bank", "new": 0, "status": "active", "errors": []})),
        sync(json!({"label": "Sample Bank", "error": {"code": "x", "message": "secret text"}})),
    ] {
        b.s.write(|tx| -> CommandResult<()> {
            tx.append_audit_record(&AuditRecord {
                actor: "app",
                command: "connect.sync",
                result,
                after: Some(json!([])),
                ..AuditRecord::default()
            })?;
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(
        rows(&mut b, 2)[..],
        [
            pair("Synced bank feed", "Sample Bank · Failed"),
            pair(
                "Finished reconciling",
                "Everyday Checking · 2026-12-20 · -50.00 · 5 transactions"
            ),
        ]
    );
}

#[test]
fn at12_pages_go_back_to_the_first_change() {
    let mut b = home();
    log(
        &mut b,
        "mcp:helper",
        "txn.create",
        json!({}),
        Value::Null,
        json!([]),
    );
    let first = b.audit_len();
    for i in 0..(250 - first) {
        // Ticks in between don't count.
        if i % 7 == 0 {
            log(
                &mut b,
                "test",
                "reconcile.select",
                json!({}),
                Value::Null,
                json!([]),
            );
        }
        log(
            &mut b,
            "test",
            "item.create",
            json!({}),
            Value::Null,
            json!([]),
        );
    }
    let page = |b: &mut Book, before: &Value| b.run("history.page", json!({"before": before}));
    let one = page(&mut b, &Value::Null);
    let two = page(&mut b, &one["next"]);
    let three = page(&mut b, &two["next"]);
    let len = |p: &Value| p["entries"].as_array().unwrap().len();
    assert_eq!((len(&one), len(&two), len(&three)), (100, 100, 50));
    assert!(three["next"].is_null());
    let ai = b.run("history.page", json!({"actor_prefix": "mcp:"}));
    assert_eq!(len(&ai), 1);
    assert_eq!(ai["entries"][0]["actor"], "mcp:helper");
    // The last row of a page that ends exactly at the end has nothing older.
    let all = b.run("history.page", json!({"actor_prefix": "mcp:", "limit": 1}));
    assert!(all["next"].is_null());
    assert_eq!(
        b.err("history.page", json!({"limit": 0})).code(),
        "invalid_args"
    );
    assert_eq!(
        b.err("history.page", json!({"limit": 201})).code(),
        "invalid_args"
    );
    assert_eq!(
        b.err("history.detail", json!({"seq": 9999})).code(),
        "not_found"
    );
}

#[test]
fn at13_nothing_secret_reaches_the_page() {
    let mut b = home();
    let doc = |kind: &str, id: &str, json: Value| json!({"kind": kind, "id": id, "data": {"id": id, "grp": null, "ord": 0, "json": json}});
    let setting = |module: &str, key: &str, value: Value| json!({"kind": "setting", "id": format!("{module}/{key}"), "data": {"module": module, "key": key, "value": value}});
    let id = "01a2c3f0-1111-7222-8333-444455556666";
    log(
        &mut b,
        "app",
        "connect.add",
        json!({"token": "CANARY-ARGS", "label": "Sample Bank"}),
        Value::Null,
        json!([
            doc(
                "connection",
                id,
                json!({"id": id, "label": "Sample Bank 1234567890", "provider": "simplefin", "status": "active",
                "secret_ref": {"store": "os", "id": "CANARY-SECRET-REF"}, "last_error": {"message": "CANARY-ERROR"}})
            ),
            doc(
                "account_link",
                "link1",
                json!({"id": "link1", "connection": id, "name": "Savings 009988776655", "remote_account_id": "009988776655",
                "account": null, "remote": {"acct_id": "009988776655", "masked": "****6655"}})
            ),
            doc(
                "f1099_recipient",
                "r1",
                json!({"id": "r1", "name": "CANARY-RECIPIENT", "tin": "900-12-3456"})
            ),
            doc(
                "import_row",
                "row1",
                json!({"id": "row1", "fingerprint": "CANARY-FINGERPRINT"})
            ),
            doc(
                "template",
                "tpl1",
                json!({"id": "tpl1", "name": "Brand", "logo": {"rgb_zlib": "CANARY-LOGO"}})
            ),
            doc(
                "party",
                "p1",
                json!({"id": "p1", "name": "Sample Vendor", "roles": ["vendor"], "account_number_at_vendor": "CANARY-ACCOUNT", "active": true})
            ),
            setting("book", "book.icon_image", json!("CANARY-PICTURE")),
            setting(
                "expenses",
                "capture.server",
                json!({"token": "CANARY-TOKEN", "secret_ref": {"id": "CANARY-SECRET-REF"}})
            ),
            setting("expenses", "capture.wifi", json!({"pin": "CANARY-PIN"})),
        ]),
    );
    let p = b.run("history.page", json!({"limit": 1}));
    let d = newest_detail(&mut b);
    for t in [p.to_string(), d.to_string()] {
        for secret in [
            "CANARY",
            "009988776655",
            "1234567890",
            "900-12-3456",
            id,
            "link1",
        ] {
            assert!(!t.contains(secret), "{secret} in {t}");
        }
    }
    assert_eq!(d["supporting"], 2);
    let records = d["records"].as_array().unwrap();
    let link = records
        .iter()
        .find(|r| r["kind"] == "Linked bank account")
        .unwrap();
    assert_eq!(field(link, "Name").unwrap().1, "Savings ****6655");
    assert_eq!(field(link, "Number").unwrap().1, "****6655");
    let phone = records
        .iter()
        .find(|r| r["heading"] == "Phone capture server")
        .unwrap();
    assert_eq!(field(phone, "Phone capture server").unwrap().1, "Changed");
}

#[test]
fn at14_a_field_that_isnt_listed_is_only_counted() {
    let mut b = home();
    let item = |x: Value| json!([{"kind": "item", "id": "i1", "data": {"id": "i1", "grp": null, "ord": 0, "json": x}}]);
    log(
        &mut b,
        "test",
        "item.update",
        json!({}),
        item(json!({"id": "i1", "name": "Sample Item", "price": "5", "zebra": "stripes"})),
        item(json!({"id": "i1", "name": "Sample Item", "price": "5", "zebra": "spots"})),
    );
    assert_eq!(newest(&mut b).1, "Sample Item · Other details changed");
    let d = newest_detail(&mut b);
    assert_eq!(d["other_changed"], true);
    assert_eq!(d["records"][0]["other_changed"], true);
    let t = d.to_string().to_lowercase();
    for word in ["zebra", "stripes", "spots"] {
        assert!(!t.contains(word), "{t}");
    }
}

#[test]
fn at16_entries_without_copies_or_with_damaged_ones_still_show() {
    let mut b = home();
    log(
        &mut b,
        "test",
        "book.encrypted",
        json!({}),
        Value::Null,
        Value::Null,
    );
    log(
        &mut b,
        "test",
        "txn.create",
        json!({"payee": "Corner Market", "date": "2026-12-14"}),
        Value::Null,
        json!([{"kind": "transaction", "data": 7}, "rubbish"]),
    );
    log(
        &mut b,
        "test",
        "item.update",
        json!({}),
        json!("rubbish"),
        json!({"x": 1}),
    );
    b.run(
        "txn.create",
        purchase("Corner Market", "2026-12-14", "45.20", "Groceries"),
    );
    let all = rows(&mut b, 4);
    assert_eq!(all[1], pair("Changed item", "No details were kept"));
    assert_eq!(
        all[2],
        pair("Added transaction", "Corner Market · 2026-12-14")
    );
    assert_eq!(
        all[3],
        pair("Protected book with a password", "No details were kept")
    );
    assert!(all[0].1.contains("45.20"));
    let p = b.run("history.page", json!({"limit": 4}));
    for e in p["entries"].as_array().unwrap() {
        b.run("history.detail", json!({"seq": e["seq"]}));
    }
}

#[test]
fn text_from_the_book_is_one_plain_line() {
    let mut b = home();
    log(
        &mut b,
        "test",
        "item.delete",
        json!({}),
        json!([{"kind": "item", "id": "i1", "data": {"id": "i1", "grp": null, "ord": 0,
            "json": {"id": "i1", "name": "<b>Shop</b>\r\n\u{202e}[link](x)"}}}]),
        Value::Null,
    );
    assert_eq!(
        newest(&mut b),
        pair("Deleted item", "<b>Shop</b> [link](x)")
    );
}

#[test]
fn settings_features_and_the_closing_date() {
    let mut b = home();
    b.run("module.enable", json!({"module": "bank-feeds"}));
    b.run(
        "module.set_setting",
        json!({"key": "bank-feeds.date_source", "value": "posted"}),
    );
    b.run("book.set_closing_date", json!({"date": "2025-12-31"}));
    let all = rows(&mut b, 3);
    assert_eq!(all[0], pair("Set closing date", "none → 2025-12-31"));
    assert_eq!(all[1].0, "Changed setting");
    assert!(
        all[1]
            .1
            .ends_with("Transaction date when given → Posted date"),
        "{}",
        all[1].1
    );
    assert_eq!(all[2], pair("Turned feature on", "Bank feeds · Off → On"));
}

/// Speed: listing a log with a large import doesn't read its copies.
#[test]
fn an_import_of_many_is_one_row() {
    let mut b = home();
    import(&mut b, "many.ofx", &ofx(1..28));
    assert_eq!(
        newest(&mut b),
        pair("Added import to books", "many.ofx · 27 added")
    );
}
