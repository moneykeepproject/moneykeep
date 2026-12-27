//! Investment import (spec: import-investments.md): investment sections of a batch,
//! security resolution, classification, the commit through the `inv.*` action
//! rules, prices, the positions check, and investment profiles for broker CSV, JSON
//! and XML files. Cash rows of an investment section are ordinary bank rows and go
//! through `import.rs` unchanged.

use std::collections::{HashMap, HashSet};

use mk_core::currency::format_amount;
use mk_core::{
    AccountId, AccountSubtype, AccountType, Date, Decimal, Reconcile, TransactionId, TxnStatus,
};
use mk_import::{InvAction, InvProfile, InvRow, Section, SectionKind, SourceSecurity, Statement};
use mk_store::{Doc, DocTable};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::accounts::Chart;
use crate::import::{BatchDoc, SectionDoc, hex, match_window};
use crate::inv_options::{self as opts, Day, Held, MoveOf, Open, Plan};
use crate::investments::{
    Action, ActionArgs, BasisMethod, LotArg, Security, SecurityCreateArgs, SecurityKind, all_metas,
    create_security_with, find_security, is_enabled, post, prices_of, sec_account_of, securities,
    store_price, valuations,
};
use crate::txns::validate_change;
use crate::{CommandError, CommandResult, Ctx, Registry};

const STORE_PRICES_KEY: &str = "import.store_prices";
const DIV_KIND_KEY: &str = "import.ofx_div_kind";
const CONFIRMED_KEY: &str = "import.confirmed_action_texts";
const UNVERIFIED: &str = "unverified action text: ";

pub(crate) fn register(r: &mut Registry) {
    r.add(
        "import.set_security",
        "Choose how a file's security is recorded: an existing security or a new one",
        true,
        set_security,
    );
    r.add(
        "import.add_holding_row",
        "Add a shares-in or shares-out row for a holdings difference a feed reported (needs review; the basis is asked)",
        true,
        add_holding_row,
    );
    r.add(
        "import.set_inv_row",
        "Change a staged investment row: skip, transfer basis, split ratio, Move shares in first",
        true,
        set_inv_row,
    );
    r.add(
        "inv_profile.save",
        "Save an investment profile",
        true,
        profile_save,
    );
    r.add(
        "inv_profile.list",
        "List investment profiles (saved and built-in)",
        false,
        profile_list,
    );
    r.add(
        "inv_profile.get",
        "Get an investment profile",
        false,
        profile_get,
    );
    r.add(
        "inv_profile.delete",
        "Delete a saved investment profile",
        true,
        profile_delete,
    );
    r.add(
        "inv_profile.suggest",
        "Propose a profile for a broker file: format, records, fields, action texts",
        false,
        profile_suggest,
    );
    r.add(
        "inv_profile.preview",
        "The first 20 rows of a file as a profile reads them",
        false,
        profile_preview,
    );
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::InvalidArgs(m.into())
}

fn bad_doc(e: impl std::fmt::Display) -> CommandError {
    CommandError::Integrity(format!("bad stored import record: {e}"))
}

// ----- documents -------------------------------------------------------------------

/// A proposed new security.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct NewSec {
    pub symbol: String,
    pub name: String,
    /// `stock`, `etf`, `mutual_fund`, `bond`, `cd`, `money_market`, `other`.
    pub kind: String,
    pub basis_method: String,
    /// Bonds and CDs: the rate in percent and the maturity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    pub coupon_rate: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maturity: Option<Date>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payments_per_year: Option<u32>,
}

impl NewSec {
    /// Why its details can't be saved.
    fn problem(&self) -> Option<String> {
        if self.kind == "bond" && self.coupon_rate.is_some() != self.maturity.is_some() {
            return Some("give a bond both its rate and its maturity, or neither".into());
        }
        if !matches!(self.kind.as_str(), "bond" | "cd")
            && (self.coupon_rate.is_some() || self.maturity.is_some())
        {
            return Some("a rate and maturity are only for bonds and CDs".into());
        }
        None
    }
}

/// The user's choice for a source security.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub(crate) enum SecChoice {
    Existing { security: String },
    New(NewSec),
}

/// A source security and how it resolves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecRes {
    pub source: SourceSecurity,
    #[serde(default)]
    pub choice: Option<SecChoice>,
    /// Resolved existing security id.
    #[serde(default)]
    pub security: Option<String>,
    /// `mapping`, `cusip`, `ticker`, `user`, `new` or `unsupported`.
    #[serde(default)]
    pub how: String,
    #[serde(default)]
    pub proposed: Option<NewSec>,
    /// The proposed symbol was derived from the name (check it).
    #[serde(default)]
    pub flagged: bool,
    /// Why the proposal cannot be committed (empty or clashing symbol).
    #[serde(default)]
    pub problem: Option<String>,
    /// Why nothing on it can be recorded (how `unsupported`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct InvOverrides {
    pub skip: Option<bool>,
    pub basis: Option<Decimal>,
    pub acquired: Option<Date>,
    pub ratio_new: Option<Decimal>,
    pub ratio_old: Option<Decimal>,
    pub move_in: Option<bool>,
    pub move_in_basis: Option<Decimal>,
    pub move_in_acquired: Option<Date>,
    /// Corporate actions: the terms the file lacks (the command's own arguments,
    /// without the security and date, which come from the row).
    #[serde(default)]
    pub terms: Option<Value>,
    /// Exercise or assignment: whether to replace the plain share trade in the books.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<bool>,
    /// The transaction entered by hand this row is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entered: Option<TransactionId>,
    /// Bonds and CDs: the face amount and the price per 100 of face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Decimal>,
}

/// A Move shares (or contracts) in first proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MoveIn {
    pub quantity: Decimal,
    pub basis: Option<Decimal>,
    #[serde(default)]
    pub of: MoveOf,
    /// Source key, when it is not the row's own security.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct InvRowDoc {
    pub id: String,
    pub batch: String,
    pub section: usize,
    pub index: usize,
    pub row: InvRow,
    pub fingerprint: Option<String>,
    /// `pending`, `duplicate`, `match`, `reverse`, `unsupported`, `new`, or `paired`
    /// (recorded with another row).
    pub class: String,
    /// `create`, `match`, `void`, `skip`.
    pub action: String,
    pub link: Option<TransactionId>,
    pub needs_review: bool,
    pub notes: Vec<String>,
    pub overrides: InvOverrides,
    pub proposal: Option<MoveIn>,
    pub result: Option<Value>,
    /// Option rows: what is recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
    /// The row's place in the recording order of a section with option rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<usize>,
}

fn row_ord(r: &InvRowDoc) -> i64 {
    i64::try_from(r.section * 1_000_000 + r.index).unwrap_or(i64::MAX)
}

fn save_row(ctx: &Ctx<'_>, r: &InvRowDoc) -> CommandResult<()> {
    let doc = Doc {
        id: r.id.clone(),
        grp: Some(r.batch.clone()),
        ord: row_ord(r),
        json: serde_json::to_value(r)?,
    };
    if ctx.tx.get_doc(DocTable::InvImportRow, &r.id)?.as_ref() == Some(&doc) {
        return Ok(());
    }
    ctx.save_doc(DocTable::InvImportRow, &r.id, Some(&doc))
}

pub(crate) fn load_rows(ctx: &Ctx<'_>, batch: &str) -> CommandResult<Vec<InvRowDoc>> {
    let mut v: Vec<InvRowDoc> = ctx
        .tx
        .docs(DocTable::InvImportRow, Some(batch))?
        .into_iter()
        .map(|d| serde_json::from_value(d.json).map_err(bad_doc))
        .collect::<CommandResult<_>>()?;
    v.sort_by_key(row_ord);
    Ok(v)
}

fn setting_bool(ctx: &Ctx<'_>, key: &str, default: bool) -> CommandResult<bool> {
    Ok(ctx
        .tx
        .get_setting("core", key)?
        .and_then(|v| v.as_bool())
        .unwrap_or(default))
}

fn confirmed_texts(ctx: &Ctx<'_>) -> CommandResult<Vec<String>> {
    Ok(ctx
        .tx
        .get_setting("core", CONFIRMED_KEY)?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

// ----- staging ---------------------------------------------------------------------

/// Before staging: drop investment sections when the module is off (with a warning),
/// and apply the OFX dividend-kind setting.
pub(crate) fn prepare_statement(
    ctx: &Ctx<'_>,
    st: &mut Statement,
    format: &str,
) -> CommandResult<()> {
    let on = is_enabled(ctx)?;
    let n = st
        .sections
        .iter()
        .filter(|s| s.kind == SectionKind::Investment)
        .count();
    if !on && n > 0 {
        st.sections.retain(|s| s.kind != SectionKind::Investment);
        st.warnings.push(format!(
            "skipped: investment statements ({n}); turn on the investments module to import them"
        ));
        return Ok(());
    }
    if format == "ofx" {
        let qualified = ctx
            .tx
            .get_setting("core", DIV_KIND_KEY)?
            .and_then(|v| v.as_str().map(str::to_owned))
            .is_some_and(|k| k == "qualified");
        if qualified {
            for s in &mut st.sections {
                for r in &mut s.inv_rows {
                    let is_div = r.raw.starts_with("INCOME") || r.raw.starts_with("REINVEST");
                    if is_div && r.kind.as_deref() == Some("ordinary") && !r.needs_review {
                        r.kind = Some("qualified".into());
                    }
                }
            }
        }
    }
    Ok(())
}

/// Copy a statement section's investment parts into its section document.
pub(crate) fn fill_section(doc: &mut SectionDoc, s: &Section, profile: Option<&str>) {
    doc.kind = s.kind;
    doc.securities = s
        .securities
        .iter()
        .map(|src| SecRes {
            source: src.clone(),
            choice: None,
            security: None,
            how: String::new(),
            proposed: None,
            flagged: false,
            problem: None,
            why: None,
        })
        .collect();
    doc.positions = s.positions.clone();
    doc.positions_unread = s.positions_unread;
    doc.cash_balance = s.cash_balance.clone();
    doc.as_of = s.as_of;
    doc.profile = profile.map(str::to_owned);
}

/// Save a section's investment rows.
pub(crate) fn stage_rows(ctx: &Ctx<'_>, batch: &str, si: usize, s: &Section) -> CommandResult<()> {
    for (ri, row) in s.inv_rows.iter().enumerate() {
        save_row(
            ctx,
            &InvRowDoc {
                id: mk_core::Id::<()>::new().to_string(),
                batch: batch.to_owned(),
                section: si,
                index: ri,
                row: row.clone(),
                fingerprint: None,
                class: "pending".into(),
                action: "skip".into(),
                link: None,
                needs_review: false,
                notes: Vec::new(),
                overrides: InvOverrides::default(),
                proposal: None,
                result: None,
                plan: None,
                seq: None,
            },
        )?;
    }
    Ok(())
}

/// Investment sections need a brokerage account.
pub(crate) fn check_account(
    chart: &Chart,
    sec: &SectionDoc,
    account: AccountId,
) -> CommandResult<()> {
    if sec.kind == SectionKind::Investment {
        let ok = chart
            .get(account)
            .is_some_and(|a| a.subtype == AccountSubtype::Brokerage);
        if !ok {
            return Err(CommandError::Rejected(format!(
                "section {} is an investment statement; pick a brokerage account",
                sec.index
            )));
        }
    }
    Ok(())
}

// ----- security resolution -----------------------------------------------------------

fn parse_kind(s: &str) -> CommandResult<SecurityKind> {
    serde_json::from_value(json!(s)).map_err(|_| invalid(format!("unknown security kind {s:?}")))
}

fn parse_method(s: &str) -> CommandResult<BasisMethod> {
    serde_json::from_value(json!(s)).map_err(|_| invalid(format!("unknown basis method {s:?}")))
}

/// A symbol derived from a name: its letters and digits, upper case, at most 12.
fn derive_symbol(name: &str) -> String {
    name.split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .collect::<String>()
        .to_ascii_uppercase()
}

fn mapped_security(ctx: &Ctx<'_>, key: &str) -> CommandResult<Option<String>> {
    Ok(ctx
        .tx
        .get_doc(DocTable::ImportSecurityMap, key)?
        .and_then(|d| {
            d.json
                .get("security")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }))
}

/// Resolve every source security of a section (in place).
fn resolve_securities(ctx: &Ctx<'_>, sec: &mut SectionDoc) -> CommandResult<()> {
    let all = securities(ctx)?;
    let mut mapped: HashMap<String, String> = HashMap::new();
    for r in &mut sec.securities {
        r.security = None;
        r.proposed = None;
        r.flagged = false;
        r.problem = None;
        if opts::is_option(r) {
            if let Some(id) = mapped_security(ctx, &r.source.key)? {
                mapped.insert(r.source.key.clone(), id);
            }
            continue;
        }
        match &r.choice {
            Some(SecChoice::Existing { security }) => {
                if let Some(s) = all.iter().find(|s| s.id == *security) {
                    r.security = Some(s.id.clone());
                    r.how = "user".into();
                    continue;
                }
            }
            Some(SecChoice::New(n)) => {
                r.how = "new".into();
                r.proposed = Some(n.clone());
                r.problem = symbol_problem(&all, &n.symbol).or_else(|| n.problem());
                continue;
            }
            None => {}
        }
        if let Some(id) = mapped_security(ctx, &r.source.key)?
            && all.iter().any(|s| s.id == id)
        {
            r.security = Some(id);
            r.how = "mapping".into();
            continue;
        }
        if let Some(c) = &r.source.cusip
            && let Some(s) = all.iter().find(|s| s.cusip.as_deref() == Some(c.as_str()))
        {
            r.security = Some(s.id.clone());
            r.how = "cusip".into();
            continue;
        }
        if let Some(f) = &r.source.figi
            && let Some(s) = all.iter().find(|s| s.figi.as_deref() == Some(f.as_str()))
        {
            r.security = Some(s.id.clone());
            r.how = "figi".into();
            continue;
        }
        if let Some(t) = &r.source.ticker {
            // The current symbol first, then an earlier one (symbol changes).
            let found = all
                .iter()
                .find(|s| s.symbol.eq_ignore_ascii_case(t))
                .or_else(|| all.iter().find(|s| s.answers_to(t)));
            if let Some(s) = found {
                r.security = Some(s.id.clone());
                r.how = "ticker".into();
                continue;
            }
        }
        // A CUSIP-only security (a CD or bond) uses its CUSIP as the symbol.
        if let Some(c) = r
            .source
            .cusip
            .as_ref()
            .filter(|_| r.source.ticker.is_none())
            && let Some(s) = all.iter().find(|s| s.symbol.eq_ignore_ascii_case(c))
        {
            r.security = Some(s.id.clone());
            r.how = "ticker".into();
            continue;
        }
        let name = r
            .source
            .name
            .clone()
            .or_else(|| r.source.ticker.clone())
            .unwrap_or_else(|| r.source.key.clone());
        let (symbol, flagged) = match (&r.source.ticker, &r.source.cusip) {
            (Some(t), _) => (t.clone(), false),
            (None, Some(c)) => (c.clone(), false),
            (None, None) => (derive_symbol(&name), true),
        };
        let kind = match r.source.kind.as_deref() {
            Some(k @ ("stock" | "mutual_fund" | "bond" | "cd" | "other" | "etf")) => k.to_owned(),
            _ => "stock".to_owned(),
        };
        let mut n = NewSec {
            symbol: symbol.clone(),
            name: name.chars().take(100).collect(),
            kind,
            basis_method: "fifo".into(),
            coupon_rate: None,
            maturity: None,
            payments_per_year: None,
        };
        crate::bond_counts::describe(&mut n, &name);
        r.problem = symbol_problem(&all, &n.symbol);
        r.proposed = Some(n);
        r.flagged = flagged;
        r.how = "new".into();
    }
    opts::resolve(sec, &all, &mapped);
    Ok(())
}

fn symbol_problem(all: &[Security], symbol: &str) -> Option<String> {
    let s = symbol.trim();
    if s.is_empty() {
        return Some("enter a symbol".into());
    }
    if all.iter().any(|x| x.symbol.eq_ignore_ascii_case(s)) {
        return Some(format!(
            "{} is already a different security; use it or pick another symbol",
            s.to_ascii_uppercase()
        ));
    }
    None
}

/// How a row's source security resolves: existing id, new proposal, or unsupported.
fn res_of<'a>(sec: &'a SectionDoc, key: Option<&str>) -> Option<&'a SecRes> {
    let k = key?;
    sec.securities.iter().find(|r| r.source.key == k)
}

pub(crate) fn kind_of_res(r: &SecRes, all: &[Security]) -> SecurityKind {
    if let Some(id) = &r.security
        && let Some(s) = all.iter().find(|s| s.id == *id)
    {
        return s.kind;
    }
    r.proposed
        .as_ref()
        .and_then(|p| parse_kind(&p.kind).ok())
        .unwrap_or(SecurityKind::Stock)
}

// ----- classification ----------------------------------------------------------------

fn action_of(a: InvAction) -> Option<Action> {
    Some(match a {
        InvAction::Buy => Action::Buy,
        InvAction::Sell => Action::Sell,
        InvAction::Dividend => Action::Dividend,
        InvAction::Reinvest => Action::Reinvest,
        InvAction::Interest => Action::Interest,
        InvAction::Fee => Action::Fee,
        InvAction::SharesIn | InvAction::WrittenIn => Action::SharesIn,
        InvAction::SharesOut => Action::SharesOut,
        InvAction::Split => Action::Split,
        InvAction::ReturnOfCapital => Action::ReturnOfCapital,
        InvAction::CashInLieu => Action::CashInLieu,
        a => return opts::action_of(a),
    })
}

fn action_word(a: InvAction) -> &'static str {
    match a {
        InvAction::Buy => "buy",
        InvAction::Sell => "sell",
        InvAction::Dividend => "dividend",
        InvAction::Reinvest => "reinvest",
        InvAction::Interest => "interest",
        InvAction::Fee => "fee",
        InvAction::SharesIn => "shares_in",
        InvAction::SharesOut => "shares_out",
        InvAction::Split => "split",
        InvAction::ReturnOfCapital => "return_of_capital",
        InvAction::Merger => "merger",
        InvAction::Spinoff => "spinoff",
        InvAction::SymbolChange => "symbol_change",
        InvAction::CashInLieu => "cash_in_lieu",
        InvAction::OptionBuy | InvAction::OptionBuyAny => "option_buy",
        InvAction::OptionSell | InvAction::OptionSellAny => "option_sell",
        InvAction::OptionWrite => "option_write",
        InvAction::OptionCover => "option_cover",
        InvAction::OptionExpire => "option_expire",
        InvAction::OptionExercise => "option_exercise",
        InvAction::OptionAssigned => "option_assigned",
        InvAction::WrittenIn => "written_in",
        InvAction::Unsupported => "unsupported",
    }
}

fn fingerprint(account: AccountId, r: &InvRow, occurrence: usize) -> String {
    match &r.external_id {
        Some(x) => format!("ext:{account}:{x}"),
        None => {
            let material = format!(
                "{}|{}|{}|{}|{}|{occurrence}",
                r.date,
                action_word(r.action),
                r.security.as_deref().unwrap_or(""),
                r.quantity
                    .map(|q| q.normalize().to_string())
                    .unwrap_or_default(),
                r.amount
                    .map(|q| q.normalize().to_string())
                    .unwrap_or_default(),
            );
            format!(
                "hash:{account}:{}",
                hex(&Sha256::digest(material.as_bytes()))
            )
        }
    }
}

/// A fingerprint already on a split in the brokerage account or its security
/// accounts: that transaction.
pub(crate) fn fingerprint_txn(
    ctx: &Ctx<'_>,
    chart: &Chart,
    account: AccountId,
    fp: &str,
) -> CommandResult<Option<TransactionId>> {
    for a in chart.subtree(account) {
        if let Some((t, _)) = ctx.tx.fingerprint_split(a, fp)? {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// Why an investment row can't be recorded by an import (`None`: it can, or it
/// reverses another one).
pub(crate) fn unsupported_reason(sec: &SectionDoc, r: &InvRowDoc) -> Option<String> {
    if r.row.reversal_of.is_some() {
        return None;
    }
    r.row.unsupported.clone().or_else(|| {
        res_of(sec, r.row.security.as_deref())
            .filter(|x| x.how == "unsupported")
            .map(|x| {
                x.why
                    .clone()
                    .unwrap_or_else(|| "options are not supported".to_owned())
            })
    })
}

/// Resolve securities and classify every investment row of a batch. Saves the batch
/// (with the resolution) and the rows.
pub(crate) fn classify(ctx: &Ctx<'_>, batch: &mut BatchDoc) -> CommandResult<()> {
    if !batch
        .sections
        .iter()
        .any(|s| s.kind == SectionKind::Investment)
    {
        return Ok(());
    }
    for r in &classified(ctx, batch, &crate::import::Shared::default())? {
        save_row(ctx, r)?;
    }
    crate::import::save_batch(ctx, batch)
}

/// The investment rows of a batch as classifying them now gives them, with the
/// securities resolved in `batch`; nothing is saved.
pub(crate) fn classified(
    ctx: &Ctx<'_>,
    batch: &mut BatchDoc,
    shared: &crate::import::Shared,
) -> CommandResult<Vec<InvRowDoc>> {
    if !batch
        .sections
        .iter()
        .any(|s| s.kind == SectionKind::Investment)
    {
        return Ok(Vec::new());
    }
    let skips = shared.skips_of(ctx, batch)?;
    for sec in &mut batch.sections {
        if sec.kind == SectionKind::Investment {
            resolve_securities(ctx, sec)?;
        }
    }
    let chart = Chart::load(ctx)?;
    let all = securities(ctx)?;
    let metas = all_metas(ctx)?;
    let window = match_window(ctx)?;
    let confirmed = confirmed_texts(ctx)?;
    let mut rows = load_rows(ctx, &batch.id)?;
    // Occurrence numbers for rows without an id.
    let mut occ: HashMap<String, usize> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut used: HashSet<TransactionId> = HashSet::new();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|i| rows.get(*i).map(|r| (r.section, r.row.date, r.index)));
    // How a feed counts each bond or CD, as far as the rows have told.
    let mut ways: HashMap<(usize, String), mk_import::bonds::Way> = HashMap::new();
    // Rows that may be new or match, and why some of them start skipped.
    let mut live: HashSet<usize> = HashSet::new();
    let mut earlier: HashMap<usize, &'static str> = HashMap::new();
    for i in order {
        let Some(r) = rows.get_mut(i) else { continue };
        let Some(sec) = batch.sections.get(r.section) else {
            continue;
        };
        r.notes = r.row.notes.clone();
        r.needs_review = r.row.needs_review;
        r.link = None;
        r.proposal = None;
        r.plan = None;
        r.seq = None;
        crate::bond_counts::reset(r);
        let Some(target) = sec.account else {
            r.class = "pending".into();
            r.action = "skip".into();
            r.fingerprint = None;
            continue;
        };
        let key_material = format!(
            "{}|{}|{}|{:?}|{:?}",
            r.row.date,
            action_word(r.row.action),
            r.row.security.as_deref().unwrap_or(""),
            r.row.quantity,
            r.row.amount
        );
        let n = occ
            .entry(format!("{}|{key_material}", r.section))
            .or_insert(0);
        *n += 1;
        let fp = fingerprint(target, &r.row, *n);
        r.fingerprint = Some(fp.clone());
        let duplicate = seen.contains(&fp) || fingerprint_txn(ctx, &chart, target, &fp)?.is_some();
        // The face amount and price of a bond or CD (investments-cds.md C2).
        if r.row.counted.is_some()
            && let Some(key) = r.row.security.clone()
            && let Some(res) = res_of(sec, Some(&key))
        {
            let at = (r.section, key);
            let known = match ways.get(&at) {
                Some(w) => Some(*w),
                None => crate::bond_counts::remembered(
                    ctx,
                    batch.feed.as_deref(),
                    res.security.as_deref(),
                )?,
            };
            let before = (r.notes.clone(), r.needs_review);
            crate::bond_counts::convert(r, crate::bond_counts::kept(res, &all), known);
            if duplicate {
                (r.notes, r.needs_review) = before;
            } else if res.source.guess && res.how == "new" && res.choice.is_none() {
                r.needs_review = true;
                r.notes.push(
                    "The source gives no kind for this security: check that it is a bond".into(),
                );
            }
            let way = r.row.counted.as_ref().and_then(|c| c.way);
            // A row already in the book says how it was counted then, not now.
            if let Some(w) = way.filter(|_| {
                r.row.action != InvAction::Unsupported && (!duplicate || known.is_none())
            }) {
                ways.insert(at, w);
            }
        }
        // 1. Duplicate.
        if duplicate {
            r.class = "duplicate".into();
            r.action = "skip".into();
            continue;
        }
        // 3. Reverse.
        if let Some(orig) = &r.row.reversal_of {
            seen.insert(fp);
            let ofp = format!("ext:{target}:{orig}");
            match fingerprint_txn(ctx, &chart, target, &ofp)? {
                Some(t) => {
                    r.class = "reverse".into();
                    r.action = "void".into();
                    r.link = Some(t);
                    if metas.get(&t).is_some_and(|m| {
                        matches!(m.action, Action::OptionExercise | Action::OptionAssigned)
                    }) {
                        r.needs_review = true;
                        r.notes.push(
                            "This reverses one side of an exercise or assignment; adding it voids both: check it"
                                .into(),
                        );
                    }
                }
                None => {
                    r.class = "reverse".into();
                    r.action = "skip".into();
                    r.notes.push(format!(
                        "the reversed transaction {orig} is not in the book"
                    ));
                }
            }
            continue;
        }
        // 4. Unsupported.
        if let Some(w) = unsupported_reason(sec, r) {
            seen.insert(fp);
            r.class = "unsupported".into();
            r.action = "skip".into();
            if !r.notes.contains(&w) {
                r.notes.insert(0, w);
            }
            continue;
        }
        if r.overrides.skip.is_none() {
            // connectivity.md revision 6: skipped before, so it starts skipped.
            if skips.contains(&fp) {
                earlier.insert(i, crate::import::SKIPPED_EARLIER);
            } else if crate::unrecorded::is_ignored(ctx, target, &fp)? {
                earlier.insert(i, opts::IGNORED_EARLIER);
            }
        }
        seen.insert(fp);
        r.class = "new".into();
        r.action = if r.overrides.skip == Some(true) {
            "skip".into()
        } else {
            "create".into()
        };
        live.insert(i);
    }
    let needs_held = rows.iter().enumerate().any(|(i, r)| {
        live.contains(&i)
            && (opts::is_option_action(r.row.action)
                || matches!(
                    r.row.action,
                    InvAction::Sell | InvAction::SharesOut | InvAction::CashInLieu
                ))
    });
    let held = if needs_held {
        Held::load(ctx)?
    } else {
        Held::default()
    };
    for (si, sec) in batch.sections.iter().enumerate() {
        let Some(target) = sec.account else { continue };
        let mine: HashSet<usize> = live
            .iter()
            .copied()
            .filter(|i| rows.get(*i).is_some_and(|r| r.section == si))
            .collect();
        let day = Day {
            ctx,
            chart: &chart,
            all: &all,
            metas: &metas,
            held: &held,
            window,
            sec,
            target,
        };
        day.plans(&mut rows, &mine);
        let options = rows.iter().any(|r| r.section == si && r.plan.is_some());
        let open = Open {
            live: &mine,
            earlier: &earlier,
        };
        day.events(&mut rows, &open, &mut used)?;
        // Units the batch adds or removes before each row (per security), in order.
        let mut delta: HashMap<String, Decimal> = HashMap::new();
        let mut days: std::collections::BTreeMap<Date, Vec<usize>> =
            std::collections::BTreeMap::new();
        for (i, r) in rows.iter().enumerate() {
            if r.section == si {
                days.entry(r.on()).or_default().push(i);
            }
        }
        let mut seq = 0usize;
        for (date, mut list) in days {
            list.sort_by_key(|i| rows.get(*i).map(|r| r.index));
            if options {
                let before = date.previous_day().unwrap_or(date);
                day.order(&rows, &mut list, &|key| {
                    let d = delta.get(&opts::ident(sec, key)).copied();
                    plus(day.book(key, before), d.unwrap_or_default())
                });
            }
            for i in list {
                let Some(r) = rows.get_mut(i) else { continue };
                if options {
                    r.seq = Some(seq);
                    seq += 1;
                }
                if !live.contains(&i) || r.class != "new" {
                    continue;
                }
                if let Some(note) = earlier.get(&i) {
                    r.action = "skip".into();
                    r.needs_review = false;
                    r.notes.push((*note).to_owned());
                    continue;
                }
                if r.plan.is_some() {
                    day.classify(r, &delta, &mut used)?;
                } else {
                    classify_plain(&day, r, &delta, &mut used, &confirmed)?;
                }
                if r.class == "new" && r.action == "create" {
                    for (key, n) in r.moves() {
                        let slot = delta.entry(opts::ident(sec, &key)).or_default();
                        *slot = plus(*slot, n);
                    }
                }
            }
        }
    }
    Ok(rows)
}

/// Match a row that is not an option trade, or check what it needs.
fn classify_plain(
    day: &Day<'_, '_>,
    r: &mut InvRowDoc,
    delta: &HashMap<String, Decimal>,
    used: &mut HashSet<TransactionId>,
    confirmed: &[String],
) -> CommandResult<()> {
    let res = res_of(day.sec, r.row.security.as_deref());
    // 2. Match.
    if let (Some(a), Some(sid)) = (
        action_of(r.row.action),
        res.and_then(|x| x.security.clone()),
    ) {
        for m in day.metas.values() {
            if m.account != Some(day.target)
                || m.action != a
                || m.security.as_deref() != Some(sid.as_str())
                || used.contains(&m.txn)
                || (m.date.days_until(r.row.date)).abs() > day.window
                || m.quantity != r.row.quantity
                || m.amount != r.row.amount
            {
                continue;
            }
            let Some(t) = day.ctx.tx.transaction(m.txn)? else {
                continue;
            };
            if t.status != TxnStatus::Posted || t.splits.iter().any(|s| s.fingerprint.is_some()) {
                continue;
            }
            used.insert(t.id);
            r.class = "match".into();
            r.action = "match".into();
            r.link = Some(t.id);
            return Ok(());
        }
    }
    // 5. New.
    for n in &r.row.notes {
        if let Some(text) = n.strip_prefix(UNVERIFIED)
            && !confirmed.iter().any(|c| c.eq_ignore_ascii_case(text))
        {
            r.needs_review = true;
        }
    }
    if matches!(r.row.action, InvAction::SharesIn | InvAction::WrittenIn)
        && r.row.basis.is_none()
        && r.overrides.basis.is_none()
    {
        r.needs_review = true;
    }
    // Corporate actions always need review (files rarely carry their terms).
    if matches!(
        r.row.action,
        InvAction::Merger | InvAction::Spinoff | InvAction::SymbolChange | InvAction::CashInLieu
    ) {
        r.needs_review = true;
    }
    if r.row.action == InvAction::Split
        && r.row.ratio.is_none()
        && (r.overrides.ratio_new.is_none() || r.overrides.ratio_old.is_none())
    {
        r.needs_review = true;
    }
    // Shares available for a sell or move out.
    if let (Some(key), true) = (
        r.row.security.clone(),
        matches!(
            r.row.action,
            InvAction::Sell | InvAction::SharesOut | InvAction::CashInLieu
        ),
    ) {
        let before = delta
            .get(&opts::ident(day.sec, &key))
            .copied()
            .unwrap_or_default();
        let available = plus(day.book(&key, r.row.date), before);
        let q = r.row.quantity.unwrap_or_default();
        if q > available && r.action == "create" {
            let short = q.checked_sub(available).unwrap_or(q);
            let per100 = res.is_some_and(|x| kind_of_res(x, day.all).per_hundred());
            r.proposal = Some(MoveIn {
                quantity: short,
                basis: per100.then_some(short),
                of: MoveOf::Shares,
                security: None,
            });
            if r.overrides.move_in != Some(true) {
                r.needs_review = true;
                r.notes.push(format!(
                    "you hold {} on that date: Move shares in first",
                    format_amount(available, None)
                ));
            }
        }
    }
    Ok(())
}

// ----- review commands ---------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetSecurityArgs {
    batch: String,
    #[serde(default)]
    section: usize,
    /// The file's source security key.
    key: String,
    /// Use this existing security (id or symbol).
    #[serde(default)]
    security: Option<String>,
    /// Or record it as a new security with these details.
    #[serde(default)]
    symbol: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    basis_method: Option<String>,
    /// Bonds and CDs: the rate in percent and the maturity (empty clears them).
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    coupon_rate: crate::inv_kinds::Detail<Decimal>,
    #[serde(default)]
    maturity: crate::inv_kinds::Detail<Date>,
    #[serde(default)]
    payments_per_year: crate::inv_kinds::Detail<u32>,
    /// Forget the choice (back to the automatic resolution).
    #[serde(default)]
    reset: bool,
}

fn set_security(ctx: &Ctx<'_>, a: SetSecurityArgs) -> CommandResult<Value> {
    let mut batch = crate::import::staged(ctx, &a.batch)?;
    let sec = batch
        .sections
        .get_mut(a.section)
        .ok_or_else(|| invalid(format!("the batch has no section {}", a.section)))?;
    let r = sec
        .securities
        .iter_mut()
        .find(|r| r.source.key == a.key)
        .ok_or_else(|| CommandError::NotFound(format!("security {} in the file", a.key)))?;
    if a.reset || (opts::is_option(r) && a.security.is_none()) {
        // An option's symbol and name come from its terms.
        r.choice = None;
    } else if let Some(s) = &a.security {
        let s = find_security(ctx, s)?;
        if opts::is_option(r) != (s.kind == SecurityKind::OptionContract) {
            return Err(CommandError::Rejected(if opts::is_option(r) {
                format!("{} is not an option; choose an option", s.symbol)
            } else {
                format!("{} is an option; choose another security", s.symbol)
            }));
        }
        r.choice = Some(SecChoice::Existing { security: s.id });
    } else {
        let was = r
            .proposed
            .as_ref()
            .map(|p| p.kind.clone())
            .unwrap_or_default();
        let base = r.proposed.clone().unwrap_or(NewSec {
            symbol: String::new(),
            name: String::new(),
            kind: "stock".into(),
            basis_method: "fifo".into(),
            coupon_rate: None,
            maturity: None,
            payments_per_year: None,
        });
        let mut n = NewSec {
            symbol: a
                .symbol
                .map_or(base.symbol, |s| s.trim().to_ascii_uppercase()),
            name: a.name.map_or(base.name, |s| s.trim().to_owned()),
            kind: a.kind.unwrap_or(base.kind),
            basis_method: a.basis_method.unwrap_or(base.basis_method),
            coupon_rate: base.coupon_rate,
            maturity: base.maturity,
            payments_per_year: base.payments_per_year,
        };
        if n.kind != was {
            // Another kind reads the description anew.
            (n.coupon_rate, n.maturity, n.payments_per_year) = (None, None, None);
            crate::bond_counts::describe(&mut n, r.source.name.as_deref().unwrap_or_default());
        }
        n.coupon_rate = a.coupon_rate.over(n.coupon_rate);
        n.maturity = a.maturity.over(n.maturity);
        n.payments_per_year = a.payments_per_year.over(n.payments_per_year);
        parse_kind(&n.kind)?;
        parse_method(&n.basis_method)?;
        r.choice = Some(SecChoice::New(n));
    }
    classify(ctx, &mut batch)?;
    crate::import::sealed_json(ctx, &batch.id)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInvRowArgs {
    batch: String,
    row: String,
    #[serde(default)]
    skip: Option<bool>,
    /// Shares in: the lot's total basis.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    basis: Option<Decimal>,
    #[serde(default)]
    acquired: Option<Date>,
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    ratio_new: Option<Decimal>,
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    ratio_old: Option<Decimal>,
    /// Accept (true) or decline (false) the Move shares in first proposal.
    #[serde(default)]
    move_in: Option<bool>,
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    move_in_basis: Option<Decimal>,
    #[serde(default)]
    move_in_acquired: Option<Date>,
    /// Corporate actions: the missing terms (e.g. new_security, ratio_new, ratio_old,
    /// mode for a merger; new_security, new_per_parent, allocation_percent for a
    /// spin-off; new_symbol for a symbol change).
    #[serde(default)]
    terms: Option<Value>,
    /// Exercise or assignment: replace the plain share trade already in the book (true)
    /// or leave it (false).
    #[serde(default)]
    replace: Option<bool>,
    /// This row is already entered as this transaction (attach it instead of adding).
    #[serde(default)]
    entered: Option<TransactionId>,
    /// Bond or CD: the face amount (with `price`), when the feed's units can't be read.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    face: Option<Decimal>,
    /// Bond or CD: the price per 100 of face.
    #[serde(default)]
    #[schemars(schema_with = "mk_core::schema::optional_decimal_string")]
    price: Option<Decimal>,
}

fn set_inv_row(ctx: &Ctx<'_>, a: SetInvRowArgs) -> CommandResult<Value> {
    let mut batch = crate::import::staged(ctx, &a.batch)?;
    let d = ctx
        .tx
        .get_doc(DocTable::InvImportRow, &a.row)?
        .filter(|d| d.grp.as_deref() == Some(a.batch.as_str()))
        .ok_or_else(|| CommandError::NotFound(format!("row {} in batch {}", a.row, a.batch)))?;
    let mut r: InvRowDoc = serde_json::from_value(d.json).map_err(bad_doc)?;
    if let Some(id) = a.entered {
        check_entered(ctx, &batch, &r, id)?;
    }
    if a.face.is_some() || a.price.is_some() {
        if r.row.counted.is_none() {
            return Err(CommandError::Rejected(
                "a face amount can only be given for a bond or CD from a feed".into(),
            ));
        }
        if [a.face, a.price]
            .into_iter()
            .flatten()
            .any(|x| x <= Decimal::ZERO)
        {
            return Err(invalid(
                "the face amount and the price must be more than zero",
            ));
        }
    }
    if a.skip.is_some() {
        // Rows recorded with this one are skipped with it.
        for id in r.plan.iter().flat_map(|p| p.with.iter()) {
            if let Some(d) = ctx.tx.get_doc(DocTable::InvImportRow, id)? {
                let mut x: InvRowDoc = serde_json::from_value(d.json).map_err(bad_doc)?;
                x.overrides.skip = a.skip;
                save_row(ctx, &x)?;
            }
        }
    }
    let o = &mut r.overrides;
    if a.skip.is_some() {
        o.skip = a.skip;
    }
    if a.replace.is_some() {
        o.replace = a.replace;
    }
    if a.entered.is_some() {
        o.entered = a.entered;
    }
    if a.basis.is_some() {
        o.basis = a.basis;
    }
    if a.acquired.is_some() {
        o.acquired = a.acquired;
    }
    if a.ratio_new.is_some() {
        o.ratio_new = a.ratio_new;
    }
    if a.ratio_old.is_some() {
        o.ratio_old = a.ratio_old;
    }
    if a.move_in.is_some() {
        o.move_in = a.move_in;
    }
    if a.move_in_basis.is_some() {
        o.move_in_basis = a.move_in_basis;
    }
    if a.move_in_acquired.is_some() {
        o.move_in_acquired = a.move_in_acquired;
    }
    if a.terms.is_some() {
        o.terms = a.terms;
    }
    if a.face.is_some() {
        o.face = a.face;
    }
    if a.price.is_some() {
        o.price = a.price;
    }
    save_row(ctx, &r)?;
    classify(ctx, &mut batch)?;
    crate::import::sealed_json(ctx, &batch.id)
}

/// "It's already entered…": the transaction must be one this option row can be.
fn check_entered(
    ctx: &Ctx<'_>,
    batch: &BatchDoc,
    r: &InvRowDoc,
    id: TransactionId,
) -> CommandResult<()> {
    let t = ctx
        .tx
        .transaction(id)?
        .ok_or_else(|| CommandError::NotFound(format!("transaction {id}")))?;
    if r.plan.as_ref().is_none_or(|p| p.shares.is_some()) {
        return Err(CommandError::Rejected(
            "only an option trade or expiration can be linked here".into(),
        ));
    }
    if t.status != TxnStatus::Posted {
        return Err(CommandError::Rejected("that transaction is voided".into()));
    }
    if t.splits.iter().any(|s| s.fingerprint.is_some()) {
        return Err(CommandError::Rejected(
            "that transaction already came from a download".into(),
        ));
    }
    let chart = Chart::load(ctx)?;
    let target = batch.sections.get(r.section).and_then(|s| s.account);
    let here = target.is_some_and(|a| {
        t.splits
            .iter()
            .any(|s| chart.subtree(a).contains(&s.account))
    });
    if !here {
        return Err(CommandError::Rejected(
            "that transaction changes nothing in this account".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HoldingRowArgs {
    batch: String,
    /// The security of the difference (its symbol or source key).
    security: String,
}

/// connectivity-brokerage.md part C: MoneyKeep never adjusts holdings by itself; the
/// review offers this row for the difference, which the user checks (basis asked).
fn add_holding_row(ctx: &Ctx<'_>, a: HoldingRowArgs) -> CommandResult<Value> {
    let mut batch = crate::import::staged(ctx, &a.batch)?;
    let feed = batch
        .feed
        .clone()
        .ok_or_else(|| CommandError::Rejected("this batch did not come from a feed".into()))?;
    let rows = load_rows(ctx, &batch.id)?;
    let mut found = None;
    for sec in batch
        .sections
        .iter()
        .filter(|s| s.kind == SectionKind::Investment)
    {
        let Some(account) = sec.account else { continue };
        for l in crate::connect::links_of(ctx, &feed)? {
            if l.account.as_deref() != Some(account.to_string().as_str()) {
                continue;
            }
            let diffs = l
                .remote
                .as_ref()
                .and_then(|r| r.holdings.as_ref())
                .filter(|h| h.get("batch").and_then(Value::as_str) == Some(batch.id.as_str()))
                .and_then(|h| h.get("differences").and_then(Value::as_array).cloned())
                .unwrap_or_default();
            if let Some(d) = diffs.iter().find(|d| {
                d.get("security").and_then(Value::as_str) == Some(a.security.as_str())
                    || d.get("key").and_then(Value::as_str) == Some(a.security.as_str())
            }) {
                found = Some((sec.index, sec.as_of, d.clone()));
            }
        }
    }
    let (si, as_of, d) = found.ok_or_else(|| {
        CommandError::NotFound(format!(
            "a holdings difference for {} in this batch",
            a.security
        ))
    })?;
    let diff: Decimal = d
        .get("difference")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .replace(',', "")
        .parse()
        .map_err(|_| CommandError::Integrity("bad holdings difference".into()))?;
    let key = d
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let date = as_of.map_or_else(mk_store::today_utc, Ok)?;
    let units = |k: &str| -> Decimal {
        d.get(k)
            .and_then(Value::as_str)
            .and_then(|t| t.replace(',', "").parse().ok())
            .unwrap_or_default()
    };
    let (theirs, ours) = (units("provider"), units("book_after"));
    let all = securities(ctx)?;
    let option = batch.sections.get(si).is_some_and(|s| {
        s.securities
            .iter()
            .any(|r| r.source.key == key && opts::is_option(r))
    }) || all
        .iter()
        .any(|s| s.kind == SecurityKind::OptionContract && key == format!("TICKER:{}", s.symbol));
    let written = option && diff < Decimal::ZERO && ours <= Decimal::ZERO && theirs < Decimal::ZERO;
    if option && !written && ours < Decimal::ZERO {
        return Err(CommandError::Rejected(
            "written contracts can't be moved out: record how they closed (expired, assigned or bought back)"
                .into(),
        ));
    }
    // Held here and written there: the held ones leave first.
    let diff = if option && !written && diff < Decimal::ZERO {
        diff.max(-ours)
    } else {
        diff
    };
    // A holding the provider does not list has no source security yet.
    if let Some(sec) = batch.sections.get_mut(si)
        && !sec.securities.iter().any(|r| r.source.key == key)
        && let Some(s) = all.iter().find(|s| key == format!("TICKER:{}", s.symbol))
    {
        sec.securities.push(SecRes {
            source: SourceSecurity {
                key: key.clone(),
                ticker: Some(s.symbol.clone()),
                name: Some(s.name.clone()),
                ..SourceSecurity::default()
            },
            choice: None,
            security: None,
            how: String::new(),
            proposed: None,
            flagged: false,
            problem: None,
            why: None,
        });
    }
    let incoming = diff > Decimal::ZERO;
    let index = rows
        .iter()
        .filter(|r| r.section == si)
        .map(|r| r.index + 1)
        .max()
        .unwrap_or(0);
    let note = if written {
        "Added for the holdings difference: enter the premium received for these written contracts"
    } else if incoming && option {
        "Added for the holdings difference: enter the cost of these contracts"
    } else if incoming {
        "Added for the holdings difference: enter the basis of these shares"
    } else {
        "Added for the holdings difference: check which lots leave"
    };
    save_row(
        ctx,
        &InvRowDoc {
            id: mk_core::Id::<()>::new().to_string(),
            batch: batch.id.clone(),
            section: si,
            index,
            row: InvRow {
                external_id: None,
                date,
                action: if written {
                    InvAction::WrittenIn
                } else if incoming {
                    InvAction::SharesIn
                } else {
                    InvAction::SharesOut
                },
                security: Some(key),
                quantity: Some(diff.abs()),
                price: None,
                commission: Decimal::ZERO,
                amount: None,
                kind: None,
                ratio: None,
                basis: None,
                acquired: None,
                expense_account: None,
                memo: "Holdings difference".into(),
                reversal_of: None,
                unsupported: None,
                needs_review: true,
                notes: vec![note.into()],
                line: 0,
                raw: "holdings difference".into(),
                cleaned: Vec::new(),
                link: mk_import::RowLink::default(),
                counted: None,
            },
            fingerprint: None,
            class: "pending".into(),
            action: "skip".into(),
            link: None,
            needs_review: true,
            notes: Vec::new(),
            overrides: InvOverrides::default(),
            proposal: None,
            result: None,
            plan: None,
            seq: None,
        },
    )?;
    classify(ctx, &mut batch)?;
    crate::import::sealed_json(ctx, &batch.id)
}

// ----- commit -------------------------------------------------------------------------

/// Counts from the investment part of a commit.
#[derive(Debug, Default)]
pub(crate) struct Committed {
    pub created: usize,
    pub matched: usize,
    pub voided: usize,
    pub skipped: usize,
}

pub(crate) fn cleared_fingerprint(
    ctx: &Ctx<'_>,
    txn: TransactionId,
    chart: &Chart,
    target: AccountId,
    fp: &str,
) -> CommandResult<()> {
    let old = ctx
        .tx
        .transaction(txn)?
        .ok_or_else(|| CommandError::Integrity("imported transaction missing".into()))?;
    let mut new = old.clone();
    let subtree = chart.subtree(target);
    let pick = new
        .splits
        .iter()
        .position(|s| s.account == target)
        .or_else(|| new.splits.iter().position(|s| subtree.contains(&s.account)));
    let Some(i) = pick else {
        return Ok(());
    };
    if let Some(s) = new.splits.get_mut(i) {
        if s.fingerprint.is_some() {
            return Err(CommandError::Rejected(format!(
                "transaction {txn} changed since staging; re-stage the file"
            )));
        }
        s.fingerprint = Some(fp.to_owned());
        if s.reconcile == Reconcile::New {
            s.reconcile = Reconcile::Cleared;
        }
    }
    validate_change(ctx, Some(&old), Some(&new))?;
    ctx.save_txn(Some(&old), &new)
}

fn row_error(e: CommandError, r: &InvRowDoc) -> CommandError {
    let line = r.row.line;
    match e {
        CommandError::Coded { code, message } => CommandError::Coded {
            code,
            message: format!("row at line {line}: {message}"),
        },
        CommandError::InvalidArgs(m) => {
            CommandError::InvalidArgs(format!("row at line {line}: {m}"))
        }
        CommandError::Rejected(m) => CommandError::Rejected(format!("row at line {line}: {m}")),
        other => other,
    }
}

/// Commit the investment rows of a batch (called by `import.commit`, same command).
pub(crate) fn commit(ctx: &Ctx<'_>, batch: &mut BatchDoc) -> CommandResult<Committed> {
    let mut out = Committed::default();
    if !batch
        .sections
        .iter()
        .any(|s| s.kind == SectionKind::Investment)
    {
        return Ok(out);
    }
    let mut rows = load_rows(ctx, &batch.id)?;
    let store_prices = setting_bool(ctx, STORE_PRICES_KEY, true)?;
    let mut confirmed = confirmed_texts(ctx)?;
    let feed = batch.feed.clone();
    let ways = crate::bond_counts::ways_of(&rows);
    // Securities: create the proposed ones that rows or positions need; remember every
    // resolution.
    let mut ids: HashMap<(usize, String), String> = HashMap::new();
    for sec in batch
        .sections
        .iter_mut()
        .filter(|s| s.kind == SectionKind::Investment)
    {
        let needed: HashSet<String> = rows
            .iter()
            .filter(|r| r.section == sec.index && matches!(r.action.as_str(), "create" | "match"))
            .flat_map(|r| {
                let under = r.plan.as_ref().and_then(|p| p.shares.as_ref());
                [
                    r.sec_key().map(str::to_owned),
                    r.row.security.clone(),
                    under.map(|s| s.security.clone()),
                ]
            })
            .flatten()
            .chain(sec.positions.iter().map(|p| p.security.clone()))
            .collect();
        let unders: Vec<String> = sec
            .securities
            .iter()
            .filter(|r| needed.contains(&r.source.key))
            .filter_map(|r| r.source.option.as_ref().map(|o| o.underlying.clone()))
            .collect();
        let needed: HashSet<String> = needed.into_iter().chain(unders).collect();
        // Options after what they are options on.
        let mut order: Vec<usize> = (0..sec.securities.len()).collect();
        order.sort_by_key(|i| sec.securities.get(*i).is_some_and(opts::is_option));
        for i in order {
            let Some(r) = sec.securities.get_mut(i) else {
                continue;
            };
            let id = match (&r.security, &r.proposed) {
                (Some(id), _) => Some(id.clone()),
                (None, Some(p)) if needed.contains(&r.source.key) => {
                    if let Some(problem) = &r.problem {
                        return Err(CommandError::Rejected(format!(
                            "security {}: {problem}",
                            r.source.key
                        )));
                    }
                    let mut s = match &r.source.option {
                        Some(o) => create_security_with(
                            ctx,
                            SecurityCreateArgs {
                                kind: SecurityKind::OptionContract,
                                cusip: r.source.cusip.clone(),
                                underlying: ids.get(&(sec.index, o.underlying.clone())).cloned(),
                                right: Some(opts::right_of(o.right)),
                                strike: Some(o.strike),
                                expiration: Some(o.expiration),
                                multiplier: Some(o.multiplier),
                                ..SecurityCreateArgs::default()
                            },
                        )?,
                        None => create_security_with(
                            ctx,
                            SecurityCreateArgs {
                                symbol: p.symbol.clone(),
                                name: p.name.clone(),
                                kind: parse_kind(&p.kind)?,
                                basis_method: Some(parse_method(&p.basis_method)?),
                                cusip: r.source.cusip.clone(),
                                coupon_rate: p.coupon_rate,
                                maturity: p.maturity,
                                payments_per_year: p.payments_per_year,
                                // Files and feeds count bonds in dollars of face.
                                face_per_unit: (p.kind == "bond" && p.maturity.is_some())
                                    .then_some(Decimal::ONE),
                                ..SecurityCreateArgs::default()
                            },
                        )?,
                    };
                    if r.source.figi.is_some() {
                        s.figi.clone_from(&r.source.figi);
                        crate::investments::save_security(ctx, &s)?;
                    }
                    Some(s.id)
                }
                _ => None,
            };
            if let Some(id) = id {
                if r.security.is_none() {
                    r.security = Some(id.clone());
                    r.how = "created".into();
                    r.proposed = None;
                }
                ids.insert((sec.index, r.source.key.clone()), id.clone());
                let key = r.source.key.clone();
                let doc = Doc {
                    id: key.clone(),
                    grp: None,
                    ord: 0,
                    json: json!({"key": key, "security": id}),
                };
                if ctx.tx.get_doc(DocTable::ImportSecurityMap, &key)?.as_ref() != Some(&doc) {
                    ctx.save_doc(DocTable::ImportSecurityMap, &key, Some(&doc))?;
                }
                if store_prices {
                    let s = find_security(ctx, &id)?;
                    let existing = prices_of(ctx, &s.id)?;
                    let mut prices: Vec<(Date, Decimal)> = Vec::new();
                    if let (Some(p), Some(d)) = (r.source.price, r.source.price_date) {
                        prices.push((d, p));
                    }
                    let kept = crate::bond_counts::kept(r, std::slice::from_ref(&s));
                    let known = match ways.get(&(sec.index, key.clone())) {
                        Some(w) => Some(*w),
                        None => crate::bond_counts::remembered(ctx, feed.as_deref(), Some(&s.id))?,
                    };
                    for pos in sec.positions.iter().filter(|p| p.security == key) {
                        if pos.uncounted && crate::bond_counts::misfiled(r, s.kind) {
                            continue;
                        }
                        let read = crate::bond_counts::position(pos, kept, known, Decimal::ZERO);
                        if let (Some(p), Some(d)) = (read.and_then(|x| x.1), pos.as_of) {
                            prices.push((d, p));
                        }
                    }
                    for (d, p) in prices {
                        if p > Decimal::ZERO && !existing.contains_key(&d) {
                            store_price(ctx, &s, d, p.normalize())?;
                        }
                    }
                }
            }
        }
    }
    // Rows in date order, then file order.
    rows.sort_by_key(|r| (r.on(), r.section, r.seq.unwrap_or(r.index)));
    // The fingerprints of rows recorded with another one.
    let partners: HashMap<String, String> = rows
        .iter()
        .filter_map(|r| Some((r.id.clone(), r.fingerprint.clone()?)))
        .collect();
    let mut together: HashMap<String, Value> = HashMap::new();
    let chart = Chart::load(ctx)?;
    for r in &mut rows {
        let Some(sec) = batch.sections.get(r.section) else {
            continue;
        };
        let Some(target) = sec.account else { continue };
        let Some(fp) = r.fingerprint.clone() else {
            continue;
        };
        if r.class == "paired" {
            continue;
        }
        if r.action == "create" && r.row.counted.as_ref().is_some_and(|c| c.unknown) {
            return Err(row_error(
                invalid("enter the face amount and the price per 100 of this bond or CD"),
                r,
            ));
        }
        if fingerprint_txn(ctx, &chart, target, &fp)?.is_some() {
            out.skipped += 1;
            r.result = Some(json!({"skipped": true}));
            continue;
        }
        let with: Vec<String> = r
            .plan
            .iter()
            .flat_map(|p| p.with.iter())
            .filter_map(|id| partners.get(id).cloned())
            .collect();
        if matches!(r.action.as_str(), "create" | "match") {
            for other in &with {
                if fingerprint_txn(ctx, &chart, target, other)?.is_some() {
                    return Err(row_error(
                        CommandError::Rejected(
                            "part of it was recorded since this was reviewed; open the review again"
                                .into(),
                        ),
                        r,
                    ));
                }
            }
        }
        match r.action.as_str() {
            "match" if is_event_txn(ctx, r.link)? => {
                let t = r
                    .link
                    .ok_or_else(|| CommandError::Integrity("match without a link".into()))?;
                for f in std::iter::once(&fp).chain(&with) {
                    opts::remember(ctx, &chart, target, t, f)?;
                }
                let (event, shares) = r
                    .plan
                    .as_ref()
                    .map_or((false, true), |p| (p.shares.is_some(), p.has_shares));
                opts::mark(ctx, t, event, shares)?;
                out.matched += 1;
                r.result = Some(json!({"matched": t}));
            }
            "match" => {
                let t = r
                    .link
                    .ok_or_else(|| CommandError::Integrity("match without a link".into()))?;
                cleared_fingerprint(ctx, t, &chart, target, &fp)?;
                out.matched += 1;
                r.result = Some(json!({"matched": t}));
            }
            "void" => {
                let t = r
                    .link
                    .ok_or_else(|| CommandError::Integrity("void without a link".into()))?;
                let old = ctx.tx.transaction(t)?.ok_or_else(|| {
                    CommandError::Rejected(
                        "the transaction to void no longer exists; re-stage".into(),
                    )
                })?;
                if old.status == TxnStatus::Posted {
                    let mut new = old.clone();
                    new.status = TxnStatus::Voided;
                    new.void_reason = Some("reversed by the broker".into());
                    validate_change(ctx, Some(&old), Some(&new)).map_err(|e| row_error(e, r))?;
                    ctx.save_txn(Some(&old), &new)?;
                    crate::investments::after_plain_change(ctx, &old, false)
                        .map_err(|e| row_error(e, r))?;
                }
                out.voided += 1;
                r.result = Some(json!({"voided": t}));
            }
            "create"
                if matches!(
                    r.row.action,
                    InvAction::Merger | InvAction::Spinoff | InvAction::SymbolChange
                ) =>
            {
                let sec_id = r
                    .row
                    .security
                    .as_ref()
                    .and_then(|k| ids.get(&(r.section, k.clone())).cloned())
                    .ok_or_else(|| row_error(invalid("choose the security"), r))?;
                let terms = r.overrides.terms.clone().ok_or_else(|| {
                    row_error(invalid("enter the terms of this corporate action"), r)
                })?;
                let id = crate::corporate::imported(ctx, r.row.action, r.row.date, &sec_id, terms)
                    .map_err(|e| row_error(e, r))?;
                if let Some(id) = id {
                    let chart = Chart::load(ctx)?;
                    cleared_fingerprint(ctx, id, &chart, target, &fp)?;
                }
                out.created += 1;
                r.result = Some(json!({"created": id}));
            }
            "create" => {
                let action = action_of(r.act()).ok_or_else(|| {
                    CommandError::Integrity("unsupported row marked create".into())
                })?;
                let sec_id = r
                    .sec_key()
                    .and_then(|k| ids.get(&(r.section, k.to_owned())).cloned());
                let date = r.on();
                // Move shares (or contracts) in first.
                let moved = r.proposal.clone().and_then(|p| {
                    let id = match &p.security {
                        Some(k) => ids.get(&(r.section, k.clone())).cloned(),
                        None => sec_id.clone(),
                    };
                    Some((p, id?))
                });
                if r.overrides.move_in == Some(true)
                    && let Some((p, sid)) = moved
                {
                    let basis = r.overrides.move_in_basis.or(p.basis).ok_or_else(|| {
                        row_error(
                            invalid(match p.of {
                                MoveOf::Shares => "enter the basis of the shares moved in",
                                MoveOf::Contracts => "enter the cost of the contracts moved in",
                                MoveOf::Written => {
                                    "enter the premium received for the contracts moved in"
                                }
                            }),
                            r,
                        )
                    })?;
                    let s = find_security(ctx, &sid)?;
                    let acquired = match r.overrides.move_in_acquired {
                        Some(d) => d,
                        None => first_date(ctx, &chart, target, &s)?
                            .unwrap_or(date)
                            .min(date)
                            .previous_day()
                            .unwrap_or(date),
                    };
                    let args = ActionArgs {
                        account: Some(target.to_string()),
                        security: Some(sid),
                        date: Some(acquired.min(date)),
                        quantity: Some(p.quantity),
                        lots: Some(vec![LotArg {
                            lot: None,
                            acquired: Some(acquired),
                            quantity: p.quantity,
                            basis: Some(basis),
                            ..LotArg::default()
                        }]),
                        memo: Some(
                            "Moved in before an imported sale (acquired date assumed)".into(),
                        ),
                        short: p.of == MoveOf::Written,
                        ..ActionArgs::default()
                    };
                    post(ctx, Action::SharesIn, args, None).map_err(|e| row_error(e, r))?;
                }
                let args = match (&r.plan, &sec_id) {
                    (Some(p), Some(sid)) => {
                        let m = find_security(ctx, sid)?
                            .option
                            .map_or(Decimal::ONE_HUNDRED, |o| o.multiplier);
                        opts::action_args(p, r.row.price, m, target, sid.clone())
                    }
                    (Some(_), None) => {
                        return Err(row_error(invalid("choose the option"), r));
                    }
                    (None, _) => action_args(ctx, r, target, sec_id.clone())?,
                };
                if let Some(p) = r.plan.as_ref().filter(|p| !p.replaces.is_empty()) {
                    let done = opts::replace_trades(ctx, p, &args).map_err(|e| row_error(e, r))?;
                    let chart = Chart::load(ctx)?;
                    for (n, t) in done.iter().enumerate() {
                        if n == 0 {
                            opts::remember(ctx, &chart, target, *t, &fp)?;
                        }
                        let row = p.replaces.get(n).and_then(|x| x.row.as_ref());
                        if let Some(f) = row.and_then(|id| partners.get(id)) {
                            opts::remember(ctx, &chart, target, *t, f)?;
                        }
                        opts::mark(ctx, *t, true, true)?;
                    }
                    out.created += 1;
                    r.result = Some(json!({"created": done.first(), "replaced": done}));
                    continue;
                }
                let v = post(ctx, action, args, None).map_err(|e| row_error(e, r))?;
                // The trade price as that day's price, unless one exists (revision 4).
                if store_prices
                    && matches!(
                        action,
                        Action::Buy
                            | Action::Sell
                            | Action::Reinvest
                            | Action::OptionBuy
                            | Action::OptionSell
                            | Action::OptionWrite
                            | Action::OptionCover
                    )
                    && let (Some(p), Some(sid)) =
                        (r.row.price.filter(|p| *p > Decimal::ZERO), &sec_id)
                {
                    let s = find_security(ctx, sid)?;
                    if !prices_of(ctx, &s.id)?.contains_key(&r.row.date) {
                        store_price(ctx, &s, r.row.date, p.normalize())?;
                    }
                }
                let id: TransactionId = v
                    .get("transaction")
                    .and_then(|t| t.get("id"))
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        CommandError::Integrity("posted transaction without id".into())
                    })?;
                let chart = Chart::load(ctx)?;
                cleared_fingerprint(ctx, id, &chart, target, &fp)?;
                for f in &with {
                    opts::remember(ctx, &chart, target, id, f)?;
                }
                if let Some(p) = &r.plan {
                    // A part without its own activity still has it remembered on another
                    // part's transaction.
                    opts::mark(ctx, id, p.shares.is_some(), p.has_shares)?;
                }
                for n in &r.row.notes {
                    if let Some(text) = n.strip_prefix(UNVERIFIED)
                        && !confirmed.iter().any(|c| c.eq_ignore_ascii_case(text))
                    {
                        confirmed.push(text.to_owned());
                    }
                }
                out.created += 1;
                r.result = Some(json!({"created": id}));
            }
            _ => {
                out.skipped += 1;
                r.result = Some(json!({"skipped": true}));
            }
        }
    }
    for r in &rows {
        for id in r.plan.iter().flat_map(|p| p.with.iter()) {
            if let Some(v) = &r.result {
                together.insert(id.clone(), v.clone());
            }
        }
    }
    for r in rows.iter_mut().filter(|r| r.class == "paired") {
        r.result = together.get(&r.id).cloned();
        if r.result.as_ref().is_none_or(|v| v.get("skipped").is_some()) {
            out.skipped += 1;
        }
    }
    for r in &rows {
        save_row(ctx, r)?;
    }
    // How the feed counts each bond or CD is known from here on.
    if let Some(feed) = &feed {
        for (at, way) in &ways {
            if let Some(id) = ids.get(at) {
                crate::bond_counts::remember(ctx, feed, id, *way)?;
            }
        }
    }
    if confirmed != confirmed_texts(ctx)? {
        ctx.save_setting("core", CONFIRMED_KEY, Some(&json!(confirmed)))?;
    }
    Ok(out)
}

fn is_event_txn(ctx: &Ctx<'_>, txn: Option<TransactionId>) -> CommandResult<bool> {
    let Some(t) = txn else { return Ok(false) };
    Ok(crate::investments::meta_of(ctx, t)?
        .is_some_and(|m| matches!(m.action, Action::OptionExercise | Action::OptionAssigned)))
}

/// The first transaction date in the book for a security in an account.
fn first_date(
    ctx: &Ctx<'_>,
    chart: &Chart,
    target: AccountId,
    s: &Security,
) -> CommandResult<Option<Date>> {
    let Some(acc) = sec_account_of(chart, target, &s.symbol) else {
        return Ok(None);
    };
    Ok(ctx
        .tx
        .posted_splits(None)?
        .iter()
        .filter(|r| r.account == acc)
        .map(|r| r.date)
        .min())
}

fn action_args(
    ctx: &Ctx<'_>,
    r: &InvRowDoc,
    target: AccountId,
    sec_id: Option<String>,
) -> CommandResult<ActionArgs> {
    let row = &r.row;
    let mut a = ActionArgs {
        account: Some(target.to_string()),
        security: sec_id,
        date: Some(row.date),
        memo: Some(row.memo.clone()).filter(|m| !m.trim().is_empty()),
        ..ActionArgs::default()
    };
    let need_amount = || {
        row.amount
            .ok_or_else(|| row_error(invalid("the row has no amount"), r))
    };
    match row.action {
        InvAction::Buy | InvAction::Sell | InvAction::CashInLieu => {
            a.quantity = row.quantity;
            a.price = row.price;
            a.commission = Some(row.commission);
            a.amount = row.amount;
        }
        InvAction::Dividend | InvAction::Interest | InvAction::ReturnOfCapital => {
            a.amount = Some(need_amount()?);
            if row.action == InvAction::Dividend {
                a.kind = row
                    .kind
                    .as_deref()
                    .and_then(|k| serde_json::from_value(json!(k)).ok());
            }
        }
        InvAction::Fee => {
            a.amount = Some(need_amount()?);
            if let Some(name) = &row.expense_account {
                let mut chart = Chart::load(ctx)?;
                let id = crate::investments::ensure_top(
                    ctx,
                    &mut chart,
                    name,
                    AccountType::Expense,
                    AccountSubtype::Expense,
                )?;
                a.expense_account = Some(id.to_string());
                a.security = None;
            }
        }
        InvAction::Reinvest => {
            a.quantity = row.quantity;
            a.price = row.price;
            a.amount = row.amount;
            a.kind = row
                .kind
                .as_deref()
                .and_then(|k| serde_json::from_value(json!(k)).ok());
        }
        InvAction::SharesIn | InvAction::WrittenIn => {
            let written = row.action == InvAction::WrittenIn;
            let q = row
                .quantity
                .ok_or_else(|| row_error(invalid("the row has no quantity"), r))?;
            let basis = r.overrides.basis.or(row.basis).ok_or_else(|| {
                row_error(
                    invalid(if written {
                        "enter the premium received for the written contracts"
                    } else {
                        "enter the cost basis of the shares moved in"
                    }),
                    r,
                )
            })?;
            a.short = written;
            a.quantity = Some(q);
            a.lots = Some(vec![LotArg {
                lot: None,
                acquired: r.overrides.acquired.or(row.acquired).or(Some(row.date)),
                quantity: q,
                basis: Some(basis),
                ..LotArg::default()
            }]);
        }
        InvAction::SharesOut => {
            a.quantity = row.quantity;
        }
        InvAction::Split => {
            let (n, o) = match (r.overrides.ratio_new, r.overrides.ratio_old, row.ratio) {
                (Some(n), Some(o), _) => (n, o),
                (_, _, Some((n, o))) => (n, o),
                _ => return Err(row_error(invalid("enter the split ratio"), r)),
            };
            a.account = None;
            a.ratio_new = Some(n);
            a.ratio_old = Some(o);
        }
        // Options take their arguments from their plan.
        _ => {}
    }
    Ok(a)
}

// ----- feeds (connectivity-brokerage.md part C) -------------------------------------------

/// An existing security a source security names (mapping, CUSIP, FIGI, ticker).
fn existing_security(
    ctx: &Ctx<'_>,
    all: &[Security],
    key: &str,
    src: Option<&SourceSecurity>,
    section: &[SourceSecurity],
) -> CommandResult<Option<Security>> {
    if let Some(id) = mapped_security(ctx, key)?
        && let Some(s) = all.iter().find(|s| s.id == id)
    {
        return Ok(Some(s.clone()));
    }
    if let Some(o) = src.and_then(|s| s.option.as_ref()) {
        let under = section.iter().find(|s| s.key == o.underlying);
        let under = existing_security(ctx, all, &o.underlying, under, &[])?;
        return Ok(under.and_then(|u| opts::existing_option(all, &u.id, o).cloned()));
    }
    if let Some(src) = src {
        if let Some(c) = &src.cusip
            && let Some(s) = all.iter().find(|s| s.cusip.as_deref() == Some(c.as_str()))
        {
            return Ok(Some(s.clone()));
        }
        if let Some(f) = &src.figi
            && let Some(s) = all.iter().find(|s| s.figi.as_deref() == Some(f.as_str()))
        {
            return Ok(Some(s.clone()));
        }
    }
    let ticker = src
        .and_then(|s| s.ticker.clone())
        .or_else(|| key.strip_prefix("TICKER:").map(str::to_owned));
    Ok(ticker.and_then(|t| all.iter().find(|s| s.answers_to(&t)).cloned()))
}

/// Store the prices a feed reports for securities already in the book (the source is
/// noted with each price; an existing price for the date is kept).
pub(crate) fn store_feed_prices(ctx: &Ctx<'_>, st: &Statement, source: &str) -> CommandResult<()> {
    if !is_enabled(ctx)? {
        return Ok(());
    }
    let all = securities(ctx)?;
    for sec in st
        .sections
        .iter()
        .filter(|s| s.kind == SectionKind::Investment)
    {
        for p in &sec.positions {
            let (Some(price), Some(date)) = (p.price, p.as_of) else {
                continue;
            };
            if price <= Decimal::ZERO || date.year() <= 1990 {
                continue;
            }
            let src = sec.securities.iter().find(|s| s.key == p.security);
            let Some(s) = existing_security(ctx, &all, &p.security, src, &sec.securities)? else {
                continue;
            };
            if !prices_of(ctx, &s.id)?.contains_key(&date) {
                crate::investments::store_price_from(
                    ctx,
                    &s,
                    date,
                    price.normalize(),
                    Some(source),
                )?;
            }
        }
    }
    Ok(())
}

/// Whether a batch holds a bond or CD whose way of counting may be remembered.
pub(crate) fn counts_bonds(ctx: &Ctx<'_>, batch: &BatchDoc) -> CommandResult<bool> {
    let all = securities(ctx)?;
    Ok(batch.sections.iter().any(|s| {
        s.positions.iter().any(|p| p.uncounted)
            && s.securities
                .iter()
                .any(|r| crate::bond_counts::is_debt(kind_of_res(r, &all)))
    }) || load_rows(ctx, &batch.id)?.iter().any(|r| {
        r.row
            .counted
            .as_ref()
            .is_some_and(|c| c.way.is_some() || c.unknown)
    }))
}

/// What a staged feed batch says of its positions: how each bond or CD is counted.
struct Positions<'a> {
    all: &'a [Security],
    feed: Option<&'a str>,
    ways: HashMap<(usize, String), mk_import::bonds::Way>,
}

impl Positions<'_> {
    /// A position in the book's quantities (`None`: its counting is unknown).
    fn read(
        &self,
        ctx: &Ctx<'_>,
        sec: &SectionDoc,
        p: &mk_import::Position,
        book: Decimal,
    ) -> CommandResult<Option<(Decimal, Option<Decimal>)>> {
        let Some(res) = res_of(sec, Some(&p.security)) else {
            return Ok(Some((p.quantity, p.price)));
        };
        let known = match self.ways.get(&(sec.index, p.security.clone())) {
            Some(w) => Some(*w),
            None => crate::bond_counts::remembered(ctx, self.feed, res.security.as_deref())?,
        };
        let kept = crate::bond_counts::kept(res, self.all);
        Ok(crate::bond_counts::position(p, kept, known, book))
    }
}

/// Store the prices of a feed that does not say how it counts bonds and CDs, from its
/// staged batch, and note the ones the book has as stock.
pub(crate) fn store_counted_prices(
    ctx: &Ctx<'_>,
    batch_id: &str,
    source: &str,
) -> CommandResult<()> {
    if !is_enabled(ctx)? {
        return Ok(());
    }
    let batch = crate::import::load_batch(ctx, batch_id)?;
    let rows = load_rows(ctx, batch_id)?;
    let all = securities(ctx)?;
    let chart = Chart::load(ctx)?;
    let reader = Positions {
        all: &all,
        feed: batch.feed.as_deref(),
        ways: crate::bond_counts::ways_of(&rows),
    };
    crate::bond_counts::note_misfiled(ctx, &batch, &rows)?;
    for sec in batch
        .sections
        .iter()
        .filter(|s| s.kind == SectionKind::Investment)
    {
        let sources: Vec<SourceSecurity> =
            sec.securities.iter().map(|r| r.source.clone()).collect();
        for p in &sec.positions {
            let Some(date) = p.as_of.filter(|d| d.year() > 1990) else {
                continue;
            };
            let src = sources.iter().find(|s| s.key == p.security);
            let Some(s) = existing_security(ctx, &all, &p.security, src, &sources)? else {
                continue;
            };
            if res_of(sec, Some(&p.security))
                .is_some_and(|r| crate::bond_counts::misfiled(r, s.kind))
            {
                continue;
            }
            let book = match sec.account {
                Some(a) => book_quantity(ctx, &chart, a, &s, date)?,
                None => Decimal::ZERO,
            };
            let price = reader.read(ctx, sec, p, book)?.and_then(|x| x.1);
            if let Some(price) = price.filter(|p| *p > Decimal::ZERO)
                && !prices_of(ctx, &s.id)?.contains_key(&date)
            {
                crate::investments::store_price_from(
                    ctx,
                    &s,
                    date,
                    price.normalize(),
                    Some(source),
                )?;
            }
        }
    }
    Ok(())
}

/// The book's quantity of a security in a brokerage account at the end of a date.
fn book_quantity(
    ctx: &Ctx<'_>,
    chart: &Chart,
    account: AccountId,
    s: &Security,
    date: Date,
) -> CommandResult<Decimal> {
    let Some(acc) = sec_account_of(chart, account, &s.symbol) else {
        return Ok(Decimal::ZERO);
    };
    Ok(ctx
        .tx
        .posted_splits(Some(date))?
        .iter()
        .filter(|r| r.account == acc)
        .fold(Decimal::ZERO, |a, r| plus(a, r.quantity)))
}

/// The book's quantity of a security in a brokerage account before a date.
pub(crate) fn book_quantity_before(
    ctx: &Ctx<'_>,
    account: AccountId,
    key: &str,
    date: Date,
) -> CommandResult<Option<Decimal>> {
    let all = securities(ctx)?;
    let Some(s) = existing_security(ctx, &all, key, None, &[])? else {
        return Ok(None);
    };
    let chart = Chart::load(ctx)?;
    let Some(acc) = sec_account_of(&chart, account, &s.symbol) else {
        return Ok(None);
    };
    let Some(before) = date.add_days(-1) else {
        return Ok(None);
    };
    let q = ctx
        .tx
        .posted_splits(Some(before))?
        .iter()
        .filter(|r| r.account == acc)
        .fold(Decimal::ZERO, |a, r| a.checked_add(r.quantity).unwrap_or(a));
    Ok(Some(q))
}

/// Units beyond which a holding differs.
const HOLDING_TOLERANCE: &str = "0.0001";

fn plus(a: Decimal, b: Decimal) -> Decimal {
    a.checked_add(b).unwrap_or(a)
}

/// The holdings check of a feed batch: per investment section, the provider's
/// quantities and cash against MoneyKeep's after the batch would be committed. Each
/// result is kept on the connection's remote account (Home and `connect.holdings_check`).
pub(crate) fn feed_holdings(
    ctx: &Ctx<'_>,
    conn: &crate::connect::ConnDoc,
    batch_id: &str,
    provider: &str,
) -> CommandResult<Value> {
    if !is_enabled(ctx)? {
        return Ok(Value::Array(Vec::new()));
    }
    let batch = crate::import::load_batch(ctx, batch_id)?;
    let rows = load_rows(ctx, batch_id)?;
    let cash_rows = crate::import::load_rows(ctx, batch_id)?;
    let chart = Chart::load(ctx)?;
    let all = securities(ctx)?;
    let tolerance: Decimal = HOLDING_TOLERANCE.parse().unwrap_or_default();
    let reader = Positions {
        all: &all,
        feed: batch.feed.as_deref(),
        ways: crate::bond_counts::ways_of(&rows),
    };
    let mut out = Vec::new();
    for sec in batch
        .sections
        .iter()
        .filter(|s| s.kind == SectionKind::Investment)
    {
        let Some(account) = sec.account else { continue };
        if sec.positions.is_empty() && sec.cash_balance.is_none() {
            continue;
        }
        let Some(as_of) = sec.as_of.or(sec.period.map(|p| p.1)) else {
            continue;
        };
        let vals = valuations(ctx, &chart, as_of)?;
        let mut mine: Vec<&InvRowDoc> = rows
            .iter()
            .filter(|r| r.section == sec.index && r.action == "create")
            .collect();
        mine.sort_by_key(|r| (r.on(), r.seq.unwrap_or(r.index)));
        // The symbol of a source key: resolved, proposed, or the key itself.
        let symbol_of = |key: &str| -> String {
            let res = sec.securities.iter().find(|r| r.source.key == key);
            res.and_then(|r| r.security.as_ref())
                .and_then(|id| all.iter().find(|s| s.id == *id))
                .map(|s| s.symbol.clone())
                .or_else(|| res.and_then(|r| r.proposed.as_ref().map(|n| n.symbol.clone())))
                .unwrap_or_else(|| key.trim_start_matches("TICKER:").to_owned())
        };
        let mut keys: Vec<String> = sec.positions.iter().map(|p| p.security.clone()).collect();
        for r in mine.iter().filter(|_| !sec.positions_unread) {
            let own = r.sec_key().map(str::to_owned);
            for k in own.into_iter().chain(r.moves().into_iter().map(|m| m.0)) {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        // Securities the book holds in the account that the provider does not list.
        let listed: Vec<String> = keys.iter().map(|k| symbol_of(k)).collect();
        for child in chart.children(account).filter(|_| !sec.positions_unread) {
            if child.subtype == AccountSubtype::Security
                && !listed.iter().any(|s| s == child.commodity.as_str())
                && vals.get(&child.id).is_some_and(|v| !v.quantity.is_zero())
            {
                keys.push(format!("TICKER:{}", child.commodity));
            }
        }
        let mut lines = Vec::new();
        let mut diffs = Vec::new();
        for key in &keys {
            let symbol = symbol_of(key);
            let mut q = sec_account_of(&chart, account, &symbol)
                .and_then(|a| vals.get(&a))
                .map_or(Decimal::ZERO, |v| v.quantity);
            for r in &mine {
                if r.row.action == InvAction::Split
                    && r.row.security.as_deref() == Some(key.as_str())
                    && let Some((new, old)) = r.row.ratio.filter(|x| !x.1.is_zero())
                {
                    q = q
                        .checked_mul(new)
                        .and_then(|x| x.checked_div(old))
                        .unwrap_or(q);
                }
                for (_, n) in r.moves().into_iter().filter(|m| m.0 == *key) {
                    q = plus(q, n);
                }
            }
            let provider_q = match sec.positions.iter().find(|p| p.security == *key) {
                Some(p) => match reader.read(ctx, sec, p, q)? {
                    Some((n, _)) => n,
                    None => {
                        lines.push(json!({
                            "security": symbol, "key": key,
                            "provider": format_amount(p.quantity.normalize(), None),
                            "book_after": format_amount(q.normalize(), None),
                            "difference": null, "differs": false, "unknown": true,
                            "message": crate::bond_counts::cannot_compare(p),
                        }));
                        continue;
                    }
                },
                None => Decimal::ZERO,
            };
            let diff = plus(provider_q, -q);
            let differs = diff.abs() > tolerance;
            let shown = |d: Decimal| format_amount(d.normalize(), None);
            // Negative holdings are written contracts.
            let held = |d: Decimal| shown(d).replace('-', "\u{2212}");
            let written = if provider_q.is_sign_negative() && !provider_q.is_zero() {
                " (written)"
            } else {
                ""
            };
            let line = json!({
                "security": symbol, "key": key, "provider": shown(provider_q),
                "book_after": shown(q), "difference": shown(diff), "differs": differs,
                "message": format!("{} holds {} {symbol}{written}; MoneyKeep will hold {} after this import",
                    if provider == "SnapTrade" { "SnapTrade" } else { "The bank" },
                    held(provider_q), held(q)),
            });
            if differs {
                diffs.push(line.clone());
            }
            lines.push(line);
        }
        let cash = match &sec.cash_balance {
            Some(c) => {
                let mut book = ctx
                    .tx
                    .posted_splits(Some(as_of))?
                    .iter()
                    .filter(|r| r.account == account)
                    .fold(Decimal::ZERO, |a, r| plus(a, r.quantity));
                for r in &mine {
                    book = plus(book, r.cash());
                }
                for r in cash_rows.iter().filter(|r| {
                    r.section == sec.index && r.action == crate::import::RowAction::Create
                }) {
                    book = plus(book, r.raw.amount);
                }
                let diff = plus(c.amount, -book);
                let differs = diff.abs() >= Decimal::new(1, 2);
                json!({"provider": format_amount(c.amount, Some(2)), "book_after": format_amount(book, Some(2)),
                    "difference": format_amount(diff, Some(2)), "differs": differs})
            }
            None => Value::Null,
        };
        let cash_differs = cash.get("differs").and_then(Value::as_bool) == Some(true);
        let result = json!({
            "account": account, "account_name": chart.full_name(account), "provider": provider,
            "as_of": as_of, "batch": batch_id, "positions": lines, "differences": diffs,
            "cash": cash, "agree": diffs.is_empty() && !cash_differs,
        });
        for mut l in crate::connect::links_of(ctx, &conn.id)? {
            if l.account.as_deref() == Some(account.to_string().as_str()) {
                let mut r = l.remote.clone().unwrap_or_default();
                r.holdings = Some(result.clone());
                l.remote = Some(r);
                crate::connect::save_link_doc(ctx, &l)?;
            }
        }
        out.push(result);
    }
    Ok(Value::Array(out))
}

// ----- review output -----------------------------------------------------------------

/// The positions check of a section: the statement's holdings and cash against the
/// book's as of the statement date.
fn positions_check(ctx: &Ctx<'_>, batch: &BatchDoc, sec: &SectionDoc) -> CommandResult<Value> {
    let (Some(account), true) = (
        sec.account,
        !sec.positions.is_empty() || sec.cash_balance.is_some(),
    ) else {
        return Ok(Value::Null);
    };
    let as_of = sec
        .as_of
        .or(sec.cash_balance.as_ref().map(|c| c.date))
        .or(sec.positions.iter().find_map(|p| p.as_of))
        .or(sec.period.map(|p| p.1));
    let Some(as_of) = as_of else {
        return Ok(Value::Null);
    };
    let chart = Chart::load(ctx)?;
    let vals = valuations(ctx, &chart, as_of)?;
    let all = securities(ctx)?;
    let reader = Positions {
        all: &all,
        feed: batch.feed.as_deref(),
        ways: if sec.positions.iter().any(|p| p.uncounted) {
            crate::bond_counts::ways_of(&load_rows(ctx, &batch.id)?)
        } else {
            HashMap::new()
        },
    };
    let mut diffs = Vec::new();
    let mut agree = true;
    let mut lines = Vec::new();
    for p in &sec.positions {
        let res = sec.securities.iter().find(|r| r.source.key == p.security);
        if res.is_some_and(|r| r.how == "unsupported") {
            continue;
        }
        let symbol = res
            .and_then(|r| r.security.as_ref())
            .and_then(|id| all.iter().find(|s| s.id == *id))
            .map(|s| s.symbol.clone());
        let shown = symbol
            .clone()
            .or_else(|| res.and_then(|r| r.proposed.as_ref().map(|n| n.symbol.clone())))
            .unwrap_or_else(|| p.security.clone());
        let book = symbol
            .as_ref()
            .and_then(|s| sec_account_of(&chart, account, s))
            .and_then(|acc| vals.get(&acc))
            .map_or(Decimal::ZERO, |v| v.quantity);
        let Some((held, _)) = reader.read(ctx, sec, p, book)? else {
            lines.push(json!({
                "security": shown,
                "book": format_amount(book, None),
                "statement": format_amount(p.quantity, None),
                "agree": true,
                "unknown": true,
                "message": crate::bond_counts::cannot_compare(p),
            }));
            continue;
        };
        let same = book.normalize() == held.normalize();
        agree &= same;
        let line = json!({
            "security": shown,
            "book": format_amount(book, None),
            "statement": format_amount(held, None),
            "agree": same,
        });
        if !same {
            diffs.push(line.clone());
        }
        lines.push(line);
    }
    let cash = match &sec.cash_balance {
        Some(c) => {
            let book = ctx
                .tx
                .posted_splits(Some(as_of))?
                .iter()
                .filter(|r| r.account == account)
                .fold(Decimal::ZERO, |a, r| a.checked_add(r.quantity).unwrap_or(a));
            let same = book == c.amount;
            agree &= same;
            json!({"book": format_amount(book, Some(2)), "statement": format_amount(c.amount, Some(2)), "agree": same})
        }
        None => Value::Null,
    };
    Ok(json!({
        "as_of": as_of,
        "agree": agree,
        "message": if agree { "Holdings agree with the statement" } else { "Holdings differ from the statement" },
        "positions": lines,
        "differences": diffs,
        "cash": cash,
    }))
}

/// Investment fields of a section in `import.get`.
pub(crate) fn section_extra(
    ctx: &Ctx<'_>,
    batch: &BatchDoc,
    sec: &SectionDoc,
) -> CommandResult<Value> {
    if sec.kind != SectionKind::Investment {
        return Ok(Value::Null);
    }
    let all = securities(ctx)?;
    let secs: Vec<Value> = sec
        .securities
        .iter()
        .map(|r| {
            let existing = r
                .security
                .as_ref()
                .and_then(|id| all.iter().find(|s| s.id == *id));
            json!({
                "key": r.source.key,
                "ticker": r.source.ticker,
                "name": r.source.name,
                "cusip": r.source.cusip,
                "file_kind": r.source.kind,
                "how": r.how,
                "security": r.security,
                "symbol": existing.map(|s| s.symbol.clone()),
                "proposed": r.proposed,
                "flagged": r.flagged,
                "problem": r.problem,
                "from_description": r.choice.is_none()
                    && r.proposed.as_ref().is_some_and(|p| {
                        p.coupon_rate.is_some() || p.maturity.is_some()
                    }),
            })
        })
        .collect();
    Ok(json!({
        "securities": secs,
        "positions_check": positions_check(ctx, batch, sec)?,
    }))
}

/// An exercise or assignment in words: "Assigned: 100 sh. XYZ at 50".
fn summary(r: &InvRowDoc, sec: Option<&SectionDoc>, all: &[Security]) -> Option<String> {
    let s = r.plan.as_ref()?.shares.as_ref()?;
    let res = sec.and_then(|x| res_of(x, Some(&s.security)))?;
    let symbol = res
        .security
        .as_ref()
        .and_then(|id| all.iter().find(|x| x.id == *id))
        .map(|x| x.symbol.clone())
        .or_else(|| res.proposed.as_ref().map(|p| p.symbol.clone()))?;
    let word = if r.act() == InvAction::OptionAssigned {
        "Assigned"
    } else {
        "Exercised"
    };
    Some(format!(
        "{word}: {} sh. {symbol} at {}",
        format_amount(s.quantity, None),
        s.strike.normalize()
    ))
}

/// Investment rows of a batch in `import.get`.
pub(crate) fn rows_json(ctx: &Ctx<'_>, batch: &BatchDoc) -> CommandResult<Vec<Value>> {
    let all = securities(ctx)?;
    let rows = load_rows(ctx, &batch.id)?;
    let raws: HashMap<String, String> = rows
        .iter()
        .map(|r| (r.id.clone(), r.row.raw.clone()))
        .collect();
    let mut out = Vec::new();
    for r in rows {
        let sec = batch.sections.get(r.section);
        let res = sec.and_then(|s| res_of(s, r.sec_key()));
        let symbol = res
            .and_then(|x| {
                x.security
                    .as_ref()
                    .and_then(|id| all.iter().find(|s| s.id == *id))
                    .map(|s| s.symbol.clone())
                    .or_else(|| x.proposed.as_ref().map(|p| p.symbol.clone()))
            })
            .or_else(|| res.and_then(|x| x.source.ticker.clone()));
        let mut v = serde_json::to_value(&r)?;
        if let Some(o) = v.as_object_mut() {
            o.insert("date".into(), json!(r.on()));
            o.insert("inv_action".into(), json!(action_word(r.act())));
            o.insert("summary".into(), json!(summary(&r, sec, &all)));
            let parts: Vec<&String> = std::iter::once(&r.id)
                .chain(r.plan.iter().flat_map(|p| p.with.iter()))
                .filter_map(|id| raws.get(id))
                .collect();
            o.insert("raws".into(), json!(parts));
            o.insert("symbol".into(), json!(symbol));
            o.insert(
                "quantity".into(),
                json!(
                    r.plan
                        .as_ref()
                        .map_or(r.row.quantity, |p| p.quantity)
                        .map(|q| format_amount(q, None))
                ),
            );
            o.insert(
                "price".into(),
                json!(r.row.price.map(|p| p.normalize().to_string())),
            );
            o.insert(
                "amount".into(),
                json!(
                    r.plan
                        .as_ref()
                        .map_or(r.row.amount, |p| p.amount)
                        .map(|a| format_amount(a, Some(2)))
                ),
            );
            o.insert(
                "commission".into(),
                json!(format_amount(
                    r.plan.as_ref().map_or(r.row.commission, |p| p.commission),
                    Some(2)
                )),
            );
        }
        out.push(v);
    }
    Ok(out)
}

/// Whether every proposed security of the batch can be committed.
pub(crate) fn securities_ready(batch: &BatchDoc) -> Option<String> {
    batch
        .sections
        .iter()
        .flat_map(|s| s.securities.iter())
        // An option's problem matters only to the rows that need it: commit says so.
        .filter(|r| !opts::is_option(r))
        .find_map(|r| {
            r.problem
                .clone()
                .map(|p| format!("security {}: {p}", r.source.key))
        })
}

// ----- profiles -----------------------------------------------------------------------

fn profile_id(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Saved and built-in investment profiles (saved first).
pub(crate) fn all_profiles(ctx: &Ctx<'_>) -> CommandResult<Vec<InvProfile>> {
    let mut out: Vec<InvProfile> = ctx
        .tx
        .docs(DocTable::InvProfile, None)?
        .into_iter()
        .map(|d| serde_json::from_value(d.json).map_err(bad_doc))
        .collect::<CommandResult<_>>()?;
    out.extend(mk_import::builtin_profiles());
    Ok(out)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProfileSaveArgs {
    /// The profile (see `inv_profile.suggest` for its shape).
    #[schemars(with = "Value")]
    profile: InvProfile,
}

fn profile_save(ctx: &Ctx<'_>, a: ProfileSaveArgs) -> CommandResult<Value> {
    let mut p = a.profile;
    p.builtin = false;
    p.name = p.name.trim().to_owned();
    mk_import::validate_profile(&p).map_err(|e| invalid(e.to_string()))?;
    if mk_import::builtin_profiles()
        .iter()
        .any(|b| b.name.eq_ignore_ascii_case(&p.name))
    {
        return Err(CommandError::Rejected(format!(
            "{} is a built-in profile; save yours under another name",
            p.name
        )));
    }
    let id = profile_id(&p.name);
    ctx.save_doc(
        DocTable::InvProfile,
        &id,
        Some(&Doc {
            id: id.clone(),
            grp: None,
            ord: 0,
            json: serde_json::to_value(&p)?,
        }),
    )?;
    Ok(serde_json::to_value(&p)?)
}

fn profile_list(ctx: &Ctx<'_>, _: crate::builtin::NoArgs) -> CommandResult<Value> {
    Ok(serde_json::to_value(all_profiles(ctx)?)?)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProfileName {
    name: String,
}

fn find_profile(ctx: &Ctx<'_>, name: &str) -> CommandResult<InvProfile> {
    all_profiles(ctx)?
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| CommandError::NotFound(format!("investment profile {name:?}")))
}

fn profile_get(ctx: &Ctx<'_>, a: ProfileName) -> CommandResult<Value> {
    Ok(serde_json::to_value(find_profile(ctx, &a.name)?)?)
}

fn profile_delete(ctx: &Ctx<'_>, a: ProfileName) -> CommandResult<Value> {
    let p = find_profile(ctx, &a.name)?;
    if p.builtin {
        return Err(CommandError::Rejected(
            "built-in profiles cannot be deleted".into(),
        ));
    }
    ctx.save_doc(DocTable::InvProfile, &profile_id(&p.name), None)?;
    Ok(json!({"deleted": p.name}))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileArgs {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    content_base64: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

fn file_bytes(a: &FileArgs) -> CommandResult<Vec<u8>> {
    use base64::Engine;
    match (&a.content, &a.content_base64) {
        (Some(c), None) => Ok(c.as_bytes().to_vec()),
        (None, Some(b)) => base64::engine::general_purpose::STANDARD
            .decode(b.trim())
            .map_err(|e| invalid(format!("content_base64 is not valid base64: {e}"))),
        _ => Err(invalid("give exactly one of content or content_base64")),
    }
}

fn profile_suggest(ctx: &Ctx<'_>, a: FileArgs) -> CommandResult<Value> {
    let _ = ctx;
    let bytes = file_bytes(&a)?;
    let s = mk_import::suggest(&bytes, a.name.as_deref()).map_err(|e| invalid(e.to_string()))?;
    Ok(serde_json::to_value(s)?)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreviewArgs {
    #[schemars(with = "Value")]
    profile: InvProfile,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    content_base64: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// One neutral row for the profile editor's preview.
fn neutral(r: &InvRow) -> Value {
    json!({
        "line": r.line,
        "date": r.date,
        "action": action_word(r.action),
        "security": r.security,
        "quantity": r.quantity.map(|q| format_amount(q, None)),
        "price": r.price.map(|p| p.normalize().to_string()),
        "commission": format_amount(r.commission, Some(2)),
        "amount": r.amount.map(|a| format_amount(a, Some(2))),
        "kind": r.kind,
        "memo": r.memo,
        "unsupported": r.unsupported,
        "needs_review": r.needs_review,
        "notes": r.notes,
    })
}

pub(crate) fn preview_rows(st: &Statement) -> Vec<Value> {
    let mut rows: Vec<(usize, Value)> = Vec::new();
    for s in &st.sections {
        for r in &s.inv_rows {
            rows.push((r.line, neutral(r)));
        }
        for c in &s.rows {
            rows.push((
                c.line,
                json!({"line": c.line, "date": c.date, "action": "cash",
                       "amount": format_amount(c.amount, Some(2)), "memo": c.payee}),
            ));
        }
    }
    rows.sort_by_key(|(l, _)| *l);
    rows.into_iter().take(20).map(|(_, v)| v).collect()
}

fn profile_preview(ctx: &Ctx<'_>, a: PreviewArgs) -> CommandResult<Value> {
    let _ = ctx;
    let bytes = file_bytes(&FileArgs {
        content: a.content.clone(),
        content_base64: a.content_base64.clone(),
        name: a.name.clone(),
    })?;
    match mk_import::parse_with_profile(&bytes, &a.profile, a.name.as_deref()) {
        Ok(st) => Ok(json!({"rows": preview_rows(&st), "warnings": st.warnings, "error": null})),
        Err(e) => Ok(json!({"rows": [], "warnings": [], "error": e.to_string()})),
    }
}

/// Parse a broker file with a matching (or named) investment profile, or report that
/// it needs one.
pub(crate) enum ProfileParse {
    Parsed(Statement, String),
    NeedsProfile(Value),
    NotInvestment,
}

pub(crate) fn parse_broker_file(
    ctx: &Ctx<'_>,
    bytes: &[u8],
    format: &str,
    profile: Option<&str>,
    file_name: Option<&str>,
) -> CommandResult<ProfileParse> {
    let profiles = all_profiles(ctx)?;
    let chosen = match profile {
        Some(n) => profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(n.trim()))
            .cloned(),
        None => profiles
            .iter()
            .find(|p| mk_import::profile_matches(bytes, p))
            .cloned(),
    };
    match chosen {
        Some(p) => {
            if !is_enabled(ctx)? {
                return Err(CommandError::ModuleDisabled {
                    command: "import.stage".into(),
                    module: crate::investments::INVESTMENTS.into(),
                });
            }
            let st = mk_import::parse_with_profile(bytes, &p, file_name)
                .map_err(|e| invalid(e.to_string()))?;
            Ok(ProfileParse::Parsed(st, p.name))
        }
        None if format == "csv" => Ok(ProfileParse::NotInvestment),
        None => {
            let s = mk_import::suggest(bytes, file_name).map_err(|e| invalid(e.to_string()))?;
            Ok(ProfileParse::NeedsProfile(
                json!({ "needs_inv_profile": s }),
            ))
        }
    }
}

/// `inv_profile.save` / `inv_profile.delete` from JSON arguments (definition installs).
pub(crate) fn profile_save_json(ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
    profile_save(ctx, crate::parse_args(args)?)
}

pub(crate) fn profile_delete_json(ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
    profile_delete(ctx, crate::parse_args(args)?)
}
