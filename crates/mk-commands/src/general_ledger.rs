//! The general ledger (general-ledger.md Part B): every account's entries for a
//! period between its opening and closing balance, as data, CSV and PDF. It reads the
//! ledger and holds nothing of its own.

use std::collections::{BTreeSet, HashMap, HashSet};

use mk_core::currency::{format_amount, minor_units};
use mk_core::{AccountId, AccountType, Date, Decimal, Split, Transaction, TransactionId};
use mk_store::{SplitRow, TxnFilter};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::accounts::Chart;
use crate::dimensions::{fund_of, module_of, tag_of};
use crate::pdf::{Font, Page, Style, Writer, wrap};
use crate::reports::{Csv, Dates};
use crate::year_end::{self, RETAINED_LINE};
use crate::{CommandError, CommandResult, Ctx, Registry};

const COMMAND: &str = "report.general_ledger";
const CARRY_MEMO: &str = "Year-end carry to retained earnings";
/// The value of a tag argument that chooses splits without the tag.
const UNSET: &str = "unset";
const DIMENSIONS: [&str; 4] = ["class", "location", "fund", "project"];
const MOST_ROWS: usize = 5000;
const MOST_PDF_ROWS: usize = 10_000;

pub(crate) fn register(r: &mut Registry) {
    r.add(
        COMMAND,
        "Every account's entries for a period, with opening and closing balances",
        false,
        general_ledger,
    );
}

// ----- arguments ------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Detail {
    #[default]
    Summary,
    Full,
}

fn yes() -> bool {
    true
}

fn default_limit() -> usize {
    500
}

/// A class, location or project: a name or id (with those under it) or `unset`; or an
/// object whose `exact` leaves out the records under it.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
enum TagArg {
    Record(String),
    Exact {
        id: String,
        #[serde(default)]
        exact: bool,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Args {
    #[serde(flatten)]
    dates: Dates,
    /// Accounts to show: ids, full names or codes (default: every account).
    #[serde(default)]
    accounts: Option<Vec<String>>,
    /// Each listed account brings its sub-accounts. Default true.
    #[serde(default = "yes")]
    include_children: bool,
    /// Text found anywhere in the payee, ignoring case.
    #[serde(default)]
    payee: Option<String>,
    /// A class (name or id) with those under it, or `unset`.
    #[serde(default)]
    class: Option<TagArg>,
    /// A location (name or id) with those under it, or `unset`.
    #[serde(default)]
    location: Option<TagArg>,
    /// A project (name or id) with those under it, or `unset`.
    #[serde(default)]
    project: Option<TagArg>,
    /// A fund (name or id). Splits without a fund belong to General.
    #[serde(default)]
    fund: Option<String>,
    /// Also list accounts with a zero opening balance and no rows. Default false.
    #[serde(default)]
    include_inactive: bool,
    /// `summary` (default): figures only. `full`: with rows.
    #[serde(default)]
    detail: Detail,
    /// For `full`: rows to skip, counted across all accounts.
    #[serde(default)]
    offset: usize,
    /// For `full`: rows to return (default 500, max 5000).
    #[serde(default = "default_limit")]
    limit: usize,
}

/// Which splits a tag argument chooses.
#[derive(Debug)]
struct TagFilter {
    dim: &'static str,
    /// The records' ids; `None` for splits without the tag.
    ids: Option<BTreeSet<String>>,
}

impl TagFilter {
    fn accepts(&self, r: &SplitRow) -> bool {
        if self.dim == "fund" {
            return self
                .ids
                .as_ref()
                .is_some_and(|i| i.contains(fund_of(&r.tags)));
        }
        match (&self.ids, tag_of(&r.tags, self.dim)) {
            (None, tag) => tag.is_none(),
            (Some(ids), Some(tag)) => ids.contains(tag),
            (Some(_), None) => false,
        }
    }
}

/// Resolve one tag argument; also what was applied, for `filters`.
fn tag_filter(
    ctx: &Ctx<'_>,
    dim: &'static str,
    arg: Option<TagArg>,
) -> CommandResult<Option<(TagFilter, Value)>> {
    let (r, exact) = match arg {
        None => return Ok(None),
        Some(TagArg::Record(r)) => (r, false),
        Some(TagArg::Exact { id, exact }) => (id, exact),
    };
    let Some(r) = Some(r.trim()).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if !crate::is_module_enabled(ctx.tx, module_of(dim))? {
        return Err(CommandError::ModuleDisabled {
            command: COMMAND.into(),
            module: module_of(dim).into(),
        });
    }
    if r == UNSET && dim != "fund" {
        return Ok(Some((TagFilter { dim, ids: None }, json!(UNSET))));
    }
    let (id, name, ids) = if dim == "project" {
        let p = crate::projects::find(ctx, r)?;
        let ids = if exact {
            BTreeSet::from([p.id.clone()])
        } else {
            crate::projects::family(&crate::projects::all(ctx)?, &p)
        };
        (p.id, p.name, ids)
    } else {
        let rec = crate::dimensions::find(ctx, dim, r)?;
        let mut ids = BTreeSet::from([rec.id.clone()]);
        if dim != "fund" && !exact {
            let under = format!("{}:", rec.name.to_lowercase());
            ids.extend(
                crate::dimensions::records(ctx, dim)?
                    .into_iter()
                    .filter(|x| x.name.to_lowercase().starts_with(&under))
                    .map(|x| x.id),
            );
        }
        (rec.id, rec.name, ids)
    };
    Ok(Some((
        TagFilter {
            dim,
            ids: Some(ids),
        },
        if exact {
            json!({"id": id, "name": name, "exact": true})
        } else {
            json!({"id": id, "name": name})
        },
    )))
}

// ----- the ledger -----------------------------------------------------------------------

/// One row: an entry (a split) or a computed carry.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// Index into [`Ledger::splits`]; `None` for a carry row.
    split: Option<usize>,
    date: Date,
    /// Raw change (a debit is positive).
    change: Decimal,
    /// Raw balance after the row.
    balance: Decimal,
}

/// One account's part. Amounts are raw (a debit is positive).
#[derive(Debug)]
struct Part {
    /// `None` for the computed retained earnings line.
    id: Option<AccountId>,
    code: Option<String>,
    full_name: String,
    account_type: AccountType,
    opening: Decimal,
    closing: Decimal,
    debits: Decimal,
    credits: Decimal,
    /// The period's entries without carry rows.
    net: Decimal,
    rows: Vec<Row>,
}

struct Ledger {
    from: Date,
    to: Date,
    filters: Value,
    partial: bool,
    splits: Vec<SplitRow>,
    parts: Vec<Part>,
    debits: Decimal,
    credits: Decimal,
    left_out: usize,
    dp: u32,
}

impl Ledger {
    fn money(&self, v: Decimal) -> String {
        format_amount(v, Some(self.dp))
    }

    fn row_count(&self) -> usize {
        self.parts.iter().map(|p| p.rows.len()).sum()
    }

    /// (debit, credit) as text: one of them, or neither for a zero value.
    fn sides(&self, change: Decimal) -> (Option<String>, Option<String>) {
        if change.is_zero() {
            (None, None)
        } else if change > Decimal::ZERO {
            (Some(self.money(change)), None)
        } else {
            (None, Some(self.money(change.abs())))
        }
    }
}

/// Balances and rows as the period is walked.
struct Walk<'c> {
    chart: &'c Chart,
    holder: Option<AccountId>,
    /// Income and expense accounts in the order of `account.list`.
    restarting: Vec<AccountId>,
    /// `None` is the computed retained earnings line.
    balances: HashMap<Option<AccountId>, Decimal>,
    rows: HashMap<Option<AccountId>, Vec<Row>>,
}

impl Walk<'_> {
    fn post(
        &mut self,
        account: Option<AccountId>,
        split: Option<usize>,
        date: Date,
        change: Decimal,
    ) -> CommandResult<()> {
        let b = self.balances.entry(account).or_default();
        year_end::add(b, change)?;
        let balance = *b;
        self.rows.entry(account).or_default().push(Row {
            split,
            date,
            change,
            balance,
        });
        Ok(())
    }

    /// Bring income and expenses to zero at the fiscal year start `day`, and their net
    /// to retained earnings.
    fn carry(&mut self, day: Date) -> CommandResult<()> {
        let mut net = Decimal::ZERO;
        let mut any = false;
        for id in self.restarting.clone() {
            let b = self.balances.get(&Some(id)).copied().unwrap_or_default();
            if b.is_zero() {
                continue;
            }
            any = true;
            year_end::add(&mut net, b)?;
            self.post(Some(id), None, day, -b)?;
        }
        if any {
            self.post(self.holder, None, day, net)?;
        }
        Ok(())
    }
}

fn build(ctx: &Ctx<'_>, a: &Args) -> CommandResult<Ledger> {
    let (from, to) = crate::reports::resolve(ctx, &a.dates)?;
    let chart = Chart::load(ctx)?;
    let info = ctx.tx.info()?;
    let base: mk_core::CommodityCode = info.base_currency.parse()?;
    let mut filters = Map::new();

    // `accounts` chooses which accounts show; the others choose splits.
    let shown: Option<HashSet<AccountId>> = match a.accounts.as_deref() {
        None | Some([]) => None,
        Some(refs) => {
            let mut set = HashSet::new();
            let mut named = Vec::new();
            for r in refs {
                let id = chart.resolve(r)?.id;
                named.push(json!({"id": id, "full_name": chart.full_name(id)}));
                if a.include_children {
                    set.extend(chart.subtree(id));
                } else {
                    set.insert(id);
                }
            }
            filters.insert("accounts".into(), json!(named));
            filters.insert("include_children".into(), json!(a.include_children));
            Some(set)
        }
    };
    let payee = a.payee.as_deref().map(str::trim).filter(|p| !p.is_empty());
    let of_payee: Option<HashSet<TransactionId>> = match payee {
        None => None,
        Some(p) => {
            filters.insert("payee".into(), json!(p));
            let wanted = p.to_lowercase();
            Some(
                ctx.tx
                    .posted_payees(to)?
                    .into_iter()
                    .filter(|(_, p)| p.to_lowercase().contains(&wanted))
                    .map(|(id, _)| id)
                    .collect(),
            )
        }
    };
    let mut tags = Vec::new();
    for (dim, arg) in [
        ("class", a.class.clone()),
        ("location", a.location.clone()),
        ("fund", a.fund.clone().map(TagArg::Record)),
        ("project", a.project.clone()),
    ] {
        if let Some((f, applied)) = tag_filter(ctx, dim, arg)? {
            filters.insert(dim.into(), applied);
            tags.push(f);
        }
    }

    let mut splits = ctx.tx.posted_splits(Some(to))?;
    splits.retain(|r| {
        of_payee.as_ref().is_none_or(|s| s.contains(&r.txn_id)) && tags.iter().all(|t| t.accepts(r))
    });
    let is_shown = |id: AccountId| shown.as_ref().is_none_or(|s| s.contains(&id));
    let left_out = splits
        .iter()
        .filter(|r| r.currency != base && is_shown(r.account))
        .count();
    splits.retain(|r| r.currency == base);

    // Splits are in register order, so those before the period come first.
    let first = splits.partition_point(|r| r.date < from);
    let year_start = year_end::fiscal_year_start(ctx, from)?;
    let opening = year_end::position(&chart, splits.iter().take(first), year_start)?;
    let order = year_end::listed(&chart);
    let mut balances: HashMap<Option<AccountId>, Decimal> = opening
        .balances
        .into_iter()
        .map(|(id, v)| (Some(id), v))
        .collect();
    balances.insert(None, opening.retained_line);
    let opened = balances.clone();
    let mut walk = Walk {
        chart: &chart,
        holder: year_end::retained_holder(&chart).map(|h| h.id),
        restarting: order
            .iter()
            .flatten()
            .filter(|x| year_end::restarts(x.account_type))
            .map(|x| x.id)
            .collect(),
        balances,
        rows: HashMap::new(),
    };
    let mut starts = year_end::year_starts(ctx, from, to)?.into_iter().peekable();
    for (i, r) in splits.iter().enumerate().skip(first) {
        while let Some(s) = starts.next_if(|s| *s <= r.date) {
            walk.carry(s)?;
        }
        if walk.chart.get(r.account).is_none() {
            return Err(CommandError::Integrity(
                "split references a missing account".into(),
            ));
        }
        walk.post(Some(r.account), Some(i), r.date, r.value)?;
    }
    for s in starts {
        walk.carry(s)?;
    }

    let mut parts = Vec::new();
    let (mut debits, mut credits) = (Decimal::ZERO, Decimal::ZERO);
    for acc in &order {
        let id = acc.map(|x| x.id);
        // With accounts chosen, the computed line (no account) is not among them.
        if !id.map_or(shown.is_none(), is_shown) || acc.is_some_and(|x| x.placeholder) {
            continue;
        }
        let opening = opened.get(&id).copied().unwrap_or_default();
        let rows = walk.rows.remove(&id).unwrap_or_default();
        let active = !opening.is_zero() || !rows.is_empty();
        if !active && (id.is_none() || !a.include_inactive) {
            continue;
        }
        let mut p = Part {
            id,
            code: acc.and_then(|x| x.code.clone()),
            full_name: acc.map_or_else(|| RETAINED_LINE.to_owned(), |x| chart.full_name(x.id)),
            account_type: acc.map_or(AccountType::Equity, |x| x.account_type),
            opening,
            closing: walk.balances.get(&id).copied().unwrap_or_default(),
            debits: Decimal::ZERO,
            credits: Decimal::ZERO,
            net: Decimal::ZERO,
            rows,
        };
        for r in &p.rows {
            if r.change > Decimal::ZERO {
                year_end::add(&mut p.debits, r.change)?;
            } else {
                year_end::add(&mut p.credits, r.change.abs())?;
            }
            if r.split.is_some() {
                year_end::add(&mut p.net, r.change)?;
            }
        }
        year_end::add(&mut debits, p.debits)?;
        year_end::add(&mut credits, p.credits)?;
        parts.push(p);
    }
    let l = Ledger {
        from,
        to,
        partial: !filters.is_empty(),
        filters: Value::Object(filters),
        splits,
        parts,
        debits,
        credits,
        left_out,
        dp: minor_units(&info.base_currency),
    };
    if !l.partial && l.debits != l.credits {
        return Err(CommandError::Integrity(format!(
            "the books do not balance: debits {} and credits {} differ (this is a defect)",
            l.money(l.debits),
            l.money(l.credits)
        )));
    }
    Ok(l)
}

// ----- what an entry shows --------------------------------------------------------------

/// The transactions behind the rows, and the names of tags for modules that are on.
struct Texts {
    txns: HashMap<TransactionId, Transaction>,
    names: Vec<(&'static str, HashMap<String, String>)>,
}

/// One entry's texts.
#[derive(Default)]
struct Entry {
    txn: Option<TransactionId>,
    split: Option<String>,
    number: Option<String>,
    payee: Option<String>,
    memo: Option<String>,
    other: Value,
    /// In the order of [`Texts::names`].
    tags: Vec<Option<String>>,
}

/// More transactions than this are read in one query.
const ONE_BY_ONE: usize = 1000;

impl Texts {
    /// Read what `rows` need.
    fn read<'r>(
        ctx: &Ctx<'_>,
        l: &Ledger,
        rows: impl Iterator<Item = &'r Row>,
    ) -> CommandResult<Self> {
        let ids: HashSet<TransactionId> = rows
            .filter_map(|r| r.split.and_then(|i| l.splits.get(i)))
            .map(|s| s.txn_id)
            .collect();
        let mut txns = HashMap::new();
        if ids.len() > ONE_BY_ONE {
            for t in ctx.tx.transactions(&TxnFilter {
                accounts: None,
                from: Some(l.from),
                to: Some(l.to),
                include_voided: false,
                limit: None,
                offset: 0,
            })? {
                if ids.contains(&t.id) {
                    txns.insert(t.id, t);
                }
            }
        } else {
            for id in ids {
                if let Some(t) = ctx.tx.transaction(id)? {
                    txns.insert(id, t);
                }
            }
        }
        let mut names = Vec::new();
        for dim in DIMENSIONS {
            if !crate::is_module_enabled(ctx.tx, module_of(dim))? {
                continue;
            }
            let map = if dim == "project" {
                crate::projects::all(ctx)?
                    .into_iter()
                    .map(|p| (p.id, p.name))
                    .collect()
            } else {
                crate::dimensions::records(ctx, dim)?
                    .into_iter()
                    .map(|r| (r.id, r.name))
                    .collect()
            };
            names.push((dim, map));
        }
        Ok(Self { txns, names })
    }

    fn entry(&self, chart: &Chart, l: &Ledger, row: &Row) -> CommandResult<Entry> {
        let Some(s) = row.split.and_then(|i| l.splits.get(i)) else {
            return Ok(Entry {
                memo: Some(CARRY_MEMO.into()),
                tags: vec![None; self.names.len()],
                ..Entry::default()
            });
        };
        let missing = || CommandError::Integrity("split references a missing transaction".into());
        let t = self.txns.get(&s.txn_id).ok_or_else(missing)?;
        let own: &Split = t.splits.get(s.index).ok_or_else(missing)?;
        // As in account.register: the lines in other accounts.
        let others: Vec<AccountId> = t
            .splits
            .iter()
            .map(|x| x.account)
            .filter(|x| *x != s.account)
            .collect();
        let other = match others.as_slice() {
            [] => json!({"kind": "none"}),
            [o] => json!({"kind": "account", "account": o, "full_name": chart.full_name(*o)}),
            many => json!({"kind": "split", "count": many.len()}),
        };
        let tags = self
            .names
            .iter()
            .map(|(dim, names)| {
                let id = if *dim == "fund" {
                    Some(fund_of(&s.tags))
                } else {
                    tag_of(&s.tags, dim)
                };
                id.and_then(|id| names.get(id).cloned())
            })
            .collect();
        Ok(Entry {
            txn: Some(s.txn_id),
            split: Some(format!("{}:{}", s.txn_id, s.index)),
            number: t.number.clone(),
            payee: t.payee.clone(),
            memo: own
                .memo
                .clone()
                .filter(|m| !m.trim().is_empty())
                .or_else(|| t.memo.clone()),
            other,
            tags,
        })
    }
}

/// The other side as one text: an account's name or "Split (n)".
fn other_text(other: &Value) -> String {
    match other.get("kind").and_then(Value::as_str) {
        Some("account") => other
            .get("full_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        Some("split") => format!(
            "Split ({})",
            other.get("count").and_then(Value::as_u64).unwrap_or(0)
        ),
        _ => String::new(),
    }
}

// ----- the command ----------------------------------------------------------------------

fn general_ledger(ctx: &Ctx<'_>, a: Args) -> CommandResult<Value> {
    if a.limit > MOST_ROWS {
        return Err(CommandError::InvalidArgs(format!(
            "limit is at most {MOST_ROWS}"
        )));
    }
    let l = build(ctx, &a)?;
    let mut accounts = Vec::new();
    if a.detail == Detail::Summary {
        accounts.extend(l.parts.iter().map(|p| part_json(&l, p)));
    } else {
        // The page's rows, counted across all accounts.
        let mut skip = a.offset;
        let mut left = a.limit;
        let mut page: Vec<(&Part, &[Row])> = Vec::new();
        for p in &l.parts {
            let start = skip.min(p.rows.len());
            skip = skip.saturating_sub(p.rows.len());
            let end = start.saturating_add(left).min(p.rows.len());
            let rows = p.rows.get(start..end).unwrap_or(&[]);
            left = left.saturating_sub(rows.len());
            if !rows.is_empty() {
                page.push((p, rows));
            }
        }
        let texts = Texts::read(ctx, &l, page.iter().flat_map(|(_, r)| r.iter()))?;
        let chart = Chart::load(ctx)?;
        for (p, rows) in page {
            let mut v = part_json(&l, p);
            let rows = rows
                .iter()
                .map(|r| row_json(&chart, &l, p, &texts, r))
                .collect::<CommandResult<Vec<Value>>>()?;
            if let Some(o) = v.as_object_mut() {
                o.insert("rows".into(), json!(rows));
            }
            accounts.push(v);
        }
    }
    Ok(json!({
        "from": l.from,
        "to": l.to,
        "filters": l.filters,
        "partial": l.partial,
        "total_rows": l.row_count(),
        "total_debit": l.money(l.debits),
        "total_credit": l.money(l.credits),
        "foreign_currency_splits_excluded": l.left_out,
        "accounts": accounts,
    }))
}

fn part_json(l: &Ledger, p: &Part) -> Value {
    let shown = |v: Decimal| l.money(p.account_type.display(v));
    json!({
        "account": p.id,
        "code": p.code,
        "full_name": p.full_name,
        "type": p.account_type,
        "computed": p.id.is_none(),
        "opening_balance": shown(p.opening),
        "total_debit": l.money(p.debits),
        "total_credit": l.money(p.credits),
        "closing_balance": shown(p.closing),
        "net_change": shown(p.net),
        "row_count": p.rows.len(),
    })
}

fn row_json(chart: &Chart, l: &Ledger, p: &Part, texts: &Texts, r: &Row) -> CommandResult<Value> {
    let e = texts.entry(chart, l, r)?;
    let (debit, credit) = l.sides(r.change);
    let mut v = json!({
        "kind": if r.split.is_some() { "entry" } else { "carry" },
        "txn": e.txn,
        "split": e.split,
        "date": r.date,
        "number": e.number,
        "payee": e.payee,
        "memo": e.memo,
        "other": e.other,
        "debit": debit,
        "credit": credit,
        "balance": l.money(p.account_type.display(r.balance)),
    });
    if let Some(o) = v.as_object_mut() {
        for ((dim, _), name) in texts.names.iter().zip(e.tags) {
            o.insert((*dim).into(), json!(name));
        }
    }
    Ok(v)
}

// ----- CSV ------------------------------------------------------------------------------

fn title(dim: &str) -> &'static str {
    match dim {
        "class" => "Class",
        "location" => "Location",
        "fund" => "Fund",
        _ => "Project",
    }
}

/// `report.export` as CSV: the ledger's dates (for the file name) and the content.
/// Every row is written, whatever `detail`, `offset` and `limit` say.
pub(crate) fn export_csv(ctx: &Ctx<'_>, args: Value) -> CommandResult<(Value, String)> {
    let l = build(ctx, &crate::parse_args(args)?)?;
    let chart = Chart::load(ctx)?;
    let texts = Texts::read(ctx, &l, l.parts.iter().flat_map(|p| p.rows.iter()))?;
    let mut header: Vec<String> = [
        "Type",
        "Account number",
        "Account",
        "Date",
        "Number",
        "Payee",
        "Memo",
        "Other account",
        "Debit",
        "Credit",
        "Balance",
    ]
    .iter()
    .map(|h| (*h).to_owned())
    .collect();
    header.extend(texts.names.iter().map(|(d, _)| title(d).to_owned()));
    let mut c = Csv::new(&header);
    for p in &l.parts {
        let start = |kind: &str, date: Date| {
            vec![
                kind.to_owned(),
                p.code.clone().unwrap_or_default(),
                p.full_name.clone(),
                date.to_string(),
            ]
        };
        let balance = |v: Decimal| l.money(p.account_type.display(v));
        let edge = |kind: &str, date: Date, v: Decimal| {
            let mut cells = start(kind, date);
            cells.extend(vec![String::new(); 6]);
            cells.push(balance(v));
            cells
        };
        c.row(&edge("Opening", l.from, p.opening));
        for r in &p.rows {
            let e = texts.entry(&chart, &l, r)?;
            let (debit, credit) = l.sides(r.change);
            let kind = if r.split.is_some() { "Entry" } else { "Carry" };
            let mut cells = start(kind, r.date);
            cells.extend([
                e.number.unwrap_or_default(),
                e.payee.unwrap_or_default(),
                e.memo.unwrap_or_default(),
                other_text(&e.other),
                debit.unwrap_or_default(),
                credit.unwrap_or_default(),
                balance(r.balance),
            ]);
            cells.extend(e.tags.into_iter().map(Option::unwrap_or_default));
            c.row(&cells);
        }
        c.row(&edge("Closing", l.to, p.closing));
    }
    let mut total = vec!["Total".to_owned()];
    total.extend(vec![String::new(); 7]);
    total.push(l.money(l.debits));
    total.push(l.money(l.credits));
    c.row(&total);
    Ok((json!({"from": l.from, "to": l.to}), c.out))
}

// ----- PDF ------------------------------------------------------------------------------

// Letter, turned on its side; points.
const W: i64 = 792;
const H: i64 = 612;
const MARGIN: i64 = 40;
const RIGHT: i64 = W - MARGIN;
const SIZE: i64 = 8;
const LEAD: i64 = 11;
/// Left edge and width of Date, Number, Payee, Memo and Other account.
const TEXTS: [(i64, i64, &str); 5] = [
    (MARGIN, 52, "Date"),
    (92, 48, "Number"),
    (140, 126, "Payee"),
    (266, 126, "Memo"),
    (392, 126, "Other account"),
];
/// Right edge of Debit, Credit and Balance.
const AMOUNTS: [(i64, &str); 3] = [(592, "Debit"), (670, "Credit"), (RIGHT, "Balance")];

struct Paper {
    done: Vec<Page>,
    cur: Page,
    y: i64,
    wr: Writer,
}

impl Paper {
    fn text(&mut self, x: i64, f: Font, size: i64, s: &str) {
        let bytes = self.wr.encode(s);
        self.cur.text(x, self.y, f, size, &bytes);
    }

    fn right(&mut self, x: i64, f: Font, size: i64, s: &str) {
        let bytes = self.wr.encode(s);
        self.cur.right(x, self.y, f, size, &bytes);
    }

    /// Text over as many lines as it needs.
    fn lines(&mut self, f: Font, size: i64, s: &str) {
        for line in wrap(&self.wr.encode(s), f, size, RIGHT - MARGIN) {
            self.cur.text(MARGIN, self.y, f, size, &line);
            self.y -= size + 3;
        }
    }

    fn heads(&mut self) {
        for (x, _, t) in TEXTS {
            self.text(x, Font::Bold, SIZE, t);
        }
        for (x, t) in AMOUNTS {
            self.right(x, Font::Bold, SIZE, t);
        }
        self.cur.rule(MARGIN, RIGHT, self.y - 4);
        self.y -= LEAD + 5;
    }

    /// Room for `height` points, on a new page if this one is full; an account that
    /// continues there has its name repeated at the top.
    fn need(&mut self, height: i64, account: Option<&str>) {
        if self.y - height >= MARGIN + 10 {
            return;
        }
        let full = std::mem::replace(&mut self.cur, Page { ops: Vec::new() });
        self.done.push(full);
        self.y = H - MARGIN - 10;
        self.heads();
        if let Some(a) = account {
            self.text(MARGIN, Font::Bold, SIZE + 1, &format!("{a} (continued)"));
            self.y -= LEAD + 2;
        }
    }
}

/// The filters in words, for the PDF's heading.
fn filter_words(filters: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    if let Some(list) = filters.get("accounts").and_then(Value::as_array) {
        let names: Vec<String> = list.iter().filter_map(|a| text(a, "full_name")).collect();
        let alone = filters.get("include_children") == Some(&json!(false));
        out.push(format!(
            "Accounts: {}{}",
            names.join(", "),
            if alone { " (without sub-accounts)" } else { "" }
        ));
    }
    if let Some(p) = text(filters, "payee") {
        out.push(format!("Payee contains: {p}"));
    }
    for dim in DIMENSIONS {
        if let Some(v) = filters.get(dim) {
            let name = text(v, "name").unwrap_or_else(|| "Not set".into());
            out.push(format!("{}: {name}", title(dim)));
        }
    }
    out
}

/// `report.export` as PDF.
pub(crate) fn export_pdf(ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
    let l = build(ctx, &crate::parse_args(args)?)?;
    let count = l.row_count();
    if count > MOST_PDF_ROWS {
        return Err(CommandError::Rejected(format!(
            "This ledger has {} entries, too many for a PDF. Choose a shorter period or \
             fewer accounts, or export CSV.",
            crate::sales::group(&count.to_string())
        )));
    }
    let chart = Chart::load(ctx)?;
    let texts = Texts::read(ctx, &l, l.parts.iter().flat_map(|p| p.rows.iter()))?;
    let group = |v: Decimal| crate::sales::group(&l.money(v));
    let mut d = Paper {
        done: Vec::new(),
        cur: Page { ops: Vec::new() },
        y: H - MARGIN - 14,
        wr: Writer {
            replaced: Vec::new(),
        },
    };
    d.text(MARGIN, Font::Bold, 12, &ctx.tx.info()?.name);
    d.right(RIGHT, Font::Bold, 18, "General ledger");
    d.y -= 20;
    d.lines(Font::Regular, 10, &format!("{} to {}", l.from, l.to));
    let words = filter_words(&l.filters);
    if !words.is_empty() {
        d.lines(Font::Regular, SIZE, &words.join("; "));
        d.lines(
            Font::Regular,
            SIZE,
            "Filtered: balances and totals cover only the entries shown.",
        );
    }
    if l.left_out > 0 {
        d.lines(
            Font::Regular,
            SIZE,
            &format!("Entries in other currencies, not included: {}", l.left_out),
        );
    }
    d.y -= 8;
    d.heads();
    if l.parts.is_empty() {
        d.lines(Font::Regular, SIZE, "No entries for these choices.");
    }
    for p in &l.parts {
        let name = match &p.code {
            Some(c) => format!("{c}  {}", p.full_name),
            None => p.full_name.clone(),
        };
        let balance = |v: Decimal| group(p.account_type.display(v));
        // The name, the opening balance and a first row stay together.
        d.need(LEAD * 4, None);
        d.text(MARGIN, Font::Bold, SIZE + 1, &name);
        d.y -= LEAD + 2;
        d.text(140, Font::Regular, SIZE, "Opening balance");
        d.right(RIGHT, Font::Regular, SIZE, &balance(p.opening));
        d.y -= LEAD;
        for r in &p.rows {
            let e = texts.entry(&chart, &l, r)?;
            let cells: Vec<Vec<Vec<u8>>> = [
                r.date.to_string(),
                e.number.unwrap_or_default(),
                e.payee.unwrap_or_default(),
                e.memo.unwrap_or_default(),
                other_text(&e.other),
            ]
            .iter()
            .zip(TEXTS)
            .map(|(t, (_, w, _))| wrap(&d.wr.encode(t), Font::Regular, SIZE, w - 6))
            .collect();
            let tall = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let height = i64::try_from(tall).unwrap_or(1) * LEAD;
            d.need(height, Some(&name));
            for (cell, (x, _, _)) in cells.iter().zip(TEXTS) {
                for (y, line) in (0_i64..).zip(cell) {
                    d.cur.text(x, d.y - y * LEAD, Font::Regular, SIZE, line);
                }
            }
            let (debit, credit) = l.sides(r.change);
            let amounts = [
                debit.map(|v| crate::sales::group(&v)).unwrap_or_default(),
                credit.map(|v| crate::sales::group(&v)).unwrap_or_default(),
                balance(r.balance),
            ];
            for (t, (x, _)) in amounts.iter().zip(AMOUNTS) {
                d.right(x, Font::Regular, SIZE, t);
            }
            d.y -= height;
        }
        d.need(LEAD * 2, Some(&name));
        d.text(140, Font::Bold, SIZE, "Totals and closing balance");
        for (v, (x, _)) in [group(p.debits), group(p.credits), balance(p.closing)]
            .iter()
            .zip(AMOUNTS)
        {
            d.right(x, Font::Bold, SIZE, v);
        }
        d.cur.rule(MARGIN, RIGHT, d.y - 4);
        d.y -= LEAD + 8;
    }
    d.need(LEAD, None);
    d.text(MARGIN, Font::Bold, SIZE + 1, "Total");
    for (v, (x, _)) in [group(l.debits), group(l.credits)].iter().zip(AMOUNTS) {
        d.right(x, Font::Bold, SIZE, v);
    }
    let Paper {
        mut done, cur, wr, ..
    } = d;
    done.push(cur);
    let pages = done.len();
    for (i, p) in done.iter_mut().enumerate() {
        let t = format!("Page {} of {pages}", i + 1);
        p.right(RIGHT, MARGIN - 18, Font::Regular, SIZE, t.as_bytes());
    }
    let bytes = crate::pdf::assemble(&done, W, H, &Style::default());
    Ok(crate::sales::pdf_answer(
        &format!("general-ledger-{}-to-{}", l.from, l.to),
        bytes,
        &wr.replaced,
    ))
}
