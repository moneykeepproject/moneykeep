//! Option rows of an investment import (connectivity-brokerage.md revision 5 and
//! import-investments.md revision 5): which book contract a source contract is, the
//! pairing of an exercise or assignment with its share trade, the order within a day,
//! matching trades entered by hand, and what each row does to holdings and cash.
//!
//! `inv_import::classified` runs these in order: [`Day::plans`] and [`Day::events`]
//! before the rows are ordered, [`Day::order`] for each day, then [`Day::classify`]
//! for each option row.

use std::collections::{HashMap, HashSet};

use mk_core::currency::format_amount;
use mk_core::{AccountId, Date, Decimal, Reconcile, TransactionId, TxnStatus};
use mk_import::InvAction;
use mk_import::options::{CHECK_CONTRACT, KIND_UNSUPPORTED, NOT_SAID, OptionContract, OptionRight};
use serde::{Deserialize, Serialize};

use crate::accounts::Chart;
use crate::import::SectionDoc;
use crate::inv_import::{InvRowDoc, MoveIn, NewSec, SecChoice, SecRes};
use crate::inv_kinds::{Right, option_name, option_symbol};
use crate::investments::{
    Action, ActionArgs, InvMeta, Security, SecurityKind, meta_of, post, save_meta, sec_account_of,
};
use crate::txns::validate_change;
use crate::{CommandError, CommandResult, Ctx};

/// Days between an exercise or assignment and its share trade.
const SHARE_DAYS: i64 = 5;
/// Days after its expiration a contract's expiration may be reported.
const EXPIRE_DAYS: i64 = 7;
const NOT_ARRIVED: &str = "The share trade at the strike has not arrived yet";
pub(crate) const IGNORED_EARLIER: &str = "You ignored this earlier";

// ----- what a row records ------------------------------------------------------------------

/// The shares an exercise or assignment moves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Shares {
    /// Source key of the underlying.
    pub security: String,
    pub quantity: Decimal,
    pub buys: bool,
    pub strike: Decimal,
}

impl Shares {
    fn total(&self) -> Decimal {
        cents(self.quantity.checked_mul(self.strike).unwrap_or_default())
    }
}

/// A plain share trade in the books that an exercise or assignment replaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Replaced {
    pub txn: TransactionId,
    pub date: Date,
    pub shares: Decimal,
    pub commission: Decimal,
    /// Why it cannot be replaced.
    #[serde(default)]
    pub problem: Option<String>,
    /// The batch's row of this share trade, when it was entered by hand before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
}

/// A trade entered by hand that may be this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Suspect {
    pub txn: TransactionId,
    pub date: Date,
    pub amount: Option<Decimal>,
}

/// What an option row records, decided when it is classified.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Plan {
    pub action: InvAction,
    /// Source key of the contract.
    pub security: String,
    pub date: Date,
    pub quantity: Option<Decimal>,
    pub commission: Decimal,
    /// Cash moved, without a sign.
    pub amount: Option<Decimal>,
    pub memo: String,
    /// On written contracts.
    pub written: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares: Option<Shares>,
    /// Ids of the rows recorded with this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
    /// This row and `with` hold the share trade.
    #[serde(default)]
    pub has_shares: bool,
    /// This row and `with` hold the option event.
    #[serde(default)]
    pub has_event: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<Replaced>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suspect: Option<Suspect>,
}

fn cents(d: Decimal) -> Decimal {
    let mut x = d.round_dp(2);
    x.rescale(2);
    x
}

fn add(a: Decimal, b: Decimal) -> Decimal {
    a.checked_add(b).unwrap_or(a)
}

fn sub(a: Decimal, b: Decimal) -> Decimal {
    a.checked_sub(b).unwrap_or(a)
}

fn count(q: Decimal, what: &str) -> String {
    let s = if q == Decimal::ONE { "" } else { "s" };
    format!("{} {what}{s}", format_amount(q, None))
}

pub(crate) fn is_option_action(a: InvAction) -> bool {
    is_trade(a) || is_event(a) || a == InvAction::OptionExpire
}

fn is_trade(a: InvAction) -> bool {
    matches!(
        a,
        InvAction::OptionBuy
            | InvAction::OptionSell
            | InvAction::OptionWrite
            | InvAction::OptionCover
            | InvAction::OptionBuyAny
            | InvAction::OptionSellAny
    )
}

fn is_event(a: InvAction) -> bool {
    matches!(a, InvAction::OptionExercise | InvAction::OptionAssigned)
}

impl InvRowDoc {
    /// The action this row records.
    pub(crate) fn act(&self) -> InvAction {
        self.plan.as_ref().map_or(self.row.action, |p| p.action)
    }

    pub(crate) fn on(&self) -> Date {
        self.plan.as_ref().map_or(self.row.date, |p| p.date)
    }

    pub(crate) fn sec_key(&self) -> Option<&str> {
        match &self.plan {
            Some(p) => Some(p.security.as_str()),
            None => self.row.security.as_deref(),
        }
    }

    /// What recording this row adds to each security (source key, units), splits
    /// aside.
    pub(crate) fn moves(&self) -> Vec<(String, Decimal)> {
        let Some(key) = self.sec_key().map(str::to_owned) else {
            return Vec::new();
        };
        let q = match &self.plan {
            Some(p) => p.quantity,
            None => self.row.quantity,
        }
        .unwrap_or_default();
        let written = self.plan.as_ref().is_some_and(|p| p.written);
        let mut out = Vec::new();
        if self.overrides.move_in == Some(true)
            && let Some(p) = &self.proposal
        {
            let n = if p.of == MoveOf::Written {
                -p.quantity
            } else {
                p.quantity
            };
            out.push((p.security.clone().unwrap_or_else(|| key.clone()), n));
        }
        let signed = match self.act() {
            InvAction::Buy
            | InvAction::Reinvest
            | InvAction::SharesIn
            | InvAction::OptionBuy
            | InvAction::OptionBuyAny
            | InvAction::OptionCover
            | InvAction::OptionAssigned => q,
            InvAction::OptionExpire if written => q,
            InvAction::Sell
            | InvAction::SharesOut
            | InvAction::OptionSell
            | InvAction::OptionSellAny
            | InvAction::OptionWrite
            | InvAction::WrittenIn
            | InvAction::OptionExercise
            | InvAction::OptionExpire => -q,
            _ => return out,
        };
        out.push((key, signed));
        if let Some(p) = &self.plan
            && let Some(s) = &p.shares
            && p.replaces.is_empty()
        {
            let n = if s.buys { s.quantity } else { -s.quantity };
            out.push((s.security.clone(), n));
        }
        out
    }

    /// What recording this row adds to the account's cash.
    pub(crate) fn cash(&self) -> Decimal {
        let amount = match &self.plan {
            Some(p) if !p.replaces.is_empty() => None,
            Some(p) => p.amount,
            None => self.row.amount,
        }
        .unwrap_or_default();
        match self.act() {
            InvAction::Buy
            | InvAction::Fee
            | InvAction::OptionBuy
            | InvAction::OptionBuyAny
            | InvAction::OptionCover => -amount,
            InvAction::Sell
            | InvAction::Dividend
            | InvAction::Interest
            | InvAction::ReturnOfCapital
            | InvAction::CashInLieu
            | InvAction::OptionSell
            | InvAction::OptionSellAny
            | InvAction::OptionWrite => amount,
            InvAction::OptionExercise | InvAction::OptionAssigned => {
                let buys = self
                    .plan
                    .as_ref()
                    .and_then(|p| p.shares.as_ref())
                    .is_some_and(|s| s.buys);
                if buys { -amount } else { amount }
            }
            _ => Decimal::ZERO,
        }
    }
}

/// What a "move in first" proposal moves in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MoveOf {
    #[default]
    Shares,
    /// Option contracts held.
    Contracts,
    /// Option contracts written.
    Written,
}

// ----- contracts -----------------------------------------------------------------------------

pub(crate) fn right_of(r: OptionRight) -> Right {
    match r {
        OptionRight::Call => Right::Call,
        OptionRight::Put => Right::Put,
    }
}

/// The book's option with these terms on the underlying `under` (a security id).
pub(crate) fn existing_option<'a>(
    all: &'a [Security],
    under: &'a str,
    c: &'a OptionContract,
) -> Option<&'a Security> {
    same_option(all, under, c).find(|s| {
        s.option
            .as_ref()
            .is_some_and(|o| o.multiplier == c.multiplier)
    })
}

/// Options that differ from these terms by their multiplier at most.
fn same_option<'a>(
    all: &'a [Security],
    under: &'a str,
    c: &'a OptionContract,
) -> impl Iterator<Item = &'a Security> {
    all.iter().filter(move |s| {
        s.option.as_ref().is_some_and(|o| {
            o.underlying == under
                && o.right == right_of(c.right)
                && o.strike == c.strike
                && o.expiration == c.expiration
        })
    })
}

/// Resolve a section's options, once its other securities are resolved. `mapped` is
/// the remembered security of each option's source key.
pub(crate) fn resolve(sec: &mut SectionDoc, all: &[Security], mapped: &HashMap<String, String>) {
    let unders: HashMap<String, SecRes> = sec
        .securities
        .iter()
        .filter(|r| !is_option(r))
        .map(|r| (r.source.key.clone(), r.clone()))
        .collect();
    let option = |id: &str| {
        all.iter()
            .find(|s| s.id == id && s.kind == SecurityKind::OptionContract)
            .map(|s| s.id.clone())
    };
    for r in sec.securities.iter_mut().filter(|r| is_option(r)) {
        r.why = None;
        let Some(c) = &r.source.option else {
            r.how = "unsupported".into();
            continue;
        };
        if let Some(SecChoice::Existing { security }) = &r.choice
            && let Some(id) = option(security)
        {
            r.security = Some(id);
            r.how = "user".into();
            continue;
        }
        if let Some(id) = mapped.get(&r.source.key).and_then(|id| option(id)) {
            r.security = Some(id);
            r.how = "mapping".into();
            continue;
        }
        let Some(under) = unders.get(&c.underlying) else {
            r.how = "unsupported".into();
            r.why = Some(NOT_SAID.into());
            continue;
        };
        let book = under
            .security
            .as_ref()
            .and_then(|id| all.iter().find(|s| s.id == *id));
        let allowed = match (book, &under.proposed) {
            (Some(s), _) => matches!(s.kind, SecurityKind::Stock | SecurityKind::Etf),
            (None, Some(p)) => matches!(p.kind.as_str(), "stock" | "etf"),
            (None, None) => false,
        };
        if !allowed {
            r.how = "unsupported".into();
            r.why = Some(KIND_UNSUPPORTED.into());
            continue;
        }
        if let Some(s) = book.and_then(|u| existing_option(all, &u.id, c)) {
            r.security = Some(s.id.clone());
            r.how = "terms".into();
            continue;
        }
        let symbol = book
            .map(|u| u.symbol.clone())
            .or_else(|| under.proposed.as_ref().map(|p| p.symbol.clone()))
            .unwrap_or_default()
            .to_ascii_uppercase();
        let right = right_of(c.right);
        let n = NewSec {
            symbol: option_symbol(&symbol, c.expiration, right, c.strike),
            name: option_name(&symbol, c.expiration, right, c.strike),
            kind: "option".into(),
            basis_method: "fifo".into(),
            coupon_rate: None,
            maturity: None,
            payments_per_year: None,
        };
        r.problem = if book.is_some_and(|u| same_option(all, &u.id, c).next().is_some()) {
            Some(format!(
                "{} is already in your book with another number of shares per contract; use it or skip these rows",
                n.symbol
            ))
        } else if all.iter().any(|s| s.symbol == n.symbol) {
            Some(format!(
                "{} is already a different security; use it or skip these rows",
                n.symbol
            ))
        } else if symbol.is_empty() {
            Some("enter a symbol for the underlying first".into())
        } else if mk_core::currency::decimal_places(c.strike) > 4
            || !mk_core::CommodityCode::is_option_form(&n.symbol)
        {
            Some(format!("{} cannot be used as a symbol", n.symbol))
        } else {
            None
        };
        r.proposed = Some(n);
        r.how = "new".into();
    }
}

pub(crate) fn is_option(r: &SecRes) -> bool {
    r.source.kind.as_deref() == Some("option")
}

/// One name for a security whatever source key it came under.
pub(crate) fn ident(sec: &SectionDoc, key: &str) -> String {
    match sec.securities.iter().find(|r| r.source.key == key) {
        Some(SecRes {
            security: Some(id), ..
        }) => format!("id:{id}"),
        Some(SecRes {
            proposed: Some(p), ..
        }) => format!("new:{}", p.symbol.to_ascii_uppercase()),
        _ => key.to_owned(),
    }
}

/// A row's contract.
#[derive(Debug, Clone)]
struct Terms {
    call: bool,
    strike: Decimal,
    expiration: Date,
    multiplier: Decimal,
    /// Source key and name of the underlying.
    under_key: String,
    under: String,
}

fn terms(sec: &SectionDoc, all: &[Security], key: &str) -> Option<Terms> {
    let r = sec.securities.iter().find(|r| r.source.key == key)?;
    let source = r.source.option.as_ref()?;
    let under_key = source.underlying.clone();
    let book = r
        .security
        .as_ref()
        .and_then(|id| all.iter().find(|s| s.id == *id))
        .and_then(|s| s.option.as_ref());
    Some(match book {
        Some(o) => Terms {
            call: o.right == Right::Call,
            strike: o.strike,
            expiration: o.expiration,
            multiplier: o.multiplier,
            under: format!("id:{}", o.underlying),
            under_key,
        },
        None => Terms {
            call: source.right == OptionRight::Call,
            strike: source.strike,
            expiration: source.expiration,
            multiplier: source.multiplier,
            under: ident(sec, &under_key),
            under_key,
        },
    })
}

// ----- the book as rows need it -------------------------------------------------------------

/// Units held per account and date, read once.
#[derive(Debug, Default)]
pub(crate) struct Held {
    by: HashMap<AccountId, Vec<(Date, Decimal)>>,
}

impl Held {
    pub(crate) fn load(ctx: &Ctx<'_>) -> CommandResult<Held> {
        let mut by: HashMap<AccountId, Vec<(Date, Decimal)>> = HashMap::new();
        for r in ctx.tx.posted_splits(None)? {
            by.entry(r.account).or_default().push((r.date, r.quantity));
        }
        Ok(Held { by })
    }

    pub(crate) fn on(&self, account: AccountId, date: Date) -> Decimal {
        self.by.get(&account).map_or(Decimal::ZERO, |v| {
            v.iter()
                .filter(|(d, _)| *d <= date)
                .fold(Decimal::ZERO, |a, (_, q)| add(a, *q))
        })
    }

    /// Whether written contracts were open when something was bought on `date`.
    fn written_before(&self, account: AccountId, date: Date) -> bool {
        let Some(v) = self.by.get(&account) else {
            return false;
        };
        let before = v
            .iter()
            .filter(|(d, q)| *d < date || (*d == date && q.is_sign_negative()))
            .fold(Decimal::ZERO, |a, (_, q)| add(a, *q));
        before < Decimal::ZERO
    }
}

/// What classifying the option rows of one section needs.
pub(crate) struct Day<'a, 'c> {
    pub ctx: &'a Ctx<'c>,
    pub chart: &'a Chart,
    pub all: &'a [Security],
    pub metas: &'a HashMap<TransactionId, InvMeta>,
    pub held: &'a Held,
    pub window: i64,
    pub sec: &'a SectionDoc,
    pub target: AccountId,
}

/// Rows still to be classified (not duplicates, reversals or unsupported), and those
/// among them the user skipped or ignored before.
pub(crate) struct Open<'a> {
    pub live: &'a HashSet<usize>,
    pub earlier: &'a HashMap<usize, &'static str>,
}

impl Open<'_> {
    fn has(&self, i: usize) -> bool {
        self.live.contains(&i) && !self.earlier.contains_key(&i)
    }
}

impl Day<'_, '_> {
    fn sec_id(&self, key: &str) -> Option<String> {
        self.sec
            .securities
            .iter()
            .find(|r| r.source.key == key)
            .and_then(|r| r.security.clone())
    }

    /// Book units of a source security on a date.
    pub(crate) fn book(&self, key: &str, date: Date) -> Decimal {
        self.sec_id(key)
            .and_then(|id| self.all.iter().find(|s| s.id == id))
            .and_then(|s| sec_account_of(self.chart, self.target, &s.symbol))
            .map_or(Decimal::ZERO, |a| self.held.on(a, date))
    }

    fn symbol(&self, key: &str) -> String {
        let r = self.sec.securities.iter().find(|r| r.source.key == key);
        r.and_then(|r| r.security.as_ref())
            .and_then(|id| self.all.iter().find(|s| s.id == *id))
            .map(|s| s.symbol.clone())
            .or_else(|| r.and_then(|r| r.proposed.as_ref().map(|p| p.symbol.clone())))
            .unwrap_or_else(|| key.to_owned())
    }

    /// Give every live option row its starting plan.
    pub(crate) fn plans(&self, rows: &mut [InvRowDoc], live: &HashSet<usize>) {
        for (i, r) in rows.iter_mut().enumerate() {
            if !live.contains(&i) || !is_option_action(r.row.action) {
                continue;
            }
            let Some(key) = r.row.security.clone() else {
                continue;
            };
            let Some(t) = terms(self.sec, self.all, &key) else {
                continue;
            };
            let mut p = Plan {
                action: r.row.action,
                security: key,
                date: r.row.date,
                quantity: r.row.quantity,
                commission: r.row.commission,
                amount: r.row.amount,
                memo: r.row.memo.clone(),
                written: r.row.link.written,
                shares: None,
                with: Vec::new(),
                has_shares: false,
                has_event: is_event(r.row.action),
                replaces: Vec::new(),
                suspect: None,
            };
            if p.action == InvAction::OptionExpire {
                let late = t.expiration.days_until(r.row.date);
                if (1..=EXPIRE_DAYS).contains(&late) {
                    p.date = t.expiration;
                    p.memo = format!("{} (dated {} by the brokerage)", p.memo, r.row.date)
                        .trim()
                        .to_owned();
                }
                p.amount = None;
                p.commission = Decimal::ZERO;
            }
            if is_event(p.action) {
                p.written = p.action == InvAction::OptionAssigned;
                p.shares = shares_of(&t, p.action, p.quantity.unwrap_or_default());
                set_cash(&mut p, Decimal::ZERO);
            }
            r.plan = Some(p);
        }
    }

    /// Pair exercises and assignments with their share trades (part 3), match those
    /// already in the books, and find the plain trades to replace.
    pub(crate) fn events(
        &self,
        rows: &mut [InvRowDoc],
        open: &Open<'_>,
        used: &mut HashSet<TransactionId>,
    ) -> CommandResult<()> {
        let mut events: Vec<usize> = open
            .live
            .iter()
            .copied()
            .filter(|i| {
                open.has(*i)
                    && rows
                        .get(*i)
                        .and_then(|r| r.plan.as_ref())
                        .is_some_and(|p| p.shares.is_some())
            })
            .collect();
        events.sort_by_key(|i| {
            rows.get(*i)
                .map(|r| (r.row.date, r.row.external_id.clone(), r.index))
        });
        // Share trades the user entered by hand already belong to those entries, so the
        // event replaces the entry (case 4) instead of recording the shares again.
        let typed = if events.is_empty() {
            HashMap::new()
        } else {
            self.typed_trades(rows, open, used)?
        };
        let mut taken: HashSet<usize> = typed.keys().copied().collect();
        let mut paired: HashSet<usize> = HashSet::new();
        // One event, one share trade.
        for named in [true, false] {
            for &e in &events {
                if paired.contains(&e) {
                    continue;
                }
                let Some(need) = shares_at(rows, e).map(|s| s.quantity) else {
                    continue;
                };
                let best = self
                    .candidates(rows, e, open, &taken, named)
                    .into_iter()
                    .filter(|c| quantity_at(rows, *c) == Some(need))
                    .min_by_key(|c| closeness(rows, e, *c));
                if let Some(s) = best {
                    self.pair(rows, e, s);
                    taken.insert(s);
                    paired.insert(e);
                }
            }
        }
        // One event, several share trades with the same total.
        let left: Vec<usize> = events
            .iter()
            .copied()
            .filter(|e| !paired.contains(e))
            .collect();
        for &e in &left {
            let mine = self.candidates(rows, e, open, &taken, false);
            let contested = left.iter().any(|o| {
                *o != e
                    && !paired.contains(o)
                    && self
                        .candidates(rows, *o, open, &taken, false)
                        .iter()
                        .any(|c| mine.contains(c))
            });
            if mine.len() > 1 && !contested && self.split_event(rows, e, &mine) {
                taken.extend(mine);
                paired.insert(e);
            }
        }
        // Several events of one contract and date, one share trade.
        for &e in &left {
            if paired.contains(&e) {
                continue;
            }
            let same: Vec<usize> = left
                .iter()
                .copied()
                .filter(|o| !paired.contains(o) && same_event(rows, e, *o))
                .collect();
            let total = same
                .iter()
                .filter_map(|o| shares_at(rows, *o))
                .fold(Decimal::ZERO, |a, s| add(a, s.quantity));
            let one = self
                .candidates(rows, e, open, &taken, false)
                .into_iter()
                .filter(|c| quantity_at(rows, *c) == Some(total))
                .min_by_key(|c| closeness(rows, e, *c));
            if let (Some(s), true) = (one, same.len() > 1) {
                self.join_events(rows, &same, s);
                taken.insert(s);
                paired.extend(same);
            }
        }
        // Already in the books: entered by hand, or recorded before its share trade.
        self.match_events(rows, open, used)?;
        for &e in &events {
            if paired.contains(&e) || rows.get(e).is_none_or(|r| r.class == "match") {
                continue;
            }
            // Part 3, case 4: the share trade is in the books as a plain one.
            if rows
                .get(e)
                .is_some_and(|r| r.overrides.replace != Some(false))
                && self.replace(rows, e, used, &typed)?
            {
                continue;
            }
            let near = self.candidates(rows, e, open, &taken, false);
            let Some(r) = rows.get_mut(e) else { continue };
            r.needs_review = true;
            if near.is_empty() {
                r.notes.push(NOT_ARRIVED.into());
                continue;
            }
            let n = shares_at(std::slice::from_ref(r), 0).map_or(Decimal::ZERO, |s| s.quantity);
            let text = format!(
                "The share trades at the strike do not add up to {}",
                count(n, "share")
            );
            r.notes.push(text.clone());
            for c in near {
                if let Some(s) = rows.get_mut(c) {
                    s.needs_review = true;
                    if !s.notes.contains(&text) {
                        s.notes.push(text.clone());
                    }
                }
            }
        }
        Ok(())
    }

    /// Share trades in the batch that could belong to event `e`. With `named` only the
    /// one its source names, whatever its date; else those within [`SHARE_DAYS`].
    fn candidates(
        &self,
        rows: &[InvRowDoc],
        e: usize,
        open: &Open<'_>,
        taken: &HashSet<usize>,
        named: bool,
    ) -> Vec<usize> {
        let (Some(r), Some(s)) = (rows.get(e), shares_at(rows, e)) else {
            return Vec::new();
        };
        let under = ident(self.sec, &s.security);
        let side = if s.buys {
            InvAction::Buy
        } else {
            InvAction::Sell
        };
        let mut out: Vec<usize> = open
            .live
            .iter()
            .copied()
            .filter(|c| open.has(*c) && !taken.contains(c))
            .filter(|c| {
                rows.get(*c).is_some_and(|x| {
                    x.row.action == side
                        && x.row.price == Some(s.strike)
                        && x.row
                            .security
                            .as_deref()
                            .is_some_and(|k| ident(self.sec, k) == under)
                        && if named {
                            r.row.link.related.is_some() && r.row.link.related == x.row.external_id
                        } else {
                            r.row.date.days_until(x.row.date).abs() <= SHARE_DAYS
                        }
                })
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// Case 1: the event's row records both.
    fn pair(&self, rows: &mut [InvRowDoc], e: usize, s: usize) {
        let Some((id, date, fee)) = rows.get(s).and_then(|x| {
            let sh = shares_at(rows, e)?;
            Some((x.id.clone(), x.row.date, fee_of(x, &sh)))
        }) else {
            return;
        };
        if let Some(r) = rows.get_mut(e) {
            if let Some(p) = &mut r.plan {
                p.date = date;
                p.with.push(id);
                p.has_shares = true;
            }
            charge(r, fee);
        }
        self.absorb(rows, s);
    }

    /// Case 2, more share trades than events: each share trade's row records its part.
    fn split_event(&self, rows: &mut [InvRowDoc], e: usize, trades: &[usize]) -> bool {
        let Some((plan, id, sh)) = rows
            .get(e)
            .and_then(|r| Some((r.plan.clone()?, r.id.clone(), shares_at(rows, e)?)))
        else {
            return false;
        };
        let per = plan
            .quantity
            .filter(|q| !q.is_zero())
            .and_then(|q| sh.quantity.checked_div(q))
            .unwrap_or_default();
        let parts: Vec<(usize, Decimal)> = trades
            .iter()
            .filter_map(|t| Some((*t, quantity_at(rows, *t)?)))
            .collect();
        let total = parts.iter().fold(Decimal::ZERO, |a, (_, q)| add(a, *q));
        let whole = |q: Decimal| {
            q.checked_div(per)
                .filter(|c| c.fract().is_zero() && !c.is_zero())
                .map(|c| c.normalize())
        };
        if total != sh.quantity || parts.iter().any(|(_, q)| whole(*q).is_none()) {
            return false;
        }
        let review = rows.get(e).map(|r| (r.needs_review, r.notes.clone()));
        for (n, (t, q)) in parts.iter().enumerate() {
            let Some(r) = rows.get_mut(*t) else { continue };
            let mut p = plan.clone();
            p.quantity = whole(*q);
            p.date = r.row.date;
            p.has_shares = true;
            p.has_event = n == 0;
            p.memo = r.row.memo.clone();
            let part = Shares {
                quantity: *q,
                ..sh.clone()
            };
            let fee = fee_of(r, &part);
            p.shares = Some(part);
            if n == 0 {
                p.with.push(id.clone());
                if let Some((true, notes)) = &review {
                    r.needs_review = true;
                    r.notes.extend(notes.iter().cloned());
                }
            }
            r.plan = Some(p);
            charge(r, fee);
        }
        self.absorb(rows, e);
        true
    }

    /// Case 2, more events than share trades: each event's row records its part; the
    /// first carries the share trade's commission.
    fn join_events(&self, rows: &mut [InvRowDoc], events: &[usize], s: usize) {
        let total = events
            .iter()
            .filter_map(|e| shares_at(rows, *e))
            .reduce(|a, b| Shares {
                quantity: add(a.quantity, b.quantity),
                ..a
            });
        let Some((id, date, fee)) = rows
            .get(s)
            .zip(total)
            .map(|(x, t)| (x.id.clone(), x.row.date, fee_of(x, &t)))
        else {
            return;
        };
        for (n, e) in events.iter().enumerate() {
            let Some(r) = rows.get_mut(*e) else { continue };
            if let Some(p) = &mut r.plan {
                p.date = date;
                p.has_shares = true;
                if n == 0 {
                    p.with.push(id.clone());
                }
            }
            charge(r, if n == 0 { fee } else { Decimal::ZERO });
        }
        self.absorb(rows, s);
    }

    /// A row recorded with another one.
    fn absorb(&self, rows: &mut [InvRowDoc], i: usize) {
        if let Some(r) = rows.get_mut(i) {
            r.class = "paired".into();
            r.action = "skip".into();
            r.needs_review = false;
            r.plan = None;
        }
    }

    /// Posted investment transactions of this account no row has claimed.
    fn free(&self, used: &HashSet<TransactionId>) -> CommandResult<Vec<(&InvMeta, bool)>> {
        let mut out = Vec::new();
        for m in self.metas.values() {
            if m.account != Some(self.target) || used.contains(&m.txn) {
                continue;
            }
            let Some(t) = self.ctx.tx.transaction(m.txn)? else {
                continue;
            };
            if t.status == TxnStatus::Posted {
                out.push((m, t.splits.iter().any(|s| s.fingerprint.is_some())));
            }
        }
        out.sort_by_key(|(m, _)| (m.date, m.txn));
        Ok(out)
    }

    fn match_events(
        &self,
        rows: &mut [InvRowDoc],
        open: &Open<'_>,
        used: &mut HashSet<TransactionId>,
    ) -> CommandResult<()> {
        let booked: Vec<(&InvMeta, bool)> = self
            .free(used)?
            .into_iter()
            .filter(|(m, _)| matches!(m.action, Action::OptionExercise | Action::OptionAssigned))
            .collect();
        if booked.is_empty() {
            return Ok(());
        }
        let near = self.window.max(SHARE_DAYS);
        for (i, r) in rows.iter_mut().enumerate() {
            if !open.has(i) || r.class == "paired" || r.overrides.skip == Some(true) {
                continue;
            }
            let Some(p) = r.plan.clone().filter(|p| p.shares.is_some()) else {
                continue;
            };
            let id = self.sec_id(&p.security);
            let hit = booked.iter().find(|(m, imported)| {
                let x = m.extra.clone().unwrap_or_default();
                // Recorded by an earlier import without the mark: its event is known.
                let event_known = x.event_known || (*imported && !x.shares_known);
                !used.contains(&m.txn)
                    && Some(m.action) == action_of(p.action)
                    && m.security.is_some()
                    && m.security == id
                    && m.quantity == p.quantity
                    && !(p.has_event && event_known)
                    && !(p.has_shares && x.shares_known)
                    && m.date.days_until(p.date).abs() <= near
            });
            if let Some((m, _)) = hit {
                used.insert(m.txn);
                matched(r, m, p.has_shares.then_some(p.commission));
            }
        }
        // Share trades of an event recorded before them.
        for (m, imported) in &booked {
            let x = m.extra.clone().unwrap_or_default();
            if used.contains(&m.txn) || x.shares_known || !(x.event_known || *imported) {
                // Not yet claimed by its event either: the share trade may come first.
                if used.contains(&m.txn) || x.shares_known {
                    continue;
                }
            }
            let (Some(n), Some(under)) = (x.shares, m.security2.clone()) else {
                continue;
            };
            let buys = (x.right == Some(Right::Call)) != x.short;
            let side = if buys {
                InvAction::Buy
            } else {
                InvAction::Sell
            };
            let found: Vec<usize> = (0..rows.len())
                .filter(|i| open.has(*i))
                .filter(|i| {
                    rows.get(*i).is_some_and(|r| {
                        r.class == "new"
                            && r.plan.is_none()
                            && r.row.action == side
                            && r.row.price == m.price
                            && r.overrides.skip != Some(true)
                            && r.row
                                .security
                                .as_deref()
                                .and_then(|k| self.sec_id(k))
                                .is_some_and(|id| id == under)
                            && m.date.days_until(r.row.date).abs() <= SHARE_DAYS
                    })
                })
                .collect();
            let one = found
                .iter()
                .copied()
                .filter(|i| quantity_at(rows, *i) == Some(n))
                .min_by_key(|i| {
                    rows.get(*i).map(|r| {
                        (
                            m.date.days_until(r.row.date).abs(),
                            r.row.external_id.clone(),
                        )
                    })
                });
            let total = found
                .iter()
                .filter_map(|i| quantity_at(rows, *i))
                .fold(Decimal::ZERO, add);
            let all = match one {
                Some(i) => vec![i],
                None if total == n => found,
                None => continue,
            };
            used.insert(m.txn);
            let fee = all
                .iter()
                .filter_map(|i| rows.get(*i))
                .filter_map(|r| {
                    let part = Shares {
                        security: String::new(),
                        quantity: r.row.quantity?,
                        buys,
                        strike: r.row.price?,
                    };
                    Some(fee_of(r, &part))
                })
                .fold(Decimal::ZERO, add);
            for i in all {
                if let Some(r) = rows.get_mut(i) {
                    matched(r, m, Some(fee));
                }
            }
        }
        Ok(())
    }

    /// Plain share trades of the batch that match one entered by hand, with it.
    fn typed_trades(
        &self,
        rows: &[InvRowDoc],
        open: &Open<'_>,
        used: &HashSet<TransactionId>,
    ) -> CommandResult<HashMap<usize, TransactionId>> {
        let booked: Vec<&InvMeta> = self
            .free(used)?
            .into_iter()
            .filter(|(m, imported)| !imported && matches!(m.action, Action::Buy | Action::Sell))
            .map(|(m, _)| m)
            .collect();
        let mut out = HashMap::new();
        let mut claimed: HashSet<TransactionId> = HashSet::new();
        for (i, r) in rows.iter().enumerate().filter(|(i, _)| open.has(*i)) {
            let side = match r.row.action {
                InvAction::Buy => Action::Buy,
                InvAction::Sell => Action::Sell,
                _ => continue,
            };
            let Some(id) = r.row.security.as_deref().and_then(|k| self.sec_id(k)) else {
                continue;
            };
            let hit = booked.iter().find(|m| {
                !claimed.contains(&m.txn)
                    && m.action == side
                    && m.security.as_deref() == Some(id.as_str())
                    && m.quantity == r.row.quantity
                    && m.amount == r.row.amount
                    && m.date.days_until(r.row.date).abs() <= self.window
            });
            if let Some(m) = hit {
                claimed.insert(m.txn);
                out.insert(i, m.txn);
            }
        }
        Ok(out)
    }

    /// Case 4: the share trade is in the books as a plain buy or sale.
    fn replace(
        &self,
        rows: &mut [InvRowDoc],
        e: usize,
        used: &mut HashSet<TransactionId>,
        typed: &HashMap<usize, TransactionId>,
    ) -> CommandResult<bool> {
        let Some(sh) = shares_at(rows, e) else {
            return Ok(false);
        };
        let Some(under) = self.sec_id(&sh.security) else {
            return Ok(false);
        };
        let Some(r) = rows.get_mut(e) else {
            return Ok(false);
        };
        let named = match &r.row.link.related {
            Some(x) => crate::inv_import::fingerprint_txn(
                self.ctx,
                self.chart,
                self.target,
                &format!("ext:{}:{x}", self.target),
            )?,
            None => None,
        };
        let side = if sh.buys { Action::Buy } else { Action::Sell };
        let date = r.row.date;
        let found: Vec<&InvMeta> = self
            .free(used)?
            .into_iter()
            .map(|(m, _)| m)
            .filter(|m| {
                m.action == side
                    && m.security.as_deref() == Some(under.as_str())
                    && m.price == Some(sh.strike)
                    && (named == Some(m.txn) || m.date.days_until(date).abs() <= SHARE_DAYS)
            })
            .collect();
        let exact = found
            .iter()
            .copied()
            .filter(|m| m.quantity == Some(sh.quantity))
            .min_by_key(|m| {
                (
                    named != Some(m.txn),
                    m.date.days_until(date).abs(),
                    m.date,
                    m.txn,
                )
            });
        let total = found
            .iter()
            .filter_map(|m| m.quantity)
            .fold(Decimal::ZERO, add);
        let per = sh
            .quantity
            .checked_div(
                r.plan
                    .as_ref()
                    .and_then(|p| p.quantity)
                    .unwrap_or(Decimal::ONE),
            )
            .unwrap_or_default();
        let whole = found.iter().all(|m| {
            m.quantity
                .and_then(|q| q.checked_div(per))
                .is_some_and(|c| c.fract().is_zero())
        });
        let take = match exact {
            Some(m) => vec![m],
            None if total == sh.quantity && whole => found,
            None if found.is_empty() => return Ok(false),
            None => {
                r.needs_review = true;
                r.notes.push(format!(
                    "Your book has share trades at the strike, but not for {}: check whether they belong to this",
                    count(sh.quantity, "share")
                ));
                return Ok(true);
            }
        };
        let mut replaces = Vec::new();
        let mut mine: Vec<usize> = Vec::new();
        for m in take {
            let row = typed.iter().find(|(_, t)| **t == m.txn).map(|(i, _)| *i);
            mine.extend(row);
            let q = m.quantity.unwrap_or_default();
            let part = Shares {
                quantity: q,
                ..sh.clone()
            };
            replaces.push(Replaced {
                txn: m.txn,
                date: m.date,
                shares: q,
                commission: cash_fee(m.amount, m.commission, &part),
                problem: self.cannot_replace(m, sh.buys)?,
                row: row.and_then(|i| rows.get(i)).map(|r| r.id.clone()),
            });
            used.insert(m.txn);
        }
        let Some(r) = rows.get_mut(e) else {
            return Ok(false);
        };
        for x in &replaces {
            r.notes.push(match &x.problem {
                Some(p) => p.clone(),
                None => format!(
                    "Replace the share trade: the {} of {} on {} is already in your book, and this takes its place",
                    if sh.buys { "purchase" } else { "sale" },
                    count(x.shares, "share"),
                    x.date
                ),
            });
        }
        let refused = replaces.iter().any(|x| x.problem.is_some());
        r.needs_review = r.needs_review || refused || r.overrides.replace != Some(true);
        let fee = replaces
            .iter()
            .fold(Decimal::ZERO, |a, x| add(a, x.commission));
        if let Some(p) = &mut r.plan {
            p.date = replaces.iter().map(|x| x.date).max().unwrap_or(p.date);
            p.with.extend(replaces.iter().filter_map(|x| x.row.clone()));
            p.replaces = replaces;
        }
        charge(r, fee);
        for i in mine {
            self.absorb(rows, i);
        }
        Ok(true)
    }

    fn cannot_replace(&self, m: &InvMeta, buys: bool) -> CommandResult<Option<String>> {
        let Some(t) = self.ctx.tx.transaction(m.txn)? else {
            return Ok(Some("The share trade is no longer in your book".into()));
        };
        if t.splits
            .iter()
            .any(|s| s.reconcile == Reconcile::Reconciled)
        {
            return Ok(Some(format!(
                "The share trade of {} is already in your book and reconciled, so it can't be replaced: undo that reconciliation first, or skip this row",
                m.date
            )));
        }
        if !buys {
            return Ok(None);
        }
        // Rows come in the order they are replayed.
        let mut after = false;
        for s in self.ctx.tx.posted_splits(None)? {
            if s.txn_id == m.txn {
                after = true;
            } else if after
                && Some(s.account) == m.sec_account
                && s.quantity.is_sign_negative()
                && !s.quantity.is_zero()
            {
                return Ok(Some(format!(
                    "The share trade of {} is already in your book, but shares were sold after it on {}, so it can't be replaced: void that sale first, or skip this row",
                    m.date, s.date
                )));
            }
        }
        Ok(None)
    }

    // ----- order within a day (part 4) -------------------------------------------------------

    /// Put one day's rows in the order they are recorded. `start` gives the units of a
    /// contract at the start of the day.
    pub(crate) fn order(
        &self,
        rows: &[InvRowDoc],
        day: &mut [usize],
        start: &dyn Fn(&str) -> Decimal,
    ) {
        let mut unders: HashSet<String> = HashSet::new();
        let mut trades: HashMap<String, Vec<Option<String>>> = HashMap::new();
        let mut keys: HashMap<String, String> = HashMap::new();
        for r in day.iter().filter_map(|i| rows.get(*i)) {
            let Some(p) = &r.plan else { continue };
            if let Some(t) = terms(self.sec, self.all, &p.security) {
                unders.insert(t.under);
            }
            if is_trade(p.action) {
                let id = ident(self.sec, &p.security);
                keys.entry(id.clone()).or_insert_with(|| p.security.clone());
                trades.entry(id).or_default().push(r.row.link.time.clone());
            }
        }
        if unders.is_empty() {
            return;
        }
        let written: HashMap<String, bool> = keys
            .iter()
            .map(|(id, key)| (id.clone(), start(key).is_sign_negative()))
            .collect();
        let timed = |id: &str| {
            trades.get(id).is_some_and(|v| {
                let set: HashSet<&String> = v.iter().flatten().collect();
                set.len() == v.len()
            })
        };
        let key = |i: &usize| -> (u8, String, u8, String, usize) {
            let Some(r) = rows.get(*i) else {
                return (9, String::new(), 0, String::new(), *i);
            };
            let plain = |rank| (rank, String::new(), 0, String::new(), r.index);
            if let Some(p) = &r.plan {
                if !is_trade(p.action) {
                    return plain(3);
                }
                let id = ident(self.sec, &p.security);
                if timed(&id) {
                    let t = r.row.link.time.clone().unwrap_or_default();
                    return (1, id, 0, t, r.index);
                }
                let w = written.get(&id).copied().unwrap_or(false);
                let step = match (p.action, w) {
                    (InvAction::OptionBuy | InvAction::OptionBuyAny, false) => 0,
                    (InvAction::OptionSell | InvAction::OptionSellAny, false) => 1,
                    (InvAction::OptionWrite, false) => 2,
                    (InvAction::OptionWrite | InvAction::OptionSellAny, true) => 0,
                    (InvAction::OptionCover | InvAction::OptionBuyAny, true) => 1,
                    (InvAction::OptionBuy, true) => 2,
                    _ => 3,
                };
                return (1, id, step, String::new(), r.index);
            }
            let brings = matches!(
                r.row.action,
                InvAction::Buy | InvAction::Reinvest | InvAction::SharesIn | InvAction::WrittenIn
            );
            let Some(k) = r.row.security.as_deref().filter(|_| brings) else {
                return plain(4);
            };
            let option = self
                .sec
                .securities
                .iter()
                .any(|s| s.source.key == k && is_option(s));
            if option {
                plain(0)
            } else if unders.contains(&ident(self.sec, k)) {
                plain(2)
            } else {
                plain(4)
            }
        };
        day.sort_by_cached_key(key);
    }

    // ----- one option row -----------------------------------------------------------------------

    /// Classify an option row that is not a duplicate, unsupported or already matched:
    /// decide its action, match what was entered by hand, and check the contracts and
    /// shares it needs. `delta` is what earlier rows of the batch add, by [`ident`].
    pub(crate) fn classify(
        &self,
        r: &mut InvRowDoc,
        delta: &HashMap<String, Decimal>,
        used: &mut HashSet<TransactionId>,
    ) -> CommandResult<()> {
        let Some(mut p) = r.plan.clone() else {
            return Ok(());
        };
        let have = |key: &str, date: Date| {
            let before = delta
                .get(&ident(self.sec, key))
                .copied()
                .unwrap_or_default();
            add(self.book(key, date), before)
        };
        if let Some(res) = self
            .sec
            .securities
            .iter()
            .find(|x| x.source.key == p.security)
            && res.problem.is_some()
        {
            review(r, CHECK_CONTRACT);
        }
        let skipped = r.overrides.skip == Some(true);
        if p.shares.is_none() && !skipped {
            // The user said which transaction this is.
            if let Some(t) = r.overrides.entered {
                used.insert(t);
                r.class = "match".into();
                r.action = "match".into();
                r.link = Some(t);
                r.needs_review = false;
                return Ok(());
            }
            let (same, other) = self.by_hand(&p, used)?;
            if let Some(m) = same {
                used.insert(m.txn);
                if let Some(a) = import_action(m.action) {
                    p.action = a;
                }
                r.plan = Some(p);
                r.class = "match".into();
                r.action = "match".into();
                r.link = Some(m.txn);
                return Ok(());
            }
            if let Some(m) = other {
                review(
                    r,
                    &format!(
                        "You may have entered this already: {}, {}",
                        m.date,
                        m.amount
                            .map(|a| format_amount(a, Some(2)))
                            .unwrap_or_default()
                    ),
                );
                p.suspect = Some(Suspect {
                    txn: m.txn,
                    date: m.date,
                    amount: m.amount,
                });
            }
        }
        let open = have(&p.security, p.date);
        let (long, short) = (open.max(Decimal::ZERO), (-open).max(Decimal::ZERO));
        let q = p.quantity.unwrap_or_default();
        p.action = match p.action {
            InvAction::OptionBuyAny if short >= q => InvAction::OptionCover,
            InvAction::OptionBuyAny => InvAction::OptionBuy,
            InvAction::OptionSellAny if long.is_zero() => InvAction::OptionWrite,
            InvAction::OptionSellAny => InvAction::OptionSell,
            a => a,
        };
        if matches!(p.action, InvAction::OptionSell | InvAction::OptionCover)
            && r.row.price.is_some_and(|x| x.is_zero())
            && p.amount.is_none_or(|x| x.is_zero())
        {
            p.written = p.action == InvAction::OptionCover;
            p.action = InvAction::OptionExpire;
            p.amount = None;
            p.commission = Decimal::ZERO;
            review(
                r,
                "Closed for nothing, so it is recorded as an expiration: check it",
            );
        }
        if p.action == InvAction::OptionExpire {
            if !open.is_zero() {
                p.written = open.is_sign_negative();
            }
            if p.quantity.is_none() {
                p.quantity = Some(open.abs().normalize()).filter(|x| !x.is_zero());
            }
            if p.quantity.is_none() {
                review(
                    r,
                    "No contracts of this option are open on that date: skip this row, or record how they were opened first",
                );
            }
        }
        if p.action == InvAction::OptionWrite && !long.is_zero() {
            review(
                r,
                &format!(
                    "{} held on that date: sell them to close before writing contracts",
                    count(long, "contract")
                ),
            );
        }
        // What the row takes away and the books do not have.
        let q = p.quantity.unwrap_or_default();
        let (needs, has, of) = match p.action {
            InvAction::OptionSell | InvAction::OptionExercise => (q, long, MoveOf::Contracts),
            InvAction::OptionCover | InvAction::OptionAssigned => (q, short, MoveOf::Written),
            InvAction::OptionExpire if p.written => (q, short, MoveOf::Written),
            InvAction::OptionExpire => (q, long, MoveOf::Contracts),
            _ => (Decimal::ZERO, Decimal::ZERO, MoveOf::Contracts),
        };
        let accepted = r.overrides.move_in == Some(true);
        if needs > has && !skipped {
            r.proposal = Some(MoveIn {
                quantity: sub(needs, has),
                basis: None,
                of,
                security: None,
            });
            if !accepted {
                let (n, what) = (
                    count(has, "contract"),
                    if of == MoveOf::Written {
                        "written"
                    } else {
                        "held"
                    },
                );
                let verb = if has == Decimal::ONE { "is" } else { "are" };
                review(
                    r,
                    &format!("{n} {verb} {what} on that date: Move contracts in first"),
                );
            }
        }
        if let Some(s) = p
            .shares
            .as_ref()
            .filter(|s| !s.buys && p.replaces.is_empty())
        {
            let held = have(&s.security, p.date).max(Decimal::ZERO);
            if s.quantity > held && !skipped {
                let free = r.proposal.is_none();
                if free {
                    r.proposal = Some(MoveIn {
                        quantity: sub(s.quantity, held),
                        basis: None,
                        of: MoveOf::Shares,
                        security: Some(s.security.clone()),
                    });
                }
                if !(free && accepted) {
                    review(
                        r,
                        &format!(
                            "you hold {} {} on that date: Move shares in first",
                            format_amount(held, None),
                            self.symbol(&s.security)
                        ),
                    );
                }
            }
        }
        r.plan = Some(p);
        Ok(())
    }

    /// The transaction entered by hand that is this trade or expiration, and one that
    /// differs from the trade by its amount only.
    fn by_hand(
        &self,
        p: &Plan,
        used: &HashSet<TransactionId>,
    ) -> CommandResult<(Option<&InvMeta>, Option<&InvMeta>)> {
        let Some(id) = self.sec_id(&p.security) else {
            return Ok((None, None));
        };
        let same_action = |m: &InvMeta| match p.action {
            InvAction::OptionBuyAny => {
                matches!(m.action, Action::OptionBuy | Action::OptionCover)
            }
            InvAction::OptionSellAny => {
                matches!(m.action, Action::OptionSell | Action::OptionWrite)
            }
            // Buying closes written contracts first, so a purchase may be a cover.
            InvAction::OptionCover => {
                m.action == Action::OptionCover
                    || (m.action == Action::OptionBuy
                        && m.sec_account
                            .is_some_and(|a| self.held.written_before(a, m.date)))
            }
            a => action_of(a) == Some(m.action),
        };
        let mut other = None;
        for (m, imported) in self.free(used)? {
            if imported
                || m.security.as_deref() != Some(id.as_str())
                || !same_action(m)
                || m.date.days_until(p.date).abs() > self.window
                || p.quantity.is_some() && m.quantity != p.quantity
            {
                continue;
            }
            if p.action == InvAction::OptionExpire || m.amount == p.amount {
                return Ok((Some(m), None));
            }
            other.get_or_insert(m);
        }
        Ok((None, other))
    }
}

fn review(r: &mut InvRowDoc, note: &str) {
    r.needs_review = true;
    if !r.notes.iter().any(|n| n == note) {
        r.notes.push(note.to_owned());
    }
}

fn matched(r: &mut InvRowDoc, m: &InvMeta, fee: Option<Decimal>) {
    r.class = "match".into();
    r.action = "match".into();
    r.link = Some(m.txn);
    if fee.is_some_and(|f| f != m.commission) {
        review(
            r,
            &format!(
                "The commission is {} here and {} in your book: correct it, or the cash will not agree",
                format_amount(fee.unwrap_or_default(), Some(2)),
                format_amount(m.commission, Some(2))
            ),
        );
    }
}

/// Set an event's commission, and the cash it moves.
fn charge(r: &mut InvRowDoc, fee: Decimal) {
    if fee.is_sign_negative() && !fee.is_zero() {
        review(
            r,
            "The share trade's amount does not fit the strike price: check it",
        );
    }
    if let Some(p) = &mut r.plan {
        set_cash(p, fee.max(Decimal::ZERO));
    }
}

fn set_cash(p: &mut Plan, fee: Decimal) {
    p.commission = fee;
    p.amount = p.shares.as_ref().map(|s| {
        if s.buys {
            add(s.total(), fee)
        } else {
            sub(s.total(), fee)
        }
    });
}

fn shares_of(t: &Terms, action: InvAction, contracts: Decimal) -> Option<Shares> {
    Some(Shares {
        security: t.under_key.clone(),
        quantity: contracts.checked_mul(t.multiplier)?.normalize(),
        buys: t.call == (action == InvAction::OptionExercise),
        strike: t.strike,
    })
}

fn shares_at(rows: &[InvRowDoc], i: usize) -> Option<Shares> {
    rows.get(i)?.plan.as_ref()?.shares.clone()
}

fn quantity_at(rows: &[InvRowDoc], i: usize) -> Option<Decimal> {
    rows.get(i)?.row.quantity
}

/// What the share trade's amount differs from the strike total: its commission.
fn fee_of(r: &InvRowDoc, s: &Shares) -> Decimal {
    cash_fee(r.row.amount, r.row.commission, s)
}

fn cash_fee(amount: Option<Decimal>, commission: Decimal, s: &Shares) -> Decimal {
    match amount {
        Some(a) if s.buys => sub(a, s.total()),
        Some(a) => sub(s.total(), a),
        None => commission,
    }
}

/// The nearest date, then the same reference, then the lowest id.
fn closeness(rows: &[InvRowDoc], e: usize, c: usize) -> Option<(i64, bool, Option<String>)> {
    let (a, b) = (&rows.get(e)?.row, &rows.get(c)?.row);
    Some((
        a.date.days_until(b.date).abs(),
        a.link.reference.is_none() || a.link.reference != b.link.reference,
        b.external_id.clone(),
    ))
}

fn same_event(rows: &[InvRowDoc], a: usize, b: usize) -> bool {
    let (Some(a), Some(b)) = (rows.get(a), rows.get(b)) else {
        return false;
    };
    a.row.action == b.row.action && a.row.security == b.row.security && a.row.date == b.row.date
}

/// The investment action of an option row.
pub(crate) fn action_of(a: InvAction) -> Option<Action> {
    Some(match a {
        InvAction::OptionBuy => Action::OptionBuy,
        InvAction::OptionSell => Action::OptionSell,
        InvAction::OptionWrite => Action::OptionWrite,
        InvAction::OptionCover => Action::OptionCover,
        InvAction::OptionExpire => Action::OptionExpire,
        InvAction::OptionExercise => Action::OptionExercise,
        InvAction::OptionAssigned => Action::OptionAssigned,
        _ => return None,
    })
}

fn import_action(a: Action) -> Option<InvAction> {
    Some(match a {
        Action::OptionBuy => InvAction::OptionBuy,
        Action::OptionSell => InvAction::OptionSell,
        Action::OptionWrite => InvAction::OptionWrite,
        Action::OptionCover => InvAction::OptionCover,
        Action::OptionExpire => InvAction::OptionExpire,
        _ => return None,
    })
}

// ----- recording --------------------------------------------------------------------------------

/// Put a fingerprint on a split of `txn` in the account or its security accounts that
/// has none yet (an exercise or assignment remembers two activities).
pub(crate) fn remember(
    ctx: &Ctx<'_>,
    chart: &Chart,
    target: AccountId,
    txn: TransactionId,
    fp: &str,
) -> CommandResult<()> {
    let old = ctx
        .tx
        .transaction(txn)?
        .ok_or_else(|| CommandError::Integrity("imported transaction missing".into()))?;
    let mut new = old.clone();
    let subtree = chart.subtree(target);
    let free = |s: &mk_core::Split| s.fingerprint.is_none();
    let i = new
        .splits
        .iter()
        .position(|s| s.account == target && free(s))
        .or_else(|| {
            new.splits
                .iter()
                .position(|s| subtree.contains(&s.account) && free(s))
        })
        .ok_or_else(|| {
            CommandError::Rejected(format!(
                "transaction {txn} changed since staging; re-stage the file"
            ))
        })?;
    if let Some(s) = new.splits.get_mut(i) {
        s.fingerprint = Some(fp.to_owned());
        if s.reconcile == Reconcile::New {
            s.reconcile = Reconcile::Cleared;
        }
    }
    validate_change(ctx, Some(&old), Some(&new))?;
    ctx.save_txn(Some(&old), &new)
}

/// Note which activities of an exercise or assignment its transaction remembers.
pub(crate) fn mark(
    ctx: &Ctx<'_>,
    txn: TransactionId,
    event: bool,
    shares: bool,
) -> CommandResult<()> {
    let Some(mut m) = meta_of(ctx, txn)? else {
        return Ok(());
    };
    if !matches!(m.action, Action::OptionExercise | Action::OptionAssigned) {
        return Ok(());
    }
    let mut x = m.extra.clone().unwrap_or_default();
    x.event_known |= event;
    x.shares_known |= shares;
    if m.extra.as_ref() != Some(&x) {
        m.extra = Some(x);
        save_meta(ctx, &m)?;
    }
    Ok(())
}

/// The arguments of an option row's action.
pub(crate) fn action_args(
    p: &Plan,
    price: Option<Decimal>,
    multiplier: Decimal,
    target: AccountId,
    security: String,
) -> ActionArgs {
    let mut a = ActionArgs {
        account: Some(target.to_string()),
        security: Some(security),
        date: Some(p.date),
        quantity: p.quantity,
        memo: Some(p.memo.clone()).filter(|m| !m.trim().is_empty()),
        ..ActionArgs::default()
    };
    match p.action {
        InvAction::OptionExpire => {}
        InvAction::OptionExercise | InvAction::OptionAssigned => {
            a.commission = Some(p.commission);
        }
        _ => {
            a.commission = Some(p.commission);
            a.amount = p.amount;
            // Without a price per share, the one the amount gives.
            a.price = price.filter(|x| *x > Decimal::ZERO).or_else(|| {
                let buys = matches!(p.action, InvAction::OptionBuy | InvAction::OptionCover);
                let gross = if buys {
                    sub(p.amount?, p.commission)
                } else {
                    add(p.amount?, p.commission)
                };
                let units = p.quantity?.checked_mul(multiplier)?;
                let each = gross.checked_div(units)?.round_dp(6).normalize();
                (each > Decimal::ZERO).then_some(each)
            });
        }
    }
    a
}

/// Replace plain share trades with the exercise or assignment they belong to: one
/// transaction each, keeping the share trade's id, date and fingerprint. Returns their
/// ids.
pub(crate) fn replace_trades(
    ctx: &Ctx<'_>,
    p: &Plan,
    args: &ActionArgs,
) -> CommandResult<Vec<TransactionId>> {
    let action = action_of(p.action)
        .ok_or_else(|| CommandError::Integrity("replacement without an option event".into()))?;
    let (Some(q), Some(sh)) = (p.quantity, &p.shares) else {
        return Err(CommandError::Integrity(
            "replacement without contracts".into(),
        ));
    };
    let mut out = Vec::new();
    for x in &p.replaces {
        if let Some(why) = &x.problem {
            return Err(CommandError::Rejected(why.clone()));
        }
        let gone = || {
            CommandError::Rejected(
                "the share trade changed since this was reviewed; open the review again".into(),
            )
        };
        let t = ctx.tx.transaction(x.txn)?.ok_or_else(gone)?;
        let m = meta_of(ctx, x.txn)?.ok_or_else(gone)?;
        let plain = if sh.buys { Action::Buy } else { Action::Sell };
        if t.status != TxnStatus::Posted || m.action != plain || m.quantity != Some(x.shares) {
            return Err(gone());
        }
        let keep: Vec<String> = t
            .splits
            .iter()
            .filter_map(|s| s.fingerprint.clone())
            .collect();
        let contracts = x
            .shares
            .checked_mul(q)
            .and_then(|n| n.checked_div(sh.quantity))
            .map(|n| n.normalize());
        let a = ActionArgs {
            date: Some(x.date),
            quantity: contracts,
            commission: Some(x.commission),
            ..args.clone()
        };
        post(ctx, action, a, Some((t, m)))?;
        // The cash split keeps its fingerprint when it does not change.
        let chart = Chart::load(ctx)?;
        let target = args
            .account
            .as_deref()
            .and_then(|a| a.parse().ok())
            .ok_or_else(|| CommandError::Integrity("replacement without an account".into()))?;
        for fp in keep {
            if crate::inv_import::fingerprint_txn(ctx, &chart, target, &fp)?.is_none() {
                remember(ctx, &chart, target, x.txn, &fp)?;
            }
        }
        out.push(x.txn);
    }
    Ok(out)
}
