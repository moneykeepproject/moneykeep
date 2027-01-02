//! Saved transactions (spec: saved-transactions.md): transactions the user keeps to fill
//! in new ones from. Each is one record in the book's own settings, as dashboards are,
//! so the book's format doesn't change and an older version ignores them. Saving posts
//! nothing; a transaction is only ever made by `txn.create`'s own function.

use mk_core::currency::{decimal_places, format_amount, grouped, minor_units};
use mk_core::{
    AccountId, AccountSubtype, AccountType, CommodityCode, Date, Decimal, Transaction,
    TransactionId, TxnStatus,
};
use mk_import::split_amount;
use mk_ledger::{MAX_MEMO_LEN, MAX_PAYEE_LEN, canonical_amount};
use mk_store::today_utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::accounts::{Chart, Patch};
use crate::book_profile::MODULE;
use crate::builtin::NoArgs;
use crate::dimensions::{self, module_of, tag_names};
use crate::projects;
use crate::txns::{self, SplitInput, TxnInput};
use crate::{CommandError, CommandResult, Ctx, Registry, is_module_enabled, parse_args};

/// Setting key prefix of a stored saved transaction (`saved_txn.<id>`).
pub(crate) const PREFIX: &str = "saved_txn.";
const MAX_NAME: usize = 60;
const MAX_LINES: usize = 100;
const MAX_SAVED: usize = 500;
/// The code of "Enter the total.": everything else about the saved transaction is right,
/// so a front end can show its lines and wait for the amount.
const NEEDS_TOTAL: &str = "needs_total";
const UNREADABLE: &str = "Can't be read";

pub(crate) fn register(r: &mut Registry) {
    r.add(
        "saved_txn.create",
        "Save a transaction to fill in new ones from (posts nothing)",
        true,
        create,
    );
    r.add(
        "saved_txn.update",
        "Change a saved transaction; transactions already entered stay as they are",
        true,
        update,
    );
    r.add(
        "saved_txn.delete",
        "Delete a saved transaction; transactions already entered stay",
        true,
        delete,
    );
    r.add(
        "saved_txn.list",
        "List saved transactions by name, with what stops one from being used",
        false,
        list,
    );
    r.add(
        "saved_txn.get",
        "Get one saved transaction by id or name",
        false,
        get,
    );
    r.add(
        "saved_txn.fill",
        "The arguments of txn.create for a new transaction from a saved one, without saving it",
        false,
        fill,
    );
    r.add(
        "saved_txn.enter",
        "Enter a new transaction from a saved one",
        true,
        enter,
    );
    r.add(
        "saved_txn.from_txn",
        "Save a copy of an existing transaction to fill in new ones from",
        true,
        from_txn,
    );
    r.add(
        "saved_txn.can_save",
        "Which of these transactions saved_txn.from_txn accepts (for menus)",
        false,
        can_save,
    );
}

/// A refusal shown as it is, without the "invalid arguments" in front.
fn refused(message: impl Into<String>) -> CommandError {
    CommandError::Coded {
        code: "invalid_args",
        message: message.into(),
    }
}

fn rejected(message: impl Into<String>) -> CommandError {
    CommandError::Rejected(message.into())
}

fn overflow() -> CommandError {
    rejected("arithmetic overflow")
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

// ----- stored form ---------------------------------------------------------------------

/// Which way the money goes, as seen from the money account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Direction {
    #[default]
    Out,
    In,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Amounts {
    /// Every line has its amount.
    Fixed,
    /// The total is typed and divided by percent.
    Percent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Line {
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// "" means no fund, even where the project has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fund: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<Decimal>,
    /// Fields of a newer version, kept unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedTxn {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payee: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<String>,
    /// The money account; none: any account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default)]
    pub direction: Direction,
    pub amounts: Amounts,
    /// `percent` only: the usual total.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<Decimal>,
    pub lines: Vec<Line>,
    #[serde(default = "yes")]
    pub suggest: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn yes() -> bool {
    true
}

impl SavedTxn {
    /// Whether every line has the number its kind needs.
    fn whole(&self) -> bool {
        !self.lines.is_empty()
            && self.lines.iter().all(|l| match self.amounts {
                Amounts::Fixed => l.amount.is_some(),
                Amounts::Percent => l.percent.is_some(),
            })
    }

    /// The sum of fixed lines, or the usual total of percent ones.
    fn total(&self) -> CommandResult<Option<Decimal>> {
        match self.amounts {
            Amounts::Percent => Ok(self.total),
            Amounts::Fixed => sum(self.lines.iter().filter_map(|l| l.amount)).map(Some),
        }
    }
}

fn sum(of: impl Iterator<Item = Decimal>) -> CommandResult<Decimal> {
    of.into_iter()
        .try_fold(Decimal::ZERO, |a, d| a.checked_add(d).ok_or_else(overflow))
}

/// A record of the book: one this version can read, or the id of one it can't.
enum Record {
    Saved(Box<SavedTxn>),
    Unreadable(String),
}

fn records(ctx: &Ctx<'_>) -> CommandResult<Vec<Record>> {
    Ok(ctx
        .tx
        .all_settings()?
        .into_iter()
        .filter(|(module, _, _)| module == MODULE)
        .filter_map(|(_, key, value)| {
            let id = key.strip_prefix(PREFIX)?.to_owned();
            Some(match serde_json::from_value::<SavedTxn>(value) {
                Ok(mut s) if s.whole() => {
                    s.id = id;
                    Record::Saved(Box::new(s))
                }
                _ => Record::Unreadable(id),
            })
        })
        .collect())
}

/// The readable ones, by name.
pub(crate) fn load_all(ctx: &Ctx<'_>) -> CommandResult<Vec<SavedTxn>> {
    let mut v: Vec<SavedTxn> = records(ctx)?
        .into_iter()
        .filter_map(|r| match r {
            Record::Saved(s) => Some(*s),
            Record::Unreadable(_) => None,
        })
        .collect();
    v.sort_by_cached_key(|s| (s.name.to_lowercase(), s.id.clone()));
    Ok(v)
}

/// One by id, else by name. One that can't be read has only its id.
fn find_record(ctx: &Ctx<'_>, reference: &str) -> CommandResult<Record> {
    let r = reference.trim();
    let all = records(ctx)?;
    let lower = r.to_lowercase();
    let at = all
        .iter()
        .position(|x| match x {
            Record::Saved(s) => s.id == r,
            Record::Unreadable(id) => id == r,
        })
        .or_else(|| {
            all.iter()
                .position(|x| matches!(x, Record::Saved(s) if s.name.to_lowercase() == lower))
        });
    at.and_then(|i| all.into_iter().nth(i))
        .ok_or_else(|| CommandError::NotFound(format!("no saved transaction {reference:?}")))
}

fn find(ctx: &Ctx<'_>, reference: &str) -> CommandResult<SavedTxn> {
    match find_record(ctx, reference)? {
        Record::Saved(s) => Ok(*s),
        Record::Unreadable(_) => Err(rejected(
            "This saved transaction can't be read. It can only be deleted.",
        )),
    }
}

fn store(ctx: &Ctx<'_>, s: &SavedTxn) -> CommandResult<()> {
    ctx.save_setting(
        MODULE,
        &format!("{PREFIX}{}", s.id),
        Some(&serde_json::to_value(s)?),
    )
}

/// How many saved transactions name this class, location, fund or project.
pub(crate) fn uses_tag(ctx: &Ctx<'_>, id: &str) -> CommandResult<usize> {
    let needle = format!("\"{id}\"");
    Ok(ctx
        .tx
        .all_settings()?
        .iter()
        .filter(|(module, key, value)| {
            module == MODULE && key.starts_with(PREFIX) && value.to_string().contains(&needle)
        })
        .count())
}

// ----- what an account can be used for ---------------------------------------------------

/// The accounts a saved transaction can't touch, and the currency it is in.
struct Rules<'a> {
    chart: &'a Chart,
    receivable: Option<AccountId>,
    payable: Option<AccountId>,
}

impl<'a> Rules<'a> {
    fn load(ctx: &Ctx<'_>, chart: &'a Chart) -> CommandResult<Self> {
        Ok(Self {
            chart,
            receivable: crate::sales::receivable_id(ctx)?,
            payable: crate::purchases::payable_id(ctx)?,
        })
    }

    fn stored(&self, id: &str) -> Option<&'a mk_core::Account> {
        id.parse().ok().and_then(|id| self.chart.get(id))
    }

    /// Why an account can't take a split here, if it can't.
    fn unusable(&self, a: &mk_core::Account) -> Option<String> {
        let name = self.chart.full_name(a.id);
        if a.archived {
            Some(format!("{name} is archived."))
        } else if a.placeholder {
            Some(format!("{name} is a placeholder."))
        } else if a.subtype == AccountSubtype::Security {
            Some(format!("{name} is a security."))
        } else if Some(a.id) == self.receivable {
            Some(format!("{name} belongs to invoices."))
        } else if Some(a.id) == self.payable {
            Some(format!("{name} belongs to bills."))
        } else {
            None
        }
    }

    fn money_problem(&self, a: &mk_core::Account) -> Option<String> {
        let name = || self.chart.full_name(a.id);
        if matches!(a.account_type, AccountType::Asset | AccountType::Liability) {
            self.unusable(a)
        } else {
            Some(format!("{} is not an asset or a liability.", name()))
        }
    }

    /// Why line `n` can't be used with this money account and currency.
    fn line_problem(
        &self,
        n: usize,
        line: &Line,
        money: Option<AccountId>,
        currency: &CommodityCode,
    ) -> Option<String> {
        let Some(a) = self.stored(&line.account) else {
            return Some(format!("Line {n}: its category no longer exists."));
        };
        let why = self.unusable(a).or_else(|| {
            let name = self.chart.full_name(a.id);
            if Some(a.id) == money {
                Some(format!("{name} is the account itself."))
            } else if a.commodity != *currency {
                Some(format!("{name} is in {}, not {currency}.", a.commodity))
            } else {
                None
            }
        })?;
        Some(format!("Line {n}: {why}"))
    }
}

fn base_currency(ctx: &Ctx<'_>) -> CommandResult<CommodityCode> {
    Ok(ctx.tx.info()?.base_currency.parse()?)
}

/// What stops a saved transaction from being used as it is.
fn problems(ctx: &Ctx<'_>, rules: &Rules<'_>, s: &SavedTxn) -> CommandResult<Vec<String>> {
    let mut out = Vec::new();
    let mut currency = base_currency(ctx)?;
    let mut money = None;
    if let Some(id) = &s.account {
        match rules.stored(id) {
            Some(a) => {
                out.extend(rules.money_problem(a));
                currency = a.commodity.clone();
                money = Some(a.id);
            }
            None => out.push("Its account no longer exists.".to_owned()),
        }
    }
    for (i, l) in s.lines.iter().enumerate() {
        out.extend(rules.line_problem(i + 1, l, money, &currency));
    }
    Ok(out)
}

// ----- saving --------------------------------------------------------------------------

/// A line as it is given: accounts and tags by id or name.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LineInput {
    /// Account id, full name or code.
    account: String,
    #[serde(default)]
    memo: Option<String>,
    /// Class (id or name).
    #[serde(default)]
    class: Option<String>,
    /// Location (id or name).
    #[serde(default)]
    location: Option<String>,
    /// Fund (id or name; "" for none, even where the project has one).
    #[serde(default)]
    fund: Option<String>,
    /// Project (id or name).
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    billable: Option<bool>,
    /// `fixed`: the amount in the saved transaction's direction, not zero; a line may be
    /// negative.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    amount: Option<Decimal>,
    /// `percent`: above 0; all lines add up to exactly 100.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    percent: Option<Decimal>,
}

impl From<LineInput> for Line {
    fn from(l: LineInput) -> Self {
        Self {
            account: l.account,
            memo: l.memo,
            class: l.class,
            location: l.location,
            fund: l.fund,
            project: l.project,
            billable: l.billable,
            amount: l.amount,
            percent: l.percent,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    /// 1–60 characters, unique; defaults to the payee.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    payee: Option<String>,
    #[serde(default)]
    memo: Option<String>,
    /// The money account (an asset or liability: id, full name or code). Leave out for
    /// any account.
    #[serde(default)]
    account: Option<String>,
    /// `out` (default) or `in`, as seen from the money account.
    #[serde(default)]
    direction: Direction,
    /// `fixed` (every line has an amount) or `percent` (a typed total is divided).
    amounts: Amounts,
    /// `percent` only: the usual total, above zero.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    total: Option<Decimal>,
    /// 1–100 lines: everything except the money account's own split.
    lines: Vec<LineInput>,
    /// Offer it when its payee is typed (default true).
    #[serde(default = "yes")]
    suggest: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    /// The saved transaction to change: id or name.
    saved_txn: String,
    #[serde(default)]
    name: Option<String>,
    /// null or "" removes it.
    #[serde(default)]
    payee: Patch<String>,
    /// null or "" removes it.
    #[serde(default)]
    memo: Patch<String>,
    /// null or "": any account.
    #[serde(default)]
    account: Patch<String>,
    #[serde(default)]
    direction: Option<Direction>,
    #[serde(default)]
    amounts: Option<Amounts>,
    /// null removes the usual total.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    total: Patch<Decimal>,
    /// The complete new list of lines.
    #[serde(default)]
    lines: Option<Vec<LineInput>>,
    #[serde(default)]
    suggest: Option<bool>,
}

fn new_id() -> String {
    format!("svt_{}", mk_core::Id::<()>::new())
}

/// The payee, as long as a name may be.
fn name_from(payee: Option<&str>) -> String {
    let cut: String = payee.unwrap_or_default().chars().take(MAX_NAME).collect();
    cut.trim_end().to_owned()
}

fn taken(all: &[SavedTxn], name: &str, except: &str) -> bool {
    let lower = name.to_lowercase();
    all.iter()
        .any(|s| s.id != except && s.name.to_lowercase() == lower)
}

/// A tag to keep: the id of an existing record. A module that is off hides its tags and
/// doesn't forbid keeping them.
fn tag_id(ctx: &Ctx<'_>, n: usize, dim: &str, given: &str) -> CommandResult<String> {
    let found = if dim == "project" {
        projects::find(ctx, given).map(|p| p.id)
    } else {
        dimensions::find(ctx, dim, given).map(|r| r.id)
    };
    found.map_err(|e| match e {
        CommandError::NotFound(_) => refused(format!("Line {n}: there is no {dim} {given:?}.")),
        e => e,
    })
}

fn check_places(what: &str, d: Decimal, currency: &CommodityCode) -> CommandResult<()> {
    let dp = minor_units(currency.as_str());
    if decimal_places(d) > dp {
        return Err(refused(format!(
            "{what} {d} has more than {dp} decimal places for {currency}."
        )));
    }
    Ok(())
}

/// Every rule for saving except the name's; ids are stored for names.
fn check(ctx: &Ctx<'_>, rules: &Rules<'_>, s: &mut SavedTxn) -> CommandResult<()> {
    s.payee = clean(s.payee.take());
    s.memo = clean(s.memo.take());
    s.account = clean(s.account.take());
    for (what, text, max) in [
        ("The payee", &s.payee, MAX_PAYEE_LEN),
        ("The memo", &s.memo, MAX_MEMO_LEN),
    ] {
        if text.as_ref().is_some_and(|t| t.chars().count() > max) {
            return Err(refused(format!("{what} can be at most {max} characters.")));
        }
    }
    let chart = rules.chart;
    let mut currency = base_currency(ctx)?;
    let mut money = None;
    if let Some(r) = &s.account {
        let a = chart
            .resolve(r)
            .map_err(|_| refused(format!("There is no account {r:?}.")))?;
        if let Some(why) = rules.money_problem(a) {
            return Err(refused(format!("Account: {why}")));
        }
        currency = a.commodity.clone();
        money = Some(a.id);
        s.account = Some(a.id.to_string());
    }
    if s.lines.is_empty() {
        return Err(refused("Add at least one line."));
    }
    if s.lines.len() > MAX_LINES {
        return Err(refused(format!("There can be at most {MAX_LINES} lines.")));
    }
    for (i, l) in s.lines.iter_mut().enumerate() {
        let n = i + 1;
        // A stored id whose account is gone keeps its own message.
        if l.account.trim().parse::<AccountId>().is_err() {
            l.account = chart
                .resolve(&l.account)
                .map_err(|_| {
                    refused(if l.account.trim().is_empty() {
                        format!("Line {n}: choose a category.")
                    } else {
                        format!("Line {n}: there is no account {:?}.", l.account.trim())
                    })
                })?
                .id
                .to_string();
        }
        l.account = l.account.trim().to_owned();
        if let Some(why) = rules.line_problem(n, l, money, &currency) {
            return Err(refused(why));
        }
        l.memo = clean(l.memo.take());
        if l.memo
            .as_ref()
            .is_some_and(|m| m.chars().count() > MAX_MEMO_LEN)
        {
            return Err(refused(format!(
                "Line {n}: a memo can be at most {MAX_MEMO_LEN} characters."
            )));
        }
        for (dim, tag) in [
            ("class", &mut l.class),
            ("location", &mut l.location),
            ("project", &mut l.project),
        ] {
            *tag = clean(tag.take())
                .map(|t| tag_id(ctx, n, dim, &t))
                .transpose()?;
        }
        if let Some(f) = l.fund.take() {
            l.fund = match clean(Some(f)) {
                Some(f) => Some(tag_id(ctx, n, "fund", &f)?),
                // Only a project would bring a fund of its own.
                None => l.project.is_some().then(String::new),
            };
        }
        if l.project.is_none() {
            l.billable = None;
        }
    }
    check_numbers(s, &currency)
}

fn check_numbers(s: &mut SavedTxn, currency: &CommodityCode) -> CommandResult<()> {
    let dp = minor_units(currency.as_str());
    match s.amounts {
        Amounts::Fixed => {
            if s.total.is_some() {
                return Err(refused(
                    "With the same amounts each time, the total is the sum of the lines.",
                ));
            }
            for (i, l) in s.lines.iter_mut().enumerate() {
                let n = i + 1;
                if l.percent.is_some() {
                    return Err(refused(format!("Line {n}: give an amount, not a percent.")));
                }
                let a = l
                    .amount
                    .filter(|a| !a.is_zero())
                    .ok_or_else(|| refused(format!("Line {n}: enter an amount.")))?;
                check_places(&format!("Line {n}:"), a, currency)?;
                l.amount = Some(canonical_amount(a, dp));
            }
            let total = s.total()?.unwrap_or_default();
            if total <= Decimal::ZERO {
                return Err(refused("The lines must add up to more than zero."));
            }
        }
        Amounts::Percent => {
            for (i, l) in s.lines.iter_mut().enumerate() {
                let n = i + 1;
                if l.amount.is_some() {
                    return Err(refused(format!("Line {n}: give a percent, not an amount.")));
                }
                let p = l
                    .percent
                    .filter(|p| *p > Decimal::ZERO)
                    .ok_or_else(|| refused(format!("Line {n}: enter a percent above 0.")))?;
                l.percent = Some(p.normalize());
            }
            let percent = sum(s.lines.iter().filter_map(|l| l.percent))?;
            if percent != Decimal::ONE_HUNDRED {
                return Err(refused(format!(
                    "The percents add up to {}, not 100.",
                    percent.normalize()
                )));
            }
            if let Some(t) = s.total {
                if t <= Decimal::ZERO {
                    return Err(refused("The usual total must be above zero."));
                }
                check_places("The usual total", t, currency)?;
                s.total = Some(canonical_amount(t, dp));
            }
        }
    }
    Ok(())
}

fn check_name(ctx: &Ctx<'_>, s: &mut SavedTxn) -> CommandResult<()> {
    let name = mk_core::text::clean(&s.name, usize::MAX).text;
    s.name = name.trim().to_owned();
    if s.name.is_empty() {
        s.name = name_from(s.payee.as_deref());
    }
    if s.name.is_empty() {
        return Err(refused("Give it a name."));
    }
    if s.name.chars().count() > MAX_NAME {
        return Err(refused(format!(
            "A name can be at most {MAX_NAME} characters."
        )));
    }
    if taken(&load_all(ctx)?, &s.name, &s.id) {
        return Err(refused(format!(
            "There is already a saved transaction named {}.",
            s.name
        )));
    }
    Ok(())
}

/// Save a new one.
fn insert(ctx: &Ctx<'_>, mut s: SavedTxn) -> CommandResult<Value> {
    if records(ctx)?.len() >= MAX_SAVED {
        return Err(refused(format!(
            "A book can have at most {MAX_SAVED} saved transactions."
        )));
    }
    let chart = Chart::load(ctx)?;
    let rules = Rules::load(ctx, &chart)?;
    check(ctx, &rules, &mut s)?;
    check_name(ctx, &mut s)?;
    store(ctx, &s)?;
    saved_json(ctx, &rules, &s)
}

fn create(ctx: &Ctx<'_>, a: CreateArgs) -> CommandResult<Value> {
    insert(
        ctx,
        SavedTxn {
            id: new_id(),
            name: a.name.unwrap_or_default(),
            payee: a.payee,
            memo: a.memo,
            account: a.account,
            direction: a.direction,
            amounts: a.amounts,
            total: a.total,
            lines: a.lines.into_iter().map(Line::from).collect(),
            suggest: a.suggest,
            extra: Map::new(),
        },
    )
}

/// New lines keep what a newer version stored on the old line of the same account.
fn keep_extra(ctx: &Ctx<'_>, old: &[Line], new: &mut [Line]) -> CommandResult<()> {
    if old.iter().all(|l| l.extra.is_empty()) {
        return Ok(());
    }
    let chart = Chart::load(ctx)?;
    let mut left: Vec<&Line> = old.iter().collect();
    for l in new {
        let id = chart
            .resolve(&l.account)
            .map_or_else(|_| l.account.clone(), |a| a.id.to_string());
        if let Some(i) = left.iter().position(|o| o.account == id) {
            l.extra = left.remove(i).extra.clone();
        }
    }
    Ok(())
}

fn update(ctx: &Ctx<'_>, a: UpdateArgs) -> CommandResult<Value> {
    let old = find(ctx, &a.saved_txn)?;
    let mut s = old.clone();
    if let Some(n) = a.name {
        s.name = n;
    }
    if let Some(p) = a.payee.0 {
        s.payee = p;
    }
    if let Some(m) = a.memo.0 {
        s.memo = m;
    }
    if let Some(x) = a.account.0 {
        s.account = x;
    }
    s.direction = a.direction.unwrap_or(s.direction);
    s.suggest = a.suggest.unwrap_or(s.suggest);
    if let Some(x) = a.amounts {
        s.amounts = x;
        if x == Amounts::Fixed {
            s.total = None;
        }
    }
    if let Some(t) = a.total.0 {
        s.total = t;
    }
    if let Some(l) = a.lines {
        s.lines = l.into_iter().map(Line::from).collect();
        keep_extra(ctx, &old.lines, &mut s.lines)?;
    }
    let chart = Chart::load(ctx)?;
    let rules = Rules::load(ctx, &chart)?;
    check(ctx, &rules, &mut s)?;
    check_name(ctx, &mut s)?;
    if s != old {
        store(ctx, &s)?;
    }
    saved_json(ctx, &rules, &s)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RefArgs {
    /// Id or name.
    saved_txn: String,
}

fn delete(ctx: &Ctx<'_>, a: RefArgs) -> CommandResult<Value> {
    let (id, name) = match find_record(ctx, &a.saved_txn)? {
        Record::Saved(s) => (s.id, json!(s.name)),
        Record::Unreadable(id) => (id, Value::Null),
    };
    ctx.save_setting(MODULE, &format!("{PREFIX}{id}"), None)?;
    Ok(json!({"deleted": id, "name": name}))
}

// ----- showing -------------------------------------------------------------------------

fn tags_of(l: &Line) -> mk_core::SplitTags {
    mk_core::SplitTags {
        class: l.class.clone(),
        location: l.location.clone(),
        fund: clean(l.fund.clone()),
        project: l.project.clone(),
        billable: l.billable.unwrap_or(false),
    }
}

/// One with the names of its accounts and tags, its total and its problems.
fn saved_json(ctx: &Ctx<'_>, rules: &Rules<'_>, s: &SavedTxn) -> CommandResult<Value> {
    let money = s.account.as_deref().and_then(|id| rules.stored(id));
    let base = base_currency(ctx)?;
    let dp = Some(minor_units(
        money.map_or(base.as_str(), |a| a.commodity.as_str()),
    ));
    let mut lines = Vec::with_capacity(s.lines.len());
    for l in &s.lines {
        let mut v = serde_json::to_value(l)?;
        if let Some(o) = v.as_object_mut() {
            let name = rules
                .stored(&l.account)
                .map(|a| rules.chart.full_name(a.id));
            o.insert("account_name".into(), json!(name));
            let tags = tags_of(l);
            if !tags.is_empty() {
                o.insert("tag_names".into(), tag_names(ctx, &tags)?);
            }
        }
        lines.push(v);
    }
    let category = match lines.as_slice() {
        [one] => one.get("account_name").cloned().unwrap_or_default(),
        many => json!(format!("Split ({})", many.len())),
    };
    let mut v = serde_json::to_value(s)?;
    if let Some(o) = v.as_object_mut() {
        o.insert("payee".into(), json!(s.payee));
        o.insert("memo".into(), json!(s.memo));
        o.insert("lines".into(), Value::Array(lines));
        o.insert(
            "account".into(),
            match (&s.account, money) {
                (None, _) => Value::Null,
                (Some(id), None) => json!({"id": id, "full_name": null}),
                (Some(id), Some(a)) => {
                    json!({"id": id, "full_name": rules.chart.full_name(a.id)})
                }
            },
        );
        o.insert("category".into(), category);
        o.insert(
            "total".into(),
            json!(s.total()?.map(|t| format_amount(t, dp))),
        );
        o.insert("problems".into(), json!(problems(ctx, rules, s)?));
    }
    Ok(v)
}

fn unreadable_json(id: &str) -> Value {
    json!({
        "id": id, "name": UNREADABLE, "unreadable": true,
        "problems": ["It was changed or damaged by another program, or needs a newer MoneyKeep."],
    })
}

fn respond(ctx: &Ctx<'_>, s: &SavedTxn) -> CommandResult<Value> {
    let chart = Chart::load(ctx)?;
    saved_json(ctx, &Rules::load(ctx, &chart)?, s)
}

fn list(ctx: &Ctx<'_>, _: NoArgs) -> CommandResult<Value> {
    let chart = Chart::load(ctx)?;
    let rules = Rules::load(ctx, &chart)?;
    let mut out = load_all(ctx)?
        .iter()
        .map(|s| saved_json(ctx, &rules, s))
        .collect::<CommandResult<Vec<Value>>>()?;
    for r in records(ctx)? {
        if let Record::Unreadable(id) = r {
            out.push(unreadable_json(&id));
        }
    }
    Ok(Value::Array(out))
}

fn get(ctx: &Ctx<'_>, a: RefArgs) -> CommandResult<Value> {
    match find_record(ctx, &a.saved_txn)? {
        Record::Saved(s) => respond(ctx, &s),
        Record::Unreadable(id) => Ok(unreadable_json(&id)),
    }
}

// ----- filling in ----------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FillArgs {
    /// Id or name.
    saved_txn: String,
    /// The money account (id, full name or code); only for one saved for any account, or
    /// its own account.
    #[serde(default)]
    account: Option<String>,
    /// The total, above zero, in the saved direction. Percents divide it; a single fixed
    /// line takes it.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    amount: Option<Decimal>,
    /// Default today.
    #[serde(default)]
    date: Option<Date>,
    #[serde(default)]
    number: Option<String>,
    /// In place of the saved memo.
    #[serde(default)]
    memo: Option<String>,
}

/// A new transaction worked out from a saved one.
struct Filled {
    saved: SavedTxn,
    args: Value,
    /// Its lines with names, for front ends: amounts in the saved direction.
    lines: Vec<Value>,
    total: String,
    warnings: Vec<String>,
}

/// The tags of a line that can still be used; the others are named in `warnings`.
fn usable_tags(
    ctx: &Ctx<'_>,
    n: usize,
    l: &Line,
    warnings: &mut Vec<String>,
) -> CommandResult<Line> {
    let mut out = l.clone();
    for (dim, tag) in [
        ("class", &mut out.class),
        ("location", &mut out.location),
        ("fund", &mut out.fund),
        ("project", &mut out.project),
    ] {
        let Some(id) = tag.clone().filter(|t| !t.is_empty()) else {
            continue;
        };
        let found = if dim == "project" {
            projects::all(ctx)?
                .into_iter()
                .find(|p| p.id == id)
                .map(|p| (p.open(), p.name))
        } else {
            dimensions::records(ctx, dim)?
                .into_iter()
                .find(|r| r.id == id)
                .map(|r| (r.active, r.name))
        };
        let why = match found {
            None => format!("its {dim} no longer exists"),
            Some((_, name)) if !is_module_enabled(ctx.tx, module_of(dim))? => {
                format!(
                    "{dim} {name} is left out, because {} are turned off",
                    plural(dim)
                )
            }
            Some((false, name)) if dim == "project" => {
                format!("{dim} {name} is left out, because it is closed")
            }
            Some((false, name)) => format!("{dim} {name} is left out, because it is inactive"),
            Some((true, _)) => continue,
        };
        warnings.push(format!("Line {n}: {why}."));
        *tag = None;
    }
    if out.project.is_none() {
        out.billable = None;
    } else if out.fund.is_none() && l.fund.is_some() {
        // A fund that was left out isn't replaced by the project's own.
        out.fund = Some(String::new());
    }
    Ok(out)
}

fn plural(dim: &str) -> String {
    if dim == "class" {
        "classes".into()
    } else {
        format!("{dim}s")
    }
}

fn work_out(ctx: &Ctx<'_>, a: FillArgs) -> CommandResult<Filled> {
    let s = find(ctx, &a.saved_txn)?;
    let chart = Chart::load(ctx)?;
    let rules = Rules::load(ctx, &chart)?;
    let given = clean(a.account).map(|r| chart.resolve(&r)).transpose()?;
    let own = match &s.account {
        Some(id) => Some(
            rules
                .stored(id)
                .ok_or_else(|| rejected("Its account no longer exists."))?,
        ),
        None => None,
    };
    let money = match (given, own) {
        (Some(g), Some(o)) if g.id != o.id => {
            return Err(rejected(format!(
                "{} can only be used in {}.",
                s.name,
                chart.full_name(o.id)
            )));
        }
        (Some(x), _) | (None, Some(x)) => x,
        (None, None) => return Err(rejected("Choose the account.")),
    };
    let currency = money.commodity.clone();
    let mut wrong: Vec<String> = rules.money_problem(money).into_iter().collect();
    for (i, l) in s.lines.iter().enumerate() {
        wrong.extend(rules.line_problem(i + 1, l, Some(money.id), &currency));
    }
    if !wrong.is_empty() {
        return Err(rejected(wrong.join(" ")));
    }
    if let Some(x) = a.amount {
        if x <= Decimal::ZERO {
            return Err(refused("Enter a total above zero."));
        }
        check_places("The total", x, &currency)?;
    }
    let dp = minor_units(currency.as_str());
    let shown = |d: Decimal| format_amount(d, Some(dp));
    let (total, parts) = match s.amounts {
        Amounts::Fixed => {
            let sum = s.total()?.unwrap_or_default();
            let fixed = || s.lines.iter().filter_map(|l| l.amount).collect::<Vec<_>>();
            match a.amount {
                Some(x) if s.lines.len() == 1 => (x, vec![x]),
                Some(x) if x != sum => {
                    return Err(rejected(format!(
                        "Its amounts are fixed and add up to {}.",
                        grouped(&shown(sum))
                    )));
                }
                _ => (sum, fixed()),
            }
        }
        Amounts::Percent => {
            let total = a.amount.or(s.total).ok_or(CommandError::Coded {
                code: NEEDS_TOTAL,
                message: "Enter the total.".into(),
            })?;
            let shares: Vec<Decimal> = s.lines.iter().filter_map(|l| l.percent).collect();
            let parts =
                split_amount(total, &shares, &currency).map_err(|e| rejected(e.to_string()))?;
            (total, parts)
        }
    };
    let side = |d: Decimal| match s.direction {
        Direction::Out => d,
        Direction::In => -d,
    };
    let split = |account: String, value: Decimal| SplitInput {
        account,
        value: canonical_amount(value, dp),
        quantity: None,
        memo: None,
        class: None,
        location: None,
        fund: None,
        project: None,
        billable: None,
    };
    let mut splits = vec![split(money.id.to_string(), side(-total))];
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    for (i, (l, part)) in s.lines.iter().zip(parts).enumerate() {
        // A share that rounds to nothing has no line.
        if part.is_zero() {
            continue;
        }
        let l = usable_tags(ctx, i + 1, l, &mut warnings)?;
        let x = SplitInput {
            memo: l.memo.clone(),
            class: l.class.clone(),
            location: l.location.clone(),
            fund: l.fund.clone(),
            project: l.project.clone(),
            billable: l.billable,
            ..split(l.account.clone(), side(part))
        };
        let mut v = serde_json::to_value(&x)?;
        if let Some(o) = v.as_object_mut() {
            o.remove("value");
            o.insert("amount".into(), json!(shown(part)));
            let name = rules.stored(&l.account).map(|a| chart.full_name(a.id));
            o.insert("account_name".into(), json!(name));
            o.insert("tag_names".into(), tag_names(ctx, &tags_of(&l))?);
        }
        lines.push(v);
        splits.push(x);
    }
    let date = match a.date {
        Some(d) => d,
        None => today_utc()?,
    };
    let mut args = json!({"date": date, "splits": splits});
    if let Some(o) = args.as_object_mut() {
        for (key, text) in [
            ("payee", s.payee.clone()),
            ("number", clean(a.number)),
            ("memo", clean(a.memo).or_else(|| s.memo.clone())),
        ] {
            if let Some(t) = text {
                o.insert(key.into(), json!(t));
            }
        }
        if currency != base_currency(ctx)? {
            o.insert("currency".into(), json!(currency));
        }
    }
    Ok(Filled {
        saved: s,
        args,
        lines,
        total: shown(total),
        warnings,
    })
}

fn fill(ctx: &Ctx<'_>, a: FillArgs) -> CommandResult<Value> {
    let f = work_out(ctx, a)?;
    Ok(json!({
        "saved_txn": f.saved.id,
        "name": f.saved.name,
        "args": f.args,
        "warnings": f.warnings,
        "direction": f.saved.direction,
        "amounts": f.saved.amounts,
        "total": f.total,
        "lines": f.lines,
        "saved_lines": f.saved.lines.len(),
    }))
}

/// Fill in and create in one step, through `txn.create`'s own function.
fn enter(ctx: &Ctx<'_>, a: FillArgs) -> CommandResult<Value> {
    let f = work_out(ctx, a)?;
    let input: TxnInput = parse_args(f.args)?;
    let t = txns::create_txn(ctx, input)?;
    let mut v = txns::respond(ctx, &t)?;
    if let Some(o) = v.as_object_mut().filter(|_| !f.warnings.is_empty()) {
        o.insert("warnings".into(), json!(f.warnings));
    }
    Ok(v)
}

// ----- saving one from a transaction ------------------------------------------------------

/// A transaction as a saved one, without a name: seen from money account `a`.
fn copy_of(
    ctx: &Ctx<'_>,
    rules: &Rules<'_>,
    t: &Transaction,
    a: &mk_core::Account,
) -> CommandResult<SavedTxn> {
    if t.status == TxnStatus::Voided {
        return Err(rejected("A void transaction can't be saved for reuse."));
    }
    if t.opening {
        return Err(rejected("An opening balance can't be saved for reuse."));
    }
    let base = base_currency(ctx)?;
    if t.currency != base {
        return Err(rejected(
            "A foreign-currency transaction can't be saved for reuse.",
        ));
    }
    let security = |id| {
        rules
            .chart
            .get(id)
            .is_some_and(|a| a.subtype == AccountSubtype::Security)
    };
    if crate::investments::meta_of(ctx, t.id)?.is_some()
        || t.splits.iter().any(|s| security(s.account))
    {
        return Err(rejected(
            "An investment transaction can't be saved for reuse.",
        ));
    }
    if t.splits.iter().all(|s| s.account != a.id) {
        return Err(rejected(format!(
            "The transaction isn't in {}.",
            rules.chart.full_name(a.id)
        )));
    }
    let net = sum(t
        .splits
        .iter()
        .filter(|s| s.account == a.id)
        .map(|s| s.value))?;
    if net.is_zero() {
        return Err(rejected(format!(
            "It changes nothing in {}, so it can't be saved for reuse.",
            rules.chart.full_name(a.id)
        )));
    }
    let direction = if net.is_sign_negative() {
        Direction::Out
    } else {
        Direction::In
    };
    let lines = t
        .splits
        .iter()
        .filter(|s| s.account != a.id && !s.value.is_zero())
        .map(|s| Line {
            account: s.account.to_string(),
            memo: s.memo.clone(),
            class: s.tags.class.clone(),
            location: s.tags.location.clone(),
            // No fund on a project's line was a choice: "" keeps it.
            fund: s
                .tags
                .fund
                .clone()
                .or_else(|| s.tags.project.as_ref().map(|_| String::new())),
            project: s.tags.project.clone(),
            billable: s.tags.project.as_ref().map(|_| s.tags.billable),
            amount: Some(match direction {
                Direction::Out => s.value,
                Direction::In => -s.value,
            }),
            percent: None,
            extra: Map::new(),
        })
        .collect();
    let mut s = SavedTxn {
        id: String::new(),
        name: String::new(),
        payee: t.payee.clone(),
        memo: t.memo.clone(),
        account: Some(a.id.to_string()),
        direction,
        amounts: Amounts::Fixed,
        total: None,
        lines,
        suggest: true,
        extra: Map::new(),
    };
    check(ctx, rules, &mut s)?;
    Ok(s)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FromTxnArgs {
    /// Transaction id to copy.
    txn: TransactionId,
    /// The money account it is seen from (id, full name or code).
    account: String,
    /// Default the payee, with " (2)" and so on when that is taken.
    #[serde(default)]
    name: Option<String>,
    /// Save nothing and return what would be saved.
    #[serde(default)]
    preview: bool,
}

/// `name`, or `name (2)` and so on: the first that is free, at most as long as a name
/// may be.
fn free_name(all: &[SavedTxn], name: &str) -> String {
    let mut out = name.to_owned();
    let mut n = 2;
    while taken(all, &out, "") {
        let tail = format!(" ({n})");
        let room = MAX_NAME.saturating_sub(tail.chars().count());
        let head: String = name.chars().take(room).collect();
        out = format!("{}{tail}", head.trim_end());
        n += 1;
    }
    out
}

fn from_txn(ctx: &Ctx<'_>, a: FromTxnArgs) -> CommandResult<Value> {
    // A preview changes nothing, and then no audit entry is written.
    ctx.quiet_noop.set(a.preview);
    let chart = Chart::load(ctx)?;
    let rules = Rules::load(ctx, &chart)?;
    let t = ctx
        .tx
        .transaction(a.txn)?
        .ok_or_else(|| CommandError::NotFound(format!("transaction {}", a.txn)))?;
    let mut s = copy_of(ctx, &rules, &t, chart.resolve(&a.account)?)?;
    let name = clean(a.name).unwrap_or_else(|| name_from(s.payee.as_deref()));
    if !name.is_empty() {
        s.name = free_name(&load_all(ctx)?, &name);
    }
    if a.preview {
        // Without a payee there is no name yet; the form asks for one.
        return saved_json(ctx, &rules, &s);
    }
    s.id = new_id();
    insert(ctx, s)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CanSaveArgs {
    /// The money account they are seen from (id, full name or code).
    account: String,
    /// Transaction ids, at most 200.
    txns: Vec<TransactionId>,
}

fn can_save(ctx: &Ctx<'_>, a: CanSaveArgs) -> CommandResult<Value> {
    if a.txns.len() > 200 {
        return Err(refused("At most 200 transactions at a time."));
    }
    let chart = Chart::load(ctx)?;
    let rules = Rules::load(ctx, &chart)?;
    let account = chart.resolve(&a.account)?;
    let mut out = Vec::new();
    for id in a.txns {
        let Some(t) = ctx.tx.transaction(id)? else {
            continue;
        };
        match copy_of(ctx, &rules, &t, account) {
            Ok(_) => out.push(id),
            Err(e @ (CommandError::Store(_) | CommandError::Integrity(_))) => return Err(e),
            Err(_) => {}
        }
    }
    Ok(json!({"txns": out}))
}

// ----- in the payee list ------------------------------------------------------------------

/// Most saved transactions offered at once in the payee list.
const MAX_OFFERED: usize = 3;

/// The saved transactions to offer for a typed payee, in the shape of `payee.suggest`'s
/// rows. `matches` is the rule payees use.
pub(crate) fn suggestions(
    ctx: &Ctx<'_>,
    account: Option<AccountId>,
    limit: usize,
    matches: impl Fn(&str) -> bool,
) -> CommandResult<Vec<Value>> {
    let chart = Chart::load(ctx)?;
    let base = base_currency(ctx)?;
    let account = account.map(|a| a.to_string());
    let mut out = Vec::new();
    for s in load_all(ctx)? {
        if out.len() >= limit.min(MAX_OFFERED) {
            break;
        }
        let here = s.account.is_none() || s.account == account;
        let named = s.payee.as_deref().is_some_and(&matches) || matches(&s.name);
        if !(s.suggest && here && named) {
            continue;
        }
        let currency = s
            .account
            .as_deref()
            .and_then(|id| id.parse().ok())
            .and_then(|id| chart.get(id))
            .map_or(base.as_str(), |a| a.commodity.as_str());
        let dp = minor_units(currency);
        out.push(json!({
            "payee": s.payee.as_ref().unwrap_or(&s.name),
            "last_txn": null, "last_date": null, "other": null, "amount": null,
            "from_account": s.account.is_some(),
            "saved": {
                "id": s.id, "name": s.name, "lines": s.lines.len(),
                "total": s.total()?.map(|t| format_amount(t, Some(dp))),
                "amounts": s.amounts, "direction": s.direction,
            },
        }));
    }
    Ok(out)
}
