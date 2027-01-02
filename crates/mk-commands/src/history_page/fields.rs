//! What is shown of each record (history-page.md, "Fields shown"). Only what is listed
//! here ever reaches the screen; anything else that differs is counted as "other
//! details".

use std::borrow::Cow;

use mk_core::Decimal;
use mk_core::currency::grouped;
use serde_json::Value;

use super::entry::{Rec, What};
use super::names::{Look, name_in};
use super::values::{
    Val, amount, code, counted, decimal, flag, list, mask_numbers, percent, price, quantity, s,
    words,
};
use crate::changes::Kind;
use crate::module_settings::{self, Kind as SettingKind};

/// A field: its label, its value, and the stored keys it shows.
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub label: Cow<'static, str>,
    pub val: Val,
    keys: &'static [&'static str],
}

/// The lines of a transaction, a document or a budget.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lines {
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<Val>>,
    keys: &'static [&'static str],
    /// The parts of the lines that aren't shown, to notice when they differ.
    rest: Vec<Value>,
    /// For a changed record, only the lines that differ are shown.
    changed_only: bool,
}

/// A record as it is shown.
#[derive(Debug, Clone, Default)]
pub(crate) struct View {
    pub fields: Vec<Field>,
    pub lines: Option<Lines>,
}

impl View {
    fn add(&mut self, label: &'static str, keys: &'static [&'static str], val: Val) {
        self.fields.push(Field {
            label: label.into(),
            val,
            keys,
        });
    }
}

/// A field of a changed record.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    pub label: Cow<'static, str>,
    pub before: Val,
    pub after: Val,
}

impl Shown {
    pub fn changed(&self) -> bool {
        self.before != self.after
    }
}

/// A record before and after, ready to show.
#[derive(Debug, Clone, Default)]
pub(crate) struct Compared {
    pub fields: Vec<Shown>,
    pub columns: Vec<&'static str>,
    pub lines_before: Vec<Vec<Val>>,
    pub lines_after: Vec<Vec<Val>>,
    /// Something that isn't in the field list differs.
    pub other: bool,
}

impl Compared {
    pub fn lines_changed(&self) -> bool {
        self.lines_before != self.lines_after
    }

    /// The fields of an added or deleted record: those with a value, and switches that
    /// say something (an account that isn't archived needn't say so).
    pub fn held(&self) -> impl Iterator<Item = &Shown> {
        self.fields.iter().filter(|f| {
            let v = if f.after.is_none() {
                &f.before
            } else {
                &f.after
            };
            match v {
                Val::None => false,
                Val::Flag(false) => matches!(f.label.as_ref(), "Active" | "On"),
                _ => true,
            }
        })
    }

    pub fn nothing_shown(&self) -> bool {
        !self.lines_changed() && !self.fields.iter().any(Shown::changed)
    }
}

/// Stored keys that only tie records together or keep the program's own books: no
/// person would call a difference there a change.
const LINKS: &[&str] = &[
    "id",
    "txn",
    "transaction",
    "transactions",
    "created",
    "created_at",
    "entered_at",
    "added_at",
    "installed_at",
    "started_at",
    "version",
    "kind_label",
    "actor",
    "sequence",
    "sec_account",
    "sec_account2",
    "args",
    "answer",
    "client_id",
    "source",
    "adjustment",
    "deposit",
    "investment",
    "late_fee_for",
    "linked",
    "opening",
    "po",
    "reimbursement",
    "reverses",
    "saved_trip",
];

/// Bookkeeping of a bank connection that every sync rewrites.
const SYNC: &[&str] = &[
    "attention",
    "available",
    "balance",
    "balance_date",
    "conn_id",
    "connections",
    "deprecations",
    "dismissed",
    "errors",
    "failures",
    "last_error",
    "last_seen",
    "last_success",
    "last_sync_at",
    "next_retry_at",
    "partial",
    "remote",
    "requests",
    "secret_ref",
];

fn ignored(what: What, key: &str) -> bool {
    LINKS.contains(&key)
        || matches!(what, What::Of(Kind::Connection | Kind::AccountLink)) && SYNC.contains(&key)
        || what == What::Of(Kind::InvTxn) && key == "amount_given"
        || what == What::Of(Kind::Reconciliation)
            && matches!(
                key,
                "finished_at" | "finished_by" | "prior_flags" | "statement"
            )
        || what == What::Of(Kind::BillDoc) && key == "lines"
}

fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    let empty = |v: &Value| match v {
        Value::Null => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::String(t) => t.is_empty(),
        _ => false,
    };
    match (a.filter(|v| !empty(v)), b.filter(|v| !empty(v))) {
        (None, None) => true,
        (Some(a), Some(b)) => a == b,
        // A switch that was never stored is off.
        (Some(v), None) | (None, Some(v)) => *v == Value::Bool(false),
    }
}

/// Whether what lines hold besides the shown columns differs. Each is the line's
/// account (or item) and then the rest; another account for a line shows in its columns,
/// so such a line is matched by the rest alone. An added or removed line shows too.
fn rests_differ(before: &[Value], after: &[Value]) -> bool {
    let kept = |x: &Value, others: &[Value]| {
        let of = |v: &Value| v.get(0).cloned();
        others.iter().any(|y| of(y) == of(x))
    };
    let rest = |v: &Value| (v.get(1).cloned(), v.get(2).cloned());
    before.len() == after.len()
        && before.iter().any(|x| {
            if kept(x, after) {
                !after.contains(x)
            } else {
                !after.iter().any(|y| !kept(y, before) && rest(x) == rest(y))
            }
        })
}

/// What to show of a record. For a changed record both sides hold every field, with
/// what differs; for an added or deleted one, only the side there is.
pub(crate) fn compare(l: Look<'_, '_, '_>, r: &Rec) -> Option<Compared> {
    let before = match &r.before {
        Some(v) => Some(view(l, r.what, &r.id, v)?),
        None => None,
    };
    let after = match &r.after {
        Some(v) => Some(view(l, r.what, &r.id, v)?),
        None => None,
    };
    let mut out = Compared::default();
    let labels = before.as_ref().or(after.as_ref())?;
    for (i, f) in labels.fields.iter().enumerate() {
        let side = |v: &Option<View>| {
            v.as_ref()
                .and_then(|v| v.fields.get(i))
                .map(|f| &f.val)
                .cloned()
        };
        out.fields.push(Shown {
            label: f.label.clone(),
            before: side(&before).unwrap_or(Val::None),
            after: side(&after).unwrap_or(Val::None),
        });
    }
    let mut rest_differs = false;
    let lines_keys: &[&str] = {
        let lb = before.as_ref().and_then(|v| v.lines.clone());
        let la = after.as_ref().and_then(|v| v.lines.clone());
        let any = la.as_ref().or(lb.as_ref());
        let keys = any.map_or(&[][..], |x| x.keys);
        let changed_only = any.is_some_and(|x| x.changed_only) && lb.is_some() && la.is_some();
        let (mut lb, mut la) = (lb.unwrap_or_default(), la.unwrap_or_default());
        out.columns
            .clone_from(if la.columns.len() >= lb.columns.len() {
                &la.columns
            } else {
                &lb.columns
            });
        align(&mut lb, &out.columns);
        align(&mut la, &out.columns);
        if r.before.is_some() && r.after.is_some() {
            if same_lines(&lb.rows, &la.rows) {
                // Only the order differs: not a change a person would see.
                la.rows.clone_from(&lb.rows);
            }
            rest_differs = rests_differ(&lb.rest, &la.rest);
        }
        if changed_only {
            let keep = lb.rows.clone();
            lb.rows.retain(|x| !la.rows.contains(x));
            la.rows.retain(|x| !keep.contains(x));
        }
        out.lines_before = lb.rows;
        out.lines_after = la.rows;
        keys
    };
    if let (Some(Value::Object(b)), Some(Value::Object(a))) = (&r.before, &r.after) {
        // A payment processor's connection also keeps where the last sync got to.
        let synced = l.entry.head.command == "connect.sync";
        out.other = rest_differs
            || b.keys()
                .chain(a.keys().filter(|k| !b.contains_key(*k)))
                .filter(|k| !same(b.get(*k), a.get(*k)))
                .filter(|k| !ignored(r.what, k))
                .filter(|k| !(synced && k.as_str() == "processor"))
                .any(|k| {
                    let k = k.as_str();
                    let by_field = labels
                        .fields
                        .iter()
                        .zip(&out.fields)
                        .any(|(f, x)| f.keys.contains(&k) && x.changed());
                    let by_lines = lines_keys.contains(&k);
                    !(by_field || by_lines && (out.lines_changed() || only_marks(b, a)))
                });
    }
    Some(out)
}

/// Whether a transaction's lines differ only in an import's marks or in their cleared
/// status, which has a field of its own.
fn only_marks(b: &serde_json::Map<String, Value>, a: &serde_json::Map<String, Value>) -> bool {
    let money = |m: &serde_json::Map<String, Value>| -> Vec<Value> {
        let lines = m.get("splits").and_then(Value::as_array);
        lines
            .into_iter()
            .flatten()
            .map(|x| {
                let mut x = x.clone();
                if let Some(o) = x.as_object_mut() {
                    o.remove("fingerprint");
                    o.remove("reconcile");
                }
                x
            })
            .collect()
    };
    a.contains_key("splits") && money(b) == money(a)
}

fn align(l: &mut Lines, columns: &[&'static str]) {
    if l.columns == columns {
        return;
    }
    let from: Vec<Option<usize>> = columns
        .iter()
        .map(|c| l.columns.iter().position(|x| x == c))
        .collect();
    for row in &mut l.rows {
        *row = from
            .iter()
            .map(|i| i.and_then(|i| row.get(i).cloned()).unwrap_or(Val::None))
            .collect();
    }
}

fn same_lines(a: &[Vec<Val>], b: &[Vec<Val>]) -> bool {
    let mut left: Vec<&Vec<Val>> = b.iter().collect();
    a.len() == b.len()
        && a.iter().all(|row| {
            left.iter()
                .position(|x| *x == row)
                .map(|i| left.swap_remove(i))
                .is_some()
        })
}

/// What a record is called above its fields, and whether a person would recognise it.
pub(crate) fn kind_label(what: What, v: &Value) -> &'static str {
    let k = match what {
        What::Book => return "Book",
        What::Dashboard => return "Dashboard",
        What::SavedTxn => return "Saved transaction",
        What::Of(k) => k,
    };
    match k {
        Kind::Account => "Account",
        Kind::Transaction => "Transaction",
        Kind::Setting => "Setting",
        Kind::CsvProfile => "CSV import profile",
        Kind::InvProfile => "Investment import profile",
        Kind::Rule => "Import rule",
        Kind::Reconciliation => "Reconciliation",
        Kind::Schedule if s(v, "creates") == "invoice" => "Recurring invoice",
        Kind::Schedule => "Scheduled transaction",
        Kind::Budget => "Budget",
        Kind::Security => "Security",
        Kind::Price => "Price",
        Kind::InvTxn => "Investment entry",
        Kind::Definition => "Definition file",
        Kind::Party => {
            let roles = list(v, "roles");
            if !roles.is_empty() && roles.iter().all(|r| r.as_str() == Some("vendor")) {
                "Vendor"
            } else {
                "Customer"
            }
        }
        Kind::Item => "Item",
        Kind::TaxRate => "Sales tax rate",
        Kind::SalesDoc => match s(v, "kind") {
            "estimate" => "Estimate",
            "credit_memo" => "Credit memo",
            _ => "Invoice",
        },
        Kind::BillDoc => match s(v, "kind") {
            "po" => "Purchase order",
            "vendor_credit" => "Vendor credit",
            _ => "Bill",
        },
        Kind::Payment => "Payment",
        Kind::Deposit => "Deposit",
        Kind::BillPayment => "Bill payment",
        Kind::Dimension => match s(v, "dim") {
            "class" => "Class",
            "location" => "Location",
            _ => "Fund",
        },
        Kind::Template => "Document template",
        Kind::Connection => "Connection",
        Kind::AccountLink => "Linked bank account",
        Kind::Expense => "Expense",
        Kind::Receipt => "Receipt",
        Kind::Vehicle => "Vehicle",
        Kind::Trip => "Trip",
        Kind::SavedTrip => "Saved trip",
        Kind::MileageRate => "Mileage rate",
        Kind::Subscription if s(v, "kind") == "bill" => "Recurring bill",
        Kind::Subscription => "Subscription",
        Kind::Project => "Project",
        _ => "Record",
    }
}

/// The name in the heading of a record.
pub(crate) fn heading(l: Look<'_, '_, '_>, what: What, id: &str, v: &Value) -> String {
    let k = match what {
        What::Book => return s(v, "name").to_owned(),
        What::Dashboard => return dashboard_name(v),
        What::SavedTxn => return s(v, "name").to_owned(),
        What::Of(k) => k,
    };
    match k {
        Kind::Account => l.account_full(id),
        Kind::Setting => setting_label(id).into_owned(),
        Kind::Price | Kind::InvTxn => l.name(Kind::Security, s(v, "security")),
        Kind::Reconciliation => l.account_full(s(v, "account")),
        Kind::Payment | Kind::BillPayment => l.name(Kind::Party, party_of(v)),
        Kind::Deposit => l.account_full(s(v, "bank")),
        k => name_in(k, v),
    }
}

/// Order of the records in the window: what a person would look for first.
pub(crate) fn rank(what: What) -> u8 {
    match what {
        What::Of(k) => match k {
            Kind::InvTxn | Kind::Transaction => 0,
            Kind::Account => 1,
            Kind::Reconciliation => 2,
            Kind::Party | Kind::Item | Kind::TaxRate | Kind::Dimension | Kind::Project => 4,
            Kind::Setting => 6,
            Kind::Price => 5,
            _ => 3,
        },
        What::Dashboard | What::SavedTxn => 3,
        What::Book => 6,
    }
}

/// Bookkeeping records, counted in one line instead of being shown.
pub(crate) fn supporting(what: What, id: &str, command: &str) -> bool {
    let What::Of(k) = what else { return false };
    match k {
        Kind::ImportBatch
        | Kind::ImportRow
        | Kind::ImportAccountMap
        | Kind::Statement
        | Kind::ScheduleOccurrence
        | Kind::InvImportRow
        | Kind::ImportSecurityMap
        | Kind::TxnLink
        | Kind::OfxInstitution
        | Kind::F1099Payer
        | Kind::F1099Recipient
        | Kind::F1099Form
        | Kind::ImportForgotten
        | Kind::SubscriptionAnswer => true,
        Kind::Setting => {
            let asked = matches!(command, "setting.set" | "module.set_setting");
            let key = setting_key(id);
            !asked
                && (key.ends_with("next_number")
                    || key.ends_with("next_check_number")
                    || key.ends_with("dismissed_alerts")
                    || key.starts_with("feed.")
                    || key.starts_with("chart.")
                    || matches!(key, "capture.collected" | "capture.state"))
        }
        _ => false,
    }
}

// ----- one record's fields -----------------------------------------------------------

struct Read<'v, 'e, 'a, 'b> {
    l: Look<'e, 'a, 'b>,
    v: &'v Value,
}

impl Read<'_, '_, '_, '_> {
    fn text(&self, key: &str) -> Val {
        Val::text(s(self.v, key))
    }
    fn code(&self, key: &str) -> Val {
        code(s(self.v, key))
    }
    fn date(&self, key: &str) -> Val {
        Val::date(s(self.v, key))
    }
    fn flag(&self, key: &str) -> Val {
        Val::Flag(flag(self.v, key))
    }
    fn money(&self, key: &str) -> Val {
        money(self.l, self.v.get(key))
    }
    fn name(&self, kind: Kind, key: &str) -> Val {
        Val::text(&self.l.name(kind, s(self.v, key)))
    }
    fn lines_text(&self, key: &str) -> Val {
        let all: Vec<&str> = list(self.v, key).iter().filter_map(Value::as_str).collect();
        Val::text(&all.join(", "))
    }
}

fn money(l: Look<'_, '_, '_>, v: Option<&Value>) -> Val {
    decimal(v).map_or(Val::None, |d| amount(d, "", l.currency()))
}

fn terms(v: Option<&Value>) -> Val {
    match v {
        Some(t @ Value::Object(_)) => Val::Text(module_settings::terms_label(t)),
        _ => Val::None,
    }
}

/// The party of a payment, whichever side it is on.
pub(crate) fn party_of(v: &Value) -> &str {
    let c = s(v, "customer");
    if c.is_empty() { s(v, "vendor") } else { c }
}

fn view(l: Look<'_, '_, '_>, what: What, id: &str, v: &Value) -> Option<View> {
    let r = Read { l, v };
    let mut o = View::default();
    let k = match what {
        What::Book => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Tagline", &["tagline"], r.text("tagline"));
            o.add("Description", &["description"], r.text("description"));
            o.add("Closing date", &["closing_date"], r.date("closing_date"));
            return Some(o);
        }
        What::Dashboard => {
            o.add("Name", &["name"], Val::text(&dashboard_name(v)));
            return Some(o);
        }
        What::SavedTxn => {
            saved_txn(&r, &mut o);
            return Some(o);
        }
        What::Of(k) => k,
    };
    match k {
        Kind::Transaction => transaction(&r, &mut o),
        Kind::Account => account(&r, &mut o),
        Kind::InvTxn => investment(&r, &mut o),
        Kind::Security => security(&r, &mut o),
        Kind::Price => {
            o.add(
                "Security",
                &["security"],
                r.name(Kind::Security, "security"),
            );
            o.add("Date", &["date"], r.date("date"));
            o.add("Price", &["price"], price(v.get("price")));
        }
        Kind::SalesDoc => sales(&r, &mut o),
        Kind::BillDoc => purchase(&r, &mut o),
        Kind::Payment | Kind::BillPayment | Kind::Deposit => payment(k, &r, &mut o),
        Kind::Party => party(&r, &mut o),
        Kind::Item => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Description", &["description"], r.text("description"));
            let p = if flag(v, "percent") {
                percent(v.get("price"))
            } else {
                price(v.get("price"))
            };
            o.add("Price", &["price", "percent"], p);
            o.add(
                "Account",
                &["income_account"],
                r.name(Kind::Account, "income_account"),
            );
            o.add("Taxable", &["taxable"], r.flag("taxable"));
            o.add("Active", &["active"], r.flag("active"));
        }
        Kind::TaxRate => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Rate", &["rate"], percent(v.get("rate")));
            o.add("Active", &["active"], r.flag("active"));
        }
        Kind::Dimension => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Active", &["active"], r.flag("active"));
        }
        Kind::Project => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Status", &["status"], r.code("status"));
            o.add("Customer", &["customer"], r.name(Kind::Party, "customer"));
            o.add("Start", &["start"], r.date("start"));
            o.add("End", &["end"], r.date("end"));
            let lines = list(v, "budget_lines");
            let budget = if s(v, "budget_mode") == "by_account" {
                let sum: Decimal = lines.iter().filter_map(|x| decimal(x.get("amount"))).sum();
                amount(sum, "", l.currency())
            } else {
                r.money("budget")
            };
            o.add("Budget", &["budget", "budget_lines"], budget);
            o.add("Fund", &["fund"], r.name(Kind::Dimension, "fund"));
            o.add("Billable", &["billable"], r.flag("billable"));
            let markup = decimal(v.get("markup_percent")).filter(|d| !d.is_zero());
            o.add(
                "Markup",
                &["markup_percent"],
                markup.map_or(Val::None, |_| percent(v.get("markup_percent"))),
            );
        }
        Kind::Expense => {
            o.add("Date", &["date"], r.date("date"));
            o.add("Merchant", &["merchant"], r.text("merchant"));
            o.add("Amount", &["amount"], r.money("amount"));
            o.add("Category", &["category"], r.name(Kind::Account, "category"));
            let paid = match s(v, "paid_with") {
                crate::expenses::PERSONAL => Val::Text("Personal funds".into()),
                a => Val::text(&l.name(Kind::Account, a)),
            };
            o.add("Paid with", &["paid_with"], paid);
            o.add("Purpose", &["purpose"], r.text("purpose"));
            o.add("Status", &["status"], r.code("status"));
            o.add("Reported", &["reported"], r.flag("reported"));
        }
        Kind::Receipt => {
            o.add("File name", &["file_name"], r.text("file_name"));
            o.add("Size", &["bytes"], size(v.get("bytes")));
            let to = match (s(v, "expense"), s(v, "transaction")) {
                ("", "") => Val::None,
                ("", t) => Val::text(&l.name(Kind::Transaction, t)),
                (e, _) => Val::text(&l.name(Kind::Expense, e)),
            };
            o.add("Attached to", &["expense", "transaction"], to);
        }
        Kind::Trip | Kind::SavedTrip => {
            if k == Kind::Trip {
                o.add("Date", &["date"], r.date("date"));
            } else {
                o.add("Name", &["name"], r.text("name"));
            }
            o.add("Vehicle", &["vehicle"], r.name(Kind::Vehicle, "vehicle"));
            let purpose = match (
                r.text("purpose"),
                crate::mileage::kind_label(s(v, "purpose_kind")),
            ) {
                (Val::None, "") => Val::None,
                (Val::None, k) => Val::Text(k.into()),
                (p, _) => p,
            };
            o.add("Purpose", &["purpose", "purpose_kind"], purpose);
            o.add("From", &["from_place"], r.text("from_place"));
            o.add("To", &["to_place"], r.text("to_place"));
            o.add("Miles", &["miles"], quantity(v.get("miles")));
            o.add("Round trip", &["round_trip"], r.flag("round_trip"));
            if k == Kind::Trip {
                o.add("Rate", &["rate_cents"], cents(v.get("rate_cents")));
                o.add("Amount", &["amount"], r.money("amount"));
                o.add("Category", &["category"], r.name(Kind::Account, "category"));
            }
        }
        Kind::Vehicle => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Plate", &["plate"], r.text("plate"));
            o.add("Active", &["active"], r.flag("active"));
        }
        Kind::MileageRate => {
            o.add("From", &["from"], r.date("from"));
            o.add(
                "Purpose",
                &["kind"],
                Val::text(crate::mileage::kind_label(s(v, "kind"))),
            );
            o.add("Rate", &["cents"], cents(v.get("cents")));
        }
        Kind::Schedule => schedule(&r, &mut o),
        Kind::Subscription => {
            o.add("Name", &["name"], r.text("name"));
            o.add("Account", &["account"], r.name(Kind::Account, "account"));
            let every = Val::text(
                mk_core::subscription::Cadence::ALL
                    .iter()
                    .find(|c| c.as_str() == s(v, "cadence"))
                    .map_or("", |c| c.label()),
            );
            o.add("Repeats", &["cadence"], every);
            o.add("Price", &["price", "price_on"], r.money("price"));
            o.add("Next charge", &["next_charge"], r.date("next_charge"));
            o.add("Status", &["status", "cancelled_on"], r.code("status"));
        }
        Kind::Budget => budget(&r, &mut o),
        Kind::Rule => rule(&r, &mut o),
        Kind::Reconciliation => {
            o.add("Account", &["account"], r.name(Kind::Account, "account"));
            o.add(
                "Statement date",
                &["statement_date"],
                r.date("statement_date"),
            );
            o.add(
                "Statement balance",
                &["statement_balance"],
                r.money("statement_balance"),
            );
            o.add(
                "Opening balance",
                &["opening_balance"],
                r.money("opening_balance"),
            );
            o.add(
                "Ticked",
                &["selected"],
                Val::count(list(v, "selected").len()),
            );
            o.add("Status", &["status"], r.code("status"));
        }
        Kind::Connection => {
            o.add("Name", &["label"], Val::text(&mask_numbers(s(v, "label"))));
            o.add("Service", &["provider"], service(s(v, "provider")));
            o.add("Status", &["status"], r.code("status"));
        }
        Kind::AccountLink => {
            let remote = v.get("remote").cloned().unwrap_or_default();
            o.add("Name", &["name"], Val::text(&mask_numbers(s(v, "name"))));
            o.add(
                "Connection",
                &["connection"],
                r.name(Kind::Connection, "connection"),
            );
            o.add("Number", &[], last_four(s(&remote, "masked")));
            o.add("Linked to", &["account"], r.name(Kind::Account, "account"));
        }
        Kind::Template | Kind::CsvProfile | Kind::InvProfile | Kind::Definition => {
            o.add("Name", &["name"], Val::text(&name_in(k, v)));
        }
        Kind::Setting => {
            let val = setting_value(l, id, Some(v));
            o.fields.push(Field {
                label: setting_label(id),
                val,
                keys: &["value"],
            });
        }
        _ => return None,
    }
    Some(o)
}

fn last_four(masked: &str) -> Val {
    let digits: Vec<char> = masked.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return Val::None;
    }
    let skip = digits.len().saturating_sub(4);
    let end: String = digits.into_iter().skip(skip).collect();
    Val::Text(format!("****{end}"))
}

pub(crate) fn service(provider: &str) -> Val {
    let name = match provider {
        crate::ofx_conn::PROVIDER => "OFX Direct Connect",
        crate::snap_conn::PROVIDER => "SnapTrade",
        p => crate::processors::Provider::parse(p)
            .map_or("SimpleFIN", crate::processors::Provider::title),
    };
    Val::Text(name.into())
}

fn cents(v: Option<&Value>) -> Val {
    decimal(v).map_or(Val::None, |d| {
        Val::Number(format!("{} cents a mile", d.normalize()))
    })
}

fn size(v: Option<&Value>) -> Val {
    match v.and_then(Value::as_u64) {
        None => Val::None,
        Some(n) if n < 1024 => Val::Text(format!("{n} bytes")),
        Some(n) if n < 1024 * 1024 => Val::Text(format!("{} KB", n.div_ceil(1024))),
        Some(n) => {
            let tenths = n.saturating_mul(10) / (1024 * 1024);
            Val::Text(format!("{}.{} MB", tenths / 10, tenths % 10))
        }
    }
}

/// The sum of a transaction's debit lines.
pub(crate) fn debits(v: &Value) -> Decimal {
    list(v, "splits")
        .iter()
        .filter_map(|x| decimal(x.get("value")))
        .filter(|d| d.is_sign_positive())
        .sum()
}

fn transaction(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    let currency = s(v, "currency");
    o.add("Date", &["date"], r.date("date"));
    o.add("Payee", &["payee"], r.text("payee"));
    o.add("Number", &["number"], r.text("number"));
    let total = amount(debits(v), currency, l.currency());
    o.add("Amount", &["currency"], total);
    o.add("Memo", &["memo"], r.text("memo"));
    let status = if s(v, "status") == "voided" {
        "Void"
    } else {
        "Posted"
    };
    o.add("Status", &["status"], Val::Text(status.into()));
    o.add("Void reason", &["void_reason"], r.text("void_reason"));
    o.add("Cleared status", &[], cleared(l, v));
    o.lines = Some(split_lines(l, v, currency));
}

const TAGS: [(&str, &str, Kind); 4] = [
    ("Class", "class", Kind::Dimension),
    ("Location", "location", Kind::Dimension),
    ("Fund", "fund", Kind::Dimension),
    ("Project", "project", Kind::Project),
];

fn split_lines(l: Look<'_, '_, '_>, v: &Value, currency: &str) -> Lines {
    let splits = list(v, "splits");
    let tag = |x: &Value, key: &str| {
        x.get("tags")
            .map(|t| s(t, key).to_owned())
            .unwrap_or_default()
    };
    let used: Vec<_> = TAGS
        .iter()
        .filter(|(_, key, _)| splits.iter().any(|x| !tag(x, key).is_empty()))
        .collect();
    let mut out = Lines {
        columns: vec!["Account", "Memo", "Amount"],
        keys: &["splits"],
        ..Lines::default()
    };
    out.columns.extend(used.iter().map(|(label, ..)| *label));
    for x in splits {
        let id = s(x, "account");
        let value = decimal(x.get("value")).unwrap_or_default();
        let ty = l
            .data(Kind::Account, id)
            .and_then(|a| s(&a, "type").parse::<mk_core::AccountType>().ok());
        let shown = ty.map_or(value, |t| t.display(value));
        let mut row = vec![
            Val::text(&l.account_full(id)),
            Val::text(s(x, "memo")),
            amount(shown, currency, l.currency()),
        ];
        for (_, key, kind) in &used {
            row.push(Val::text(&l.name(*kind, &tag(x, key))));
        }
        out.rows.push(row);
        let quantity = decimal(x.get("quantity")).filter(|q| *q != value);
        out.rest.push(serde_json::json!([
            id,
            quantity.map(|q| q.normalize().to_string()),
            x.get("tags")
                .map(|t| flag(t, "billable"))
                .unwrap_or_default(),
        ]));
    }
    out
}

/// The cleared status of the money lines (the bank's side of a purchase); of all lines
/// when there is no such line.
fn cleared(l: Look<'_, '_, '_>, v: &Value) -> Val {
    let splits = list(v, "splits");
    let money: Vec<&Value> = splits
        .iter()
        .filter(|x| {
            l.data(Kind::Account, s(x, "account"))
                .is_some_and(|a| matches!(s(&a, "type"), "asset" | "liability"))
        })
        .collect();
    let used: Vec<&Value> = if money.is_empty() {
        splits.iter().collect()
    } else {
        money
    };
    let word = |x: &Value| match s(x, "reconcile") {
        "c" => "Cleared",
        "r" => "Reconciled",
        _ => "Not cleared",
    };
    let mut all: Vec<&str> = used.iter().map(|x| word(x)).collect();
    all.sort_unstable();
    all.dedup();
    match all.as_slice() {
        [] => Val::None,
        [one] => Val::Text((*one).to_owned()),
        _ if used.len() <= 3 => {
            let each: Vec<String> = used
                .iter()
                .map(|x| format!("{}: {}", l.account(s(x, "account")), word(x).to_lowercase()))
                .collect();
            Val::text(&each.join(", "))
        }
        _ => Val::Text("Mixed".into()),
    }
}

/// The kind of an account as the Accounts page names it.
pub(crate) fn account_kind(v: &Value) -> Val {
    let sub = s(v, "subtype");
    let known = match sub {
        "bank" => "Bank account",
        "brokerage" => "Brokerage account",
        "receivable" => "Money owed to me",
        "fixed-asset" => "Property or equipment",
        "other-liability" => "Other debt",
        "income" => "Income category",
        "expense" => "Expense category",
        "owner-equity" => "Equity",
        "cost-of-goods" => "Cost of goods sold",
        _ => return code(sub),
    };
    Val::Text(known.into())
}

fn account(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let v = r.v;
    o.add("Name", &["name"], r.text("name"));
    o.add("Number", &["code"], r.text("code"));
    o.add("Kind", &["subtype", "type"], account_kind(v));
    o.add("Under", &["parent"], r.name(Kind::Account, "parent"));
    o.add("Description", &["description"], r.text("description"));
    o.add("Tax line", &["tax_line"], r.text("tax_line"));
    o.add("Currency", &["commodity"], r.text("commodity"));
    o.add("Heading", &["placeholder"], r.flag("placeholder"));
    o.add("Archived", &["archived"], r.flag("archived"));
    o.add("Retirement account", &["retirement"], r.flag("retirement"));
    o.add(
        "Started from zero",
        &["opening_none"],
        r.flag("opening_none"),
    );
}

fn method(m: &str) -> Val {
    let t = match m {
        "fifo" => "First in, first out",
        "average" => "Average cost",
        "specific" => "Specific lots",
        m => return code(m),
    };
    Val::Text(t.into())
}

pub(crate) fn action(v: &Value) -> Val {
    v.get("action")
        .and_then(|a| serde_json::from_value::<crate::investments::Action>(a.clone()).ok())
        .map_or_else(|| code(s(v, "action")), |a| Val::Text(a.label().to_owned()))
}

fn investment(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let v = r.v;
    o.add("Date", &["date"], r.date("date"));
    o.add("Action", &["action"], action(v));
    o.add(
        "Security",
        &["security"],
        r.name(Kind::Security, "security"),
    );
    o.add("Quantity", &["quantity"], quantity(v.get("quantity")));
    o.add("Price", &["price"], price(v.get("price")));
    let fee = decimal(v.get("commission")).filter(|d| !d.is_zero());
    o.add(
        "Commission",
        &["commission"],
        fee.map_or(Val::None, |d| amount(d, "", r.l.currency())),
    );
    o.add("Amount", &["amount"], r.money("amount"));
    o.add("Account", &["account"], r.name(Kind::Account, "account"));
    // Shares that move without money have the gains account there.
    let cash = if matches!(s(v, "action"), "transfer_lots" | "shares_out") {
        Val::None
    } else {
        r.name(Kind::Account, "other_account")
    };
    o.add("Cash account", &["other_account"], cash);
    let lots = list(v, "lots").len();
    let lots = if lots == 0 {
        Val::None
    } else {
        Val::count(lots)
    };
    o.add("Lots", &["lots"], lots);
    o.add("Cost basis method", &["method"], method(s(v, "method")));
    o.add("Dividend kind", &["kind"], r.code("kind"));
    let ratio = match (quantity(v.get("ratio_new")), quantity(v.get("ratio_old"))) {
        (Val::Number(n), Val::Number(d)) => Val::Text(format!("{n} for {d}")),
        _ => Val::None,
    };
    o.add("Ratio", &["ratio_new", "ratio_old"], ratio);
}

fn security_kind(k: &str) -> Val {
    match k {
        "etf" | "cd" => Val::Text(k.to_uppercase()),
        k => code(k),
    }
}

fn security(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let v = r.v;
    let terms = ["cd", "bond"]
        .iter()
        .find_map(|k| v.get(*k).filter(|t| t.is_object()))
        .cloned()
        .unwrap_or_default();
    o.add("Symbol", &["symbol"], r.text("symbol"));
    o.add("Name", &["name"], r.text("name"));
    o.add("Kind", &["kind"], security_kind(s(v, "kind")));
    o.add(
        "Cost basis method",
        &["basis_method", "methods"],
        method(s(v, "basis_method")),
    );
    o.add("CUSIP", &["cusip"], r.text("cusip"));
    o.add(
        "Maturity",
        &["cd", "bond"],
        Val::date(s(&terms, "maturity")),
    );
    o.add("Rate", &["cd", "bond"], percent(terms.get("coupon_rate")));
    o.add(
        "Face value",
        &["cd", "bond"],
        price(terms.get("face_per_unit")),
    );
}

/// "INV-1001 250.00, INV-1002 40.00": what a payment or credit was applied to.
fn applied(l: Look<'_, '_, '_>, v: &Value) -> Val {
    let parts: Vec<String> = list(v, "applied")
        .iter()
        .map(|a| {
            let (invoice, bill) = (s(a, "invoice"), s(a, "bill"));
            let doc = if invoice.is_empty() {
                l.name(Kind::BillDoc, bill)
            } else {
                l.name(Kind::SalesDoc, invoice)
            };
            format!("{doc} {}", amount_text(&money(l, a.get("amount"))))
        })
        .collect();
    Val::text(&parts.join(", "))
}

pub(crate) fn amount_text(v: &Val) -> String {
    let j = v.json();
    let currency = s(&j, "currency");
    if currency.is_empty() {
        s(&j, "text").to_owned()
    } else {
        format!("{} {currency}", s(&j, "text"))
    }
}

fn doc_lines(
    l: Look<'_, '_, '_>,
    rows: &[Value],
    unit: &str,
    keys: &'static [&'static str],
) -> Lines {
    let mut out = Lines {
        columns: vec!["Item", "Quantity", "Price", "Amount"],
        keys,
        ..Lines::default()
    };
    for x in rows {
        let item = match (s(x, "item_name"), s(x, "description")) {
            ("", "") => l.name(Kind::Account, s(x, "account")),
            ("", d) => d.to_owned(),
            (i, d) if d.is_empty() || d == i => i.to_owned(),
            (i, d) => format!("{i}: {d}"),
        };
        out.rows.push(vec![
            Val::text(&item),
            quantity(x.get("quantity")),
            price(x.get(unit)),
            money(l, x.get("amount")),
        ]);
    }
    out
}

fn sales(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    let totals = v.get("totals").cloned().unwrap_or_default();
    o.add("Number", &["number"], r.text("number"));
    o.add("Customer", &["customer"], r.name(Kind::Party, "customer"));
    o.add("Date", &["date"], r.date("date"));
    o.add("Due date", &["due_date", "terms"], r.date("due_date"));
    o.add("Expires", &["expires"], r.date("expires"));
    o.add("Status", &["status"], r.code("status"));
    let tax = money(l, totals.get("tax_total"));
    let tax = if tax.is_zero() { Val::None } else { tax };
    o.add("Tax", &["totals", "tax_rate"], tax);
    o.add("Total", &["totals"], money(l, totals.get("total")));
    o.add("Memo", &["memo"], r.text("memo"));
    o.add("Message", &["message"], r.text("message"));
    if s(v, "kind") == "credit_memo" {
        o.add("Applied to", &["applied"], applied(l, v));
    }
    o.lines = Some(doc_lines(
        l,
        list(&totals, "lines"),
        "rate",
        &["lines", "totals"],
    ));
}

fn purchase(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    o.add("Number", &["number"], r.text("number"));
    o.add("Vendor", &["vendor"], r.name(Kind::Party, "vendor"));
    o.add("Date", &["date"], r.date("date"));
    o.add("Due date", &["due_date", "terms"], r.date("due_date"));
    o.add("Expected date", &["expected_date"], r.date("expected_date"));
    o.add("Status", &["status"], r.code("status"));
    o.add("Total", &["total"], r.money("total"));
    o.add("Memo", &["memo"], r.text("memo"));
    if s(v, "kind") == "vendor_credit" {
        o.add("Applied to", &["applied"], applied(l, v));
    }
    o.lines = Some(doc_lines(l, list(v, "computed"), "cost", &["computed"]));
}

fn payment(k: Kind, r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    o.add("Date", &["date"], r.date("date"));
    if k != Kind::Deposit {
        let label = if s(v, "customer").is_empty() {
            "Vendor"
        } else {
            "Customer"
        };
        o.add(
            label,
            &["customer", "vendor"],
            Val::text(&l.name(Kind::Party, party_of(v))),
        );
        // Sales tax is paid per rate.
        let paid = match r.money("amount") {
            Val::None if !list(v, "amounts").is_empty() => {
                let all = list(v, "amounts").iter();
                let sum = all.filter_map(|x| decimal(x.get("amount"))).sum();
                amount(sum, "", l.currency())
            }
            a => a,
        };
        o.add("Amount", &["amount", "amounts"], paid);
        o.add("Method", &["method"], r.code("method"));
        let number = v
            .get("check_number")
            .and_then(Value::as_i64)
            .map(|n| Val::Text(n.to_string()));
        o.add(
            "Reference or check number",
            &["reference", "check_number"],
            number.unwrap_or_else(|| r.text("reference")),
        );
        let keys = ["deposit_to", "from_account", "to_account"];
        let id = keys
            .iter()
            .map(|k| s(v, k))
            .find(|t| !t.is_empty())
            .unwrap_or_default();
        o.add(
            "Account",
            &["deposit_to", "from_account", "to_account"],
            Val::text(&l.name(Kind::Account, id)),
        );
        o.add("Applied to", &["applied"], applied(l, v));
        o.add("Memo", &["memo"], r.text("memo"));
        if k == Kind::BillPayment {
            let void = if flag(v, "void") { "Void" } else { "Posted" };
            o.add("Status", &["void"], Val::Text(void.into()));
        }
    } else {
        o.add("Amount", &["total"], r.money("total"));
        o.add("Account", &["bank"], r.name(Kind::Account, "bank"));
        let n = list(v, "payments").len();
        o.add(
            "Applied to",
            &["payments"],
            Val::Text(counted(n, "payment", "payments")),
        );
        o.add("Memo", &["memo"], r.text("memo"));
    }
}

fn party(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let v = r.v;
    o.add("Name", &["name"], r.text("name"));
    o.add("Company", &["company"], r.text("company"));
    o.add("Contact", &["contact"], r.text("contact"));
    o.add("Email", &["email"], r.text("email"));
    o.add("Phone", &["phone"], r.text("phone"));
    o.add(
        "Billing address",
        &["billing_address"],
        r.lines_text("billing_address"),
    );
    o.add(
        "Shipping address",
        &["shipping_address"],
        r.lines_text("shipping_address"),
    );
    let t = match terms(v.get("terms")) {
        Val::None => terms(v.get("vendor_terms")),
        t => t,
    };
    o.add("Terms", &["terms", "vendor_terms"], t);
    o.add("Tax exempt", &["tax_exempt"], r.flag("tax_exempt"));
    o.add("Notes", &["notes"], r.text("notes"));
    o.add("Active", &["active"], r.flag("active"));
}

/// The lines of a schedule's transaction (or of its bill), and its total.
pub(crate) fn schedule_amount(l: Look<'_, '_, '_>, v: &Value) -> Val {
    let template = v.get("template").cloned().unwrap_or_default();
    let mut sum = debits(&template);
    if sum.is_zero()
        && let Some(bill) = v.get("bill")
    {
        sum = list(bill, "lines")
            .iter()
            .filter_map(|x| decimal(x.get("amount")))
            .sum();
    }
    if sum.is_zero() {
        Val::None
    } else {
        amount(sum, s(&template, "currency"), l.currency())
    }
}

/// What a recurring invoice creates. Its template holds only the customer's name.
fn recurring_invoice(l: Look<'_, '_, '_>, v: &Value, o: &mut View) {
    o.add(
        "Customer",
        &["invoice", "template"],
        Val::text(&l.name(Kind::Party, s(v, "customer"))),
    );
    let when = match s(v, "create_as") {
        "remind" => Val::Text("Remind me".into()),
        "draft" => Val::Text("Create a draft".into()),
        "open" => Val::Text("Create and finalise".into()),
        _ => Val::None,
    };
    o.add("When due", &["invoice"], when);
    o.add("Memo", &["invoice"], Val::text(s(v, "memo")));
    o.add("Message", &["invoice"], Val::text(s(v, "message")));
    let rows: Vec<Value> = list(v, "lines")
        .iter()
        .map(|x| {
            let mut x = x.clone();
            let name = l.name(Kind::Item, s(&x, "item"));
            if let Some(m) = x.as_object_mut()
                && m.contains_key("item")
            {
                m.insert("item_name".into(), Value::String(name));
            }
            x
        })
        .collect();
    let mut lines = doc_lines(l, &rows, "rate", &["invoice"]);
    // The parts without a column: terms, tax, tags, template and the lines' own.
    let mut rest = v.clone();
    if let Some(m) = rest.as_object_mut() {
        for k in ["customer", "create_as", "memo", "message"] {
            m.remove(k);
        }
        for x in m
            .get_mut("lines")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object_mut)
        {
            for k in [
                "item",
                "account",
                "description",
                "quantity",
                "rate",
                "amount",
            ] {
                x.remove(k);
            }
        }
    }
    lines.rest = vec![serde_json::json!(["invoice", rest])];
    o.lines = Some(lines);
}

fn schedule(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    let template = v.get("template").cloned().unwrap_or_default();
    let invoiced = s(v, "creates") == "invoice";
    o.add("Name", &["name"], r.text("name"));
    if invoiced {
        recurring_invoice(l, v.get("invoice").unwrap_or(&Value::Null), o);
    } else {
        o.add("Payee", &["template"], Val::text(s(&template, "payee")));
        o.add(
            "Amount",
            &["template", "bill", "amount_kind"],
            schedule_amount(l, v),
        );
        let mut accounts: Vec<String> = Vec::new();
        for x in list(&template, "splits") {
            let n = l.account(s(x, "account"));
            if !accounts.contains(&n) {
                accounts.push(n);
            }
        }
        o.add("Accounts", &["template"], Val::text(&accounts.join(", ")));
    }
    o.add(
        "Repeats",
        &["recurrence"],
        repeats(v.get("recurrence").unwrap_or(&Value::Null)),
    );
    o.add("Start", &["start"], r.date("start"));
    let end = v.get("end").cloned().unwrap_or_default();
    let ends = match (s(&end, "on"), end.get("after").and_then(Value::as_u64)) {
        ("", Some(n)) => Val::Text(format!("After {n} times")),
        ("", None) => Val::Text("Never".into()),
        (on, _) => Val::date(on),
    };
    o.add("Ends", &["end"], ends);
    if !invoiced {
        o.add("Enter automatically", &["auto_enter"], r.flag("auto_enter"));
    }
    let remind = v
        .get("remind_days")
        .and_then(Value::as_u64)
        .map_or(Val::None, |n| Val::Number(n.to_string()));
    o.add("Remind days before", &["remind_days"], remind);
    o.add("Status", &["status"], r.code("status"));
}

/// A saved transaction: the book's own copy of what a new transaction is filled in with.
fn saved_txn(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    let percents = s(v, "amounts") == "percent";
    o.add("Name", &["name"], r.text("name"));
    o.add("Payee", &["payee"], r.text("payee"));
    let account = match s(v, "account") {
        "" => "Any account".to_owned(),
        id => l.account_full(id),
    };
    o.add("Account", &["account"], Val::text(&account));
    let way = if s(v, "direction") == "in" {
        "Money in"
    } else {
        "Money out"
    };
    o.add("Direction", &["direction"], Val::Text(way.into()));
    let kind = if percents {
        "Type the total, then divide it"
    } else {
        "The same each time"
    };
    o.add("Amounts", &["amounts"], Val::Text(kind.into()));
    o.add("Usual total", &["total"], r.money("total"));
    o.add("Memo", &["memo"], r.text("memo"));
    o.add("Offer for its payee", &["suggest"], r.flag("suggest"));
    let lines = list(v, "lines");
    let used: Vec<_> = TAGS
        .iter()
        .filter(|(_, key, _)| lines.iter().any(|x| !s(x, key).is_empty()))
        .collect();
    let mut out = Lines {
        columns: vec![
            "Account",
            "Memo",
            if percents { "Percent" } else { "Amount" },
        ],
        keys: &["lines"],
        ..Lines::default()
    };
    out.columns.extend(used.iter().map(|(label, ..)| *label));
    for x in lines {
        let mut row = vec![
            Val::text(&l.account_full(s(x, "account"))),
            Val::text(s(x, "memo")),
            if percents {
                percent(x.get("percent"))
            } else {
                money(l, x.get("amount"))
            },
        ];
        for (_, key, kind) in &used {
            row.push(Val::text(&l.name(*kind, s(x, key))));
        }
        out.rows.push(row);
        out.rest.push(serde_json::json!([
            s(x, "account"),
            null,
            flag(x, "billable")
        ]));
    }
    o.lines = Some(out);
}

/// "Every month on day 15", "Every 2 weeks".
fn repeats(v: &Value) -> Val {
    let n = v.get("interval").and_then(Value::as_u64).unwrap_or(1);
    let unit = match s(v, "frequency") {
        "once" => return Val::Text("Once".into()),
        "daily" => "day",
        "weekly" => "week",
        "semi_monthly" => return Val::Text("Twice a month".into()),
        "monthly" => "month",
        "yearly" => "year",
        _ => return Val::None,
    };
    let mut t = if n <= 1 {
        format!("Every {unit}")
    } else {
        format!("Every {n} {unit}s")
    };
    let part = |key: &str| match v.get(key) {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(x)) => words(x),
        _ => String::new(),
    };
    let (day, week, weekday) = (part("day"), part("week"), part("weekday"));
    if !weekday.is_empty() {
        let which = match week.as_str() {
            "1" => "first ",
            "2" => "second ",
            "3" => "third ",
            "4" => "fourth ",
            "last" => "last ",
            _ => "",
        };
        t.push_str(&format!(" on the {which}{weekday}"));
    } else if day == "last" {
        t.push_str(" on the last day");
    } else if !day.is_empty() {
        t.push_str(&format!(" on day {day}"));
    }
    Val::Text(t)
}

fn budget(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    o.add("Name", &["name"], r.text("name"));
    o.add("Start month", &["start_month"], r.text("start_month"));
    o.add("Default", &["default"], r.flag("default"));
    let mut lines = Lines {
        columns: vec!["Account", "Month", "Amount"],
        keys: &["lines"],
        changed_only: true,
        ..Lines::default()
    };
    for x in list(v, "lines") {
        let name = Val::text(&l.account_full(s(x, "account")));
        lines.rows.push(vec![
            name.clone(),
            Val::Text("Every month".into()),
            money(l, x.get("amount")),
        ]);
        for (month, a) in x
            .get("overrides")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            lines
                .rows
                .push(vec![name.clone(), Val::text(month), money(l, Some(a))]);
        }
        lines
            .rest
            .push(serde_json::json!([s(x, "account"), flag(x, "rollover")]));
    }
    o.lines = Some(lines);
}

fn rule(r: &Read<'_, '_, '_, '_>, o: &mut View) {
    let (l, v) = (r.l, r.v);
    o.add("Name", &["name"], r.text("name"));
    o.add("On", &["enabled"], r.flag("enabled"));
    let value = |x: Option<&Value>| match x {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(a)) => {
            let all: Vec<String> = a
                .iter()
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned))
                .collect();
            all.join(" and ")
        }
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let conditions: Vec<String> = list(v, "conditions")
        .iter()
        .map(|c| {
            let field = match s(c, "field") {
                "trntype" => "type".to_owned(),
                f => words(f),
            };
            let op = match s(c, "op") {
                "eq" => "is".to_owned(),
                "regex" => "matches".to_owned(),
                o => words(o),
            };
            format!("{field} {op} {}", value(c.get("value")))
        })
        .collect();
    o.add(
        "Conditions",
        &["conditions"],
        Val::text(&conditions.join("; ")),
    );
    let actions: Vec<String> = list(v, "actions")
        .iter()
        .map(|a| match s(a, "action") {
            "set_account" => format!("account {}", l.name(Kind::Account, s(a, "account"))),
            "set_payee" => format!("payee {}", s(a, "payee")),
            "set_memo" => format!("memo {}", s(a, "memo")),
            "set_class" => format!("class {}", l.name(Kind::Dimension, s(a, "class"))),
            "set_location" => format!("location {}", l.name(Kind::Dimension, s(a, "location"))),
            "set_fund" => format!("fund {}", l.name(Kind::Dimension, s(a, "fund"))),
            "set_project" => format!("project {}", l.name(Kind::Project, s(a, "project"))),
            "split" => {
                let shares: Vec<String> = list(a, "shares")
                    .iter()
                    .map(|x| {
                        format!(
                            "{} {}%",
                            l.name(Kind::Account, s(x, "account")),
                            value(x.get("percent"))
                        )
                    })
                    .collect();
                format!("split: {}", shares.join(", "))
            }
            a => words(a),
        })
        .collect();
    o.add("Actions", &["actions"], Val::text(&actions.join("; ")));
    let order = v.get("priority").and_then(Value::as_i64);
    o.add(
        "Order",
        &["priority"],
        order.map_or(Val::None, |n| Val::Number(n.saturating_add(1).to_string())),
    );
}

// ----- settings ----------------------------------------------------------------------

pub(crate) fn dashboard_name(v: &Value) -> String {
    match s(v, "name") {
        "" => "Home".to_owned(),
        n => n.to_owned(),
    }
}

fn setting_key(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, k)| k)
}

/// "progress-invoicing" → "Progress invoicing", as the Features list shows it.
pub(crate) fn feature(module: &str) -> String {
    match code(module) {
        Val::Text(t) => t,
        _ => String::new(),
    }
}

/// The import settings, which are kept outside the settings list.
fn import_setting(key: &str) -> Option<&'static str> {
    Some(match key {
        "import.match_window_days" => "Match window (days)",
        "import.date_source" => "Date to use",
        "import.auto_commit" => "Add watched-folder files automatically when nothing needs review",
        "import.watch_folder" => "Watched folder",
        "import.store_prices" => "Keep prices from imports",
        _ => return None,
    })
}

/// A setting's name as Settings shows it.
pub(crate) fn setting_label(id: &str) -> Cow<'static, str> {
    let key = setting_key(id);
    if key == crate::ENABLED_KEY {
        let module = id.split_once('/').map_or("", |(m, _)| m);
        return format!("{} feature", feature(module)).into();
    }
    if let Some(d) = module_settings::def(key) {
        return d.label.into();
    }
    if let Some(t) = import_setting(key) {
        return t.into();
    }
    match key {
        "dashboards.startup" => "Startup dashboard".into(),
        "capture.server" => "Phone capture server".into(),
        "capture.wifi" => "Phone capture over Wi-Fi".into(),
        k if k.starts_with("capture.") => "Phone capture setup".into(),
        _ => "Other setting".into(),
    }
}

/// A setting's value in words; `v` is its stored copy, and a setting that was never
/// stored has its default. One that isn't in the settings list never shows its value.
pub(crate) fn setting_value(l: Look<'_, '_, '_>, id: &str, v: Option<&Value>) -> Val {
    let key = setting_key(id);
    let on_off = |b: bool| Val::Text(if b { "On" } else { "Off" }.into());
    let stored = v.and_then(|v| v.get("value"));
    if key == crate::ENABLED_KEY {
        return on_off(stored.and_then(Value::as_bool).unwrap_or_default());
    }
    if import_setting(key).is_some() {
        return match (key, stored) {
            (_, Some(Value::Bool(b))) => on_off(*b),
            (_, Some(Value::Number(n))) => Val::Number(n.to_string()),
            ("import.date_source", Some(Value::String(t))) => Val::Text(
                if t == "posted" {
                    "Posting date"
                } else {
                    "Transaction date when given"
                }
                .into(),
            ),
            (_, Some(Value::String(t))) => Val::text(t),
            _ => Val::None,
        };
    }
    let Some(d) = module_settings::def(key) else {
        return if v.is_some() {
            Val::Text("Changed".into())
        } else {
            Val::None
        };
    };
    let default = module_settings::default_of(d);
    let value = stored.unwrap_or(&default);
    let text = value.as_str().unwrap_or_default();
    let ids = |v: &Value| -> Vec<String> {
        let ids = v.as_array().into_iter().flatten();
        ids.filter_map(Value::as_str)
            .map(|id| l.account(id))
            .collect()
    };
    match d.kind {
        SettingKind::Bool => on_off(value.as_bool().unwrap_or_default()),
        SettingKind::Int { .. } => value
            .as_i64()
            .map_or(Val::None, |n| Val::Number(n.to_string())),
        SettingKind::Text { .. } | SettingKind::MonthDay => Val::text(text),
        SettingKind::Choice(c) => Val::text(
            c.iter()
                .find(|(v, _)| *v == text)
                .map_or(text, |(_, label)| label),
        ),
        SettingKind::Account(_) => Val::text(&l.name(Kind::Account, text)),
        SettingKind::PaidWith if text == crate::expenses::PERSONAL => {
            Val::Text("Personal funds".into())
        }
        SettingKind::PaidWith => Val::text(&l.name(Kind::Account, text)),
        SettingKind::Terms => terms(Some(value)),
        SettingKind::TaxRate => Val::text(&l.name(Kind::TaxRate, text)),
        SettingKind::Party => Val::text(&l.name(Kind::Party, text)),
        SettingKind::Template => Val::text(&l.name(Kind::Template, text)),
        SettingKind::Date => Val::date(text),
        SettingKind::Decimal | SettingKind::NonNeg { .. } => quantity(Some(value)),
        SettingKind::Cents => cents(Some(value)),
        SettingKind::AccountList(_) if value.is_null() => Val::Text("All accounts".into()),
        SettingKind::AccountList(_) => Val::text(&ids(value).join(", ")),
        SettingKind::CheckNumbers => {
            let all: Vec<String> = value
                .as_object()
                .into_iter()
                .flatten()
                .map(|(id, n)| format!("{} {n}", l.account(id)))
                .collect();
            Val::text(&all.join(", "))
        }
        SettingKind::Thresholds => {
            let mut all = Vec::new();
            for (year, forms) in value.as_object().into_iter().flatten() {
                for (form, a) in forms.as_object().into_iter().flatten() {
                    let a = grouped(a.as_str().unwrap_or_default());
                    all.push(format!("{year} {} {a}", words(form)));
                }
            }
            Val::text(&all.join(", "))
        }
        SettingKind::Bands => {
            let all: Vec<String> = value
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| format!("{}%", s(b, "percent")))
                .collect();
            Val::text(&all.join(", "))
        }
    }
}
