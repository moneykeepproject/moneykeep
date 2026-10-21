//! connectivity-processors.md acceptance tests 1–11 (12 is in mc-mcp). Answers come
//! from the scripted processor server (shapes from the vendors' documentation); no
//! network.

use super::*;
use crate::connect::{Connector, HttpMethod, MemorySecrets};
use crate::processors::FakeProcessors;

/// 2026-10-04 00:00 UTC.
const NOW: i64 = 1_791_072_000;
const DAY: i64 = 86_400;
/// 2026-10-03.
const OCT3: i64 = NOW - DAY;

struct Proc {
    b: Book,
    fake: FakeProcessors,
    secrets: MemorySecrets,
}

fn connector(fake: &FakeProcessors, secrets: &MemorySecrets, now: i64) -> Connector {
    Connector {
        fetcher: std::sync::Arc::new(fake.clone()),
        secrets: Box::new(secrets.clone()),
        utc_offset_secs: 0,
        now: Some(now),
    }
}

fn proc_book() -> Proc {
    let mut b = Book::new();
    b.standard();
    b.run("module.enable", json!({"module": "payment-processing"}));
    let fake = FakeProcessors::default();
    let secrets = MemorySecrets::new(true);
    b.r.set_connector(connector(&fake, &secrets, NOW));
    Proc { b, fake, secrets }
}

fn set_now(p: &mut Proc, now: i64) {
    if let Some(c) = p.b.r.connector_mut() {
        c.now = Some(now);
    }
}

fn bt(id: &str, kind: &str, cat: &str, amount: i64, fee: i64, desc: &str, created: i64) -> Value {
    json!({"id": id, "object": "balance_transaction", "amount": amount, "available_on": created,
           "created": created, "currency": "usd", "description": desc, "exchange_rate": null,
           "fee": fee, "fee_details": [], "net": amount - fee, "reporting_category": cat,
           "source": format!("src_{id}"), "status": "available", "type": kind})
}

/// The AT1 payout: three charges (1,000.00 with 29.90 in fees), a 0.60 Stripe fee and a
/// 24.20 refund; net 945.30, arriving Oct 3.
fn stripe_payout(fake: &FakeProcessors, charge_desc: &str) {
    fake.with(|s| {
        let mut payout = bt(
            "txn_po1",
            "payout",
            "payout",
            -94_530,
            0,
            "STRIPE PAYOUT",
            OCT3,
        );
        payout["source"] = json!("po_1");
        s.stripe_payouts = vec![payout.clone()];
        s.stripe_entries.insert(
            "po_1".into(),
            vec![
                bt(
                    "txn_c1",
                    "charge",
                    "charge",
                    40_000,
                    1_190,
                    "Order 1001",
                    OCT3 - 3 * DAY,
                ),
                bt(
                    "txn_c2",
                    "charge",
                    "charge",
                    35_000,
                    1_045,
                    "Order 1002",
                    OCT3 - 3 * DAY,
                ),
                bt(
                    "txn_c3",
                    "charge",
                    "charge",
                    25_000,
                    755,
                    charge_desc,
                    OCT3 - 2 * DAY,
                ),
                bt(
                    "txn_f1",
                    "stripe_fee",
                    "fee",
                    -60,
                    0,
                    "Radar",
                    OCT3 - 2 * DAY,
                ),
                bt(
                    "txn_r1",
                    "refund",
                    "refund",
                    -2_420,
                    0,
                    "Refund for Order 1001",
                    OCT3 - DAY,
                ),
                payout,
            ],
        );
    });
}

fn add_stripe(p: &mut Proc) -> Value {
    p.b.run(
        "connect.add",
        json!({"provider": "stripe", "setup_input": "rk_live_51TestRestrictedKey", "label": "Shop", "confirm": true}),
    )
}

fn sync(p: &mut Proc) -> Value {
    p.b.run("connect.sync", json!({"now": true}))
}

fn batch_of(p: &mut Proc, out: &Value) -> Value {
    p.b.run(
        "import.get",
        json!({"batch": out["connections"][0]["batch"]}),
    )
}

fn txn_with(p: &mut Proc, payee: &str) -> Value {
    let list = p.b.run("txn.list", json!({}));
    let t = list
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["payee"] == payee)
        .unwrap_or_else(|| panic!("no {payee} in {list}"))
        .clone();
    p.b.run("txn.get", json!({"id": t["id"]}))
}

fn split_value(t: &Value, account: &str) -> Vec<String> {
    t["splits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["account_name"] == account)
        .map(|s| s["value"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn at1_stripe_summary_payout_and_bank_match() {
    let mut p = proc_book();
    stripe_payout(&p.fake, "Order 1003");
    let c = add_stripe(&mut p);
    assert_eq!(c["host"], "api.stripe.com");
    assert_eq!(c["processor"]["clearing"]["name"], "Stripe Clearing");
    p.b.account(json!({"name": "Refunds", "type": "income"}));
    p.b.run(
        "processor.set",
        json!({"connection": c["id"], "accounts": {"refund": "Refunds"}}),
    );
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    assert_eq!(batch["source"], "Stripe — Shop");
    let rows = batch["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["amount"], "945.30");
    assert_eq!(rows[0]["date"], "2026-10-03");
    let raw: Value = serde_json::from_str(rows[0]["raw"]["raw"].as_str().unwrap()).unwrap();
    assert_eq!(raw["entries"].as_array().unwrap().len(), 5);
    assert_eq!(raw["fees"], "-30.50");
    p.b.commit(&batch);
    let t = txn_with(&mut p, "Stripe payout");
    assert_eq!(split_value(&t, "Sales"), ["-1000.00"]);
    assert_eq!(split_value(&t, "Refunds"), ["24.20"]);
    assert_eq!(split_value(&t, "Merchant Fees"), ["30.50"]);
    assert_eq!(split_value(&t, "Stripe Clearing"), ["945.30"]);
    // The bank deposit two days later is a transfer from the clearing account.
    let qif = "!Type:Bank\nD10/05/2026\nT945.30\nPSTRIPE TRANSFER\n^\n";
    let bank = p.b.stage_qif(qif, "Assets:Checking");
    let row = &bank["rows"][0];
    assert_eq!(row["other"][0]["account_name"], "Stripe Clearing", "{row}");
    p.b.commit(&bank);
    assert_eq!(p.b.shown("Stripe Clearing", "USD"), "0.00");
    // Requests: Basic auth with the key, only to the API host.
    for (_, url, _, basic, _) in p.fake.requests() {
        assert!(url.starts_with("https://api.stripe.com/"), "{url}");
        assert!(basic);
    }
}

#[test]
fn at2_resync_is_a_duplicate() {
    let mut p = proc_book();
    stripe_payout(&p.fake, "Order 1003");
    add_stripe(&mut p);
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    p.b.commit(&batch);
    set_now(&mut p, NOW + 2 * 3600);
    let out = sync(&mut p);
    assert_eq!(out["connections"][0]["counts"]["duplicate"], 1, "{out}");
    assert_eq!(out["connections"][0]["new"], 0);
    // A payout reported with a new entry after posting is flagged with the difference.
    p.fake.with(|s| {
        let e = s.stripe_entries.get_mut("po_1").unwrap();
        e.push(bt("txn_f2", "stripe_fee", "fee", -100, 0, "Late fee", OCT3));
        s.stripe_payouts[0]["amount"] = json!(-94_430);
    });
    set_now(&mut p, NOW + 4 * 3600);
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    let changed = batch["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["amount"] == "-1.00")
        .unwrap()
        .clone();
    assert_eq!(changed["needs_review"], true);
    assert!(
        changed["warnings"]
            .to_string()
            .contains("changed after it was posted")
    );
}

#[test]
fn at3_detailed_mode() {
    let mut p = proc_book();
    stripe_payout(&p.fake, "Order 1003");
    let c = add_stripe(&mut p);
    p.b.run(
        "processor.set",
        json!({"connection": c["id"], "mode": "detailed"}),
    );
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    let rows = batch["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 6, "five entries and the payout");
    assert_eq!(rows.iter().filter(|r| r["amount"] == "-945.30").count(), 1);
    p.b.commit(&batch);
    assert_eq!(p.b.shown("Stripe Clearing", "USD"), "0.00");
    assert_eq!(p.b.shown("Stripe Payouts in Transit", "USD"), "945.30");
    assert_eq!(p.b.shown("Merchant Fees", "USD"), "30.50");
    assert_eq!(p.b.shown("Sales", "USD"), "975.80");
    let qif = "!Type:Bank\nD10/05/2026\nT945.30\nPSTRIPE\n^\n";
    let bank = p.b.stage_qif(qif, "Assets:Checking");
    assert_eq!(
        bank["rows"][0]["other"][0]["account_name"],
        "Stripe Payouts in Transit"
    );
    p.b.commit(&bank);
    assert_eq!(p.b.shown("Stripe Payouts in Transit", "USD"), "0.00");
}

#[test]
fn at4_invoice_number_proposes_a_payment() {
    let mut p = proc_book();
    p.b.run("module.enable", json!({"module": "invoicing"}));
    p.b.account(json!({"name": "Consulting Income", "type": "income"}));
    p.b.run("party.create", json!({"name": "Acme LLC"}));
    p.b.run(
        "module.set_setting",
        json!({"key": "invoicing.next_number", "value": 1002}),
    );
    let inv = p.b.run(
        "invoice.create",
        json!({"customer": "Acme LLC", "date": "2026-09-20", "lines": [
            {"account": "Consulting Income", "description": "Work", "amount": "250.00"}]}),
    );
    assert_eq!(inv["number"], "INV-1002");
    stripe_payout(&p.fake, "Payment for INV-1002");
    add_stripe(&mut p);
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    let row = batch["rows"][0].clone();
    assert!(
        row["warnings"].to_string().contains("Apply to INV-1002"),
        "{row}"
    );
    assert_eq!(row["needs_review"], true);
    let batch = p.b.run(
        "import.set_row",
        json!({"batch": batch["id"], "row": row["id"], "apply_invoices": true}),
    );
    p.b.commit(&batch);
    let i = p.b.run("invoice.get", json!({"invoice": "INV-1002"}));
    assert_eq!(i["status"], "paid", "{i}");
    let pays = p.b.run("payment.list", json!({}));
    assert_eq!(pays[0]["deposit_to_name"], "Stripe Clearing");
    assert_eq!(p.b.shown("Stripe Clearing", "USD"), "945.30");
    assert_eq!(p.b.shown("Sales", "USD"), "725.80");
}

#[test]
fn at5_secret_key_refused_before_any_request() {
    let mut p = proc_book();
    let e = p.b.err(
        "connect.add",
        json!({"provider": "stripe", "setup_input": "sk_live_51SecretKeyHere", "confirm": true}),
    );
    assert_eq!(e.code(), "invalid_args");
    assert!(e.to_string().contains("restricted key"), "{e}");
    assert!(p.fake.requests().is_empty());
}

fn square_entry(id: &str, kind: &str, gross: i64, net: i64, when: &str) -> Value {
    json!({"id": id, "payout_id": "x", "effective_at": when, "type": kind,
           "gross_amount_money": {"amount": gross, "currency_code": "USD"},
           "fee_amount_money": {"amount": gross - net, "currency_code": "USD"},
           "net_amount_money": {"amount": net, "currency_code": "USD"},
           "type_charge_details": {"payment_id": format!("pay_{id}")}})
}

#[test]
fn at6_square_two_locations() {
    let mut p = proc_book();
    p.fake.with(|s| {
        s.square_locations = vec![
            json!({"id": "L1", "name": "Main Street", "currency": "USD"}),
            json!({"id": "L2", "name": "Market Stall", "currency": "USD"}),
        ];
        for (loc, po) in [("L1", "po_a"), ("L2", "po_b")] {
            s.square_payouts.insert(
                loc.into(),
                vec![json!({"id": po, "status": "PAID", "location_id": loc,
                    "created_at": "2026-10-02T10:00:00Z", "arrival_date": "2026-10-03",
                    "amount_money": {"amount": 9_710, "currency_code": "USD"}, "type": "BATCH"})],
            );
            s.square_entries.insert(
                po.into(),
                vec![
                    square_entry(
                        &format!("{po}_1"),
                        "CHARGE",
                        15_000,
                        14_535,
                        "2026-10-01T03:07:09Z",
                    ),
                    square_entry(
                        &format!("{po}_2"),
                        "REFUND",
                        -5_000,
                        -5_000,
                        "2026-10-01T05:00:00Z",
                    ),
                    square_entry(&format!("{po}_3"), "FEE", 0, 175, "2026-10-01T06:00:00Z"),
                ],
            );
        }
    });
    let c = p.b.run(
        "connect.add",
        json!({"provider": "square", "setup_input": "EAAAEtestsquaretoken1234", "confirm": true}),
    );
    assert_eq!(c["host"], "connect.squareup.com");
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    let sections = batch["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0]["account_name"], "Square — Main Street");
    let rows = batch["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["amount"], "97.10");
    p.b.commit(&batch);
    let t = txn_with(&mut p, "Square payout");
    assert_eq!(split_value(&t, "Sales").len(), 2, "sales and refunds");
    assert!(split_value(&t, "Merchant Fees") == ["2.90"], "{t}");
    for (_, url, headers, _, _) in p.fake.requests() {
        assert!(url.starts_with("https://connect.squareup.com/v2/"), "{url}");
        assert!(headers.iter().any(|h| h == "Authorization"));
    }
}

fn paypal_txn(
    id: &str,
    code: &str,
    when: &str,
    amount: &str,
    fee: Option<&str>,
    subject: &str,
) -> Value {
    let mut t = json!({"transaction_info": {"transaction_id": id, "transaction_event_code": code,
        "transaction_initiation_date": when, "transaction_updated_date": when,
        "transaction_amount": {"currency_code": "USD", "value": amount},
        "transaction_status": "S", "transaction_subject": subject}});
    if let Some(f) = fee {
        t["transaction_info"]["fee_amount"] = json!({"currency_code": "USD", "value": f});
    }
    t
}

fn add_paypal(p: &mut Proc) -> Value {
    p.b.run(
        "connect.add",
        json!({"provider": "paypal", "setup_input": "AbCdClientId:EfGhClientSecret", "label": "PayPal", "confirm": true}),
    )
}

#[test]
fn at7_paypal_windows_and_payout_groups() {
    let mut p = proc_book();
    p.b.run(
        "module.set_setting",
        json!({"key": "processors.history_days_first_sync", "value": 40}),
    );
    p.fake.with(|s| {
        s.paypal = vec![
            paypal_txn(
                "S1",
                "T0006",
                "2026-08-28T10:00:00Z",
                "100.00",
                Some("-3.20"),
                "Sale 1",
            ),
            paypal_txn(
                "S2",
                "T0006",
                "2026-09-10T10:00:00Z",
                "100.00",
                Some("-3.20"),
                "Sale 2",
            ),
            paypal_txn(
                "A1",
                "T0106",
                "2026-09-12T10:00:00Z",
                "-1.00",
                None,
                "Fee adjustment",
            ),
            paypal_txn(
                "S3",
                "T0006",
                "2026-09-20T10:00:00Z",
                "100.00",
                Some("-3.20"),
                "Sale 3",
            ),
            paypal_txn(
                "W1",
                "T0400",
                "2026-09-25T10:00:00Z",
                "-289.40",
                None,
                "Withdrawal",
            ),
            paypal_txn(
                "S4",
                "T0006",
                "2026-10-01T10:00:00Z",
                "50.00",
                Some("-1.75"),
                "Sale 4",
            ),
        ];
    });
    add_paypal(&mut p);
    let out = sync(&mut p);
    let windows: Vec<String> = p
        .fake
        .requests()
        .iter()
        .filter(|r| r.1.contains("/v1/reporting/transactions"))
        .map(|r| r.1.clone())
        .collect();
    assert_eq!(windows.len(), 2, "{windows:?}");
    let batch = batch_of(&mut p, &out);
    let rows = batch["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["amount"], "289.40");
    assert_eq!(rows[0]["date"], "2026-09-25");
    let raw: Value = serde_json::from_str(rows[0]["raw"]["raw"].as_str().unwrap()).unwrap();
    assert_eq!(raw["entries"].as_array().unwrap().len(), 4);
    assert!(
        batch["warnings"].to_string().contains("pending payout"),
        "{}",
        batch["warnings"]
    );
    let s =
        p.b.run("processor.settings", json!({"connection": "PayPal"}));
    assert_eq!(s["pending_payout"], 1);
}

#[test]
fn at8_paypal_token_never_stored() {
    let mut p = proc_book();
    p.fake.with(|s| {
        s.paypal = vec![paypal_txn(
            "W1",
            "T0400",
            "2026-09-25T10:00:00Z",
            "-10.00",
            None,
            "Withdrawal",
        )];
    });
    let c = add_paypal(&mut p);
    sync(&mut p);
    let reqs = p.fake.requests();
    let token: Vec<_> = reqs
        .iter()
        .filter(|r| r.1.ends_with("/v1/oauth2/token"))
        .collect();
    assert_eq!(token.len(), 2, "verify and sync");
    assert!(token.iter().all(|r| r.0 == HttpMethod::Post && r.3));
    assert_eq!(token[0].4.as_deref(), Some("grant_type=client_credentials"));
    assert!(
        reqs.iter()
            .filter(|r| r.1.contains("/reporting/"))
            .all(|r| r.2.iter().any(|h| h == "Authorization") && !r.3)
    );
    let stored = p.secrets.all();
    assert_eq!(stored.len(), 1);
    let v = stored.values().next().unwrap();
    assert!(v.contains("EfGhClientSecret") && !v.contains("A21AA"));
    let audit = serde_json::to_string(&p.b.s.audit_entries(50).unwrap()).unwrap();
    assert!(!audit.contains("A21AA") && !audit.contains("EfGhClientSecret"));
    let shown =
        p.b.run("connect.get", json!({"connection": c["id"]}))
            .to_string();
    assert!(!shown.contains("A21AA") && !shown.contains("EfGh"));
}

#[test]
fn at9_rate_limit_and_rejected_key() {
    let mut p = proc_book();
    stripe_payout(&p.fake, "Order");
    let c = add_stripe(&mut p);
    p.fake.with(|s| s.status = Some(429));
    let out = sync(&mut p);
    let r = &out["connections"][0];
    assert_eq!(r["status"], "active");
    assert_eq!(r["error"]["code"], "rate_limited");
    let g = p.b.run("connect.get", json!({"connection": c["id"]}));
    assert_eq!(g["next_retry_at"], NOW + 3600);
    p.fake.with(|s| s.status = Some(401));
    let out = sync(&mut p);
    assert_eq!(out["connections"][0]["status"], "needs_attention");
    assert!(
        out["connections"][0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("reconnect with a new key")
    );
}

#[test]
fn at10_foreign_payout_listed_not_posted() {
    let mut p = proc_book();
    p.fake.with(|s| {
        let mut po = bt("txn_po9", "payout", "payout", -5_000, 0, "PAYOUT", OCT3);
        po["source"] = json!("po_9");
        po["currency"] = json!("eur");
        s.stripe_payouts = vec![po];
        s.stripe_entries.insert(
            "po_9".into(),
            vec![{
                let mut c = bt("txn_e1", "charge", "charge", 5_000, 0, "Euro sale", OCT3);
                c["currency"] = json!("eur");
                c
            }],
        );
    });
    add_stripe(&mut p);
    let out = sync(&mut p);
    let r = &out["connections"][0];
    assert!(r["batch"].is_null(), "{r}");
    assert_eq!(r["listed"][0]["reason"], "multi-currency needed");
    assert!(r["warnings"].to_string().contains("multi-currency needed"));
}

#[test]
fn at11_cleaned_descriptions_and_oversize_refused() {
    let mut p = proc_book();
    stripe_payout(&p.fake, "Order\u{7} \u{202e}1003");
    let c = add_stripe(&mut p);
    p.b.run(
        "processor.set",
        json!({"connection": c["id"], "mode": "detailed"}),
    );
    let out = sync(&mut p);
    let batch = batch_of(&mut p, &out);
    let text = batch.to_string();
    assert!(!text.contains('\u{202e}') && !text.contains('\u{7}'));
    assert!(
        text.contains("Order 1003") || text.contains("Order1003"),
        "{text}"
    );
    p.fake.with(|s| s.pad_to = 25 * 1024 * 1024);
    let out = sync(&mut p);
    let r = &out["connections"][0];
    assert!(
        r["error"]["message"].as_str().unwrap().contains("20 MB"),
        "{r}"
    );
}
