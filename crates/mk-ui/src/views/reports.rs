//! Reports: the report list on the left, the selected report on the right with its
//! controls, a chart (where it has one) and the exact table from the command.

use egui::{Id, RichText, Sense, Ui};
use mk_core::Decimal;
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, PanelKind, charts};
use crate::fmt;
use crate::layout::{Align, Col};

#[derive(Debug, Default)]
pub(crate) struct ReportsState {
    pub report: usize,
    pub preset: usize,
    pub from: String,
    pub to: String,
    pub interval: usize,
    pub top_level: bool,
    /// Account filter (full name); empty for the report's default accounts.
    pub account: String,
    pub drill: Option<(String, Vec<Value>)>,
    cache: Option<(String, Value)>,
    /// The investments module is on (its reports are listed).
    pub inv_on: bool,
    /// Performance grouping: 0 by account, 1 by security, 2 total.
    pub perf_group: usize,
    /// Invoicing and sales tax modules on (their reports are listed).
    pub sales_on: bool,
    pub tax_on: bool,
    /// A/R aging by invoice date instead of due date; with invoice detail.
    pub aging_by_invoice: bool,
    pub aging_detail: bool,
    /// Bills, purchase orders and 1099 modules on.
    pub bills_on: bool,
    pub pos_on: bool,
    pub ten99_on: bool,
    /// The first bank account (the check register's default).
    pub first_bank: String,
    /// Classes, locations and funds modules on.
    pub classes_on: bool,
    pub locations_on: bool,
    pub funds_on: bool,
    /// Profit and loss columns (index into `PL_COLUMNS`).
    pub pl_columns: usize,
    /// A report to show when the view next draws (from a dashboard block or
    /// shortcut): command name, preset and custom From / To (ISO).
    pub pending: Option<(String, String, String, String)>,
}

/// Open the Reports view on report `name` (the command name without `report.`)
/// with a preset period (`custom` uses `from` / `to`, ISO dates).
pub(crate) fn open(app: &mut App, name: &str, preset: &str, from: &str, to: &str) {
    app.reports.pending = Some((
        name.to_owned(),
        preset.to_owned(),
        from.to_owned(),
        to.to_owned(),
    ));
    app.navigate(super::View::Reports);
}

/// (command name, title)
pub(crate) const REPORTS: [(&str, &str); 29] = [
    ("spending", "Spending"),
    ("income_expense", "Income & expenses"),
    ("net_worth", "Net worth"),
    ("cash_flow", "Cash flow"),
    ("payees", "Payees"),
    ("holdings", "Holdings"),
    ("realized_gains", "Realized gains"),
    ("investment_income", "Investment income"),
    ("performance", "Performance"),
    ("balance_sheet", "Balance sheet"),
    ("ar_aging", "A/R aging"),
    ("customer_balances", "Customer balances"),
    ("open_invoices", "Open invoices"),
    ("sales_by_customer", "Sales by customer"),
    ("sales_by_item", "Sales by item"),
    ("sales_tax_liability", "Sales tax liability"),
    ("ap_aging", "A/P aging"),
    ("vendor_balances", "Vendor balances"),
    ("unpaid_bills", "Unpaid bills"),
    ("expenses_by_vendor", "Expenses by vendor"),
    ("open_purchase_orders", "Open purchase orders"),
    ("check_register", "Check register"),
    ("1099", "1099 summary"),
    ("profit_loss", "Profit and loss"),
    ("balance_sheet_by_fund", "Balance sheet by fund"),
    ("statement_of_activities", "Statement of activities"),
    (
        "statement_of_financial_position",
        "Statement of financial position",
    ),
    ("functional_expenses", "Functional expenses"),
    ("fund_activity", "Fund activity"),
];

/// Profit and loss column choices: (argument, title).
const PL_COLUMNS: [(&str, &str); 7] = [
    ("total", "Total"),
    ("class", "Class"),
    ("location", "Location"),
    ("fund", "Fund"),
    ("month", "Month"),
    ("quarter", "Quarter"),
    ("year", "Year"),
];

/// The column choices available now (dimension columns only with their module on).
fn pl_columns(app: &App) -> Vec<(&'static str, &'static str)> {
    PL_COLUMNS
        .iter()
        .copied()
        .filter(|(k, _)| match *k {
            "class" => app.reports.classes_on,
            "location" => app.reports.locations_on,
            "fund" => app.reports.funds_on,
            _ => true,
        })
        .collect()
}

/// Reports that show a position as of a date.
fn as_of_report(name: &str) -> bool {
    matches!(
        name,
        "ar_aging"
            | "customer_balances"
            | "open_invoices"
            | "balance_sheet"
            | "ap_aging"
            | "vendor_balances"
            | "unpaid_bills"
            | "balance_sheet_by_fund"
            | "statement_of_financial_position"
    )
}

const GROUPS: [(&str, &str); 3] = [
    ("account", "By account"),
    ("security", "By security"),
    ("total", "Total"),
];

/// The reports listed now: the investment ones only with the module on.
fn listed(app: &App) -> Vec<(&'static str, &'static str)> {
    REPORTS
        .iter()
        .copied()
        .filter(|(n, _)| match *n {
            "holdings" | "realized_gains" | "investment_income" | "performance" => {
                app.reports.inv_on
            }
            "ar_aging" | "customer_balances" | "open_invoices" | "sales_by_customer"
            | "sales_by_item" => app.reports.sales_on,
            "sales_tax_liability" => app.reports.tax_on,
            "ap_aging" | "vendor_balances" | "unpaid_bills" | "expenses_by_vendor"
            | "check_register" => app.reports.bills_on,
            "open_purchase_orders" => app.reports.pos_on,
            "1099" => app.reports.ten99_on,
            "balance_sheet_by_fund"
            | "statement_of_activities"
            | "statement_of_financial_position"
            | "functional_expenses"
            | "fund_activity" => app.reports.funds_on,
            _ => true,
        })
        .collect()
}

const PRESETS: [(&str, &str); 9] = [
    ("this_month", "This month"),
    ("last_month", "Last month"),
    ("this_quarter", "This quarter"),
    ("this_year", "This year"),
    ("year_to_date", "Year to date"),
    ("last_12_months", "Last 12 months"),
    ("last_year", "Last year"),
    ("all", "All"),
    ("custom", "Custom…"),
];

const INTERVALS: [(&str, &str); 3] = [("month", "Month"), ("quarter", "Quarter"), ("year", "Year")];

fn name(app: &App) -> &'static str {
    listed(app)
        .get(app.reports.report)
        .map_or("spending", |r| r.0)
}

/// The To (or As of) date as ISO: the typed date when it reads, else today.
fn to_or_today(app: &App) -> String {
    match fmt::read_date(&app.reports.to) {
        Ok(Some(d)) => d.to_string(),
        _ => app.today(),
    }
}

/// The report command's arguments from the controls.
fn args(app: &App) -> Value {
    let report = name(app);
    let mut a = json!({"today": app.today()});
    match PRESETS.get(app.reports.preset).map(|p| p.0) {
        Some("custom") | None => {
            // Range fields apply once they read as dates (revision 20).
            if let Ok(Some(d)) = fmt::read_date(&app.reports.from) {
                widgets::set(&mut a, "from", json!(d));
            }
            if let Ok(Some(d)) = fmt::read_date(&app.reports.to) {
                widgets::set(&mut a, "to", json!(d));
            }
        }
        Some(p) => widgets::set(&mut a, "preset", json!(p)),
    }
    if matches!(
        report,
        "income_expense" | "net_worth" | "investment_income" | "performance"
    ) {
        let i = INTERVALS.get(app.reports.interval).map_or("month", |x| x.0);
        widgets::set(&mut a, "interval", json!(i));
    }
    if report == "performance" {
        let g = GROUPS
            .get(app.reports.perf_group)
            .map_or("account", |x| x.0);
        widgets::set(&mut a, "group", json!(g));
    }
    if as_of_report(report) {
        let mut b = json!({"as_of": to_or_today(app)});
        if report == "ap_aging" {
            let basis = if app.reports.aging_by_invoice {
                "bill_date"
            } else {
                "due_date"
            };
            widgets::set(&mut b, "basis", json!(basis));
            widgets::set(&mut b, "detail", json!(app.reports.aging_detail));
        }
        if report == "ar_aging" {
            let basis = if app.reports.aging_by_invoice {
                "invoice_date"
            } else {
                "due_date"
            };
            widgets::set(&mut b, "basis", json!(basis));
            widgets::set(&mut b, "detail", json!(app.reports.aging_detail));
        }
        if report == "balance_sheet" {
            let depth = if app.reports.top_level { 1 } else { 99 };
            widgets::set(&mut b, "depth", json!(depth));
        }
        return b;
    }
    if report == "open_purchase_orders" {
        return json!({});
    }
    if report == "1099" {
        let src = to_or_today(app);
        let year: i64 = src.get(..4).and_then(|y| y.parse().ok()).unwrap_or(2026);
        return json!({"year": year, "include_below_threshold": true});
    }
    if report == "check_register" {
        let account = if app.reports.account.is_empty() {
            app.reports.first_bank.clone()
        } else {
            app.reports.account.clone()
        };
        widgets::set(&mut a, "account", json!(account));
        return a;
    }
    if report == "holdings" {
        // As of the period's last date (custom To date, else today).
        return json!({"as_of": to_or_today(app)});
    }
    if report == "profit_loss" {
        let cols = pl_columns(app);
        let c = cols.get(app.reports.pl_columns).map_or("total", |x| x.0);
        widgets::set(&mut a, "columns", json!(c));
        if app.reports.top_level {
            widgets::set(&mut a, "depth", json!(1));
        }
        return a;
    }
    if matches!(report, "spending" | "income_expense" | "net_worth") {
        let depth = if app.reports.top_level { 1 } else { 99 };
        widgets::set(&mut a, "depth", json!(depth));
    }
    if matches!(report, "spending" | "cash_flow" | "payees") && !app.reports.account.is_empty() {
        widgets::set(&mut a, "accounts", json!([app.reports.account]));
    }
    a
}

fn data(app: &mut App) -> Option<Value> {
    let command = format!("report.{}", name(app));
    let a = args(app);
    let key = format!("{}|{command}|{a}", app.generation);
    if let Some((k, v)) = &app.reports.cache {
        if *k == key {
            return Some(v.clone());
        }
    }
    let v = app.read(&command, a)?;
    app.reports.cache = Some((key, v.clone()));
    Some(v)
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("Reports");
    app.reports.inv_on = super::investments::enabled(app);
    app.reports.sales_on = super::sales::module_on(app, "invoicing");
    app.reports.tax_on = super::sales::module_on(app, "sales-tax");
    app.reports.bills_on = super::sales::module_on(app, "bills");
    app.reports.pos_on = super::sales::module_on(app, "purchase-orders");
    app.reports.ten99_on = super::sales::module_on(app, "1099");
    app.reports.classes_on = super::sales::module_on(app, "classes");
    app.reports.locations_on = super::sales::module_on(app, "locations");
    app.reports.funds_on = super::sales::module_on(app, "funds");
    if app.reports.pl_columns >= pl_columns(app).len() {
        app.reports.pl_columns = 0;
    }
    app.reports.first_bank = app
        .sales
        .lists
        .accounts
        .iter()
        .find(|a| a.str("subtype") == "bank")
        .map(|a| a.str("full_name").to_owned())
        .unwrap_or_default();
    if let Some((name, preset, from, to)) = app.reports.pending.take() {
        if let Some(i) = listed(app).iter().position(|r| r.0 == name) {
            app.reports.report = i;
        }
        if let Some(p) = PRESETS.iter().position(|p| p.0 == preset) {
            app.reports.preset = p;
        }
        if preset == "custom" {
            app.reports.from = fmt::date(&from);
            app.reports.to = fmt::date(&to);
        }
    }
    if app.reports.report >= listed(app).len() {
        app.reports.report = 0;
    }
    app.remembered_panel(ui, PanelKind::Reports, 150.0, |app, ui| {
        for (i, (_, title)) in listed(app).iter().enumerate() {
            let selected = app.reports.report == i;
            let resp = ui.selectable_label(selected, *title);
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Tab, true, selected, *title)
            });
            if resp.clicked() {
                app.reports.report = i;
            }
        }
    });
    egui::CentralPanel::no_frame().show(ui, |ui| {
        ui.vertical(|ui| {
            controls(app, ui);
            ui.separator();
            let Some(d) = data(app) else {
                return;
            };
            let span = if let Some(y) = d.at("year").as_i64() {
                format!("Year {y}")
            } else if d.at("from").is_null() && d.at("as_of").is_null() {
                String::new()
            } else if d.at("as_of").is_string() {
                format!("As of {}", fmt::date(d.str("as_of")))
            } else {
                format!("{} – {}", fmt::date(d.str("from")), fmt::date(d.str("to")))
            };
            ui.label(widgets::secondary(ui, span));
            egui::ScrollArea::vertical()
                .id_salt("report-body")
                .auto_shrink([false, true])
                .show(ui, |ui| match name(app) {
                    "spending" => spending(app, ui, &d),
                    "income_expense" => income_expense(app, ui, &d),
                    "net_worth" => net_worth(ui, &d),
                    "cash_flow" => cash_flow(ui, &d),
                    "holdings" => holdings(ui, &d),
                    "realized_gains" => realized_gains(ui, &d),
                    "investment_income" => investment_income(ui, &d),
                    "performance" => performance(ui, &d),
                    "balance_sheet" => balance_sheet(ui, &d),
                    "ar_aging" => ar_aging(ui, &d),
                    "customer_balances" => simple_table(
                        ui,
                        &d,
                        "customers",
                        &[
                            ("Customer", "customer_name"),
                            ("Open", "open"),
                            ("Overdue", "overdue"),
                            ("Credits", "credits"),
                            ("Balance", "balance"),
                        ],
                    ),
                    "open_invoices" => simple_table(
                        ui,
                        &d,
                        "invoices",
                        &[
                            ("Number", "number"),
                            ("Customer", "customer_name"),
                            ("Date", "date"),
                            ("Due", "due_date"),
                            ("Days overdue", "days_overdue"),
                            ("Total", "total"),
                            ("Balance", "balance"),
                        ],
                    ),
                    "sales_by_customer" => simple_table(
                        ui,
                        &d,
                        "customers",
                        &[
                            ("Customer", "customer_name"),
                            ("Amount", "amount"),
                            ("Percent", "percent"),
                        ],
                    ),
                    "sales_by_item" => simple_table(
                        ui,
                        &d,
                        "items",
                        &[
                            ("Item", "item"),
                            ("Quantity", "quantity"),
                            ("Amount", "amount"),
                            ("Percent", "percent"),
                        ],
                    ),
                    "ap_aging" => ap_aging(ui, &d),
                    "vendor_balances" => simple_table(
                        ui,
                        &d,
                        "vendors",
                        &[
                            ("Vendor", "vendor_name"),
                            ("Open", "open"),
                            ("Overdue", "overdue"),
                            ("Credits", "credits"),
                            ("Balance", "balance"),
                        ],
                    ),
                    "unpaid_bills" => simple_table(
                        ui,
                        &d,
                        "bills",
                        &[
                            ("Vendor", "vendor_name"),
                            ("Number", "number"),
                            ("Date", "date"),
                            ("Due", "due_date"),
                            ("Days overdue", "days_overdue"),
                            ("Total", "total"),
                            ("Balance", "balance"),
                        ],
                    ),
                    "expenses_by_vendor" => simple_table(
                        ui,
                        &d,
                        "vendors",
                        &[
                            ("Vendor", "vendor_name"),
                            ("Amount", "amount"),
                            ("Percent", "percent"),
                        ],
                    ),
                    "open_purchase_orders" => simple_table(
                        ui,
                        &d,
                        "purchase_orders",
                        &[
                            ("Number", "number"),
                            ("Vendor", "vendor_name"),
                            ("Date", "date"),
                            ("Expected", "expected_date"),
                            ("Total", "total"),
                            ("Open", "open"),
                            ("Status", "status"),
                        ],
                    ),
                    "check_register" => simple_table(
                        ui,
                        &d,
                        "checks",
                        &[
                            ("Number", "number"),
                            ("Date", "date"),
                            ("Payee", "payee"),
                            ("Amount", "amount"),
                            ("Void", "voided"),
                        ],
                    ),
                    "1099" => simple_table(
                        ui,
                        &d,
                        "vendors",
                        &[
                            ("Vendor", "vendor_name"),
                            ("Form", "form"),
                            ("Box", "box"),
                            ("Paid", "total"),
                            ("Card (excluded)", "excluded_card"),
                            ("Threshold", "threshold"),
                            ("File", "file"),
                        ],
                    ),
                    "sales_tax_liability" => simple_table(
                        ui,
                        &d,
                        "rates",
                        &[
                            ("Rate", "name"),
                            ("Taxable sales", "taxable_sales"),
                            ("Non-taxable sales", "nontaxable_sales"),
                            ("Collected", "collected"),
                            ("Paid", "paid"),
                            ("Balance", "balance"),
                        ],
                    ),
                    "profit_loss" => profit_loss(ui, &d),
                    "balance_sheet_by_fund" => balance_by_fund(ui, &d),
                    "statement_of_activities" => activities(ui, &d),
                    "statement_of_financial_position" => financial_position(ui, &d),
                    "functional_expenses" => functional(ui, &d),
                    "fund_activity" => fund_activity(ui, &d),
                    _ => payees(app, ui, &d),
                });
        });
    });
    drill_dialog(app, ui);
}

fn combo(ui: &mut Ui, label: &str, selected: &mut usize, items: &[&str]) {
    egui::ComboBox::from_id_salt(("report", label))
        .selected_text(items.get(*selected).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                ui.selectable_value(selected, i, *t);
            }
        })
        .response
        .accessible_name(label);
}

fn controls(app: &mut App, ui: &mut Ui) {
    let report = name(app);
    ui.horizontal_wrapped(|ui| {
        let presets: Vec<&str> = PRESETS.iter().map(|p| p.1).collect();
        combo(ui, "Period", &mut app.reports.preset, &presets);
        if PRESETS.get(app.reports.preset).map(|p| p.0) == Some("custom") {
            let w = widgets::date_width(ui).max(96.0);
            widgets::date_field(ui, "From date", &mut app.reports.from, w);
            widgets::date_field(ui, "To date", &mut app.reports.to, w);
        }
        if matches!(
            report,
            "income_expense" | "net_worth" | "investment_income" | "performance"
        ) {
            let items: Vec<&str> = INTERVALS.iter().map(|p| p.1).collect();
            combo(ui, "Interval", &mut app.reports.interval, &items);
        }
        if report == "performance" {
            let items: Vec<&str> = GROUPS.iter().map(|p| p.1).collect();
            combo(ui, "Group", &mut app.reports.perf_group, &items);
        }
        if as_of_report(report) {
            let w = widgets::date_width(ui).max(96.0);
            widgets::date_field(ui, "As of date", &mut app.reports.to, w);
        }
        if report == "ap_aging" {
            ui.checkbox(&mut app.reports.aging_by_invoice, "Age by bill date");
            ui.checkbox(&mut app.reports.aging_detail, "Show bills");
        }
        if report == "ar_aging" {
            ui.checkbox(&mut app.reports.aging_by_invoice, "Age by invoice date");
            ui.checkbox(&mut app.reports.aging_detail, "Show invoices");
        }
        if report == "profit_loss" {
            let items: Vec<&str> = pl_columns(app).iter().map(|p| p.1).collect();
            combo(ui, "Columns", &mut app.reports.pl_columns, &items);
        }
        if matches!(
            report,
            "spending" | "income_expense" | "net_worth" | "balance_sheet" | "profit_loss"
        ) {
            let mut d = usize::from(app.reports.top_level);
            combo(ui, "Depth", &mut d, &["All levels", "Top-level only"]);
            app.reports.top_level = d == 1;
        }
        if matches!(
            report,
            "spending" | "cash_flow" | "payees" | "check_register"
        ) {
            let money: Vec<String> = app
                .read("account.list", json!({}))
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter(|a| matches!(a.str("type"), "asset" | "liability"))
                .map(|a| a.str("full_name").to_owned())
                .collect();
            let shown = if app.reports.account.is_empty() {
                "Default accounts".to_owned()
            } else {
                app.reports.account.clone()
            };
            egui::ComboBox::from_id_salt("report-accounts")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(app.reports.account.is_empty(), "Default accounts")
                        .clicked()
                    {
                        app.reports.account.clear();
                    }
                    for m in &money {
                        if ui.selectable_label(app.reports.account == *m, m).clicked() {
                            app.reports.account.clone_from(m);
                        }
                    }
                })
                .response
                .accessible_name("Accounts");
        }
        if ui.button("Export CSV…").clicked() {
            let a = json!({"report": report, "args": args(app), "format": "csv"});
            if let Some(e) = app.read("report.export", a) {
                app.emit(AppEvent::SaveFile {
                    file_name: e.str("file_name").to_owned(),
                    content: e.str("content").to_owned(),
                });
            }
        }
    });
}

// ----- tables ----------------------------------------------------------------------

const ROW_H: f32 = 26.0;
const GAP: f32 = 6.0;

fn dec(s: &str) -> Decimal {
    s.parse().unwrap_or_default()
}

fn amount(ui: &mut Ui, rect: egui::Rect, text: &str, strong: bool) -> egui::Response {
    let mut t = RichText::new(fmt::group(text)).monospace();
    if strong {
        t = t.strong();
    }
    crate::layout::put(ui, rect, Align::Right, |ui| {
        ui.add(egui::Label::new(t).truncate())
    })
    .on_hover_text(fmt::group(text))
}

/// One table row: a name and amounts; returns whether the name was clicked.
fn table_row(
    ui: &mut Ui,
    spans: &[(f32, f32)],
    name: &str,
    indent: u64,
    amounts: &[String],
    strong: bool,
    clickable: bool,
) -> bool {
    let (rect, resp) = widgets::row_rect(
        ui,
        ROW_H,
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let first = widgets::cell_of(rect, spans, 0);
    crate::layout::put(ui, first, Align::Left, |ui| {
        ui.add_space(crate::layout::indent(indent, 14.0));
        let mut t = RichText::new(name);
        if strong {
            t = t.strong();
        }
        ui.add(egui::Label::new(t).truncate()).on_hover_text(name)
    });
    for (k, a) in amounts.iter().enumerate() {
        amount(ui, widgets::cell_of(rect, spans, k + 1), a, strong);
    }
    if clickable {
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Show transactions for {name}"),
            )
        });
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    resp.clicked()
}

fn heading_row(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).strong());
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|x| x.as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn spending(app: &mut App, ui: &mut Ui, d: &Value) {
    let rows = d.list("rows").to_vec();
    // Chart: top 10, the rest as "Other".
    let mut items: Vec<(String, Decimal)> = rows
        .iter()
        .take(10)
        .map(|r| (r.str("full_name").to_owned(), dec(r.str("amount"))))
        .collect();
    let rest: Decimal = rows.iter().skip(10).fold(Decimal::ZERO, |t, r| {
        t.checked_add(dec(r.str("amount"))).unwrap_or(t)
    });
    if !rest.is_zero() {
        items.push(("Other".into(), rest));
    }
    let desc = format!(
        "Spending chart: {}",
        items
            .iter()
            .map(|(n, v)| format!("{n} {}", fmt::group(&v.to_string())))
            .collect::<Vec<_>>()
            .join(", ")
    );
    charts::hbars(ui, &items, &desc);
    let cols = [
        Col::flex("Category", 120.0, 1.0),
        Col::fixed("Amount", 120.0, Align::Right),
        Col::fixed("Percent", 80.0, Align::Right),
    ];
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    for r in &rows {
        let name = r.str("full_name");
        let pct = r.str("percent");
        if table_row(
            ui,
            &spans,
            name,
            0,
            &[r.str("amount").to_owned(), format!("{pct}%")],
            false,
            true,
        ) {
            drill_account(app, r.str("id"), name, d);
        }
    }
    table_row(
        ui,
        &spans,
        "Total",
        0,
        &[d.str("total").to_owned()],
        true,
        false,
    );
    excluded(ui, d);
}

fn income_expense(app: &mut App, ui: &mut Ui, d: &Value) {
    let labels: Vec<String> = d
        .list("periods")
        .iter()
        .map(|p| p.str("label").to_owned())
        .collect();
    let inc: Vec<Decimal> = strs(d.at("income").at("totals"))
        .iter()
        .map(|s| dec(s))
        .collect();
    let exp: Vec<Decimal> = strs(d.at("expenses").at("totals"))
        .iter()
        .map(|s| dec(s))
        .collect();
    let net: Vec<Decimal> = strs(d.at("net").at("amounts"))
        .iter()
        .map(|s| dec(s))
        .collect();
    let desc = format!(
        "Income and expenses chart by period: {}",
        labels
            .iter()
            .enumerate()
            .map(|(i, l)| format!(
                "{l} income {} expenses {} net {}",
                fmt::group(&inc.get(i).copied().unwrap_or_default().to_string()),
                fmt::group(&exp.get(i).copied().unwrap_or_default().to_string()),
                fmt::group(&net.get(i).copied().unwrap_or_default().to_string())
            ))
            .collect::<Vec<_>>()
            .join("; ")
    );
    charts::paired(
        ui,
        &labels,
        [("Income", &inc), ("Expenses", &exp), ("Net", &net)],
        &desc,
    );
    use super::period_table::{Kind, Row};
    let mut rows: Vec<Row> = Vec::new();
    let mut ids: Vec<Option<String>> = Vec::new();
    for (key, title) in [("income", "Income"), ("expenses", "Expenses")] {
        rows.push(Row {
            name: title.into(),
            indent: 0,
            cells: Vec::new(),
            total: None,
            kind: Kind::Heading,
        });
        ids.push(None);
        let section = d.at(key);
        for r in section.list("rows") {
            rows.push(Row {
                name: r.str("full_name").to_owned(),
                indent: r.at("depth").as_u64().unwrap_or(0),
                cells: strs(r.at("amounts")),
                total: Some(r.str("total").to_owned()),
                kind: Kind::Account,
            });
            ids.push(Some(r.str("id").to_owned()));
        }
        rows.push(Row {
            name: format!("Total {}", title.to_lowercase()),
            indent: 0,
            cells: strs(section.at("totals")),
            total: Some(section.str("total").to_owned()),
            kind: Kind::Total,
        });
        ids.push(None);
    }
    rows.push(Row {
        name: "Net".into(),
        indent: 0,
        cells: strs(d.at("net").at("amounts")),
        total: Some(d.at("net").str("total").to_owned()),
        kind: Kind::Total,
    });
    ids.push(None);
    if let Some(i) = super::period_table::show(
        ui,
        "income-expense",
        "Category",
        &labels,
        &rows,
        Some("Total"),
    ) {
        if let (Some(Some(id)), Some(row)) = (ids.get(i), rows.get(i)) {
            let name = row.name.clone();
            drill_account(app, id, &name, d);
        }
    }
    excluded(ui, d);
}

fn net_worth(ui: &mut Ui, d: &Value) {
    // The chart uses the table's short labels (from the period labels).
    let labels: Vec<String> = d
        .list("periods")
        .iter()
        .map(|p| p.str("label").to_owned())
        .collect();
    let nw: Vec<Decimal> = strs(d.at("net_worth")).iter().map(|s| dec(s)).collect();
    let assets: Vec<Decimal> = strs(d.at("assets").at("totals"))
        .iter()
        .map(|s| dec(s))
        .collect();
    let liabilities: Vec<Decimal> = strs(d.at("liabilities").at("totals"))
        .iter()
        .map(|s| dec(s))
        .collect();
    let desc = format!(
        "Net worth chart: {}",
        labels
            .iter()
            .zip(&nw)
            .map(|(l, v)| format!("{l} {}", fmt::group(&v.to_string())))
            .collect::<Vec<_>>()
            .join(", ")
    );
    charts::lines(
        ui,
        &labels,
        &[
            ("Net worth", nw),
            ("Assets", assets),
            ("Liabilities", liabilities),
        ],
        &desc,
    );
    use super::period_table::{Kind, Row};
    let period_labels: Vec<String> = d
        .list("periods")
        .iter()
        .map(|p| p.str("label").to_owned())
        .collect();
    let mut rows: Vec<Row> = Vec::new();
    for (key, title) in [("assets", "Assets"), ("liabilities", "Liabilities")] {
        rows.push(Row {
            name: title.into(),
            indent: 0,
            cells: Vec::new(),
            total: None,
            kind: Kind::Heading,
        });
        for r in d.at(key).list("rows") {
            rows.push(Row {
                name: r.str("full_name").to_owned(),
                indent: r.at("depth").as_u64().unwrap_or(0),
                cells: strs(r.at("amounts")),
                total: None,
                kind: Kind::Plain,
            });
        }
        rows.push(Row {
            name: format!("Total {}", title.to_lowercase()),
            indent: 0,
            cells: strs(d.at(key).at("totals")),
            total: None,
            kind: Kind::Total,
        });
    }
    rows.push(Row {
        name: "Net worth".into(),
        indent: 0,
        cells: strs(d.at("net_worth")),
        total: None,
        kind: Kind::Total,
    });
    // The last date (today, or the last period end) stays visible on the right while
    // earlier periods scroll.
    let (last_year, last_title) = period_labels
        .last()
        .map(|l| super::period_table::short_label(l))
        .unwrap_or_default();
    let n = period_labels.len();
    for r in &mut rows {
        if r.cells.len() == n && n > 0 {
            r.total = r.cells.pop();
        }
    }
    let earlier = period_labels
        .get(..n.saturating_sub(1))
        .unwrap_or(&[])
        .to_vec();
    // The year stays in the line above the last column's day and month.
    super::period_table::show_with_year(
        ui,
        "net-worth",
        "Account",
        &earlier,
        &rows,
        Some(&last_title),
        last_year.as_deref(),
    );
    ui.label(format!("Change {}", fmt::group(d.str("change"))));
    excluded(ui, d);
}

fn cash_flow(ui: &mut Ui, d: &Value) {
    let cols = [
        Col::flex("Item", 140.0, 1.0),
        Col::fixed("Amount", 130.0, Align::Right),
    ];
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    table_row(
        ui,
        &spans,
        "Opening",
        0,
        &[d.str("opening").to_owned()],
        true,
        false,
    );
    for (key, title) in [("inflows", "Inflows"), ("outflows", "Outflows")] {
        heading_row(ui, title);
        for r in d.at(key).list("rows") {
            table_row(
                ui,
                &spans,
                r.str("name"),
                1,
                &[r.str("amount").to_owned()],
                false,
                false,
            );
        }
        table_row(
            ui,
            &spans,
            &format!("Total {}", title.to_lowercase()),
            0,
            &[d.at(key).str("total").to_owned()],
            true,
            false,
        );
    }
    table_row(
        ui,
        &spans,
        "Internal transfers",
        0,
        &[d.str("internal").to_owned()],
        false,
        false,
    );
    table_row(
        ui,
        &spans,
        "Closing",
        0,
        &[d.str("closing").to_owned()],
        true,
        false,
    );
    ui.label(widgets::secondary(
        ui,
        format!("Check: difference {}", d.str("difference")),
    ));
    excluded(ui, d);
}

fn payees(app: &mut App, ui: &mut Ui, d: &Value) {
    let cols = [
        Col::flex("Payee", 120.0, 1.0),
        Col::fixed("Transactions", 96.0, Align::Right),
        Col::fixed("Spent", 110.0, Align::Right),
        Col::fixed("Received", 110.0, Align::Right),
    ];
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    for r in d.list("rows") {
        let name = r.str("payee");
        let amounts = [
            r.at("count").to_string(),
            r.str("spent").to_owned(),
            r.str("received").to_owned(),
        ];
        // The count is not an amount: show it without grouping changes.
        if table_row(ui, &spans, name, 0, &amounts, false, true) {
            drill_payee(app, name, d);
        }
    }
}

fn excluded(ui: &mut Ui, d: &Value) {
    let ex = d.list("excluded");
    if !ex.is_empty() {
        let names: Vec<&str> = ex.iter().map(|e| e.str("full_name")).collect();
        ui.label(widgets::secondary(
            ui,
            format!(
                "Not included (not in the base currency): {}",
                names.join(", ")
            ),
        ));
    }
}

// ----- drill-down ------------------------------------------------------------------

fn drill_account(app: &mut App, id: &str, name: &str, d: &Value) {
    let Some(list) = app.read(
        "txn.list",
        json!({"account": id, "from": d.str("from"), "to": d.str("to")}),
    ) else {
        return;
    };
    let rows = list
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|t| {
            let mine: Decimal = t
                .list("splits")
                .iter()
                .filter(|s| s.str("account") == id || s.str("account_name").starts_with(&format!("{name}:")))
                .fold(Decimal::ZERO, |acc, s| acc.checked_add(dec(s.str("value"))).unwrap_or(acc));
            json!({"date": t.str("date"), "account": name, "payee": t.str("payee"), "memo": t.str("memo"), "amount": mine.to_string()})
        })
        .collect();
    app.reports.drill = Some((name.to_owned(), rows));
}

fn drill_payee(app: &mut App, payee: &str, d: &Value) {
    let Some(list) = app.read(
        "txn.list",
        json!({"from": d.str("from"), "to": d.str("to")}),
    ) else {
        return;
    };
    let wanted = payee.trim().to_lowercase();
    let accounts = app
        .read("account.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let is_money = |id: &str| {
        accounts
            .iter()
            .any(|a| a.str("id") == id && matches!(a.str("type"), "asset" | "liability"))
    };
    let rows = list
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|t| {
            let p = t.str("payee").trim().to_lowercase();
            p == wanted || (wanted == "(no payee)" && p.is_empty())
        })
        .map(|t| {
            let money = t.list("splits").iter().find(|s| is_money(s.str("account")));
            json!({
                "date": t.str("date"),
                "account": money.map_or("", |s| s.str("account_name")),
                "payee": t.str("payee"),
                "memo": t.str("memo"),
                "amount": money.map_or("", |s| s.str("value")),
            })
        })
        .collect();
    app.reports.drill = Some((payee.to_owned(), rows));
}

fn drill_dialog(app: &mut App, ui: &mut Ui) {
    let Some((title, rows)) = app.reports.drill.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(Id::unique("report-drill")).show(ui.ctx(), |ui| {
        ui.set_width(640.0);
        ui.heading(format!("Transactions: {title}"));
        let mut cols = [
            Col::fixed("Date", 92.0, Align::Left),
            Col::flex("Account", 80.0, 2.0),
            Col::flex("Payee", 80.0, 2.0),
            Col::flex("Memo", 60.0, 2.0),
            Col::fixed("Amount", 110.0, Align::Right),
        ];
        widgets::fit_date_cols(ui, &mut cols);
        let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
        widgets::header_row(ui, &cols, &spans);
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for r in &rows {
                    let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
                    let cell = |k| widgets::cell_of(rect, &spans, k);
                    widgets::text_cell(ui, cell(0), Align::Left, fmt::date(r.str("date")), "");
                    widgets::text_cell(
                        ui,
                        cell(1),
                        Align::Left,
                        r.str("account"),
                        r.str("account"),
                    );
                    widgets::text_cell(ui, cell(2), Align::Left, r.str("payee"), r.str("payee"));
                    widgets::text_cell(ui, cell(3), Align::Left, r.str("memo"), r.str("memo"));
                    amount(ui, cell(4), r.str("amount"), false);
                }
            });
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close {
        app.reports.drill = None;
    }
}

// ----- investment reports ----------------------------------------------------------

/// A number in a grid cell: the number font, right-aligned.
fn num(ui: &mut Ui, text: &str) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(RichText::new(text).monospace());
    });
}

fn holdings(ui: &mut Ui, d: &Value) {
    for acc in d.list("accounts") {
        ui.label(RichText::new(acc.str("full_name")).strong());
        egui::Grid::new(("holdings-report", acc.str("account")))
            .num_columns(7)
            .striped(true)
            .show(ui, |ui| {
                for t in [
                    "Security",
                    "Shares",
                    "Price",
                    "Market value",
                    "Cost basis",
                    "Gain",
                    "Weight",
                ] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for h in acc.list("holdings") {
                    ui.label(format!("{}  {}", h.str("symbol"), h.str("name")));
                    num(ui, h.str("quantity"));
                    if h.at("price").is_null() {
                        ui.label("no price");
                        ui.label("");
                    } else {
                        num(ui, &fmt::group(h.str("price")));
                        num(ui, &fmt::group(h.str("market_value")));
                    }
                    num(ui, &fmt::group(h.str("basis")));
                    num(ui, &fmt::group(h.str("gain")));
                    num(ui, h.str("weight"));
                    ui.end_row();
                }
                ui.label("Cash");
                ui.label("");
                ui.label("");
                num(ui, &fmt::group(acc.str("cash")));
                ui.end_row();
                ui.label(RichText::new("Total").strong());
                ui.label("");
                ui.label("");
                num(ui, &fmt::group(acc.str("total")));
                num(ui, &fmt::group(acc.str("basis")));
                ui.end_row();
            });
        if acc.at("unpriced").as_bool() == Some(true) {
            ui.label(widgets::secondary(
                ui,
                "Holdings without a price are left out of the totals.",
            ));
        }
    }
}

fn realized_gains(ui: &mut Ui, d: &Value) {
    for sec in d.list("sections") {
        ui.label(RichText::new(sec.str("title")).strong());
        egui::Grid::new(("gains-report", sec.str("term")))
            .num_columns(9)
            .striped(true)
            .show(ui, |ui| {
                for t in [
                    "Security",
                    "Shares",
                    "Acquired",
                    "Sold",
                    "Proceeds",
                    "Cost basis",
                    "Gain",
                    "Code",
                    "Adjustment",
                ] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for r in sec.list("rows") {
                    ui.label(r.str("symbol"));
                    num(ui, r.str("quantity"));
                    ui.label(r.str("acquired"));
                    ui.label(r.str("sold"));
                    num(ui, &fmt::group(r.str("proceeds")));
                    num(ui, &fmt::group(r.str("basis")));
                    num(ui, &fmt::group(r.str("gain")));
                    let tip = wash_tip(r);
                    let code = ui.label(r.str("adjustment_code"));
                    let adj = ui.label(RichText::new(fmt::group(r.str("adjustment"))).monospace());
                    if !tip.is_empty() {
                        code.on_hover_text(&tip);
                        adj.on_hover_text(&tip);
                    }
                    ui.end_row();
                }
            });
        ui.label(format!(
            "{} total: proceeds {}, cost basis {}, gain {}",
            sec.str("title"),
            fmt::group(sec.str("proceeds")),
            fmt::group(sec.str("basis")),
            fmt::group(sec.str("gain"))
        ));
        ui.add_space(6.0);
    }
    let t = d.at("total");
    ui.label(RichText::new(format!("Total gain {}", fmt::group(t.str("gain")))).strong());
    if !t.str("disallowed").is_empty() {
        ui.label(format!(
            "Disallowed (wash sales) {}",
            fmt::group(t.str("disallowed"))
        ));
    }
    ui.label(widgets::secondary(ui, d.str("note")));
}

/// The tooltip of a wash-sale row: the replacement purchases and the note.
fn wash_tip(r: &Value) -> String {
    if r.at("wash_sale").as_bool() != Some(true) {
        return String::new();
    }
    let reps: Vec<String> = r
        .list("replacements")
        .iter()
        .map(|x| {
            format!(
                "{} {} shares of {} ({})",
                fmt::date(x.str("date")),
                x.str("quantity"),
                x.str("symbol"),
                x.str("account")
            )
        })
        .collect();
    format!(
        "Replacement purchase: {}\n{}",
        reps.join("; "),
        r.str("note")
    )
}

/// A return measure: the percent with "not annualised" as a suffix, or "n/a"
/// with the reason as a tooltip.
fn measure(ui: &mut Ui, m: &Value) {
    if m.at("percent").as_str() == Some("n/a") || m.at("percent").is_null() {
        ui.label("n/a").on_hover_text(m.str("reason"));
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{}%", m.str("percent"))).monospace());
        if m.at("annualised").as_bool() == Some(false) {
            ui.label(widgets::secondary(ui, "not annualised").small());
        }
    });
}

fn performance(ui: &mut Ui, d: &Value) {
    let series = d.list("series");
    let labels: Vec<String> = series
        .first()
        .map(|s| {
            s.list("points")
                .iter()
                .map(|p| fmt::date(p.str("date")))
                .collect()
        })
        .unwrap_or_default();
    let lines: Vec<(&str, Vec<Decimal>)> = series
        .iter()
        .map(|s| {
            (
                s.str("name"),
                s.list("points")
                    .iter()
                    .map(|p| dec(p.str("value")))
                    .collect(),
            )
        })
        .collect();
    let desc = format!(
        "Value chart: {}",
        series
            .iter()
            .map(|s| format!(
                "{} ending at {}",
                s.str("name"),
                fmt::group(s.list("points").last().map_or("0.00", |p| p.str("value")))
            ))
            .collect::<Vec<_>>()
            .join("; ")
    );
    if !labels.is_empty() {
        charts::lines(ui, &labels, &lines, &desc);
    }
    egui::Grid::new("performance-report")
        .num_columns(9)
        .striped(true)
        .show(ui, |ui| {
            for t in [
                "Name",
                "Start value",
                "Net flows",
                "Income",
                "Fees",
                "End value",
                "Gain",
                "Money-weighted",
                "Time-weighted",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in d.list("rows") {
                let mut name = r.str("name").to_owned();
                if r.at("valued_at_cost").as_bool() == Some(true) {
                    name.push_str(" (valued at cost)");
                }
                ui.label(name);
                for k in [
                    "start_value",
                    "net_flows",
                    "income",
                    "fees",
                    "end_value",
                    "gain",
                ] {
                    num(ui, &fmt::group(r.str(k)));
                }
                measure(ui, r.at("mwr"));
                measure(ui, r.at("twr"));
                ui.end_row();
            }
        });
    ui.label(widgets::secondary(ui, d.str("explanation")));
    ui.label(widgets::secondary(ui, d.str("note")));
}

fn investment_income(ui: &mut Ui, d: &Value) {
    let labels: Vec<String> = d
        .list("periods")
        .iter()
        .map(|p| p.str("label").to_owned())
        .collect();
    egui::Grid::new("inv-income-report")
        .num_columns(labels.len() + 2)
        .striped(true)
        .show(ui, |ui| {
            ui.label(RichText::new("Item").strong());
            for l in &labels {
                ui.label(RichText::new(l).strong());
            }
            ui.label(RichText::new("Total").strong());
            ui.end_row();
            for r in d.list("rows") {
                ui.label(r.str("label"));
                for a in r.list("amounts") {
                    num(ui, &fmt::group(a.as_str().unwrap_or("")));
                }
                num(ui, &fmt::group(r.str("total")));
                ui.end_row();
            }
        });
}

// ----- sales reports and the balance sheet --------------------------------------------

/// A plain table of `rows_key` rows; columns after the first that hold numbers are
/// right-aligned. A `total` value, when present, closes the table.
fn simple_table(ui: &mut Ui, d: &Value, rows_key: &str, cols: &[(&str, &str)]) {
    egui::Grid::new(("simple-report", rows_key))
        .num_columns(cols.len())
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for (t, _) in cols {
                ui.label(RichText::new(*t).strong());
            }
            ui.end_row();
            for r in d.list(rows_key) {
                for (i, (_, k)) in cols.iter().enumerate() {
                    let v = match r.at(k) {
                        // Dates in the chosen format (revision 20).
                        Value::String(s) if *k == "date" || k.ends_with("_date") => fmt::date(s),
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    if i > 0 && numeric(&v) {
                        num(ui, &fmt::group(&v));
                    } else {
                        ui.label(v);
                    }
                }
                ui.end_row();
            }
            if d.at("total").is_string() {
                ui.label(RichText::new("Total").strong());
                for _ in 2..cols.len() {
                    ui.label("");
                }
                num(ui, &fmt::group(d.str("total")));
                ui.end_row();
            }
        });
}

fn numeric(s: &str) -> bool {
    !s.is_empty() && s.replace(',', "").parse::<Decimal>().is_ok()
}

fn ar_aging(ui: &mut Ui, d: &Value) {
    let cols: Vec<String> = strs(d.at("columns"));
    egui::Grid::new("aging-report")
        .num_columns(cols.len() + 3)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Customer").strong());
            for c in &cols {
                ui.label(RichText::new(c).strong());
            }
            ui.label(RichText::new("Credits").strong());
            ui.label(RichText::new("Total").strong());
            ui.end_row();
            for r in d.list("customers") {
                ui.label(r.str("customer_name"));
                for b in strs(r.at("buckets")) {
                    num(ui, &fmt::group(&b));
                }
                num(ui, &fmt::group(r.str("credits")));
                num(ui, &fmt::group(r.str("total")));
                ui.end_row();
                for i in r.list("invoices") {
                    ui.label(format!(
                        "    {} due {}",
                        i.str("number"),
                        fmt::date(i.str("due_date"))
                    ));
                    for c in &cols {
                        if i.str("bucket") == c {
                            num(ui, &fmt::group(i.str("balance")));
                        } else {
                            ui.label("");
                        }
                    }
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                }
            }
            let t = d.at("totals");
            ui.label(RichText::new("Total").strong());
            for b in strs(t.at("buckets")) {
                num(ui, &fmt::group(&b));
            }
            num(ui, &fmt::group(t.str("credits")));
            num(ui, &fmt::group(t.str("total")));
            ui.end_row();
        });
    let balance = format!(
        "Accounts receivable balance {}",
        fmt::group(d.str("ar_balance"))
    );
    ui.label(balance);
    if d.at("balanced").as_bool() == Some(false) {
        widgets::error_text(
            ui,
            &format!(
                "The aging differs from the accounts receivable balance by {} (entries made outside invoices and payments).",
                fmt::group(d.str("difference"))
            ),
        );
    }
}

fn balance_sheet(ui: &mut Ui, d: &Value) {
    egui::Grid::new("balance-sheet")
        .num_columns(2)
        .striped(true)
        .spacing([24.0, 6.0])
        .show(ui, |ui| {
            for (title, key, total, total_label) in [
                ("Assets", "assets", "total_assets", "Total assets"),
                (
                    "Liabilities",
                    "liabilities",
                    "total_liabilities",
                    "Total liabilities",
                ),
                ("Equity", "equity", "total_equity", "Total equity"),
            ] {
                ui.label(RichText::new(title).strong());
                ui.label("");
                ui.end_row();
                for r in d.list(key) {
                    let level = r.at("level").as_u64().unwrap_or(0) + 1;
                    ui.horizontal(|ui| {
                        ui.add_space(crate::layout::indent(level, 14.0));
                        ui.label(r.str("name"));
                    });
                    num(ui, &fmt::group(r.str("balance")));
                    ui.end_row();
                }
                ui.label(RichText::new(total_label).strong());
                num(ui, &fmt::group(d.str(total)));
                ui.end_row();
            }
            ui.label(RichText::new("Total liabilities and equity").strong());
            num(ui, &fmt::group(d.str("total_liabilities_and_equity")));
            ui.end_row();
        });
    if d.at("balanced").as_bool() == Some(false) {
        widgets::error_text(
            ui,
            &format!(
                "Assets differ from liabilities and equity by {}.",
                fmt::group(d.str("difference"))
            ),
        );
    }
}

fn ap_aging(ui: &mut Ui, d: &Value) {
    let cols: Vec<String> = strs(d.at("columns"));
    egui::Grid::new("ap-aging-report")
        .num_columns(cols.len() + 3)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Vendor").strong());
            for c in &cols {
                ui.label(RichText::new(c).strong());
            }
            ui.label(RichText::new("Credits").strong());
            ui.label(RichText::new("Total").strong());
            ui.end_row();
            for r in d.list("vendors") {
                ui.label(r.str("vendor_name"));
                for b in strs(r.at("buckets")) {
                    num(ui, &fmt::group(&b));
                }
                num(ui, &fmt::group(r.str("credits")));
                num(ui, &fmt::group(r.str("total")));
                ui.end_row();
            }
            let t = d.at("totals");
            ui.label(RichText::new("Total").strong());
            for b in strs(t.at("buckets")) {
                num(ui, &fmt::group(&b));
            }
            num(ui, &fmt::group(t.str("credits")));
            num(ui, &fmt::group(t.str("total")));
            ui.end_row();
        });
    ui.label(format!(
        "Accounts payable balance {}",
        fmt::group(d.str("ap_balance"))
    ));
    if d.at("balanced").as_bool() == Some(false) {
        widgets::error_text(
            ui,
            &format!(
                "The aging differs from the accounts payable balance by {} (entries made outside bills and payments).",
                fmt::group(d.str("difference"))
            ),
        );
    }
}

// ----- dimensions and nonprofit reports ---------------------------------------------------

/// Column labels: strings, or objects with a "label".
fn labels_of(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|x| match x {
                    Value::String(s) => s.clone(),
                    other => other.str("label").to_owned(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn plain_row(
    name: &str,
    cells: Vec<String>,
    total: Option<String>,
    kind: super::period_table::Kind,
) -> super::period_table::Row {
    super::period_table::Row {
        name: name.to_owned(),
        indent: u64::from(kind == super::period_table::Kind::Plain),
        cells,
        total,
        kind,
    }
}

fn heading(name: &str) -> super::period_table::Row {
    plain_row(name, Vec::new(), None, super::period_table::Kind::Heading)
}

fn profit_loss(ui: &mut Ui, d: &Value) {
    use super::period_table::Kind;
    let labels = labels_of(d.at("columns"));
    let mut rows = Vec::new();
    for sec in d.list("sections") {
        let title = sec.str("name");
        rows.push(heading(title));
        for r in sec.list("rows") {
            rows.push(plain_row(
                r.str("name"),
                strs(r.at("amounts")),
                Some(r.str("total").to_owned()),
                Kind::Plain,
            ));
        }
        rows.push(plain_row(
            &format!("Total {}", title.to_lowercase()),
            strs(sec.at("totals")),
            Some(sec.str("total").to_owned()),
            Kind::Total,
        ));
    }
    let net = d.at("net_income");
    rows.push(plain_row(
        "Net income",
        strs(net.at("amounts")),
        Some(net.str("total").to_owned()),
        Kind::Total,
    ));
    super::period_table::show(ui, "profit-loss", "Account", &labels, &rows, Some("Total"));
}

/// A three-amount row (without, with, total) of the statement of activities.
fn three(name: &str, v: &Value, kind: super::period_table::Kind) -> super::period_table::Row {
    let mut cells = strs(v);
    let total = cells.pop();
    plain_row(name, cells, total, kind)
}

fn activities(ui: &mut Ui, d: &Value) {
    use super::period_table::Kind;
    let mut labels = labels_of(d.at("columns"));
    let total_title = labels.pop().unwrap_or_else(|| "Total".into());
    let mut rows = vec![heading("Revenue")];
    for r in d.list("revenue") {
        rows.push(three(r.str("name"), r.at("amounts"), Kind::Plain));
    }
    rows.push(three("Total revenue", d.at("total_revenue"), Kind::Total));
    rows.push(three(
        "Net assets released from restrictions",
        d.at("released"),
        Kind::Total,
    ));
    rows.push(heading("Expenses"));
    for r in d.list("expenses") {
        rows.push(three(r.str("name"), r.at("amounts"), Kind::Plain));
    }
    rows.push(three("Total expenses", d.at("total_expenses"), Kind::Total));
    if strs(d.at("other_changes"))
        .iter()
        .any(|v| dec(v) != Decimal::ZERO)
    {
        rows.push(three("Other changes", d.at("other_changes"), Kind::Total));
    }
    rows.push(three(
        "Change in net assets",
        d.at("change_in_net_assets"),
        Kind::Total,
    ));
    rows.push(three(
        "Net assets, beginning of period",
        d.at("net_assets_beginning"),
        Kind::Total,
    ));
    rows.push(three(
        "Net assets, end of period",
        d.at("net_assets_end"),
        Kind::Total,
    ));
    super::period_table::show(ui, "activities", "", &labels, &rows, Some(&total_title));
    let c = strs(d.at("change_in_net_assets"));
    widgets::a11y_note(
        ui,
        &format!(
            "Change in net assets {}",
            c.iter()
                .map(|v| fmt::group(v))
                .collect::<Vec<_>>()
                .join(" / ")
        ),
    );
}

fn balance_by_fund(ui: &mut Ui, d: &Value) {
    use super::period_table::Kind;
    let labels = labels_of(d.at("columns"));
    let mut rows = Vec::new();
    for (title, key, totals, all) in [
        ("Assets", "assets", "total_assets", "total_assets_all"),
        (
            "Liabilities",
            "liabilities",
            "total_liabilities",
            "total_liabilities_all",
        ),
    ] {
        rows.push(heading(title));
        for r in d.list(key) {
            rows.push(plain_row(
                r.str("name"),
                strs(r.at("amounts")),
                Some(r.str("total").to_owned()),
                Kind::Plain,
            ));
        }
        rows.push(plain_row(
            &format!("Total {}", title.to_lowercase()),
            strs(d.at(totals)),
            Some(d.str(all).to_owned()),
            Kind::Total,
        ));
    }
    rows.push(plain_row(
        "Net assets",
        strs(d.at("net_assets")),
        Some(d.str("total_net_assets").to_owned()),
        Kind::Total,
    ));
    super::period_table::show(
        ui,
        "balance-by-fund",
        "Account",
        &labels,
        &rows,
        Some("Total"),
    );
    if d.at("balanced").as_bool() == Some(false) {
        widgets::error_text(ui, "Assets less liabilities differ from net assets.");
    }
}

fn financial_position(ui: &mut Ui, d: &Value) {
    egui::Grid::new("financial-position")
        .num_columns(2)
        .striped(true)
        .spacing([24.0, 6.0])
        .show(ui, |ui| {
            let line = |ui: &mut Ui, name: &str, v: &str, strong: bool| {
                if strong {
                    ui.label(RichText::new(name).strong());
                } else {
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(name);
                    });
                }
                if !v.is_empty() {
                    num(ui, &fmt::group(v));
                } else {
                    ui.label("");
                }
                ui.end_row();
            };
            line(ui, "Assets", "", true);
            for r in d.list("assets") {
                line(ui, r.str("name"), r.str("balance"), false);
            }
            line(ui, "Total assets", d.str("total_assets"), true);
            line(ui, "Liabilities", "", true);
            for r in d.list("liabilities") {
                line(ui, r.str("name"), r.str("balance"), false);
            }
            line(ui, "Total liabilities", d.str("total_liabilities"), true);
            line(ui, "Net assets without donor restrictions", "", true);
            for r in d.list("without_donor_restrictions") {
                line(ui, r.str("name"), r.str("net_assets"), false);
            }
            line(
                ui,
                "Total without donor restrictions",
                d.str("total_without"),
                true,
            );
            line(ui, "Net assets with donor restrictions", "", true);
            for r in d.list("with_donor_restrictions") {
                let name = if r.at("overspent").as_bool() == Some(true) {
                    format!("{} (overspent)", r.str("name"))
                } else {
                    r.str("name").to_owned()
                };
                line(ui, &name, r.str("net_assets"), false);
            }
            line(
                ui,
                "Total with donor restrictions",
                d.str("total_with"),
                true,
            );
            line(ui, "Total net assets", d.str("total_net_assets"), true);
            line(
                ui,
                "Total liabilities and net assets",
                d.str("total_liabilities_and_net_assets"),
                true,
            );
        });
    if d.at("balanced").as_bool() == Some(false) {
        widgets::error_text(
            ui,
            &format!(
                "Assets differ from liabilities and net assets by {}.",
                fmt::group(d.str("difference"))
            ),
        );
    }
}

fn functional(ui: &mut Ui, d: &Value) {
    use super::period_table::Kind;
    let labels = labels_of(d.at("columns"));
    let mut rows = Vec::new();
    for r in d.list("rows") {
        rows.push(plain_row(
            r.str("name"),
            strs(r.at("amounts")),
            Some(r.str("total").to_owned()),
            Kind::Plain,
        ));
    }
    rows.push(plain_row(
        "Total expenses",
        strs(d.at("totals")),
        Some(d.str("total").to_owned()),
        Kind::Total,
    ));
    super::period_table::show(ui, "functional", "Expense", &labels, &rows, Some("Total"));
}

fn fund_activity(ui: &mut Ui, d: &Value) {
    simple_table(
        ui,
        d,
        "funds",
        &[
            ("Fund", "name"),
            ("Beginning", "beginning"),
            ("Revenue", "revenue"),
            ("Expenses", "expenses_tagged"),
            ("Released in", "released_in"),
            ("Released out", "released_out"),
            ("Transfers in", "transfers_in"),
            ("Transfers out", "transfers_out"),
            ("Other", "other_changes"),
            ("Ending", "ending"),
            ("Overspent by", "overspent_by"),
        ],
    );
}
