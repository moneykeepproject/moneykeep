//! Brokerage activity an import could not record (connectivity-brokerage.md revision
//! 4): listing it, recording it as an investment action or as cash, attaching it to a
//! transaction entered by hand, and ignoring it.
//!
//! An ignored activity is remembered in the `import_forgotten` table under an id of
//! its own (`inv-ignored|<account>|<fingerprint>`), apart from the feed rows an
//! opening balance removed.

use std::collections::{HashMap, HashSet};

use mk_core::currency::format_amount;
use mk_core::{AccountId, Date, Decimal, Reconcile, Split, Transaction, TransactionId, TxnStatus};
use mk_store::{Doc, DocTable, now_rfc3339};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::accounts::Chart;
use crate::import::BatchDoc;
use crate::inv_import::{InvRowDoc, cleared_fingerprint, fingerprint_txn, unsupported_reason};
use crate::investments::{Action, ActionArgs, INVESTMENTS, brokerage, invalid, post};
use crate::txns::{txn_json, validate_change};
use crate::{CommandError, CommandResult, Ctx, Registry};

pub(crate) fn register(r: &mut Registry) {
    let m = INVESTMENTS;
    r.add_in(
        m,
        "inv.unrecorded",
        "Brokerage activity an import could not record, newest first (or the ignored ones)",
        false,
        list,
    );
    r.add_in(
        m,
        "inv.dismiss_kind_hint",
        "Hide the Home line saying a security looks like a bond or CD",
        true,
        dismiss_hint,
    );
    r.add_in(
        m,
        "inv.record_row",
        "Record an unrecorded activity as an investment action, or as cash",
        true,
        record,
    );
    r.add_in(
        m,
        "inv.link_row",
        "Attach an unrecorded activity to a transaction already entered by hand",
        true,
        link,
    );
    r.add_in(
        m,
        "inv.ignore_row",
        "Hide an unrecorded activity, or bring it back",
        true,
        ignore,
    );
}

/// An activity that could not be recorded.
struct Unrecorded {
    row: InvRowDoc,
    account: AccountId,
    fingerprint: String,
    reason: String,
    symbol: Option<String>,
    /// The security of the book it resolved to.
    security: Option<String>,
}

fn ignored_id(account: AccountId, fingerprint: &str) -> String {
    format!("inv-ignored|{account}|{fingerprint}")
}

pub(crate) fn is_ignored(
    ctx: &Ctx<'_>,
    account: AccountId,
    fingerprint: &str,
) -> CommandResult<bool> {
    Ok(ctx
        .tx
        .get_doc(DocTable::ImportForgotten, &ignored_id(account, fingerprint))?
        .is_some())
}

/// The activity a batch's row holds, if an import can't record it. Decided from the
/// row itself: its stored class changes once it is recorded.
fn of_row(batch: &BatchDoc, row: InvRowDoc) -> Option<Unrecorded> {
    let sec = batch.sections.get(row.section)?;
    let account = sec.account?;
    let reason = unsupported_reason(sec, &row)?;
    let fingerprint = row.fingerprint.clone()?;
    let key = row.row.security.as_deref();
    let security = sec
        .securities
        .iter()
        .find(|r| Some(r.source.key.as_str()) == key)
        .and_then(|r| r.security.clone());
    let symbol = sec
        .securities
        .iter()
        .find(|r| Some(r.source.key.as_str()) == key)
        .and_then(|r| r.source.ticker.clone())
        .or_else(|| key.map(|k| k.strip_prefix("TICKER:").unwrap_or(k).to_owned()));
    Some(Unrecorded {
        row,
        account,
        fingerprint,
        reason,
        symbol,
        security,
    })
}

/// Why an activity that could be recorded by now still is not.
const SKIPPED: &str = "Skipped in the import";
/// How the reason of option activity imported before revision 5 starts.
const OLD_OPTION: &str = "Options are not supported";

/// Every activity of staged and committed batches that is not in the books, each
/// fingerprint once; ignored ones when `ignored`.
///
/// Revision 5: one that a staged batch holds as a row that can be recorded is left out;
/// one that a committed batch held so was skipped there.
fn all(ctx: &Ctx<'_>, ignored: bool) -> CommandResult<Vec<Unrecorded>> {
    let chart = Chart::load(ctx)?;
    let mut seen: HashSet<(AccountId, String)> = HashSet::new();
    let mut found = Vec::new();
    let mut waiting: HashSet<(AccountId, String)> = HashSet::new();
    let mut skipped: HashMap<(AccountId, String), Option<String>> = HashMap::new();
    for d in ctx.tx.docs(DocTable::ImportBatch, None)? {
        let Ok(b) = serde_json::from_value::<BatchDoc>(d.json) else {
            continue;
        };
        if !matches!(b.status.as_str(), "staged" | "committed") {
            continue;
        }
        for r in crate::inv_import::load_rows(ctx, &b.id)? {
            if let Some((key, symbol)) = recordable(&b, &r) {
                if b.status == "staged" {
                    waiting.insert(key);
                } else {
                    skipped.insert(key, symbol);
                }
                continue;
            }
            found.extend(of_row(&b, r));
        }
    }
    let mut out = Vec::new();
    for mut u in found {
        let key = (u.account, u.fingerprint.clone());
        if waiting.contains(&key) {
            continue;
        }
        if let Some(symbol) = skipped.get(&key) {
            u.reason = SKIPPED.into();
            u.symbol = symbol.clone().or(u.symbol);
        }
        if !seen.insert(key)
            || fingerprint_txn(ctx, &chart, u.account, &u.fingerprint)?.is_some()
            || is_ignored(ctx, u.account, &u.fingerprint)? != ignored
        {
            continue;
        }
        out.push(u);
    }
    // Newest first; a stable order within a day.
    out.sort_by_key(|u| std::cmp::Reverse(u.row.row.date));
    Ok(out)
}

/// The activity a batch's row holds when an import can record it, with its symbol.
fn recordable(batch: &BatchDoc, row: &InvRowDoc) -> Option<((AccountId, String), Option<String>)> {
    let sec = batch.sections.get(row.section)?;
    if unsupported_reason(sec, row).is_some() || row.row.reversal_of.is_some() {
        return None;
    }
    let res = sec
        .securities
        .iter()
        .find(|r| Some(r.source.key.as_str()) == row.row.security.as_deref());
    let symbol = res.and_then(|r| {
        r.proposed
            .as_ref()
            .map(|p| p.symbol.clone())
            .or_else(|| r.source.ticker.clone())
    });
    Some(((sec.account?, row.fingerprint.clone()?), symbol))
}

/// The date of an account's earliest option activity that was imported before options
/// were supported, is not in the books and is not ignored.
pub(crate) fn earliest_old_option(
    ctx: &Ctx<'_>,
    account: AccountId,
) -> CommandResult<Option<Date>> {
    Ok(all(ctx, false)?
        .iter()
        .filter(|u| u.account == account && u.reason.starts_with(OLD_OPTION))
        .map(|u| u.row.row.date)
        .min())
}

/// Whether another staged batch of the same connection holds one of `batch`'s new
/// investment rows for review.
pub(crate) fn waits_elsewhere(ctx: &Ctx<'_>, batch: &str) -> CommandResult<bool> {
    let mine = crate::waiting::batch_of(ctx, batch)?;
    let mut keys: HashSet<(AccountId, String)> = HashSet::new();
    for r in crate::inv_import::load_rows(ctx, &mine.id)? {
        if r.action != "skip" {
            keys.extend(recordable(&mine, &r).map(|x| x.0));
        }
    }
    for d in ctx.tx.docs(DocTable::ImportBatch, None)? {
        let Ok(b) = serde_json::from_value::<BatchDoc>(d.json) else {
            continue;
        };
        if b.id == mine.id || b.status != "staged" || b.feed != mine.feed {
            continue;
        }
        for r in crate::inv_import::load_rows(ctx, &b.id)? {
            if recordable(&b, &r).is_some_and(|x| keys.contains(&x.0)) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// How many activities are not recorded, per account.
pub(crate) fn counts(ctx: &Ctx<'_>) -> CommandResult<Vec<(AccountId, usize)>> {
    let mut out: Vec<(AccountId, usize)> = Vec::new();
    for u in all(ctx, false)? {
        match out.iter_mut().find(|(a, _)| *a == u.account) {
            Some((_, n)) => *n += 1,
            None => out.push((u.account, 1)),
        }
    }
    Ok(out)
}

/// Whether discarding `batch` would lose an activity that is not recorded: one no
/// other staged or committed batch holds. (Ignored ones count: they can be brought
/// back.)
pub(crate) fn only_in(ctx: &Ctx<'_>, batch: &BatchDoc) -> CommandResult<bool> {
    let chart = Chart::load(ctx)?;
    let mut mine: HashMap<(AccountId, String), ()> = HashMap::new();
    for r in crate::inv_import::load_rows(ctx, &batch.id)? {
        if let Some(u) = of_row(batch, r)
            && fingerprint_txn(ctx, &chart, u.account, &u.fingerprint)?.is_none()
        {
            mine.insert((u.account, u.fingerprint), ());
        }
    }
    if mine.is_empty() {
        return Ok(false);
    }
    for d in ctx.tx.docs(DocTable::ImportBatch, None)? {
        let Ok(b) = serde_json::from_value::<BatchDoc>(d.json) else {
            continue;
        };
        if b.id == batch.id || !matches!(b.status.as_str(), "staged" | "committed") {
            continue;
        }
        for r in crate::inv_import::load_rows(ctx, &b.id)? {
            if let Some(u) = of_row(&b, r) {
                mine.remove(&(u.account, u.fingerprint));
            }
        }
    }
    Ok(!mine.is_empty())
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    /// Only this brokerage account (id, full name or code).
    #[serde(default)]
    account: Option<String>,
    /// List the ignored activities instead.
    #[serde(default)]
    ignored: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HintArgs {
    /// The security (id or symbol).
    security: String,
}

fn dismiss_hint(ctx: &Ctx<'_>, a: HintArgs) -> CommandResult<Value> {
    let s = crate::investments::find_security(ctx, &a.security)?;
    if !crate::bond_counts::dismiss(ctx, &s.id)? {
        return Err(CommandError::Rejected(
            "that notice is no longer shown".into(),
        ));
    }
    Ok(json!({"security": s.id}))
}

/// The action offered first: redeeming a bond or CD past its maturity.
fn suggestion(u: &Unrecorded, all: &[crate::investments::Security]) -> Option<&'static str> {
    let s = u.security.as_ref()?;
    let s = all.iter().find(|x| x.id == *s)?;
    s.maturity()
        .is_some_and(|m| m <= u.row.row.date)
        .then_some("bond_redeem")
}

fn list(ctx: &Ctx<'_>, a: ListArgs) -> CommandResult<Value> {
    let secs = crate::investments::securities(ctx)?;
    let only = match &a.account {
        Some(r) => Some(brokerage(&Chart::load(ctx)?, Some(r))?.id),
        None => None,
    };
    let out = all(ctx, a.ignored)?
        .into_iter()
        .filter(|u| only.is_none_or(|x| x == u.account))
        .map(|u| {
            let r = &u.row.row;
            json!({
                "row": u.row.id, "batch": u.row.batch, "account": u.account,
                "date": r.date, "symbol": u.symbol,
                "quantity": r.quantity.map(|q| format_amount(q, None)),
                "price": r.price.map(|p| p.normalize().to_string()),
                "amount": r.amount.map(|x| format_amount(x, Some(2))),
                "suggested": suggestion(&u, &secs),
                "reason": u.reason, "raw": r.raw, "fingerprint": u.fingerprint,
            })
        })
        .collect();
    Ok(Value::Array(out))
}

/// The activity a command names, which must still be unrecorded.
fn find(ctx: &Ctx<'_>, id: &str) -> CommandResult<Unrecorded> {
    let d = ctx
        .tx
        .get_doc(DocTable::InvImportRow, id)?
        .ok_or_else(|| CommandError::NotFound(format!("imported row {id}")))?;
    let row: InvRowDoc = serde_json::from_value(d.json)
        .map_err(|e| CommandError::Integrity(format!("bad stored import record: {e}")))?;
    let batch = crate::waiting::batch_of(ctx, &row.batch)?;
    let u = of_row(&batch, row).ok_or_else(|| {
        CommandError::Rejected("that row is not an activity an import could not record".into())
    })?;
    if fingerprint_txn(ctx, &Chart::load(ctx)?, u.account, &u.fingerprint)?.is_some() {
        return Err(CommandError::Rejected(
            "that activity is already recorded".into(),
        ));
    }
    Ok(u)
}

/// Give a transaction the activity's fingerprint and mark it cleared.
fn attach(ctx: &Ctx<'_>, u: &Unrecorded, txn: TransactionId) -> CommandResult<()> {
    let chart = Chart::load(ctx)?;
    cleared_fingerprint(ctx, txn, &chart, u.account, &u.fingerprint)?;
    // An action that touches nothing in the account has no split to carry it.
    if fingerprint_txn(ctx, &chart, u.account, &u.fingerprint)?.is_none() {
        return Err(CommandError::Rejected(format!(
            "that transaction changes nothing in {}",
            chart.full_name(u.account)
        )));
    }
    Ok(())
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordArgs {
    /// The row, as `inv.unrecorded` gives it.
    row: String,
    /// An investment action (`buy`, `interest`, `fee`, `option_buy`, …) or `cash`.
    action: String,
    /// The arguments of that action's own command. For `cash`: date, amount (positive:
    /// money into the account), other_account, payee, memo. The account is the row's;
    /// a missing date is the activity's.
    #[serde(default)]
    args: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CashArgs {
    date: Date,
    amount: Decimal,
    other_account: String,
    #[serde(default)]
    payee: Option<String>,
    #[serde(default)]
    memo: Option<String>,
}

fn record(ctx: &Ctx<'_>, a: RecordArgs) -> CommandResult<Value> {
    let u = find(ctx, &a.row)?;
    let mut args = a.args;
    if let Some(given) = args.remove("account").filter(|v| !v.is_null()) {
        let chart = Chart::load(ctx)?;
        let given = given
            .as_str()
            .ok_or_else(|| invalid("account must be text"))?;
        if chart.resolve(given)?.id != u.account {
            return Err(CommandError::Rejected(format!(
                "that activity belongs to {}",
                chart.full_name(u.account)
            )));
        }
    }
    args.entry("date").or_insert_with(|| json!(u.row.row.date));
    let id = if a.action == "cash" {
        cash(ctx, &u, crate::parse_args(Value::Object(args))?)?
    } else {
        let action: Action = serde_json::from_value(json!(a.action))
            .map_err(|_| invalid(format!("unknown action {:?}", a.action)))?;
        if matches!(action, Action::Merger | Action::Spinoff) {
            return Err(CommandError::Rejected(
                "record the merger or spin-off with its own command, then link this activity to it"
                    .into(),
            ));
        }
        // A split changes every account holding the security, so it names none.
        if action != Action::Split {
            args.insert("account".into(), json!(u.account));
        }
        let args: ActionArgs = crate::parse_args(Value::Object(args))?;
        post(ctx, action, args, None)?
            .get("transaction")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| CommandError::Integrity("posted transaction without id".into()))?
    };
    attach(ctx, &u, id)?;
    answer(ctx, &u, id)
}

/// A plain transaction between the brokerage account and `other_account`.
fn cash(ctx: &Ctx<'_>, u: &Unrecorded, a: CashArgs) -> CommandResult<TransactionId> {
    if a.amount.is_zero() {
        return Err(invalid("enter an amount"));
    }
    let chart = Chart::load(ctx)?;
    let other = chart.resolve(&a.other_account)?;
    let currency = chart
        .get(u.account)
        .map(|x| x.commodity.clone())
        .ok_or_else(|| CommandError::NotFound("account".into()))?;
    if other.id == u.account {
        return Err(invalid("choose a category or another account"));
    }
    if other.commodity != currency {
        return Err(CommandError::Rejected(format!(
            "{} is not in {currency}; pick another account",
            chart.full_name(other.id)
        )));
    }
    let clean = |s: Option<String>| s.map(|x| x.trim().to_owned()).filter(|x| !x.is_empty());
    let split = |account: AccountId, value: Decimal| Split {
        account,
        value,
        quantity: value,
        memo: None,
        reconcile: Reconcile::New,
        fingerprint: None,
        tags: mk_core::SplitTags::default(),
    };
    let mut splits = vec![split(u.account, a.amount), split(other.id, -a.amount)];
    mk_ledger::sort_splits(&mut splits);
    let t = Transaction {
        id: TransactionId::new(),
        date: a.date,
        currency,
        payee: clean(a.payee),
        number: None,
        memo: clean(a.memo),
        status: TxnStatus::Posted,
        void_reason: None,
        reverses: None,
        opening: false,
        entered_at: now_rfc3339()?,
        splits,
    };
    validate_change(ctx, None, Some(&t))?;
    ctx.save_txn(None, &t)?;
    Ok(t.id)
}

fn answer(ctx: &Ctx<'_>, u: &Unrecorded, id: TransactionId) -> CommandResult<Value> {
    let t = ctx
        .tx
        .transaction(id)?
        .ok_or_else(|| CommandError::Integrity("recorded transaction missing".into()))?;
    let t = txn_json(&Chart::load(ctx)?, &t)?;
    Ok(json!({"row": u.row.id, "account": u.account, "transaction": t}))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinkArgs {
    /// The row, as `inv.unrecorded` gives it.
    row: String,
    /// The transaction already entered.
    txn: TransactionId,
}

fn link(ctx: &Ctx<'_>, a: LinkArgs) -> CommandResult<Value> {
    let u = find(ctx, &a.row)?;
    let t = ctx
        .tx
        .transaction(a.txn)?
        .ok_or_else(|| CommandError::NotFound(format!("transaction {}", a.txn)))?;
    if t.status != TxnStatus::Posted {
        return Err(CommandError::Rejected("that transaction is voided".into()));
    }
    if t.splits.iter().any(|s| s.fingerprint.is_some()) {
        return Err(CommandError::Rejected(
            "that transaction already came from a download".into(),
        ));
    }
    attach(ctx, &u, t.id)?;
    answer(ctx, &u, t.id)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IgnoreArgs {
    /// The row, as `inv.unrecorded` gives it.
    row: String,
    /// True hides the activity, false brings it back.
    ignored: bool,
}

fn ignore(ctx: &Ctx<'_>, a: IgnoreArgs) -> CommandResult<Value> {
    let u = find(ctx, &a.row)?;
    let id = ignored_id(u.account, &u.fingerprint);
    if is_ignored(ctx, u.account, &u.fingerprint)? != a.ignored {
        let doc = Doc {
            id: id.clone(),
            grp: Some(u.account.to_string()),
            ord: 0,
            json: json!({"account": u.account, "fingerprint": u.fingerprint,
                "kind": "inv_ignored", "date": u.row.row.date}),
        };
        ctx.save_doc(DocTable::ImportForgotten, &id, a.ignored.then_some(&doc))?;
    }
    Ok(json!({"row": a.row, "ignored": a.ignored}))
}
