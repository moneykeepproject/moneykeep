//! Balance commands (spec: ledger-balances.md).

use std::collections::BTreeMap;

use mk_core::currency::{format_amount, minor_units};
use mk_core::{AccountId, AccountType, Basis, CommodityCode, Date, Decimal};
use mk_ledger::{Balances, add_to};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::accounts::Chart;
use crate::reports::Csv;
use crate::sales_reports::{at, h, list, s, today_or};
use crate::{CommandError, CommandResult, Ctx, Registry, year_end};

pub(crate) fn register(r: &mut Registry) {
    r.add(
        "account.balance",
        "Balance of an account per commodity, raw and display, as of a date",
        false,
        balance,
    );
    r.add(
        "report.trial_balance",
        "Every account with activity, its raw balance per commodity, and totals",
        false,
        trial_balance,
    );
}

/// Sum of split quantities per commodity over `accounts`, for posted transactions
/// dated on or before `as_of`, counting only splits the basis includes.
pub(crate) fn raw_balances(
    ctx: &Ctx<'_>,
    accounts: &[AccountId],
    as_of: Option<Date>,
    basis: Basis,
) -> CommandResult<Balances> {
    let chart = Chart::load(ctx)?;
    let mut totals = Balances::new();
    for row in ctx.tx.posted_splits_of(accounts, as_of)? {
        if !basis.includes(row.reconcile) {
            continue;
        }
        let commodity = chart
            .get(row.account)
            .map(|a| a.commodity.clone())
            .ok_or_else(|| CommandError::Integrity("split references a missing account".into()))?;
        add_to(&mut totals, &commodity, row.quantity)?;
    }
    totals.retain(|_, v| !v.is_zero());
    Ok(totals)
}

/// Amounts per commodity, each at its output scale (see [`Chart::scale_of`]).
fn amounts_json(chart: &Chart, totals: &Balances, account_type: Option<AccountType>) -> Value {
    let mut m = Map::new();
    for (c, v) in totals {
        let v = account_type.map_or(*v, |t| t.display(*v));
        m.insert(c.to_string(), json!(format_amount(v, chart.scale_of(c))));
    }
    Value::Object(m)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BalanceArgs {
    /// Account id, full name or code.
    account: String,
    /// Count transactions dated on or before this date (default: all).
    #[serde(default)]
    as_of: Option<Date>,
    /// Include all sub-accounts. Default false.
    #[serde(default)]
    include_children: bool,
    #[serde(default)]
    basis: Basis,
}

fn balance(ctx: &Ctx<'_>, a: BalanceArgs) -> CommandResult<Value> {
    let chart = Chart::load(ctx)?;
    let acc = chart.resolve(&a.account)?;
    let ids = if a.include_children {
        chart.subtree(acc.id)
    } else {
        vec![acc.id]
    };
    let totals = raw_balances(ctx, &ids, a.as_of, a.basis)?;
    // `raw` is the map the spec defines (empty when there is no activity); `display`
    // shows no activity as zero in the account's own commodity.
    let display = if totals.is_empty() {
        let zero = format_amount(Decimal::ZERO, chart.scale_of(&acc.commodity));
        json!({ acc.commodity.to_string(): zero })
    } else {
        amounts_json(&chart, &totals, Some(acc.account_type))
    };
    // A security account's quantity is its share count; its value is the remaining
    // cost basis (investments-core.md).
    let value = if acc.subtype == mk_core::AccountSubtype::Security && !a.include_children {
        let mut v = Decimal::ZERO;
        for row in ctx.tx.posted_splits_of(&[acc.id], a.as_of)? {
            if a.basis.includes(row.reconcile) {
                v = v.checked_add(row.value).unwrap_or(v);
            }
        }
        json!(format_amount(
            v,
            Some(minor_units(&ctx.tx.info()?.base_currency))
        ))
    } else {
        Value::Null
    };
    Ok(json!({
        "account": acc.id,
        "full_name": chart.full_name(acc.id),
        "value": value,
        "type": acc.account_type,
        "as_of": a.as_of,
        "include_children": a.include_children,
        "basis": a.basis,
        "raw": amounts_json(&chart, &totals, None),
        "display": display,
    }))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TrialArgs {
    /// Count transactions dated on or before this date (default: all, or today with
    /// `by_fiscal_year`).
    #[serde(default)]
    as_of: Option<Date>,
    /// Also return `fiscal`: debit and credit columns, with income and expenses
    /// counted from the start of the fiscal year. Default false.
    #[serde(default)]
    by_fiscal_year: bool,
}

/// The trial balance as data, used by the command and by tests.
pub(crate) struct Trial {
    /// Raw balance per account per commodity (accounts with activity only).
    pub accounts: BTreeMap<AccountId, Balances>,
    /// Sum of split values per transaction currency (must all be zero).
    pub value_totals: Balances,
}

pub(crate) fn compute_trial(ctx: &Ctx<'_>, as_of: Option<Date>) -> CommandResult<Trial> {
    let chart = Chart::load(ctx)?;
    let mut accounts: BTreeMap<AccountId, Balances> = BTreeMap::new();
    let mut value_totals = Balances::new();
    for row in ctx.tx.posted_splits(as_of)? {
        let commodity = chart
            .get(row.account)
            .map(|a| a.commodity.clone())
            .ok_or_else(|| CommandError::Integrity("split references a missing account".into()))?;
        add_to(
            accounts.entry(row.account).or_default(),
            &commodity,
            row.quantity,
        )?;
        add_to(&mut value_totals, &row.currency, row.value)?;
    }
    for b in accounts.values_mut() {
        b.retain(|_, v| !v.is_zero());
    }
    Ok(Trial {
        accounts,
        value_totals,
    })
}

/// The trial balance by fiscal year (general-ledger.md Part A).
fn fiscal(ctx: &Ctx<'_>, chart: &Chart, as_of: Date) -> CommandResult<Value> {
    let year_start = year_end::fiscal_year_start(ctx, as_of)?;
    let (splits, left_out) = year_end::base_splits(ctx, as_of)?;
    let position = year_end::position(chart, &splits, year_start)?;
    let dp = Some(minor_units(&ctx.tx.info()?.base_currency));
    let fmt = |v: Decimal| format_amount(v, dp);
    let mut rows = Vec::new();
    let (mut debits, mut credits) = (Decimal::ZERO, Decimal::ZERO);
    for acc in year_end::listed(chart) {
        let raw = match acc {
            Some(a) => position.balances.get(&a.id).copied().unwrap_or_default(),
            None => position.retained_line,
        };
        if raw.is_zero() {
            continue;
        }
        let (debit, credit) = if raw > Decimal::ZERO {
            year_end::add(&mut debits, raw)?;
            (json!(fmt(raw)), Value::Null)
        } else {
            year_end::add(&mut credits, raw.abs())?;
            (Value::Null, json!(fmt(raw.abs())))
        };
        rows.push(json!({
            "account": acc.map(|a| a.id),
            "code": acc.and_then(|a| a.code.clone()),
            "full_name": acc.map_or_else(
                || year_end::RETAINED_LINE.to_owned(),
                |a| chart.full_name(a.id),
            ),
            "type": acc.map_or(AccountType::Equity, |a| a.account_type),
            "debit": debit,
            "credit": credit,
            "computed": acc.is_none(),
        }));
    }
    if debits != credits {
        return Err(CommandError::Integrity(format!(
            "the books do not balance: debits {} and credits {} differ (this is a defect)",
            fmt(debits),
            fmt(credits)
        )));
    }
    Ok(json!({
        "fiscal_year_start": year_start,
        "rows": rows,
        "total_debit": fmt(debits),
        "total_credit": fmt(credits),
        "foreign_currency_splits_excluded": left_out,
    }))
}

/// CSV of the trial balance by fiscal year, for `report.export`: the data and content.
pub(crate) fn export_trial(ctx: &Ctx<'_>, args: Value) -> CommandResult<(Value, String)> {
    let mut a: TrialArgs = crate::parse_args(args)?;
    a.by_fiscal_year = true;
    let d = trial_balance(ctx, a)?;
    let f = at(&d, "fiscal");
    let mut c = Csv::new(&h(&["Account number", "Account", "Debit", "Credit"]));
    for r in list(at(f, "rows")) {
        c.row(&[
            s(at(&r, "code")),
            s(at(&r, "full_name")),
            s(at(&r, "debit")),
            s(at(&r, "credit")),
        ]);
    }
    c.row(&[
        "Total".into(),
        String::new(),
        s(at(f, "total_debit")),
        s(at(f, "total_credit")),
    ]);
    Ok((d, c.out))
}

fn trial_balance(ctx: &Ctx<'_>, mut a: TrialArgs) -> CommandResult<Value> {
    if a.by_fiscal_year {
        a.as_of = Some(today_or(a.as_of)?);
    }
    let chart = Chart::load(ctx)?;
    let trial = compute_trial(ctx, a.as_of)?;
    let unbalanced: Vec<String> = trial
        .value_totals
        .iter()
        .filter(|(_, v)| !v.is_zero())
        .map(|(c, v)| format!("{v} {c}"))
        .collect();
    if !unbalanced.is_empty() {
        return Err(CommandError::Integrity(format!(
            "the books do not balance: split values sum to {} (this is a defect)",
            unbalanced.join(", ")
        )));
    }
    let mut rows = Vec::new();
    for (acc, _) in chart.tree_order() {
        let Some(b) = trial.accounts.get(&acc.id) else {
            continue;
        };
        rows.push(json!({
            "account": acc.id,
            "full_name": chart.full_name(acc.id),
            "type": acc.account_type,
            "raw": amounts_json(&chart, b, None),
        }));
    }
    let totals: BTreeMap<String, Value> = trial
        .value_totals
        .keys()
        .map(|c| {
            let zero = format_amount(Decimal::ZERO, Some(minor_units(c.as_str())));
            (c.to_string(), json!(zero))
        })
        .collect();

    // Accounting-equation diagnostic, base-currency accounts only, display balances.
    let base: CommodityCode = ctx.tx.info()?.base_currency.parse()?;
    let mut by_type: BTreeMap<AccountType, Decimal> = BTreeMap::new();
    for (id, b) in &trial.accounts {
        let Some(acc) = chart.get(*id) else { continue };
        if let Some(v) = b.get(&base) {
            let e = by_type.entry(acc.account_type).or_insert(Decimal::ZERO);
            *e = e
                .checked_add(acc.account_type.display(*v))
                .ok_or_else(|| CommandError::Rejected("arithmetic overflow".into()))?;
        }
    }
    let get = |t| by_type.get(&t).copied().unwrap_or(Decimal::ZERO);
    let assets = get(AccountType::Asset);
    let overflow = || CommandError::Rejected("arithmetic overflow".into());
    let rhs = get(AccountType::Liability)
        .checked_add(get(AccountType::Equity))
        .and_then(|v| v.checked_add(get(AccountType::Income)))
        .and_then(|v| v.checked_sub(get(AccountType::Expense)))
        .ok_or_else(overflow)?;
    let fmt = |v: Decimal| format_amount(v, Some(minor_units(base.as_str())));
    let mut out = json!({
        "as_of": a.as_of,
        "accounts": rows,
        "value_totals": totals,
        "balanced": true,
        "equation": {
            "currency": base,
            "assets": fmt(assets),
            "liabilities": fmt(get(AccountType::Liability)),
            "equity": fmt(get(AccountType::Equity)),
            "income": fmt(get(AccountType::Income)),
            "expenses": fmt(get(AccountType::Expense)),
            "holds": assets == rhs,
        },
    });
    if let (true, Some(as_of), Value::Object(o)) = (a.by_fiscal_year, a.as_of, &mut out) {
        o.insert("fiscal".into(), fiscal(ctx, &chart, as_of)?);
    }
    Ok(out)
}
