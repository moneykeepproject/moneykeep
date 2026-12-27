//! Retirement accounts in the tax figures (spec: retirement-accounts.md): which
//! income and expense splits are left out, the withdrawals, the income still counted
//! and the accounts that look like retirement accounts but are not marked.

use std::collections::{BTreeMap, HashMap, HashSet};

use mk_core::currency::format_amount;
use mk_core::{
    Account, AccountId, AccountSubtype, AccountType, Date, Decimal, Transaction, TransactionId,
};
use mk_store::TxnFilter;
use serde_json::{Value, json};

use crate::accounts::Chart;
use crate::chart::roles;
use crate::investments::{Action, InvMeta, all_metas, latest_price, securities};
use crate::{CommandResult, Ctx};

pub(crate) const TITLE: &str = "Retirement accounts";
const LEFT_OUT_NOTE: &str =
    "Interest, dividends, gains and fees inside retirement accounts are not counted above.";
const WITHDRAWALS_NOTE: &str = "Withdrawals may be taxable and are not added to the figures above. Use your Form 1099-R. Rollovers, some Roth withdrawals and qualified charitable distributions are usually not taxed. If you also record withdrawals in an income account, such as IRA Distributions, that amount is already above.";
const STILL_NOTE: &str =
    "This income went into a retirement account and is counted in the figures above.";
const CHECK_NOTE: &str = "MoneyKeep does not mark accounts by itself.";

/// Whether an account is a marked retirement (brokerage) account.
pub(crate) fn is_marked(a: &Account) -> bool {
    a.subtype == AccountSubtype::Brokerage && a.retirement
}

/// The brokerage account `id` belongs to: itself, or the parent of a security account.
fn brokerage_of(chart: &Chart, id: AccountId) -> Option<&Account> {
    let a = chart.get(id)?;
    match a.subtype {
        AccountSubtype::Brokerage => Some(a),
        AccountSubtype::Security => a
            .parent
            .and_then(|p| chart.get(p))
            .filter(|p| p.subtype == AccountSubtype::Brokerage),
        _ => None,
    }
}

/// The retirement account `id` belongs to, if any.
pub(crate) fn owner(chart: &Chart, id: AccountId) -> Option<AccountId> {
    brokerage_of(chart, id)
        .filter(|a| is_marked(a))
        .map(|a| a.id)
}

fn plus(a: Decimal, b: Decimal) -> Decimal {
    a.checked_add(b).unwrap_or(a)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Whether `word` stands in `name` with no letter or digit on either side.
fn has_word(name: &str, word: &str) -> bool {
    name.match_indices(word).any(|(i, w)| {
        let before = name.get(..i).and_then(|s| s.chars().next_back());
        let after = name.get(i + w.len()..).and_then(|s| s.chars().next());
        !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
    })
}

/// Whether an account's name reads like a retirement account's.
pub(crate) fn looks_like_one(name: &str) -> bool {
    const ANY_CASE: [&str; 9] = [
        "401k",
        "401(k)",
        "403b",
        "403(b)",
        "457b",
        "457(b)",
        "roth",
        "tsp",
        "retirement",
    ];
    let lower = name.to_lowercase();
    has_word(name, "IRA") || ANY_CASE.iter().any(|w| has_word(&lower, w))
}

/// One income or expense account's part left out for one retirement account.
struct Row {
    broker: AccountId,
    account: AccountId,
    raw: Decimal,
}

struct Withdrawal {
    date: Date,
    txn: TransactionId,
    broker: AccountId,
    payee: Option<String>,
    to: String,
    amount: Decimal,
    symbol: Option<String>,
    quantity: Option<Decimal>,
    at_cost: bool,
}

/// What the tax figures need to know about a period's retirement accounts.
#[derive(Default)]
pub(crate) struct Retirement {
    /// Income and expense splits left out, by transaction and account.
    left: HashSet<(TransactionId, AccountId)>,
    left_rows: Vec<Row>,
    withdrawals: Vec<Withdrawal>,
    still: Vec<Row>,
    check: Vec<AccountId>,
}

fn add_row(rows: &mut Vec<Row>, broker: AccountId, account: AccountId, raw: Decimal) {
    match rows
        .iter_mut()
        .find(|r| r.broker == broker && r.account == account)
    {
        Some(r) => r.raw = plus(r.raw, raw),
        None => rows.push(Row {
            broker,
            account,
            raw,
        }),
    }
}

/// The accounts investment income and fees go to: the holders of the investment
/// roles, and every income or expense account an investment action has posted to.
fn income_accounts(
    ctx: &Ctx<'_>,
    chart: &Chart,
    metas: &HashMap<TransactionId, InvMeta>,
) -> CommandResult<HashSet<AccountId>> {
    let mut out: HashSet<AccountId> = [
        roles::INV_DIVIDENDS,
        roles::INV_INTEREST,
        roles::INV_REALIZED,
        roles::INV_FEES,
    ]
    .iter()
    .filter_map(|r| roles::holder(chart, r))
    .map(|a| a.id)
    .collect();
    for s in ctx.tx.posted_splits(None)? {
        if metas.contains_key(&s.txn_id) && is_pl(chart, s.account) {
            out.insert(s.account);
        }
    }
    Ok(out)
}

fn is_pl(chart: &Chart, id: AccountId) -> bool {
    chart
        .get(id)
        .is_some_and(|a| matches!(a.account_type, AccountType::Income | AccountType::Expense))
}

/// An account in another currency, or one listed as a Schedule L balance, is not part
/// of the figures that leave amounts out.
fn counted(chart: &Chart, base: &str, id: AccountId) -> bool {
    chart.get(id).is_some_and(|a| {
        a.commodity.as_str() == base
            && !a
                .tax_line
                .as_deref()
                .is_some_and(crate::chart::tax_summary::is_balance_tag)
    })
}

impl Retirement {
    /// Whether the split of `txn` in the income or expense account `account` is left
    /// out of the tax figures.
    pub(crate) fn leaves_out(&self, txn: TransactionId, account: AccountId) -> bool {
        self.left.contains(&(txn, account))
    }

    pub(crate) fn load(
        ctx: &Ctx<'_>,
        chart: &Chart,
        base: &str,
        from: Date,
        to: Date,
    ) -> CommandResult<Self> {
        let mut out = Self::default();
        let any_marked = chart.accounts.iter().any(is_marked);
        let suspects: HashSet<AccountId> = chart
            .accounts
            .iter()
            .filter(|a| {
                a.subtype == AccountSubtype::Brokerage && !a.retirement && looks_like_one(&a.name)
            })
            .map(|a| a.id)
            .collect();
        if !any_marked && suspects.is_empty() {
            return Ok(out);
        }
        let metas = all_metas(ctx)?;
        let income = income_accounts(ctx, chart, &metas)?;
        let txns = ctx.tx.transactions(&TxnFilter {
            from: Some(from),
            to: Some(to),
            ..TxnFilter::default()
        })?;
        let mut seen: HashSet<AccountId> = HashSet::new();
        for t in &txns {
            let meta = metas.get(&t.id);
            if !suspects.is_empty() {
                let earns = meta.is_some()
                    || t.splits.iter().any(|s| {
                        chart
                            .get(s.account)
                            .is_some_and(|a| a.account_type == AccountType::Income)
                    });
                if earns {
                    seen.extend(
                        t.splits
                            .iter()
                            .map(|s| s.account)
                            .chain(meta.and_then(|m| m.account))
                            .filter_map(|id| brokerage_of(chart, id))
                            .map(|a| a.id)
                            .filter(|id| suspects.contains(id)),
                    );
                }
            }
            if any_marked {
                out.transaction(ctx, chart, base, t, meta, &income)?;
            }
        }
        out.check = chart
            .tree_order()
            .iter()
            .map(|(a, _)| a.id)
            .filter(|id| seen.contains(id))
            .collect();
        Ok(out)
    }

    fn transaction(
        &mut self,
        ctx: &Ctx<'_>,
        chart: &Chart,
        base: &str,
        t: &Transaction,
        meta: Option<&InvMeta>,
        income: &HashSet<AccountId>,
    ) -> CommandResult<()> {
        // The change of each retirement account's cash and cost basis.
        let mut change: BTreeMap<AccountId, Decimal> = BTreeMap::new();
        let mut cash = false;
        let mut outside = false;
        for s in t.splits.iter().filter(|s| !is_pl(chart, s.account)) {
            match owner(chart, s.account) {
                Some(b) => {
                    let e = change.entry(b).or_default();
                    *e = plus(*e, s.value);
                    cash |= b == s.account;
                }
                None => outside = true,
            }
        }
        let acting = meta.and_then(|m| m.account).filter(|_| meta.is_some());
        let action_owner = acting.and_then(|a| owner(chart, a));
        // The account an ordinary transaction's income belongs to: the one that moved
        // most (chart order between equals).
        let main = change
            .iter()
            .max_by_key(|(id, v)| (v.abs(), std::cmp::Reverse(**id)))
            .map(|(id, _)| *id);
        let mut left_raw: HashMap<AccountId, Decimal> = HashMap::new();
        for s in t.splits.iter().filter(|s| is_pl(chart, s.account)) {
            let kept = !counted(chart, base, s.account);
            let left_for = if meta.is_some() {
                action_owner
            } else if !outside && income.contains(&s.account) {
                main
            } else {
                None
            };
            if let Some(b) = left_for {
                // The cash rule sees every split of the action, whatever its account.
                let e = left_raw.entry(b).or_default();
                *e = plus(*e, s.value);
                if !kept {
                    self.left.insert((t.id, s.account));
                    add_row(&mut self.left_rows, b, s.account, s.quantity);
                }
                continue;
            }
            let is_income = chart
                .get(s.account)
                .is_some_and(|a| a.account_type == AccountType::Income);
            if meta.is_none()
                && !kept
                && is_income
                && let Some(b) = main
                && outside == income.contains(&s.account)
            {
                add_row(&mut self.still, b, s.account, s.quantity);
            }
        }
        if t.opening {
            return Ok(());
        }
        if self.holdings(ctx, chart, t, meta)? {
            return Ok(());
        }
        if cash {
            self.cash(chart, t, &change, &left_raw);
        }
        Ok(())
    }

    /// Securities taken out of a retirement account. True when the transaction is one
    /// that moves holdings out of an account (the cash rule then leaves it alone).
    fn holdings(
        &mut self,
        ctx: &Ctx<'_>,
        chart: &Chart,
        t: &Transaction,
        meta: Option<&InvMeta>,
    ) -> CommandResult<bool> {
        let Some(m) = meta else { return Ok(false) };
        if !matches!(m.action, Action::TransferLots | Action::SharesOut) {
            return Ok(false);
        }
        let Some(broker) = m.account.and_then(|a| owner(chart, a)) else {
            return Ok(true);
        };
        let (cost_in, to) = if m.action == Action::TransferLots {
            let Some(dest) = m.sec_account2 else {
                return Ok(true);
            };
            if owner(chart, dest).is_some() {
                return Ok(true);
            }
            let to = brokerage_of(chart, dest).map_or(dest, |a| a.id);
            (Some(dest), chart.full_name(to))
        } else {
            let to = m.other_account.map(|a| chart.full_name(a));
            (m.sec_account, to.unwrap_or_default())
        };
        let q = m.quantity.unwrap_or_default();
        let sec = securities(ctx)?
            .into_iter()
            .find(|s| m.security.as_deref() == Some(s.id.as_str()));
        let price = match &sec {
            Some(s) => latest_price(ctx, &s.id, t.date)?,
            None => None,
        };
        let (amount, at_cost) = match (&sec, price) {
            (Some(s), Some((_, p))) => (s.worth(q, p)?, false),
            _ => {
                let cost = t
                    .splits
                    .iter()
                    .filter(|s| Some(s.account) == cost_in)
                    .fold(Decimal::ZERO, |a, s| plus(a, s.value));
                (cost.abs(), true)
            }
        };
        self.withdrawals.push(Withdrawal {
            date: t.date,
            txn: t.id,
            broker,
            payee: t.payee.clone(),
            to,
            amount,
            symbol: sec.map(|s| s.symbol),
            quantity: Some(q),
            at_cost,
        });
        Ok(true)
    }

    /// Cash taken out: the fall of the retirement accounts' cash and basis that the
    /// income and expenses left out do not explain.
    fn cash(
        &mut self,
        chart: &Chart,
        t: &Transaction,
        change: &BTreeMap<AccountId, Decimal>,
        left: &HashMap<AccountId, Decimal>,
    ) {
        // Income is negative and expenses positive in `left` (debit positive).
        let mut falls: Vec<(AccountId, Decimal)> = change
            .iter()
            .map(|(id, v)| (*id, plus(*v, left.get(id).copied().unwrap_or_default())))
            .collect();
        let net = falls.iter().fold(Decimal::ZERO, |a, (_, v)| plus(a, *v));
        if net >= Decimal::ZERO {
            return;
        }
        let mut to: Vec<String> = Vec::new();
        for s in &t.splits {
            if s.value > Decimal::ZERO
                && owner(chart, s.account).is_none()
                && !self.leaves_out(t.id, s.account)
            {
                let name = chart.full_name(s.account);
                if !to.contains(&name) {
                    to.push(name);
                }
            }
        }
        let to = to.join(", ");
        falls.retain(|(_, v)| *v < Decimal::ZERO);
        falls.sort_by_key(|(id, v)| (*v, *id));
        let mut rest = net.abs();
        for (broker, fall) in falls {
            if rest.is_zero() {
                break;
            }
            let amount = fall.abs().min(rest);
            rest = rest.checked_sub(amount).unwrap_or_default();
            self.withdrawals.push(Withdrawal {
                date: t.date,
                txn: t.id,
                broker,
                payee: t.payee.clone(),
                to: to.clone(),
                amount,
                symbol: None,
                quantity: None,
                at_cost: false,
            });
        }
    }

    /// The Tax summary's Retirement accounts section; null when it has no rows.
    pub(crate) fn section(&self, chart: &Chart, dp: u32) -> Value {
        let money = |v: Decimal| format_amount(v, Some(dp));
        let order: HashMap<AccountId, usize> = chart
            .tree_order()
            .iter()
            .enumerate()
            .map(|(i, (a, _))| (a.id, i))
            .collect();
        let place = |id: AccountId| order.get(&id).copied().unwrap_or(usize::MAX);
        let table = |rows: &[Row], title: &str, note: &str| -> Value {
            let mut rows: Vec<&Row> = rows.iter().filter(|r| !r.raw.is_zero()).collect();
            if rows.is_empty() {
                return Value::Null;
            }
            rows.sort_by_key(|r| (place(r.broker), place(r.account)));
            let rows: Vec<Value> = rows
                .into_iter()
                .filter_map(|r| {
                    let a = chart.get(r.account)?;
                    Some(json!({
                        "retirement_account": r.broker,
                        "retirement_name": chart.full_name(r.broker),
                        "account": r.account,
                        "full_name": chart.full_name(r.account),
                        "code": a.code,
                        "tax_line": a.tax_line,
                        "amount": money(a.account_type.display(r.raw)),
                    }))
                })
                .collect();
            json!({"title": title, "note": note, "rows": rows})
        };
        let left = table(
            &self.left_rows,
            "Left out of the figures above",
            LEFT_OUT_NOTE,
        );
        let still = table(&self.still, "Still counted above", STILL_NOTE);
        let withdrawals = if self.withdrawals.is_empty() {
            Value::Null
        } else {
            let mut subtotals: BTreeMap<(usize, AccountId), Decimal> = BTreeMap::new();
            let mut total = Decimal::ZERO;
            let rows: Vec<Value> = self
                .withdrawals
                .iter()
                .map(|w| {
                    let e = subtotals.entry((place(w.broker), w.broker)).or_default();
                    *e = plus(*e, w.amount);
                    total = plus(total, w.amount);
                    json!({
                        "date": w.date,
                        "txn": w.txn,
                        "retirement_account": w.broker,
                        "retirement_name": chart.full_name(w.broker),
                        "payee": w.payee,
                        "to": w.to,
                        "security": w.symbol,
                        "quantity": w.quantity.map(|q| format_amount(q, None)),
                        "note": w.at_cost.then_some("valued at cost"),
                        "amount": money(w.amount),
                    })
                })
                .collect();
            json!({
                "title": "Withdrawals",
                "note": WITHDRAWALS_NOTE,
                "rows": rows,
                "subtotals": subtotals.iter().map(|((_, id), v)| json!({
                    "retirement_account": id,
                    "retirement_name": chart.full_name(*id),
                    "total": money(*v),
                })).collect::<Vec<_>>(),
                "total": money(total),
            })
        };
        let check = if self.check.is_empty() {
            Value::Null
        } else {
            json!({
                "title": "Check these accounts",
                "note": CHECK_NOTE,
                "rows": self.check.iter().map(|id| {
                    let name = chart.full_name(*id);
                    json!({
                        "account": id,
                        "full_name": name,
                        "message": format!("{name} looks like a retirement account but isn't marked as one, so its income is counted above. You can mark it in Edit account."),
                    })
                }).collect::<Vec<_>>(),
            })
        };
        if [&left, &withdrawals, &still, &check]
            .iter()
            .all(|v| v.is_null())
        {
            return Value::Null;
        }
        json!({
            "title": TITLE,
            "left_out": left,
            "withdrawals": withdrawals,
            "still_counted": still,
            "check": check,
        })
    }
}

/// What a withdrawal row says was taken out and where it went: "Checking" or
/// "10 CCC to Brokerage (valued at cost)".
pub(crate) fn where_it_went(r: &Value) -> String {
    let st = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or_default();
    let mut out = if st("security").is_empty() {
        st("to").to_owned()
    } else {
        format!("{} {} to {}", st("quantity"), st("security"), st("to"))
    };
    if !st("note").is_empty() {
        out.push_str(&format!(" ({})", st("note")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::looks_like_one;

    #[test]
    fn names_that_look_like_retirement_accounts() {
        for n in [
            "Traditional IRA",
            "My 401(k)",
            "old 401K plan",
            "ROTH",
            "403(b)",
            "457b-x",
            "tsp",
            "Retirement Account",
        ] {
            assert!(looks_like_one(n), "{n}");
        }
        for n in ["Miranda", "Ira's stocks", "Brothers", "Brokerage", "1401k"] {
            assert!(!looks_like_one(n), "{n}");
        }
    }
}
