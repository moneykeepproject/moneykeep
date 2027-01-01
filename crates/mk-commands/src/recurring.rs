//! Recurring invoices (spec: recurring-invoices.md): what a schedule with
//! `creates: "invoice"` holds, how it is checked and shown, and the arguments it gives
//! `invoice.create`. The invoice itself is built by `invoice.create`'s own code.

use mk_core::{AccountId, Date};
use mk_ledger::schedule::month_name;
use mk_store::DocTable;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::accounts::Chart;
use crate::sales::{self, DocArgs, INVOICING, LineArg};
use crate::schedules::Schedule;
use crate::{CommandError, CommandResult, Ctx};

pub(crate) const MODULE: &str = "recurring-invoices";

/// Shown for a schedule whose invoice an older version dropped.
pub(crate) const MISSING: &str = "Its invoice details are missing. Edit it to enter them again.";

/// What happens when an invoice is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CreateAs {
    /// The user creates it.
    #[default]
    Remind,
    /// MoneyKeep creates a draft.
    Draft,
    /// MoneyKeep creates it and posts it.
    Open,
}

/// What a schedule with `creates: "invoice"` enters, in place of splits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InvoiceTemplate {
    /// Customer id or name (stored as the id).
    pub customer: String,
    /// Payment terms; empty: the customer's when the invoice is created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<Value>,
    /// Lines as for `invoice.create`, without `billable_items`. A line without a rate
    /// uses its item's price when the invoice is created.
    pub lines: Vec<LineArg>,
    /// Tax rate or group; empty follows the customer, "" is no tax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_rate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<String>,
    /// Empty: the default message when the invoice is created; "" is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fund: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The document template to print with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// When an invoice is due: `remind` (default), `draft` or `open`.
    #[serde(default)]
    pub create_as: CreateAs,
}

impl InvoiceTemplate {
    /// An invoice's own contents (`invoice.duplicate`'s copy) with its template.
    pub(crate) fn copy_of(d: &sales::SalesDoc, create_as: CreateAs) -> Self {
        let a = sales::copy_args(d);
        Self {
            customer: a.customer.unwrap_or_default(),
            terms: a.terms,
            lines: a.lines.unwrap_or_default(),
            tax_rate: a.tax_rate,
            memo: a.memo,
            message: a.message,
            class: a.class,
            location: a.location,
            fund: a.fund,
            project: a.project,
            template: d.template.clone(),
            create_as,
        }
    }

    fn doc_args(&self) -> DocArgs {
        DocArgs {
            customer: Some(self.customer.clone()),
            terms: self.terms.clone(),
            lines: Some(self.lines.clone()),
            tax_rate: self.tax_rate.clone(),
            memo: self.memo.clone(),
            message: self.message.clone(),
            class: self.class.clone(),
            location: self.location.clone(),
            fund: self.fund.clone(),
            project: self.project.clone(),
            template: self.template.clone(),
            ..DocArgs::default()
        }
    }
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::InvalidArgs(m.into())
}

/// Whether the book uses recurring invoices (the feature and invoicing are both on).
pub(crate) fn is_on(ctx: &Ctx<'_>) -> CommandResult<bool> {
    Ok(crate::is_module_enabled(ctx.tx, MODULE)? && crate::is_module_enabled(ctx.tx, INVOICING)?)
}

pub(crate) fn require_on(ctx: &Ctx<'_>) -> CommandResult<()> {
    if is_on(ctx)? {
        Ok(())
    } else {
        Err(CommandError::Coded {
            code: "module_disabled",
            message: "Recurring invoices are turned off for this book.".into(),
        })
    }
}

// ----- saving ----------------------------------------------------------------------

/// Check the whole invoice by `invoice.preview`'s rules and store ids for names.
pub(crate) fn check(ctx: &Ctx<'_>, s: &mut Schedule) -> CommandResult<()> {
    require_on(ctx)?;
    if s.auto_enter {
        return Err(invalid("Use create_as."));
    }
    let t = &s.template;
    if !t.splits.is_empty() || t.number.is_some() || t.memo.is_some() || t.currency.is_some() {
        return Err(invalid(
            "a schedule that creates an invoice has an invoice, not a transaction",
        ));
    }
    if s.bill.is_some() || s.investment.is_some() {
        return Err(invalid(
            "a schedule creates an invoice, a bill or an investment action, only one of them",
        ));
    }
    if s.amount_kind != mk_core::schedule::AmountKind::Fixed {
        return Err(invalid("a recurring invoice's amount_kind is fixed"));
    }
    let t = s.invoice.as_mut().ok_or_else(|| invalid(MISSING))?;
    if t.lines.iter().any(|l| !l.billable_items.is_empty()) {
        return Err(invalid(
            "a recurring invoice can't bill project costs (billable_items)",
        ));
    }
    let d = sales::preview_invoice(ctx, t.doc_args())?;
    if d.totals.total.is_sign_negative() && !d.totals.total.is_zero() {
        return Err(invalid("the invoice's total is below zero"));
    }
    t.customer = d.customer.clone();
    if t.terms.is_some() {
        t.terms = d.terms;
    }
    if t.tax_rate.as_deref().is_some_and(|r| !r.trim().is_empty()) && d.tax_rate.is_some() {
        t.tax_rate = d.tax_rate;
    }
    if t.template.is_some() {
        t.template = d.template;
    }
    t.memo = d.memo;
    // "" stays: it means no message, where an absent one means the default message.
    t.message = t.message.take().map(|_| d.message.unwrap_or_default());
    for (given, id) in [
        (&mut t.class, d.tags.class),
        (&mut t.location, d.tags.location),
        (&mut t.fund, d.tags.fund),
        (&mut t.project, d.tags.project),
    ] {
        if given.is_some() {
            *given = id;
        }
    }
    for (l, out) in t.lines.iter_mut().zip(d.totals.lines) {
        if out.kind == "subtotal" {
            continue;
        }
        l.account = match &out.item {
            Some(_) => None,
            None => out.account.map(|a| a.to_string()),
        };
        l.item = out.item;
        for (given, id) in [
            (&mut l.class, out.tags.class),
            (&mut l.location, out.tags.location),
            (&mut l.fund, out.tags.fund),
            (&mut l.project, out.tags.project),
        ] {
            if given.is_some() {
                *given = id;
            }
        }
    }
    s.template.payee = Some(sales::find_party(ctx, &d.customer)?.name);
    Ok(())
}

// ----- one occurrence --------------------------------------------------------------

/// Replace the placeholders of a typed text, once. Months and the year are those of the
/// nominal date; `{date}` is the invoice date as invoice PDFs write it.
pub(crate) fn fill(text: &str, nominal: Date, date: Date) -> String {
    let month = |by: i64| {
        Date::shift_month(nominal.year(), nominal.month(), by)
            .map(|(y, m)| format!("{} {y}", month_name(m)))
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let value = after.split_once('}').and_then(|(name, tail)| {
            let v = match name {
                "month" => month(0),
                "previous_month" => month(-1),
                "next_month" => month(1),
                "year" => Some(nominal.year().to_string()),
                "date" => Some(date.to_string()),
                _ => None,
            };
            v.map(|v| (v, tail))
        });
        match value {
            Some((v, tail)) => {
                out.push_str(&v);
                rest = tail;
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A deleted document template is left out, so the default one is used, as it is for
/// saved invoices.
pub(crate) fn drop_deleted_template(ctx: &Ctx<'_>, t: &mut InvoiceTemplate) -> CommandResult<()> {
    if let Some(id) = &t.template
        && ctx.tx.get_doc(DocTable::Template, id)?.is_none()
    {
        t.template = None;
    }
    Ok(())
}

/// The arguments of `invoice.create` for one occurrence, dated `date`.
pub(crate) fn create_args(
    ctx: &Ctx<'_>,
    s: &Schedule,
    nominal: Date,
    date: Date,
) -> CommandResult<Value> {
    let t = s
        .invoice
        .as_ref()
        .ok_or_else(|| CommandError::Rejected(MISSING.into()))?;
    let mut t = t.clone();
    drop_deleted_template(ctx, &mut t)?;
    let status = match t.create_as {
        CreateAs::Open => "open",
        CreateAs::Remind | CreateAs::Draft => "draft",
    };
    let texts = t
        .lines
        .iter_mut()
        .map(|l| &mut l.description)
        .chain([&mut t.memo, &mut t.message]);
    for text in texts.flatten() {
        *text = fill(text, nominal, date);
    }
    let mut v = serde_json::to_value(t)?;
    if let Some(o) = v.as_object_mut() {
        o.remove("create_as");
        o.insert("date".into(), json!(date));
        o.insert("status".into(), json!(status));
        o.insert(
            "from_schedule".into(),
            json!({"schedule": s.id, "date": nominal}),
        );
    }
    Ok(v)
}

// ----- showing ---------------------------------------------------------------------

/// A recurring invoice as the lists show it.
pub(crate) struct View {
    pub customer_name: Option<String>,
    /// The total at today's prices, or why it can't be worked out.
    pub total: Result<mk_core::Decimal, String>,
    /// Accounts Receivable, when the book has it.
    pub account: Option<AccountId>,
    /// The income account of its lines, or "Split (n)".
    pub category: String,
}

pub(crate) fn view(ctx: &Ctx<'_>, chart: &Chart, s: &Schedule) -> CommandResult<View> {
    let account = sales::receivable_id(ctx)?;
    let missing = |why: String, customer_name| View {
        customer_name,
        total: Err(why),
        account,
        category: String::new(),
    };
    let Some(t) = &s.invoice else {
        return Ok(missing(MISSING.into(), s.template.payee.clone()));
    };
    let customer = match sales::find_party(ctx, &t.customer) {
        Ok(c) => c,
        Err(e) => return Ok(missing(e.to_string(), None)),
    };
    let name = Some(customer.name.clone());
    match sales::doc_totals(ctx, &customer, &t.lines, t.tax_rate.as_deref()) {
        Ok((_, _, totals)) => {
            let mut accounts: Vec<AccountId> =
                totals.lines.iter().filter_map(|l| l.account).collect();
            accounts.sort_unstable();
            accounts.dedup();
            Ok(View {
                customer_name: name,
                total: Ok(totals.total),
                account,
                category: match accounts.as_slice() {
                    [one] => chart.full_name(*one),
                    many => format!("Split ({})", many.len()),
                },
            })
        }
        Err(e) => Ok(missing(e.to_string(), name)),
    }
}

impl View {
    pub(crate) fn total_text(&self) -> Option<String> {
        self.total.as_ref().ok().map(|t| sales::money(*t))
    }

    pub(crate) fn account_json(&self, chart: &Chart) -> Value {
        json!({
            "id": self.account,
            "full_name": self
                .account
                .map_or_else(|| "Accounts Receivable".to_owned(), |a| chart.full_name(a)),
        })
    }

    /// Like other schedules' `money`: account, amount and category.
    pub(crate) fn money_json(&self, chart: &Chart) -> Value {
        json!({
            "account": self.account_json(chart),
            "amount": self.total_text(),
            "category": self.category,
        })
    }

    /// What every command that returns such a schedule or occurrence adds.
    pub(crate) fn extend(&self, s: &Schedule, o: &mut serde_json::Map<String, Value>) {
        let t = s.invoice.as_ref();
        o.insert("customer".into(), json!(t.map(|t| &t.customer)));
        o.insert("customer_name".into(), json!(self.customer_name));
        o.insert("total".into(), json!(self.total_text()));
        o.insert("create_as".into(), json!(t.map(|t| t.create_as)));
        o.insert("problem".into(), json!(self.total.as_ref().err()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_replaced_once_and_others_kept() {
        let d = |t: &str| t.parse::<Date>().unwrap();
        let f = |t: &str| fill(t, d("2027-01-01"), d("2026-12-31"));
        assert_eq!(
            f("{previous_month}|{month}|{next_month}"),
            "December 2026|January 2027|February 2027"
        );
        assert_eq!(f("{year} {date}"), "2027 2026-12-31");
        assert_eq!(
            f("{other} {Month} {{month}} {month"),
            "{other} {Month} {January 2027} {month"
        );
        assert_eq!(f("{a {month}"), "{a January 2027");
        assert_eq!(f("café {month}é"), "café January 2027é");
    }
}
