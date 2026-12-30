//! The year-end carry (general-ledger.md): income and expense accounts start each
//! fiscal year at zero, and earlier years' net income belongs to retained earnings.
//! No closing entries are posted, so the balance sheet, the trial balance and the
//! general ledger all work it out here and can't disagree.

use std::collections::HashMap;

use mk_core::{Account, AccountId, AccountType, CommodityCode, Date, Decimal};
use mk_store::SplitRow;

use crate::accounts::Chart;
use crate::{CommandError, CommandResult, Ctx};

/// The name of the computed line used when no account holds the role.
pub(crate) const RETAINED_LINE: &str = "Retained earnings";

/// The first day of the fiscal year containing `day`.
pub(crate) fn fiscal_year_start(ctx: &Ctx<'_>, day: Date) -> CommandResult<Date> {
    let s = crate::module_settings::get_str(ctx, "book.fiscal_year_start")?;
    let (m, d) = crate::module_settings::month_day(&s).unwrap_or((1, 1));
    let this = Date::from_ymd(day.year(), m, d)?;
    Ok(if this <= day {
        this
    } else {
        Date::from_ymd(day.year().saturating_sub(1), m, d)?
    })
}

/// Each fiscal year start S with `from` < S ≤ `to`, oldest first.
pub(crate) fn year_starts(ctx: &Ctx<'_>, from: Date, to: Date) -> CommandResult<Vec<Date>> {
    let first = fiscal_year_start(ctx, from)?;
    let mut out = Vec::new();
    for year in from.year()..=to.year() {
        let s = Date::from_ymd(year, first.month(), first.day())?;
        if from < s && s <= to {
            out.push(s);
        }
    }
    Ok(out)
}

/// The account retained earnings are added to: the one holding the
/// `retained_earnings` role, when it is an equity account that can hold a balance.
pub(crate) fn retained_holder(chart: &Chart) -> Option<&Account> {
    crate::chart::roles::holder(chart, crate::chart::roles::RETAINED_EARNINGS)
        .filter(|h| h.account_type == AccountType::Equity && !h.placeholder)
}

/// Whether an account starts each fiscal year at zero.
pub(crate) fn restarts(t: AccountType) -> bool {
    matches!(t, AccountType::Income | AccountType::Expense)
}

pub(crate) fn add(slot: &mut Decimal, v: Decimal) -> CommandResult<()> {
    *slot = slot
        .checked_add(v)
        .ok_or_else(|| CommandError::Rejected("arithmetic overflow".into()))?;
    Ok(())
}

/// Posted splits up to `to` of transactions in the base currency, in register order,
/// and how many splits in other currencies were left out.
pub(crate) fn base_splits(ctx: &Ctx<'_>, to: Date) -> CommandResult<(Vec<SplitRow>, usize)> {
    let base: CommodityCode = ctx.tx.info()?.base_currency.parse()?;
    let mut rows = ctx.tx.posted_splits(Some(to))?;
    let all = rows.len();
    rows.retain(|r| r.currency == base);
    let left_out = all.saturating_sub(rows.len());
    Ok((rows, left_out))
}

/// Raw balances (debits positive) with the carry applied.
#[derive(Debug, Default)]
pub(crate) struct Position {
    /// Per account. The role holder's balance includes the retained earnings.
    pub balances: HashMap<AccountId, Decimal>,
    /// Net income of earlier fiscal years, raw (a profit is negative).
    pub retained: Decimal,
    /// The part of `retained` no account holds: the computed line. Zero when an
    /// account holds the role.
    pub retained_line: Decimal,
}

/// The balances `splits` add up to, in a fiscal year starting on `year_start`.
pub(crate) fn position<'a>(
    chart: &Chart,
    splits: impl IntoIterator<Item = &'a SplitRow>,
    year_start: Date,
) -> CommandResult<Position> {
    let mut p = Position::default();
    for row in splits {
        let Some(acc) = chart.get(row.account) else {
            return Err(CommandError::Integrity(
                "split references a missing account".into(),
            ));
        };
        if restarts(acc.account_type) && row.date < year_start {
            add(&mut p.retained, row.value)?;
        } else {
            add(p.balances.entry(row.account).or_default(), row.value)?;
        }
    }
    match retained_holder(chart) {
        Some(h) if !p.retained.is_zero() => {
            add(p.balances.entry(h.id).or_default(), p.retained)?;
        }
        Some(_) => {}
        None => p.retained_line = p.retained,
    }
    Ok(p)
}

/// The accounts in the order of `account.list`, with `None` standing for the computed
/// retained earnings line, last among equity.
pub(crate) fn listed(chart: &Chart) -> Vec<Option<&Account>> {
    let mut out: Vec<Option<&Account>> = chart
        .tree_order()
        .into_iter()
        .map(|(a, _)| Some(a))
        .collect();
    let after_equity = out
        .iter()
        .rposition(|a| a.is_some_and(|a| a.account_type == AccountType::Equity))
        .map_or(out.len(), |i| i + 1);
    out.insert(after_equity, None);
    out
}
