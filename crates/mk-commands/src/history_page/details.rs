//! The Details line: what a change was about and what changed (history-page.md, "The
//! Details line").

use mk_core::AccountType;
use mk_core::Decimal;
use serde_json::Value;

use super::entry::{Entry, Rec, What};
use super::fields::{
    self, Compared, account_kind, compare, dashboard_name, feature, party_of, rank,
    schedule_amount, setting_label, setting_value, supporting,
};
use super::names::{Look, name_in};
use super::values::{Part, Val, amount, code, counted, decimal, flag, list, price, quantity, s};
use crate::changes::Kind;

pub(crate) const NO_CHANGE: &str = "No change";
pub(crate) const NO_DETAILS: &str = "No details were kept";
const OTHER_DETAILS: &str = "Other details changed";
/// Changes named on one line; the rest are counted.
const SHOWN_CHANGES: usize = 2;

/// Whether the line needs the entry's record copies. An import or a sync can hold
/// thousands of them, and says what it did in its result.
pub(crate) fn needs_copies(command: &str) -> bool {
    !(command.starts_with("import.")
        || matches!(
            command,
            "connect.sync" | "connect.answer_challenge" | "capture.collect" | "price.import"
        ))
}

pub(crate) fn details(l: Look<'_, '_, '_>) -> Vec<Part> {
    let mut parts = special(l).unwrap_or_else(|| general(l));
    parts.retain(|p| !p.is_empty());
    if parts.is_empty() {
        let nothing = l.entry.changed_nothing() && !acts_elsewhere(&l.entry.head.command);
        parts.push(Part::say(if nothing { NO_CHANGE } else { NO_DETAILS }));
    }
    parts
}

/// A row of a page: small steps stay out of the list unless asked for.
pub(crate) fn small_step(e: &Entry) -> bool {
    match e.head.command.as_str() {
        "reconcile.select"
        | "reconcile.unselect"
        | "import.refresh"
        | "import.set_row"
        | "import.set_inv_row"
        | "import.map_account"
        | "import.map_name"
        | "import.set_security"
        | "import.add_holding_row"
        | "dashboard.move_blocks"
        | "dashboard.update_block"
        | "dashboard.reorder"
        | "connect.dismiss"
        | "inv.dismiss_kind_hint"
        | "project.dismiss_alert"
        | "subscription.dismiss_alert" => true,
        "connect.sync" => {
            let all = list(&e.body.result, "connections");
            !all.is_empty()
                && all
                    .iter()
                    .all(|c| matches!(synced(c), Synced::Nothing) && s(c, "batch").is_empty())
        }
        "capture.collect" => !collect_failed(e) && collected(e) == 0,
        _ => false,
    }
}

// ----- entries with a line of their own ----------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Synced {
    Failed,
    Added(usize),
    New(usize),
    Nothing,
}

fn count(v: &Value, key: &str) -> usize {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or_default()
}

fn synced(c: &Value) -> Synced {
    let bad = c.get("error").is_some_and(|e| !e.is_null())
        || c.get("skipped").is_some_and(|e| !e.is_null())
        || !list(c, "errors").is_empty();
    let added = c.get("committed").map_or(0, |r| count(r, "created"));
    let new = count(c, "new");
    if added > 0 {
        Synced::Added(added)
    } else if new > 0 {
        Synced::New(new)
    } else if bad {
        Synced::Failed
    } else {
        Synced::Nothing
    }
}

fn collect_failed(e: &Entry) -> bool {
    flag(&e.body.args, "collect_error")
}

fn collected(e: &Entry) -> usize {
    let r = &e.body.result;
    count(r, "expenses") + count(r, "trips") + count(r, "inbox_receipts")
}

fn account_ref(l: Look<'_, '_, '_>, key: &str) -> String {
    let id = s(&l.entry.body.result, key);
    if id.is_empty() {
        s(&l.entry.body.args, key).to_owned()
    } else {
        l.account(id)
    }
}

fn special(l: Look<'_, '_, '_>) -> Option<Vec<Part>> {
    let e = l.entry;
    let (args, result) = (&e.body.args, &e.body.result);
    Some(match e.head.command.as_str() {
        "import.stage" => {
            let counts = result.get("counts").cloned().unwrap_or_default();
            let sum = |keys: &[&str]| keys.iter().map(|k| count(&counts, k)).sum();
            tally(
                l,
                [
                    (sum(&["new", "pending"]), "new"),
                    (sum(&["match"]), "matched"),
                    (
                        sum(&[
                            "correction",
                            "date_correction",
                            "reverse",
                            "correction_delete",
                        ]),
                        "corrected",
                    ),
                    (sum(&["duplicate", "unsupported"]), "skipped"),
                ],
            )
        }
        "import.commit" => tally(
            l,
            [
                (count(result, "created"), "added"),
                (count(result, "matched"), "matched"),
                (
                    count(result, "date_corrected") + count(result, "voided"),
                    "corrected",
                ),
                (count(result, "skipped"), "skipped"),
            ],
        ),
        "import.create_lists" => {
            let made: Vec<&str> = list(result, "created")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            vec![batch_name(l), some_names(&made)]
        }
        "import.map_name" => vec![batch_name(l), Part::text(s(args, "name"))],
        c if c.starts_with("import.") => vec![batch_name(l)],
        "connect.sync" | "connect.answer_challenge" => sync_parts(l),
        "capture.collect" => vec![if collect_failed(e) {
            Part::say("Failed")
        } else {
            match collected(e) {
                0 => Part::say("Nothing new"),
                n => Part::say(format!(
                    "{} new",
                    mk_core::currency::grouped(&n.to_string())
                )),
            }
        }],
        "price.import" => vec![
            Part::text(s(args, "file_name")),
            Part::say(counted(count(result, "stored"), "price", "prices")),
        ],
        "opening.apply" => {
            let base = |v| decimal(v).map_or(Val::None, |d| amount(d, "", l.currency()));
            let txn = e.of(Kind::Transaction).find_map(|r| r.after.as_ref());
            let value = txn.map_or_else(
                || base(result.get("amount")),
                |t| amount(fields::debits(t), s(t, "currency"), l.currency()),
            );
            vec![
                Part::text(&account_ref(l, "account")),
                Part::Value(value),
                Part::Value(Val::date(s(result, "date"))),
            ]
        }
        "opening.inv_apply" => {
            let cash = result
                .get("cash")
                .and_then(|c| decimal(c.get("amount")).or_else(|| decimal(c.get("balance"))))
                .or_else(|| {
                    let c = args.get("cash")?;
                    decimal(c.get("amount")).or_else(|| decimal(c.get("balance")))
                });
            vec![
                Part::text(&account_ref(l, "account")),
                Part::say(counted(list(args, "holdings").len(), "holding", "holdings")),
                Part::Labelled(
                    "cash",
                    cash.map_or(Val::None, |d| amount(d, "", l.currency())),
                ),
                Part::Value(Val::date(s(result, "date"))),
            ]
        }
        "opening.started_from_zero" => vec![Part::text(&account_ref(l, "account"))],
        c if c.starts_with("reconcile.") => reconcile(l)?,
        "txn.set_vendor" => vec![
            Part::text(&l.name(Kind::Transaction, s(args, "txn"))),
            Part::text(s(result, "vendor_name")),
        ],
        "txn.set_project" => {
            let id = s(result, "project");
            let mut parts = general(l);
            if !id.is_empty() {
                parts.insert(0, Part::text(&l.name(Kind::Project, id)));
            }
            parts
        }
        "schedule.enter" => {
            let mut parts = vec![Part::text(&schedule_name(l))];
            let made = [Kind::SalesDoc, Kind::BillDoc, Kind::Transaction]
                .into_iter()
                .find_map(|k| e.of(k).find_map(|r| r.after.as_ref()));
            if let Some(v) = made {
                let invoice = v.get("totals").and_then(|t| decimal(t.get("total")));
                if invoice.is_some() {
                    parts.push(Part::text(s(v, "number")));
                }
                let total = match invoice.or_else(|| decimal(v.get("total"))) {
                    Some(d) => amount(d, "", l.currency()),
                    None => amount(fields::debits(v), s(v, "currency"), l.currency()),
                };
                parts.push(Part::Value(total));
                parts.push(Part::Value(Val::date(s(v, "date"))));
            }
            parts
        }
        "schedule.run_due" if e.of(Kind::SalesDoc).next().is_some() => run_invoices(l),
        "schedule.skip" => vec![
            Part::text(&schedule_name(l)),
            Part::Value(Val::date(s(result, "skipped"))),
        ],
        "subscription.answer" | "subscription.restore_suggestion" => {
            let a = e.of(Kind::SubscriptionAnswer).next()?.latest();
            let name = match s(a, "display") {
                "" => s(a, "payee"),
                d => d,
            };
            vec![Part::text(name), Part::Value(code(s(a, "answer")))]
        }
        "subscription.add_charge" | "subscription.remove_charge" => {
            let name = l.name(Kind::Subscription, s(args, "subscription"));
            let mut parts = vec![Part::text(&name)];
            if let Some(t) = l.data(Kind::Transaction, s(args, "txn")) {
                let total = amount(fields::debits(&t), s(&t, "currency"), l.currency());
                parts.push(Part::Value(total));
                parts.push(Part::Value(Val::date(s(&t, "date"))));
            }
            parts
        }
        "subscription.set_reason" => vec![
            Part::text(&l.name(Kind::Subscription, s(args, "subscription"))),
            Part::text(s(args, "reason")),
        ],
        "inv.ignore_row" => {
            let row = e.of(Kind::ImportForgotten).next()?.latest();
            let account = s(row, "account");
            vec![
                Part::text(s(row, "payee")),
                Part::text(&l.account(account)),
                Part::Value(Val::date(s(row, "date"))),
            ]
        }
        "book.set_closing_date" => {
            let book = e.recs.iter().find(|r| r.what == What::Book)?;
            let side = |v: &Option<Value>| {
                Val::date(v.as_ref().map(|v| s(v, "closing_date")).unwrap_or_default())
            };
            vec![Part::Change(
                String::new(),
                side(&book.before),
                side(&book.after),
            )]
        }
        "subscription.dismiss_alert" | "project.dismiss_alert" => {
            let kind = if e.head.command.starts_with("project") {
                Kind::Project
            } else {
                Kind::Subscription
            };
            let id = s(args, "key").split(':').find(|t| looks_like_id(t))?;
            vec![Part::text(&l.name(kind, id))]
        }
        "dashboard.add_block" | "dashboard.update_block" | "dashboard.set_startup" => {
            let mut parts: Vec<Part> = e
                .recs
                .iter()
                .filter(|r| r.what == What::Dashboard)
                .map(|r| Part::text(&dashboard_name(r.latest())))
                .collect();
            parts.push(Part::text(s(result, "display_title")));
            parts.push(Part::text(s(result, "name")));
            parts
        }
        "sales_tax.pay" => {
            let names: Vec<&str> = list(result, "amounts")
                .iter()
                .map(|a| s(a, "name"))
                .collect();
            vec![
                some_names(&names),
                Part::Value(
                    decimal(result.get("total")).map_or(Val::None, |d| amount(d, "", l.currency())),
                ),
                Part::Value(Val::date(s(args, "date"))),
            ]
        }
        "chart.add" => vec![Part::say(counted(
            list(result, "added").len(),
            "account",
            "accounts",
        ))],
        "book.create" => vec![Part::say(counted(
            count(result, "accounts_created"),
            "account",
            "accounts",
        ))],
        "module.enable" | "module.disable" => features(l)?,
        crate::ai_access::CHANGED_RECORD => {
            let side = |key: &str| {
                let on = args.get(key).is_some_and(|v| flag(v, "enabled"));
                Val::Text(if on { "On" } else { "Off" }.into())
            };
            let level = |key: &str| args.get(key).map_or(Val::None, |v| code(s(v, "level")));
            let mut parts = Vec::new();
            for (field, b, a) in [
                ("access", side("old"), side("new")),
                ("level", level("old"), level("new")),
            ] {
                if b != a {
                    parts.push(Part::Change(field.into(), b, a));
                }
            }
            if parts.is_empty() {
                parts.push(Part::say(OTHER_DETAILS));
            }
            parts
        }
        crate::ai_access::SESSION_ALLOWED_RECORD => {
            vec![
                Part::text(s(args, "client")),
                Part::Value(code(s(args, "level"))),
            ]
        }
        _ => return None,
    })
}

fn batch_name(l: Look<'_, '_, '_>) -> Part {
    let e = l.entry;
    let named = !matches!(e.head.command.as_str(), "import.map_name");
    for (v, key) in [(&e.body.args, "name"), (&e.body.result, "source")] {
        if (named || key != "name") && !s(v, key).is_empty() {
            return Part::text(s(v, key));
        }
    }
    match s(&e.body.args, "batch") {
        "" => Part::Value(Val::None),
        id => Part::text(&l.name(Kind::ImportBatch, id)),
    }
}

/// "3 added, 2 skipped"
fn tally<const N: usize>(l: Look<'_, '_, '_>, counts: [(usize, &str); N]) -> Vec<Part> {
    let all: Vec<String> = counts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| format!("{} {w}", mk_core::currency::grouped(&n.to_string())))
        .collect();
    let text = if all.is_empty() {
        "Nothing new".to_owned()
    } else {
        all.join(", ")
    };
    vec![batch_name(l), Part::say(text)]
}

fn sync_parts(l: Look<'_, '_, '_>) -> Vec<Part> {
    let e = l.entry;
    let all = list(&e.body.result, "connections");
    let name = |c: &Value| match s(c, "label") {
        "" => Part::text(&l.name(Kind::Connection, s(c, "connection"))),
        label => Part::text(&super::values::mask_numbers(label)),
    };
    let told = |x: Synced| {
        Part::say(match x {
            Synced::Failed => "Failed".to_owned(),
            Synced::Added(n) => format!("{} added", mk_core::currency::grouped(&n.to_string())),
            Synced::New(n) => format!(
                "{} new to review",
                mk_core::currency::grouped(&n.to_string())
            ),
            Synced::Nothing => "Nothing new".to_owned(),
        })
    };
    match all {
        [] => match s(&e.body.args, "connection") {
            "" => vec![batch_name(l)],
            id => vec![Part::text(&l.name(Kind::Connection, id))],
        },
        [one] => vec![name(one), told(synced(one))],
        many => {
            let states: Vec<Synced> = many.iter().map(synced).collect();
            let sum = |f: fn(&Synced) -> usize| states.iter().map(f).sum::<usize>();
            let added = sum(|x| match x {
                Synced::Added(n) => *n,
                _ => 0,
            });
            let new = sum(|x| match x {
                Synced::New(n) => *n,
                _ => 0,
            });
            let failed = states.iter().filter(|x| **x == Synced::Failed).count();
            let mut parts = vec![Part::say(counted(many.len(), "connection", "connections"))];
            if added > 0 {
                parts.push(told(Synced::Added(added)));
            }
            if new > 0 {
                parts.push(told(Synced::New(new)));
            }
            if failed > 0 {
                parts.push(Part::say(format!("{failed} failed")));
            }
            if parts.len() == 1 {
                parts.push(told(Synced::Nothing));
            }
            parts
        }
    }
}

fn reconcile(l: Look<'_, '_, '_>) -> Option<Vec<Part>> {
    let e = l.entry;
    let ticks = matches!(
        e.head.command.as_str(),
        "reconcile.select" | "reconcile.unselect"
    );
    let r = e.of(Kind::Reconciliation).next().map(Rec::latest);
    let v = match r {
        Some(v) => v,
        None if !s(&e.body.result, "account").is_empty() => &e.body.result,
        None => return None,
    };
    let account = Part::text(&l.account(s(v, "account")));
    if ticks {
        let n = list(&e.body.args, "splits").len();
        return Some(vec![
            account,
            Part::say(counted(n, "transaction", "transactions")),
        ]);
    }
    let balance = decimal(v.get("statement_balance"));
    let mut parts = vec![
        account,
        Part::Value(Val::date(s(v, "statement_date"))),
        Part::Value(balance.map_or(Val::None, |d| amount(d, "", l.currency()))),
    ];
    if e.head.command == "reconcile.finish" {
        let n = list(v, "selected").len();
        parts.push(Part::say(counted(n, "transaction", "transactions")));
        let made = e.find(Kind::Transaction, s(v, "adjustment"));
        if let Some(t) = made {
            parts.push(Part::Labelled(
                "adjustment",
                amount(fields::debits(t), s(t, "currency"), l.currency()),
            ));
        }
    }
    Some(parts)
}

/// A run that created recurring invoices: their numbers, and what else it entered.
fn run_invoices(l: Look<'_, '_, '_>) -> Vec<Part> {
    const NAMED: usize = 5;
    let made: Vec<&Rec> = l.entry.of(Kind::SalesDoc).collect();
    let numbers: Vec<&str> = made.iter().map(|r| s(r.latest(), "number")).collect();
    let mut named = numbers
        .iter()
        .take(NAMED)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if numbers.len() > NAMED {
        named.push_str(&format!(" and {} more", numbers.len() - NAMED));
    }
    let mut parts = vec![
        Part::say(counted(numbers.len(), "invoice", "invoices")),
        Part::text(&named),
    ];
    let posted: Vec<&str> = made.iter().map(|r| s(r.latest(), "txn")).collect();
    let others: Vec<&Rec> = l
        .entry
        .of(Kind::Transaction)
        .filter(|r| !posted.contains(&r.id.as_str()))
        .collect();
    match others.as_slice() {
        [] => {}
        [one] => parts.extend(record(l, one)),
        many => parts.extend(several(l, many)),
    }
    parts
}

fn schedule_name(l: Look<'_, '_, '_>) -> String {
    let e = l.entry;
    let id = e
        .of(Kind::ScheduleOccurrence)
        .next()
        .map(|r| s(r.latest(), "schedule"))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| s(&e.body.result, "schedule"));
    if id.is_empty() {
        s(&e.body.result, "name").to_owned()
    } else {
        l.name(Kind::Schedule, id)
    }
}

/// The names when there are few of them, else how many.
fn some_names(names: &[&str]) -> Part {
    if names.len() <= 3 {
        Part::text(&names.join(", "))
    } else {
        Part::say(counted(names.len(), "name", "names"))
    }
}

/// Features turned on or off (one can bring others with it).
fn features(l: Look<'_, '_, '_>) -> Option<Vec<Part>> {
    let changed: Vec<&Rec> = l
        .entry
        .of(Kind::Setting)
        .filter(|r| r.id.ends_with(&format!("/{}", crate::ENABLED_KEY)))
        .collect();
    let first = changed.first()?;
    let names: Vec<String> = changed
        .iter()
        .map(|r| feature(r.id.split_once('/').map_or("", |(m, _)| m)))
        .collect();
    let what = if names.len() <= 3 {
        Part::text(&names.join(", "))
    } else {
        Part::say(counted(names.len(), "feature", "features"))
    };
    Some(vec![what, setting_change(l, first)])
}

/// "<old> → <new>"
fn setting_change(l: Look<'_, '_, '_>, r: &Rec) -> Part {
    let before = setting_value(l, &r.id, r.before.as_ref());
    let after = setting_value(l, &r.id, r.after.as_ref());
    let hidden = Val::Text("Changed".into());
    if before == hidden || after == hidden {
        // A setting that isn't in the settings list: its value isn't shown.
        return Part::say("Changed");
    }
    if before == after {
        return Part::say("No change");
    }
    Part::Change(String::new(), before.short(), after.short())
}

// ----- every other entry -------------------------------------------------------------

/// The kinds of record a command is about, most telling first.
fn about(command: &str) -> &'static [Kind] {
    use Kind as K;
    match command.split_once('.').map_or(command, |(p, _)| p) {
        "account" => &[K::Account],
        "txn" | "fund" if command != "fund.create" && command != "fund.update" => {
            &[K::Transaction, K::Dimension]
        }
        "party" => &[K::Party],
        "item" => &[K::Item],
        "tax_rate" => &[K::TaxRate],
        "invoice" | "estimate" | "credit_memo" | "late_fee" => &[K::SalesDoc],
        "payment" | "customer" | "sales_tax" => &[K::Payment],
        "deposit" => &[K::Deposit],
        "bill_payment" | "vendor" => &[K::BillPayment],
        "bill" if command.starts_with("bill.pay") => &[K::BillPayment, K::BillDoc],
        "bill" | "po" | "vendor_credit" => &[K::BillDoc],
        "class" | "location" | "fund" => &[K::Dimension],
        "template" => &[K::Template],
        "expense" if command == "expense.record_reimbursement" => &[K::Transaction],
        "expense" => &[K::Expense, K::Trip],
        "receipt" => &[K::Receipt],
        "vehicle" => &[K::Vehicle],
        "trip" | "mileage" => &[K::Trip],
        "saved_trip" => &[K::SavedTrip],
        "mileage_rate" => &[K::MileageRate],
        "subscription" => &[K::Subscription],
        "project" if command == "project.set_fund_on_tagged" => &[K::Transaction],
        "project" => &[K::Project],
        "budget" => &[K::Budget],
        "schedule" if command == "schedule.run_due" => &[K::Transaction],
        "schedule" => &[K::Schedule],
        "rule" => &[K::Rule],
        "security" => &[K::Security],
        "opening" => &[K::InvTxn, K::Transaction],
        "inv" => match command {
            "inv.bond_reminders" => &[K::Schedule],
            "inv.symbol_change" => &[K::Security],
            _ => &[K::InvTxn, K::Transaction],
        },
        "price" => &[K::Price],
        "csv" => &[K::CsvProfile],
        "inv_profile" => &[K::InvProfile],
        "definition" => &[K::Definition],
        "connect" if command == "connect.link_account" => &[K::AccountLink],
        "connect" if command == "connect.add_manual_account" => &[K::AccountLink, K::Connection],
        "connect" | "processor" => &[K::Connection, K::AccountLink],
        _ => &[],
    }
}

fn plural(what: What, v: &Value) -> (String, String) {
    let one = fields::kind_label(what, v);
    let lower = one
        .strip_prefix("CSV")
        .map_or_else(|| one.to_lowercase(), |r| format!("CSV{r}"));
    let many = match lower.as_str() {
        "class" => "classes".into(),
        "security" => "securities".into(),
        "investment entry" => "investment entries".into(),
        w => format!("{w}s"),
    };
    (lower, many)
}

fn general(l: Look<'_, '_, '_>) -> Vec<Part> {
    let e = l.entry;
    let command = e.head.command.as_str();
    if e.recs.is_empty() {
        let mut parts = from_args(l);
        if e.changed_nothing() && !acts_elsewhere(command) {
            parts.push(Part::say(NO_CHANGE));
        }
        return parts;
    }
    let listed: Vec<&Rec> = e
        .recs
        .iter()
        .filter(|r| !supporting(r.what, &r.id, command))
        .collect();
    let mut main: Vec<&Rec> = about(command)
        .iter()
        .map(|k| {
            listed
                .iter()
                .copied()
                .filter(|r| r.what == What::Of(*k))
                .collect::<Vec<_>>()
        })
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    if main.is_empty() {
        // Whatever a person would look for first.
        let best = listed.iter().map(|r| rank(r.what)).min();
        let kind = listed.iter().find(|r| Some(rank(r.what)) == best);
        if let Some(k) = kind {
            main = listed
                .iter()
                .copied()
                .filter(|r| r.what == k.what)
                .collect();
        }
    }
    // The document a command made, before those it only touched (a bill received on an
    // order, an invoice made from an estimate).
    if main.len() > 1 && main.iter().any(|r| r.before.is_none()) && one_result(command) {
        main.retain(|r| r.before.is_none());
        main.truncate(1);
    }
    match main.as_slice() {
        [] => {
            let parts = from_args(l);
            if parts.is_empty() {
                vec![Part::say(OTHER_DETAILS)]
            } else {
                parts
            }
        }
        [one] => record(l, one),
        many => several(l, many),
    }
}

fn one_result(command: &str) -> bool {
    matches!(command, "po.receive" | "estimate.convert" | "txn.reverse")
}

/// Commands that work outside the book, or only prepare something: "No change" would
/// be wrong for them.
fn acts_elsewhere(command: &str) -> bool {
    command.starts_with("capture.")
        || matches!(
            command,
            "connect.delete_credential"
                | "connect.dismiss"
                | "subscription.make_bill"
                | "project.billable_lines"
        )
}

/// One record: who or what it is, then what changed when it was changed.
fn record(l: Look<'_, '_, '_>, r: &Rec) -> Vec<Part> {
    let v = r.latest();
    let verb = l
        .entry
        .head
        .command
        .split_once('.')
        .map_or("", |(_, verb)| verb);
    let whole = r.before.is_none()
        || r.after.is_none()
        || matches!(verb, "void" | "unvoid" | "delete" | "refund");
    if r.what == What::Of(Kind::Setting) {
        return vec![Part::text(&setting_label(&r.id)), setting_change(l, r)];
    }
    if r.what == What::Of(Kind::Budget) && !whole {
        return budget(l, r);
    }
    if whole && r.what != What::Book {
        return identity(l, r.what, &r.id, v);
    }
    let mut parts = who(l, r.what, &r.id, v);
    let c = compare(l, r).unwrap_or_default();
    // For a command with a title of its own ("Set template logo"), the title already
    // says what changed when the fields don't.
    if c.nothing_shown() && !verb.starts_with("update") {
        if r.what == What::Book {
            parts.push(Part::text(l.names.book_name()));
        }
        return parts;
    }
    parts.extend(changes(l, r, &c));
    parts
}

/// Up to two changes, then how many more.
fn changes(l: Look<'_, '_, '_>, r: &Rec, c: &Compared) -> Vec<Part> {
    let transaction = r.what == What::Of(Kind::Transaction);
    let mut all: Vec<Part> = Vec::new();
    for f in &c.fields {
        if f.changed() {
            all.push(change(&f.label, &f.before, &f.after));
        }
        // The lines come after the amount in the field list.
        if transaction && f.label == "Amount" {
            all.extend(line_changes(l, r, c));
        }
    }
    let total_changed = c.fields.iter().any(|f| f.label == "Total" && f.changed());
    if !transaction && c.lines_changed() && !total_changed {
        all.push(Part::say("lines changed"));
    }
    if all.is_empty() {
        return vec![Part::say(OTHER_DETAILS)];
    }
    let more = all.len().saturating_sub(SHOWN_CHANGES);
    all.truncate(SHOWN_CHANGES);
    if more > 0 {
        all.push(Part::say(format!(
            "and {more} more {}",
            if more == 1 { "change" } else { "changes" }
        )));
    }
    all
}

fn change(label: &str, before: &Val, after: &Val) -> Part {
    let mut c = label.chars();
    let first = c.next().map(|f| f.to_lowercase().collect::<String>());
    // "CUSIP" keeps its capitals.
    let label = if label.chars().nth(1).is_some_and(char::is_uppercase) {
        label.to_owned()
    } else {
        first.unwrap_or_default() + c.as_str()
    };
    Part::Change(label, before.clone().short(), after.clone().short())
}

/// Changes of a transaction's lines, apart from its amount: the accounts, memos and
/// tags of a two-line transaction one by one; longer ones in a word.
fn line_changes(l: Look<'_, '_, '_>, r: &Rec, c: &Compared) -> Vec<Part> {
    if !c.lines_changed() {
        return Vec::new();
    }
    let empty = Value::Null;
    let (b, a) = (
        list(r.before.as_ref().unwrap_or(&empty), "splits"),
        list(r.after.as_ref().unwrap_or(&empty), "splits"),
    );
    if b.len() != a.len() {
        return vec![Part::Change(
            "lines".into(),
            Val::count(b.len()),
            Val::count(a.len()),
        )];
    }
    if a.len() > 2 {
        return vec![Part::say("lines changed")];
    }
    // Pair lines of the same account first; what is left over was moved to another.
    let mut left: Vec<&Value> = a.iter().collect();
    let mut pairs: Vec<(&Value, &Value)> = Vec::new();
    let mut alone: Vec<&Value> = Vec::new();
    for x in b {
        match left.iter().position(|y| s(y, "account") == s(x, "account")) {
            Some(i) => pairs.push((x, left.remove(i))),
            None => alone.push(x),
        }
    }
    pairs.extend(alone.into_iter().zip(left));
    let mut out = Vec::new();
    for (x, y) in &pairs {
        let (from, to) = (s(x, "account"), s(y, "account"));
        if from == to {
            continue;
        }
        let category = |id: &str| {
            l.data(Kind::Account, id)
                .and_then(|v| s(&v, "type").parse::<AccountType>().ok())
                .is_some_and(|t| matches!(t, AccountType::Income | AccountType::Expense))
        };
        let label = if category(from) && category(to) {
            "category"
        } else {
            "account"
        };
        out.push(change(
            label,
            &Val::text(&l.account(from)),
            &Val::text(&l.account(to)),
        ));
    }
    for (x, y) in &pairs {
        let (bm, am) = (Val::text(s(x, "memo")), Val::text(s(y, "memo")));
        if bm != am {
            out.push(change("line memo", &bm, &am));
        }
    }
    for (label, key, kind) in [
        ("class", "class", Kind::Dimension),
        ("location", "location", Kind::Dimension),
        ("fund", "fund", Kind::Dimension),
        ("project", "project", Kind::Project),
    ] {
        let tag = |v: &Value| {
            v.get("tags")
                .map_or(Val::None, |t| Val::text(&l.name(kind, s(t, key))))
        };
        if let Some((x, y)) = pairs.iter().find(|(x, y)| tag(x) != tag(y)) {
            out.push(change(label, &tag(x), &tag(y)));
        }
    }
    if out.is_empty() && !c.fields.iter().any(|f| f.label == "Amount" && f.changed()) {
        out.push(Part::say("lines changed"));
    }
    out
}

fn budget(l: Look<'_, '_, '_>, r: &Rec) -> Vec<Part> {
    let mut parts = vec![Part::text(s(r.latest(), "name"))];
    let c = compare(l, r).unwrap_or_default();
    let fields: Vec<Part> = c
        .fields
        .iter()
        .filter(|f| f.changed())
        .map(|f| change(&f.label, &f.before, &f.after))
        .collect();
    let mut accounts: Vec<&Val> = Vec::new();
    let lines = c.lines_before.iter().chain(&c.lines_after);
    for a in lines.clone().filter_map(|x| x.first()) {
        if !accounts.contains(&a) {
            accounts.push(a);
        }
    }
    let cell = |rows: &[Vec<Val>], i: usize| {
        rows.first()
            .and_then(|x| x.get(i))
            .cloned()
            .unwrap_or(Val::None)
    };
    if !fields.is_empty() {
        parts.extend(fields.into_iter().take(SHOWN_CHANGES));
    } else if c.lines_before.len() <= 1 && c.lines_after.len() <= 1 && accounts.len() == 1 {
        parts.extend(accounts.first().map(|a| Part::Value((*a).clone().short())));
        let month = if c.lines_after.is_empty() {
            cell(&c.lines_before, 1)
        } else {
            cell(&c.lines_after, 1)
        };
        if month != Val::Text("Every month".into()) {
            parts.push(Part::Value(month));
        }
        parts.push(change(
            "Amount",
            &cell(&c.lines_before, 2),
            &cell(&c.lines_after, 2),
        ));
    } else if accounts.is_empty() {
        parts.push(Part::say(if c.other { OTHER_DETAILS } else { NO_CHANGE }));
    } else {
        let n = c.lines_before.len().max(c.lines_after.len());
        if accounts.len() == 1 {
            parts.extend(accounts.first().map(|a| Part::Value((*a).clone().short())));
        }
        parts.push(Part::say(counted(n, "line", "lines")));
    }
    parts
}

/// The accounts on each side: "from Everyday Checking to Groceries".
fn from_to(l: Look<'_, '_, '_>, v: &Value) -> Part {
    let side = |credit: bool| -> String {
        let mut ids: Vec<&str> = Vec::new();
        for x in list(v, "splits") {
            let d = decimal(x.get("value")).unwrap_or_default();
            let id = s(x, "account");
            if !d.is_zero() && d.is_sign_negative() == credit && !ids.contains(&id) {
                ids.push(id);
            }
        }
        match ids.as_slice() {
            [] => String::new(),
            [one] => match Val::text(&l.account(one)).short() {
                Val::Text(t) => t,
                _ => String::new(),
            },
            many => counted(many.len(), "account", "accounts"),
        }
    };
    let (from, to) = (side(true), side(false));
    match (from.is_empty(), to.is_empty()) {
        (true, true) => Part::Value(Val::None),
        (false, true) => Part::say(format!("from {from}")),
        (true, false) => Part::say(format!("to {to}")),
        (false, false) => Part::say(format!("from {from} to {to}")),
    }
}

/// Who or what a changed record is.
fn who(l: Look<'_, '_, '_>, what: What, id: &str, v: &Value) -> Vec<Part> {
    let k = match what {
        What::Book => return Vec::new(),
        What::Dashboard => return vec![Part::text(&dashboard_name(v))],
        What::SavedTxn => return vec![Part::text(s(v, "name"))],
        What::Of(k) => k,
    };
    match k {
        Kind::Account => vec![Part::text(&l.account_full(id))],
        Kind::SalesDoc | Kind::BillDoc => {
            let number = s(v, "number");
            vec![
                Part::text(number),
                Part::text(&l.name(Kind::Party, party_of(v))),
            ]
        }
        Kind::Payment | Kind::BillPayment => vec![Part::text(&l.name(Kind::Party, party_of(v)))],
        Kind::Deposit => vec![Part::text(&l.account(s(v, "bank")))],
        Kind::InvTxn if s(v, "security").is_empty() => {
            vec![Part::text(&l.account(s(v, "account")))]
        }
        Kind::InvTxn | Kind::Price => vec![Part::text(&l.name(Kind::Security, s(v, "security")))],
        Kind::Reconciliation => vec![Part::text(&l.account(s(v, "account")))],
        Kind::Setting => vec![Part::text(&setting_label(id))],
        Kind::AccountLink => vec![
            Part::text(&l.name(Kind::Connection, s(v, "connection"))),
            Part::text(&name_in(k, v)),
        ],
        k => vec![Part::text(&name_in(k, v))],
    }
}

/// A record added or deleted: everything the table of the spec names for its kind.
fn identity(l: Look<'_, '_, '_>, what: What, id: &str, v: &Value) -> Vec<Part> {
    let mut parts = who(l, what, id, v);
    let What::Of(k) = what else { return parts };
    let base = |key: &str| {
        Part::Value(decimal(v.get(key)).map_or(Val::None, |d| amount(d, "", l.currency())))
    };
    let date = |key: &str| Part::Value(Val::date(s(v, key)));
    match k {
        Kind::Transaction => {
            parts.push(Part::Value(amount(
                fields::debits(v),
                s(v, "currency"),
                l.currency(),
            )));
            parts.push(from_to(l, v));
            parts.push(date("date"));
        }
        Kind::Account => {
            if !s(v, "code").is_empty() {
                parts = vec![Part::text(&format!(
                    "{} {}",
                    s(v, "code"),
                    l.account_full(id)
                ))];
            }
            parts.push(Part::Value(account_kind(v)));
        }
        Kind::InvTxn => {
            let named = !s(v, "security").is_empty();
            let q = quantity(v.get("quantity"));
            let p = price(v.get("price"));
            parts.push(match (q, p) {
                (Val::None, _) => Part::Value(Val::None),
                (q, Val::None) => Part::Value(q),
                (q, p) => Part::At(q, p),
            });
            parts.push(base("amount"));
            let to = v
                .get("args")
                .map(|a| s(a, "to_account"))
                .unwrap_or_default();
            if s(v, "action") == "transfer_lots" && !to.is_empty() {
                let from = l.account(s(v, "account"));
                let to = if looks_like_id(to) {
                    l.account(to)
                } else {
                    // Typed as a full name: its last part is the account's own name.
                    to.rsplit(':').next().unwrap_or(to).to_owned()
                };
                parts.push(Part::text(&format!("from {from} to {to}")));
            } else if named {
                parts.push(Part::text(&l.account(s(v, "account"))));
            }
            parts.push(date("date"));
        }
        Kind::SalesDoc => {
            let total = v.get("totals").and_then(|t| decimal(t.get("total")));
            parts.push(Part::Value(
                total.map_or(Val::None, |d| amount(d, "", l.currency())),
            ));
            parts.push(date("date"));
        }
        Kind::BillDoc | Kind::Deposit => {
            parts.push(base("total"));
            parts.push(date("date"));
        }
        Kind::Payment | Kind::BillPayment | Kind::Expense => {
            parts.push(base("amount"));
            parts.push(date("date"));
        }
        Kind::Trip => {
            let reimbursed = decimal(v.get("amount")).filter(|d| !d.is_zero());
            parts.push(match reimbursed {
                Some(d) => Part::Value(amount(d, "", l.currency())),
                None => match quantity(v.get("miles")) {
                    Val::Number(n) => Part::say(format!("{n} miles")),
                    _ => Part::Value(Val::None),
                },
            });
            parts.push(date("date"));
        }
        Kind::SavedTrip => {
            if let Val::Number(n) = quantity(v.get("miles")) {
                parts.push(Part::say(format!("{n} miles")));
            }
        }
        Kind::Schedule => {
            // A recurring invoice keeps no total (it follows prices): its command says
            // what it was.
            let total = match s(v, "creates") {
                "invoice" => decimal(l.entry.body.result.get("total"))
                    .map_or(Val::None, |d| amount(d, "", l.currency())),
                _ => schedule_amount(l, v),
            };
            parts.push(Part::Value(total));
            parts.push(date("start"));
        }
        Kind::Subscription => {
            parts.push(base("price"));
            parts.push(date("next_charge"));
        }
        Kind::Price => {
            parts.push(Part::Value(price(v.get("price"))));
            parts.push(date("date"));
        }
        Kind::MileageRate => {
            if let Some(c) = decimal(v.get("cents")) {
                parts.push(Part::say(format!("{} cents a mile", c.normalize())));
            }
            parts.push(date("from"));
        }
        Kind::Budget => {
            let n = list(v, "lines").len();
            if n > 0 {
                parts.push(Part::say(counted(n, "line", "lines")));
            }
        }
        Kind::Security => {
            if s(v, "name") != s(v, "symbol") {
                parts.push(Part::text(s(v, "name")));
            }
        }
        Kind::AccountLink => {
            let to = s(v, "account");
            if !to.is_empty() {
                parts.push(Part::text(&l.account(to)));
            }
        }
        _ => {}
    }
    parts
}

/// "5 transactions", with the total when it is all one currency, and the dates.
fn several(l: Look<'_, '_, '_>, all: &[&Rec]) -> Vec<Part> {
    let Some(first) = all.first() else {
        return Vec::new();
    };
    let (one, many) = plural(first.what, first.latest());
    let mut parts = vec![Part::say(counted(all.len(), &one, &many))];
    let What::Of(kind) = first.what else {
        return parts;
    };
    if !matches!(
        kind,
        Kind::Transaction
            | Kind::InvTxn
            | Kind::SalesDoc
            | Kind::BillDoc
            | Kind::Payment
            | Kind::BillPayment
            | Kind::Expense
            | Kind::Trip
    ) {
        let mut names: Vec<String> = all
            .iter()
            .map(|r| {
                if kind == Kind::Account {
                    l.account(&r.id)
                } else {
                    fields::heading(l, r.what, &r.id, r.latest())
                }
            })
            .collect();
        names.dedup();
        if names.len() <= 3 {
            parts.push(Part::text(&names.join(", ")));
        }
        return parts;
    }
    let mut sum = Decimal::ZERO;
    let mut currencies: Vec<&str> = Vec::new();
    let mut dates: Vec<&str> = Vec::new();
    for r in all {
        let v = r.latest();
        let d = match kind {
            Kind::Transaction => Some(fields::debits(v)),
            Kind::SalesDoc => v.get("totals").and_then(|t| decimal(t.get("total"))),
            Kind::BillDoc => decimal(v.get("total")),
            _ => decimal(v.get("amount")),
        };
        sum = sum.saturating_add(d.unwrap_or_default());
        let currency = s(v, "currency");
        if !currencies.contains(&currency) {
            currencies.push(currency);
        }
        if !s(v, "date").is_empty() {
            dates.push(s(v, "date"));
        }
    }
    if let ([currency], false) = (currencies.as_slice(), sum.is_zero()) {
        parts.push(Part::Value(amount(sum, currency, l.currency())));
    }
    dates.sort_unstable();
    if let (Some(from), Some(to)) = (dates.first(), dates.last()) {
        parts.push(if from == to {
            Part::Value(Val::date(from))
        } else {
            Part::Dates((*from).to_owned(), (*to).to_owned())
        });
    }
    parts
}

/// The entry's arguments, when they hold something that is shown: names, an amount and
/// a date. Nothing else of them is.
fn from_args(l: Look<'_, '_, '_>) -> Vec<Part> {
    let args = &l.entry.body.args;
    let mut parts = Vec::new();
    let named = [
        ("account", Kind::Account),
        ("customer", Kind::Party),
        ("vendor", Kind::Party),
        ("party", Kind::Party),
        ("project", Kind::Project),
        ("security", Kind::Security),
        ("invoice", Kind::SalesDoc),
        ("estimate", Kind::SalesDoc),
        ("credit_memo", Kind::SalesDoc),
        ("bill", Kind::BillDoc),
        ("po", Kind::BillDoc),
        ("schedule", Kind::Schedule),
        ("subscription", Kind::Subscription),
        ("budget", Kind::Budget),
        ("connection", Kind::Connection),
        ("item", Kind::Item),
        ("vehicle", Kind::Vehicle),
        ("expense", Kind::Expense),
        ("trip", Kind::Trip),
        ("receipt", Kind::Receipt),
        ("txn", Kind::Transaction),
    ];
    for (key, kind) in named {
        let t = s(args, key).trim();
        if t.is_empty() {
            continue;
        }
        // An argument may be a record's id, or its name or number.
        parts.push(Part::text(&if looks_like_id(t) {
            match kind {
                Kind::Account => l.account(t),
                k => l.name(k, t),
            }
        } else if kind == Kind::Connection {
            super::values::mask_numbers(t)
        } else {
            t.to_owned()
        }));
    }
    for key in ["name", "payee"] {
        parts.push(Part::text(s(args, key)));
    }
    if let Some(d) = decimal(args.get("amount")) {
        parts.push(Part::Value(amount(d, s(args, "currency"), l.currency())));
    }
    if s(args, "date").parse::<mk_core::Date>().is_ok() {
        parts.push(Part::Value(Val::date(s(args, "date"))));
    }
    parts.retain(|p| !p.is_empty());
    parts
}

/// Record ids are UUIDs, some with a short prefix ("prj_…").
fn looks_like_id(t: &str) -> bool {
    let bare = t.rsplit('_').next().unwrap_or(t);
    bare.len() == 36 && bare.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The records of the details window, those a person would look for first.
pub(crate) fn in_order(e: &Entry) -> Vec<&Rec> {
    let mut all: Vec<&Rec> = e.recs.iter().collect();
    all.sort_by_key(|r| rank(r.what));
    all
}
