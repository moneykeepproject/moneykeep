//! Sales (app-desktop.md revision 14): invoices, payments, estimates, customers, items
//! and sales tax, the invoice/estimate editor, Record payment, Make deposit, the
//! customer view and their dialogs. Every number and rule comes from the commands
//! (`invoice.preview`, `payment.open_invoices`, `deposit.preview`, …); this module only
//! collects input and shows results.

use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, MessageAction};
use crate::fmt;

/// (tab title, module that must be on; None: invoicing itself).
const TABS: [(&str, Option<&str>); 6] = [
    ("Invoices", None),
    ("Payments", None),
    ("Estimates", Some("estimates")),
    ("Customers", None),
    ("Items", Some("items")),
    ("Sales tax", Some("sales-tax")),
];

/// Terms choices: label and the terms value (None: the customer's default).
pub(super) const TERMS: [(&str, Option<i64>); 6] = [
    ("Customer default", None),
    ("Due on receipt", Some(0)),
    ("Net 15", Some(15)),
    ("Net 30", Some(30)),
    ("Net 45", Some(45)),
    ("Net 60", Some(60)),
];

const METHODS: [(&str, &str); 5] = [
    ("check", "Check"),
    ("cash", "Cash"),
    ("card", "Card"),
    ("bank_transfer", "Bank transfer"),
    ("other", "Other"),
];

const STATUSES: [(&str, &str); 6] = [
    ("", "All"),
    ("draft", "Draft"),
    ("open", "Open"),
    ("partial", "Partly paid"),
    ("paid", "Paid"),
    ("void", "Void"),
];

const ESTIMATE_STATUSES: [(&str, &str); 4] = [
    ("draft", "Draft"),
    ("sent", "Sent"),
    ("accepted", "Accepted"),
    ("declined", "Declined"),
];

const ITEM_KINDS: [(&str, &str); 4] = [
    ("service", "Service"),
    ("product", "Product"),
    ("other_charge", "Other charge"),
    ("discount", "Discount"),
];

/// Lists for pickers, refreshed once per generation.
#[derive(Debug, Default)]
pub(crate) struct Lists {
    generation: u64,
    pub modules: Vec<String>,
    pub customers: Vec<Value>,
    pub items: Vec<Value>,
    pub rates: Vec<Value>,
    pub accounts: Vec<Value>,
    pub vendors: Vec<Value>,
    /// Classes, locations and funds (empty while the module is off).
    pub classes: Vec<Value>,
    pub locations: Vec<Value>,
    pub funds: Vec<Value>,
    /// `classes.required` / `locations.required` are on.
    pub class_required: bool,
    pub location_required: bool,
}

/// One line of the editor as typed.
#[derive(Debug, Clone, Default)]
pub(crate) struct LineDraft {
    pub subtotal: bool,
    /// Item name (items on) or income account full name.
    pub what: String,
    pub description: String,
    pub quantity: String,
    pub rate: String,
    pub amount: String,
    pub taxable: Option<bool>,
    /// The line's own class / location / fund (kept through edits).
    pub tags: super::tags::Tags,
}

/// The invoice/estimate editor.
#[derive(Debug, Clone, Default)]
pub(crate) struct Editor {
    /// `invoice` or `estimate`.
    pub kind: &'static str,
    /// The saved document's id.
    pub id: Option<String>,
    pub status: String,
    pub number: String,
    pub customer: String,
    pub date: String,
    pub due_date: String,
    pub terms: usize,
    /// Tax picker: "" customer default, "-" none, else a rate name.
    pub tax: String,
    pub message: String,
    pub memo: String,
    pub lines: Vec<LineDraft>,
    pub preview_key: String,
    pub preview: Option<Value>,
    pub preview_error: Option<String>,
    pub error: Option<String>,
    /// Void… / Delete… confirmation open.
    pub confirm: Option<&'static str>,
    /// Document class / location / fund (revision 16).
    pub tags: super::tags::Tags,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PaymentForm {
    pub customer: String,
    pub date: String,
    pub amount: String,
    pub method: usize,
    pub reference: String,
    pub deposit_to: String,
    /// (invoice id, number, balance, apply amount typed)
    pub applies: Vec<(String, String, String, String)>,
    pub edited: bool,
    pub suggest_key: String,
    pub info: Option<Value>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DepositForm {
    pub bank: String,
    pub date: String,
    pub chosen: Vec<String>,
    pub total: String,
    pub total_key: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CustomerForm {
    pub id: Option<String>,
    pub name: String,
    pub company: String,
    pub contact: String,
    pub email: String,
    pub phone: String,
    pub billing: String,
    pub terms: usize,
    pub tax: String,
    pub exempt: bool,
    pub note: String,
    pub notes: String,
    pub error: Option<String>,
    /// Open a new invoice for the customer once saved (editor's "New customer…").
    pub for_editor: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ItemForm {
    pub id: Option<String>,
    pub name: String,
    pub kind: usize,
    pub description: String,
    pub sku: String,
    pub price: String,
    pub percent: bool,
    pub account: String,
    pub taxable: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RateForm {
    pub id: Option<String>,
    pub group: bool,
    pub name: String,
    pub rate: String,
    pub agency: String,
    pub members: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PayTaxForm {
    pub from: String,
    pub date: String,
    /// (rate id, name, amount)
    pub amounts: Vec<(String, String, String)>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RefundForm {
    pub customer: String,
    pub from: String,
    pub amount: String,
    pub date: String,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct SalesState {
    pub tab: usize,
    pub lists: Lists,
    pub status_filter: usize,
    pub customer_filter: String,
    pub overdue_only: bool,
    pub editor: Option<Editor>,
    pub payment: Option<PaymentForm>,
    pub deposit: Option<DepositForm>,
    /// The customer view (party id).
    pub customer: Option<String>,
    pub customer_form: Option<CustomerForm>,
    pub item_form: Option<ItemForm>,
    pub rate_form: Option<RateForm>,
    pub pay_tax: Option<PayTaxForm>,
    pub refund: Option<RefundForm>,
}

// ----- helpers --------------------------------------------------------------------------

pub(super) fn refresh_lists(app: &mut App) {
    if app.sales.lists.generation == app.generation {
        return;
    }
    let list = |app: &mut App, cmd: &str, args: Value| -> Vec<Value> {
        app.test_invoke(cmd, args)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    };
    let modules: Vec<String> = list(app, "module.list", json!({}))
        .iter()
        .filter(|m| m.at("enabled").as_bool() == Some(true))
        .map(|m| m.str("name").to_owned())
        .collect();
    let on = |m: &str| modules.iter().any(|x| x == m);
    let customers = if on("invoicing") {
        list(app, "party.list", json!({"role": "customer"}))
    } else {
        Vec::new()
    };
    let items = if on("items") {
        list(app, "item.list", json!({}))
    } else {
        Vec::new()
    };
    let rates = if on("sales-tax") {
        list(app, "tax_rate.list", json!({}))
    } else {
        Vec::new()
    };
    let vendors = if on("bills") {
        list(app, "party.list", json!({"role": "vendor"}))
    } else {
        Vec::new()
    };
    let accounts = list(app, "account.list", json!({}));
    let dim = |app: &mut App, module: &str, cmd: &str| {
        if on(module) {
            list(app, cmd, json!({}))
        } else {
            Vec::new()
        }
    };
    let classes = dim(app, "classes", "class.list");
    let locations = dim(app, "locations", "location.list");
    let funds = dim(app, "funds", "fund.list");
    let required = |app: &mut App, module: &str, key: &str| -> bool {
        on(module)
            && app
                .test_invoke("module.settings", json!({"module": module}))
                .ok()
                .is_some_and(|s| {
                    s.list("settings")
                        .iter()
                        .any(|x| x.str("key") == key && x.at("value").as_bool() == Some(true))
                })
    };
    let class_required = required(app, "classes", "classes.required");
    let location_required = required(app, "locations", "locations.required");
    app.sales.lists = Lists {
        generation: app.generation,
        modules,
        customers,
        items,
        rates,
        accounts,
        vendors,
        classes,
        locations,
        funds,
        class_required,
        location_required,
    };
}

/// Whether a module is on (from the per-generation lists).
pub(crate) fn module_on(app: &mut App, module: &str) -> bool {
    refresh_lists(app);
    app.sales.lists.modules.iter().any(|m| m == module)
}

pub(super) fn names(list: &[Value], active_only: bool) -> Vec<String> {
    list.iter()
        .filter(|x| !active_only || x.at("active").as_bool() != Some(false))
        .map(|x| x.str("name").to_owned())
        .collect()
}

pub(super) fn accounts_where(app: &App, pred: impl Fn(&Value) -> bool) -> Vec<String> {
    app.sales
        .lists
        .accounts
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true) && pred(a))
        .map(|a| a.str("full_name").to_owned())
        .collect()
}

/// A combo box over text options; `none` adds an empty choice with that label.
pub(super) fn pick(
    ui: &mut Ui,
    label: &str,
    current: &mut String,
    options: &[String],
    none: Option<&str>,
) -> bool {
    let before = current.clone();
    let shown = if current.is_empty() {
        none.unwrap_or("Choose…").to_owned()
    } else {
        current.clone()
    };
    egui::ComboBox::from_id_salt(("sales-pick", label))
        .selected_text(shown)
        .width(200.0)
        .show_ui(ui, |ui| {
            if let Some(n) = none {
                ui.selectable_value(current, String::new(), n);
            }
            for o in options {
                ui.selectable_value(current, o.clone(), o);
            }
        })
        .response
        .accessible_name(label);
    *current != before
}

/// A combo box over a fixed list of (value, label) choices.
pub(super) fn choice(ui: &mut Ui, label: &str, selected: &mut usize, items: &[&str]) -> bool {
    let before = *selected;
    egui::ComboBox::from_id_salt(("sales-choice", label))
        .selected_text(items.get(*selected).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                ui.selectable_value(selected, i, *t);
            }
        })
        .response
        .accessible_name(label);
    *selected != before
}

/// A labelled date field in a form grid (revision 20).
pub(super) fn date_row(ui: &mut Ui, label: &str, text: &mut String) -> egui::Response {
    widgets::form_label(ui, label);
    let w = widgets::date_width(ui).max(220.0);
    let r = widgets::date_field(ui, label, text, w);
    ui.end_row();
    r
}

pub(super) fn text_row(ui: &mut Ui, label: &str, text: &mut String, hint: &str) -> egui::Response {
    widgets::form_label(ui, label);
    let r = ui
        .add(
            egui::TextEdit::singleline(text)
                .desired_width(220.0)
                .hint_text(hint),
        )
        .accessible_name(label);
    ui.end_row();
    r
}

pub(super) fn put(a: &mut Value, key: &str, text: &str) {
    let t = text.trim();
    if !t.is_empty() {
        widgets::set(a, key, json!(t));
    }
}

pub(super) fn amount_arg(text: &str) -> String {
    text.trim().replace(',', "")
}

pub(super) fn anchored(ui: &Ui, name: &'static str) -> egui::Modal {
    let top = crate::layout::form_top(ui.ctx().content_rect().height());
    let area = egui::Modal::default_area(Id::unique(name))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top));
    egui::Modal::new(Id::unique(name)).area(area)
}

/// The status chip words.
pub(crate) fn status_label(status: &str) -> &'static str {
    match status {
        "draft" => "Draft",
        "open" => "Open",
        "partial" => "Partly paid",
        "paid" => "Paid",
        "void" => "Void",
        "sent" => "Sent",
        "accepted" => "Accepted",
        "declined" => "Declined",
        "expired" => "Expired",
        "converted" => "Converted",
        _ => "",
    }
}

pub(super) fn terms_value(i: usize) -> Option<Value> {
    match TERMS.get(i).and_then(|t| t.1) {
        Some(0) => Some(json!({"type": "due_on_receipt"})),
        Some(d) => Some(json!({"type": "net", "days": d})),
        None => None,
    }
}

pub(super) fn terms_index(v: &Value) -> usize {
    let days = match v.str("type") {
        "due_on_receipt" => Some(0),
        "net" => v.at("days").as_i64(),
        _ => None,
    };
    TERMS
        .iter()
        .position(|t| days.is_some() && t.1 == days)
        .unwrap_or(0)
}

pub(super) fn money_cell(ui: &mut Ui, text: &str) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(RichText::new(fmt::group(text)).monospace());
    });
}

// ----- the view -------------------------------------------------------------------------

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    refresh_lists(app);
    ui.heading("Sales");
    let tabs: Vec<&str> = TABS
        .iter()
        .filter(|(_, m)| m.is_none_or(|m| app.sales.lists.modules.iter().any(|x| x == m)))
        .map(|t| t.0)
        .collect();
    if app.sales.tab >= tabs.len() {
        app.sales.tab = 0;
    }
    ui.horizontal(|ui| {
        for (i, t) in tabs.iter().enumerate() {
            let selected = app.sales.tab == i && app.sales.editor.is_none();
            let resp = ui.selectable_label(selected, *t);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, *t));
            if resp.clicked() {
                app.sales.tab = i;
                app.sales.editor = None;
                app.sales.customer = None;
            }
        }
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("sales-body")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if app.sales.editor.is_some() {
                editor(app, ui);
                return;
            }
            match tabs.get(app.sales.tab).copied().unwrap_or("Invoices") {
                "Payments" => payments_tab(app, ui),
                "Estimates" => estimates_tab(app, ui),
                "Customers" => match app.sales.customer.clone() {
                    Some(id) => customer_view(app, ui, &id),
                    None => customers_tab(app, ui),
                },
                "Items" => items_tab(app, ui),
                "Sales tax" => tax_tab(app, ui),
                _ => invoices_tab(app, ui),
            }
        });
    dialogs(app, ui);
}

fn new_editor(app: &mut App, kind: &'static str, customer: &str) {
    let tax = String::new();
    app.sales.editor = Some(Editor {
        kind,
        status: "draft".into(),
        customer: customer.to_owned(),
        date: fmt::date(&app.today()),
        tax,
        lines: vec![LineDraft::default()],
        ..Editor::default()
    });
}

fn open_editor(app: &mut App, kind: &'static str, id: &str) {
    let cmd = format!("{kind}.get");
    let Some(d) = app.read(&cmd, json!({kind: id})) else {
        return;
    };
    let lines = d
        .list("lines")
        .iter()
        .map(|l| LineDraft {
            subtotal: l.at("subtotal").as_bool() == Some(true),
            what: if l.str("item").is_empty() {
                l.str("account").to_owned()
            } else {
                l.str("item").to_owned()
            },
            description: l.str("description").to_owned(),
            quantity: l.str("quantity").to_owned(),
            rate: l.str("rate").to_owned(),
            amount: l.str("amount").to_owned(),
            taxable: l.at("taxable").as_bool(),
            tags: super::tags::Tags::from_fields(l),
        })
        .collect::<Vec<_>>();
    // Lines keep item and account ids; show names.
    let items = app.sales.lists.items.clone();
    let accounts = app.sales.lists.accounts.clone();
    let lines = lines
        .into_iter()
        .map(|mut l| {
            if let Some(i) = items.iter().find(|i| i.str("id") == l.what) {
                l.what = i.str("name").to_owned();
            } else if let Some(a) = accounts.iter().find(|a| a.str("id") == l.what) {
                l.what = a.str("full_name").to_owned();
            }
            l
        })
        .collect();
    let rates = app.sales.lists.rates.clone();
    let tax = match d.at("tax_rate").as_str() {
        Some(id) => rates
            .iter()
            .find(|r| r.str("id") == id)
            .map(|r| r.str("name").to_owned())
            .unwrap_or_default(),
        None => "-".into(),
    };
    app.sales.editor = Some(Editor {
        kind,
        id: Some(d.str("id").to_owned()),
        status: d.str("status").to_owned(),
        number: d.str("number").to_owned(),
        customer: d.str("customer_name").to_owned(),
        date: fmt::date(d.str("date")),
        due_date: fmt::date(d.str("due_date")),
        terms: terms_index(d.at("terms")),
        tax,
        message: d.str("message").to_owned(),
        memo: d.str("memo").to_owned(),
        lines,
        tags: super::tags::Tags::from_names(d.at("tag_names")),
        ..Editor::default()
    });
}

// ----- lists ----------------------------------------------------------------------------

fn invoices_tab(app: &mut App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        if ui.add(crate::theme::primary("New invoice")).clicked() {
            new_editor(app, "invoice", "");
        }
        let labels: Vec<&str> = STATUSES.iter().map(|s| s.1).collect();
        choice(ui, "Status filter", &mut app.sales.status_filter, &labels);
        let customers = names(&app.sales.lists.customers, false);
        pick(
            ui,
            "Customer filter",
            &mut app.sales.customer_filter,
            &customers,
            Some("All customers"),
        );
        ui.checkbox(&mut app.sales.overdue_only, "Overdue only");
        if app.sales.lists.modules.iter().any(|m| m == "statements") {
            if ui.button("Statements…").clicked() {
                super::statements::open_batch(app);
            }
            if ui.button("Late fees…").clicked() {
                super::statements::open_late_fees(app);
            }
        }
    });
    let mut args = json!({"as_of": app.today(), "overdue": app.sales.overdue_only});
    if let Some((s, _)) = STATUSES.get(app.sales.status_filter) {
        put(&mut args, "status", s);
    }
    put(&mut args, "customer", &app.sales.customer_filter);
    let rows = app
        .read("invoice.list", args)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if rows.is_empty() {
        ui.label("No invoices yet.");
        return;
    }
    let mut open = None;
    egui::Grid::new("invoice-list")
        .num_columns(7)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in [
                "Number", "Customer", "Date", "Due", "Total", "Balance", "Status",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rows {
                if ui.link(r.str("number")).clicked() {
                    open = Some(r.str("id").to_owned());
                }
                ui.label(r.str("customer_name"));
                ui.label(fmt::date(r.str("date")));
                ui.label(fmt::date(r.str("due_date")));
                money_cell(ui, r.str("total"));
                money_cell(ui, r.str("balance"));
                ui.horizontal(|ui| {
                    widgets::chip(ui, status_label(r.str("status")));
                    if r.at("overdue").as_bool() == Some(true) {
                        widgets::chip(ui, "Overdue");
                    }
                });
                ui.end_row();
            }
        });
    if let Some(id) = open {
        open_editor(app, "invoice", &id);
    }
}

fn estimates_tab(app: &mut App, ui: &mut Ui) {
    if ui.add(crate::theme::primary("New estimate")).clicked() {
        new_editor(app, "estimate", "");
    }
    let rows = app
        .read("estimate.list", json!({"as_of": app.today()}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if rows.is_empty() {
        ui.label("No estimates yet.");
        return;
    }
    let mut open = None;
    egui::Grid::new("estimate-list")
        .num_columns(6)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Number", "Customer", "Date", "Expires", "Total", "Status"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rows {
                if ui.link(r.str("number")).clicked() {
                    open = Some(r.str("id").to_owned());
                }
                ui.label(r.str("customer_name"));
                ui.label(fmt::date(r.str("date")));
                ui.label(fmt::date(r.str("expires")));
                money_cell(ui, r.str("total"));
                widgets::chip(ui, status_label(r.str("status")));
                ui.end_row();
            }
        });
    if let Some(id) = open {
        open_editor(app, "estimate", &id);
    }
}

fn payments_tab(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if ui.add(crate::theme::primary("Record payment…")).clicked() {
            open_payment(app, "");
        }
        if ui.button("Make deposit…").clicked() {
            app.sales.deposit = Some(DepositForm {
                date: fmt::date(&app.today()),
                ..DepositForm::default()
            });
        }
    });
    let rows = app
        .read("payment.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if rows.is_empty() {
        ui.label("No payments yet.");
        return;
    }
    egui::Grid::new("payment-list")
        .num_columns(6)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in [
                "Date",
                "Customer",
                "Method",
                "Amount",
                "Unapplied",
                "Deposited",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rows {
                ui.label(fmt::date(r.str("date")));
                ui.label(r.str("customer_name"));
                let m = METHODS
                    .iter()
                    .find(|m| m.0 == r.str("method"))
                    .map_or("", |m| m.1);
                ui.label(m);
                money_cell(ui, r.str("amount"));
                money_cell(ui, r.str("unapplied"));
                ui.label(if r.at("deposited").as_bool() == Some(true) {
                    "Yes"
                } else {
                    "Waiting"
                });
                ui.end_row();
            }
        });
}

fn customers_tab(app: &mut App, ui: &mut Ui) {
    if ui.add(crate::theme::primary("New customer…")).clicked() {
        app.sales.customer_form = Some(CustomerForm::default());
    }
    let balances = app
        .read("report.customer_balances", json!({"as_of": app.today()}))
        .unwrap_or(Value::Null);
    let customers = app.sales.lists.customers.clone();
    if customers.is_empty() {
        ui.label("No customers yet.");
        return;
    }
    let mut open = None;
    egui::Grid::new("customer-list")
        .num_columns(4)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Name", "Open balance", "Overdue", "Credit"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for c in &customers {
                let b = balances
                    .list("customers")
                    .iter()
                    .find(|x| x.str("customer") == c.str("id"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let name = if c.at("active").as_bool() == Some(false) {
                    format!("{} (inactive)", c.str("name"))
                } else {
                    c.str("name").to_owned()
                };
                if ui.link(name).clicked() {
                    open = Some(c.str("id").to_owned());
                }
                money_cell(ui, if b.is_null() { "0.00" } else { b.str("open") });
                money_cell(
                    ui,
                    if b.is_null() {
                        "0.00"
                    } else {
                        b.str("overdue")
                    },
                );
                let credit = b.str("credits").trim_start_matches('-').to_owned();
                money_cell(ui, if credit.is_empty() { "0.00" } else { &credit });
                ui.end_row();
            }
        });
    if open.is_some() {
        app.sales.customer = open;
    }
}

fn customer_view(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(s) = app.read("customer.summary", json!({"party": id})) else {
        app.sales.customer = None;
        return;
    };
    let c = s.at("customer").clone();
    ui.horizontal(|ui| {
        if ui.button("< Customers").clicked() {
            app.sales.customer = None;
        }
        ui.heading(c.str("name"));
    });
    egui::Grid::new("customer-details")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for (k, v) in [
                ("Company", c.str("company").to_owned()),
                ("Contact", c.str("contact").to_owned()),
                ("Email", c.str("email").to_owned()),
                ("Phone", c.str("phone").to_owned()),
                (
                    "Billing address",
                    c.list("billing_address")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                ("Terms", c.str("terms_label").to_owned()),
                (
                    "Tax",
                    if c.at("tax_exempt").as_bool() == Some(true) {
                        format!("Exempt {}", c.str("exemption_note"))
                    } else {
                        "Taxable".to_owned()
                    },
                ),
            ] {
                ui.label(widgets::secondary(ui, k));
                ui.label(v);
                ui.end_row();
            }
        });
    ui.horizontal(|ui| {
        if ui.button("Edit…").clicked() {
            app.sales.customer_form = Some(customer_form_from(app, &c));
        }
        if ui.button("New invoice").clicked() {
            new_editor(app, "invoice", c.str("name"));
        }
        if ui.button("Record payment…").clicked() {
            open_payment(app, c.str("name"));
        }
        if app.sales.lists.modules.iter().any(|m| m == "statements")
            && ui.button("Statement…").clicked()
        {
            super::statements::open_statement(app, c.str("name"));
        }
        let has_credit = !fmt::is_zero(s.str("credit"));
        if ui
            .add_enabled(has_credit, egui::Button::new("Refund…"))
            .clicked()
        {
            app.sales.refund = Some(RefundForm {
                customer: c.str("name").to_owned(),
                amount: s.str("credit").to_owned(),
                date: fmt::date(&app.today()),
                ..RefundForm::default()
            });
        }
        let active = c.at("active").as_bool() != Some(false);
        let label = if active {
            "Make inactive"
        } else {
            "Make active"
        };
        if ui.button(label).clicked() {
            if let Err(e) = app.run("party.set_active", json!({"party": id, "active": !active})) {
                app.notify_error(&e);
            }
        }
    });
    ui.separator();
    ui.label(format!(
        "Open balance {}   Overdue {}   Credit {}",
        fmt::group(s.str("balance")),
        fmt::group(s.str("overdue")),
        fmt::group(s.str("credit"))
    ));
    ui.label(RichText::new("Open invoices").strong());
    let mut open = None;
    egui::Grid::new("customer-open")
        .num_columns(5)
        .striped(true)
        .show(ui, |ui| {
            for r in s.list("open_invoices") {
                if ui.link(r.str("number")).clicked() {
                    open = Some(r.str("id").to_owned());
                }
                ui.label(fmt::date(r.str("date")));
                ui.label(fmt::date(r.str("due_date")));
                money_cell(ui, r.str("balance"));
                widgets::chip(ui, status_label(r.str("status")));
                ui.end_row();
            }
        });
    ui.label(RichText::new("Payments").strong());
    egui::Grid::new("customer-payments")
        .num_columns(3)
        .striped(true)
        .show(ui, |ui| {
            for p in s.list("payments") {
                ui.label(fmt::date(p.str("date")));
                money_cell(ui, p.str("amount"));
                ui.label(format!("unapplied {}", fmt::group(p.str("unapplied"))));
                ui.end_row();
            }
        });
    if let Some(i) = open {
        open_editor(app, "invoice", &i);
    }
}

fn customer_form_from(app: &App, c: &Value) -> CustomerForm {
    let tax = c
        .at("tax_rate")
        .as_str()
        .and_then(|id| app.sales.lists.rates.iter().find(|r| r.str("id") == id))
        .map(|r| r.str("name").to_owned())
        .unwrap_or_default();
    CustomerForm {
        id: Some(c.str("id").to_owned()),
        name: c.str("name").to_owned(),
        company: c.str("company").to_owned(),
        contact: c.str("contact").to_owned(),
        email: c.str("email").to_owned(),
        phone: c.str("phone").to_owned(),
        billing: c
            .list("billing_address")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        terms: if c.at("terms").is_null() {
            0
        } else {
            terms_index(c.at("terms"))
        },
        tax,
        exempt: c.at("tax_exempt").as_bool() == Some(true),
        note: c.str("exemption_note").to_owned(),
        notes: c.str("notes").to_owned(),
        error: None,
        for_editor: false,
    }
}

fn items_tab(app: &mut App, ui: &mut Ui) {
    if ui.add(crate::theme::primary("New item…")).clicked() {
        let taxable = false;
        app.sales.item_form = Some(ItemForm {
            taxable,
            ..ItemForm::default()
        });
    }
    let items = app.sales.lists.items.clone();
    if items.is_empty() {
        ui.label("No items yet.");
        return;
    }
    let mut edit = None;
    egui::Grid::new("item-list")
        .num_columns(5)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Name", "Kind", "Price", "Income account", "Taxable"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for it in &items {
                if ui.link(it.str("name")).clicked() {
                    edit = Some(it.clone());
                }
                ui.label(
                    ITEM_KINDS
                        .iter()
                        .find(|k| k.0 == it.str("kind"))
                        .map_or("", |k| k.1),
                );
                if it.at("percent").as_bool() == Some(true) {
                    money_cell(ui, &format!("{}%", it.str("price")));
                } else {
                    money_cell(ui, it.str("price"));
                }
                ui.label(it.str("income_account_name"));
                ui.label(if it.at("taxable").as_bool() == Some(true) {
                    "Yes"
                } else {
                    "No"
                });
                ui.end_row();
            }
        });
    if let Some(it) = edit {
        app.sales.item_form = Some(ItemForm {
            id: Some(it.str("id").to_owned()),
            name: it.str("name").to_owned(),
            kind: ITEM_KINDS
                .iter()
                .position(|k| k.0 == it.str("kind"))
                .unwrap_or(0),
            description: it.str("description").to_owned(),
            sku: it.str("sku").to_owned(),
            price: it.str("price").to_owned(),
            percent: it.at("percent").as_bool() == Some(true),
            account: it.str("income_account_name").to_owned(),
            taxable: it.at("taxable").as_bool() == Some(true),
            error: None,
        });
    }
}

fn tax_tab(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if ui.add(crate::theme::primary("New rate…")).clicked() {
            app.sales.rate_form = Some(RateForm::default());
        }
        if ui.button("New group…").clicked() {
            app.sales.rate_form = Some(RateForm {
                group: true,
                ..RateForm::default()
            });
        }
    });
    let rates = app.sales.lists.rates.clone();
    let mut edit = None;
    egui::Grid::new("rate-list")
        .num_columns(4)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Name", "Rate", "Agency", "Members"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rates {
                if ui.link(r.str("name")).clicked() {
                    edit = Some(r.clone());
                }
                money_cell(ui, &format!("{}%", r.str("rate")));
                ui.label(r.str("agency"));
                ui.label(
                    r.list("members")
                        .iter()
                        .map(|m| m.str("name").to_owned())
                        .collect::<Vec<_>>()
                        .join(" + "),
                );
                ui.end_row();
            }
        });
    if let Some(r) = edit {
        app.sales.rate_form = Some(RateForm {
            id: Some(r.str("id").to_owned()),
            group: r.str("kind") == "group",
            name: r.str("name").to_owned(),
            rate: r.str("rate").to_owned(),
            agency: r.str("agency").to_owned(),
            members: r
                .list("members")
                .iter()
                .map(|m| m.str("name").to_owned())
                .collect(),
            error: None,
        });
    }
    ui.separator();
    ui.label(RichText::new("Sales tax owed").strong());
    let liability = app
        .read(
            "report.sales_tax_liability",
            json!({"preset": "all", "today": app.today()}),
        )
        .unwrap_or(Value::Null);
    egui::Grid::new("tax-liability")
        .num_columns(4)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Rate", "Collected", "Paid", "Balance"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in liability.list("rates") {
                ui.label(r.str("name"));
                money_cell(ui, r.str("collected"));
                money_cell(ui, r.str("paid"));
                money_cell(ui, r.str("balance"));
                ui.end_row();
            }
        });
    if ui.button("Pay sales tax…").clicked() {
        let amounts = liability
            .list("rates")
            .iter()
            .filter(|r| !fmt::is_zero(r.str("balance")) && !fmt::is_negative(r.str("balance")))
            .map(|r| {
                (
                    r.str("rate").to_owned(),
                    r.str("name").to_owned(),
                    r.str("balance").to_owned(),
                )
            })
            .collect();
        app.sales.pay_tax = Some(PayTaxForm {
            date: fmt::date(&app.today()),
            amounts,
            ..PayTaxForm::default()
        });
    }
}

// ----- editor ---------------------------------------------------------------------------

fn doc_args(app: &App, e: &Editor, for_preview: bool) -> Value {
    let tags_on = super::tags::options_of(app);
    let items_on = app.sales.lists.modules.iter().any(|m| m == "items");
    let lines: Vec<Value> = e
        .lines
        .iter()
        .map(|l| {
            if l.subtotal {
                let mut v = json!({"subtotal": true});
                put(&mut v, "description", &l.description);
                return v;
            }
            let mut v = json!({});
            let is_item = items_on
                && app
                    .sales
                    .lists
                    .items
                    .iter()
                    .any(|i| i.str("name") == l.what);
            put(&mut v, if is_item { "item" } else { "account" }, &l.what);
            put(&mut v, "description", &l.description);
            put(&mut v, "quantity", &amount_arg(&l.quantity));
            put(&mut v, "rate", &amount_arg(&l.rate));
            put(&mut v, "amount", &amount_arg(&l.amount));
            if let Some(t) = l.taxable {
                widgets::set(&mut v, "taxable", json!(t));
            }
            l.tags.apply_given(&mut v, &tags_on);
            v
        })
        .collect();
    let mut a = json!({"lines": lines});
    put(&mut a, "customer", &e.customer);
    put(&mut a, "date", &fmt::date_arg_lenient(&e.date));
    if e.kind == "invoice" {
        put(&mut a, "due_date", &fmt::date_arg_lenient(&e.due_date));
        if let Some(t) = terms_value(e.terms) {
            widgets::set(&mut a, "terms", t);
        }
    } else {
        put(&mut a, "expires", &fmt::date_arg_lenient(&e.due_date));
    }
    match e.tax.as_str() {
        "" => {}
        "-" => widgets::set(&mut a, "tax_rate", json!("")),
        t => widgets::set(&mut a, "tax_rate", json!(t)),
    }
    if !for_preview {
        widgets::set(&mut a, "message", json!(e.message));
        widgets::set(&mut a, "memo", json!(e.memo));
        put(&mut a, "number", &e.number);
        e.tags.apply(&mut a, &tags_on);
    }
    a
}

fn refresh_preview(app: &mut App, e: &mut Editor) {
    if e.customer.trim().is_empty() {
        e.preview = None;
        e.preview_error = None;
        return;
    }
    let mut a = doc_args(app, e, true);
    widgets::set(&mut a, "kind", json!(e.kind));
    if let Some(id) = &e.id {
        widgets::set(&mut a, "invoice", json!(id));
    }
    let key = format!("{}|{a}", app.generation);
    if key == e.preview_key {
        return;
    }
    e.preview_key = key;
    match app.test_invoke("invoice.preview", a) {
        Ok(v) => {
            e.preview = Some(v);
            e.preview_error = None;
        }
        Err(err) => {
            e.preview = None;
            e.preview_error = Some(err.display());
        }
    }
}

fn editor(app: &mut App, ui: &mut Ui) {
    let Some(mut e) = app.sales.editor.take() else {
        return;
    };
    refresh_preview(app, &mut e);
    let title = if e.kind == "estimate" {
        "Estimate"
    } else {
        "Invoice"
    };
    let mut close = false;
    ui.horizontal(|ui| {
        if ui.button("< Back").clicked() {
            close = true;
        }
        let heading = match &e.id {
            Some(_) => format!("{title} {}", e.number),
            None => format!("New {}", title.to_lowercase()),
        };
        ui.heading(heading);
        if e.id.is_some() {
            widgets::chip(ui, status_label(&e.status));
        }
    });
    let customers = names(&app.sales.lists.customers, true);
    let mut new_customer = false;
    egui::Grid::new("doc-head")
        .num_columns(4)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            widgets::form_label(ui, "Customer");
            ui.horizontal(|ui| {
                pick(ui, "Customer", &mut e.customer, &customers, None);
                if ui.button("New customer…").clicked() {
                    new_customer = true;
                }
            });
            widgets::form_label(ui, "Number");
            let hint = e
                .preview
                .as_ref()
                .map(|p| p.str("number").to_owned())
                .unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut e.number)
                    .desired_width(120.0)
                    .hint_text(hint),
            )
            .accessible_name("Number");
            ui.end_row();
            widgets::form_label(ui, "Date");
            let date_w = widgets::date_width(ui).max(120.0);
            widgets::date_field(ui, "Date", &mut e.date, date_w);
            if e.kind == "invoice" {
                widgets::form_label(ui, "Terms");
                let labels: Vec<&str> = TERMS.iter().map(|t| t.0).collect();
                choice(ui, "Terms", &mut e.terms, &labels);
                ui.end_row();
                widgets::form_label(ui, "Due date");
            } else {
                widgets::form_label(ui, "Status");
                if e.id.is_some() && e.status != "converted" {
                    let labels: Vec<&str> = ESTIMATE_STATUSES.iter().map(|s| s.1).collect();
                    let mut i = ESTIMATE_STATUSES
                        .iter()
                        .position(|s| s.0 == e.status)
                        .unwrap_or(0);
                    if choice(ui, "Estimate status", &mut i, &labels) {
                        if let Some((s, _)) = ESTIMATE_STATUSES.get(i) {
                            match app.run(
                                "estimate.set_status",
                                json!({"estimate": e.id, "status": s}),
                            ) {
                                Ok(v) => e.status = v.str("status").to_owned(),
                                Err(err) => e.error = Some(err.display()),
                            }
                        }
                    }
                } else {
                    ui.label(status_label(&e.status));
                }
                ui.end_row();
                widgets::form_label(ui, "Valid until");
            }
            let hint = e
                .preview
                .as_ref()
                .map(|p| {
                    if e.kind == "invoice" {
                        fmt::date(p.str("due_date"))
                    } else {
                        fmt::date(p.str("expires"))
                    }
                })
                .unwrap_or_default();
            let label = if e.kind == "invoice" {
                "Due date"
            } else {
                "Valid until"
            };
            // An empty due date shows the computed one as its placeholder; otherwise
            // the date format guide applies.
            let due_w = widgets::date_width(ui).max(120.0);
            if e.due_date.is_empty() && !hint.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut e.due_date)
                        .desired_width(due_w)
                        .hint_text(hint),
                )
                .accessible_name(label);
            } else {
                widgets::date_field(ui, label, &mut e.due_date, due_w);
            }
            if module_on(app, "sales-tax") {
                widgets::form_label(ui, "Tax");
                let mut opts = vec!["-".to_owned()];
                opts.extend(names(&app.sales.lists.rates, true));
                let shown = match e.tax.as_str() {
                    "" => "Customer default".to_owned(),
                    "-" => "No tax".to_owned(),
                    t => t.to_owned(),
                };
                egui::ComboBox::from_id_salt("doc-tax")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.tax, String::new(), "Customer default");
                        ui.selectable_value(&mut e.tax, "-".to_owned(), "No tax");
                        for o in opts.iter().skip(1) {
                            ui.selectable_value(&mut e.tax, o.clone(), o);
                        }
                    })
                    .response
                    .accessible_name("Tax");
            }
            ui.end_row();
        });
    let tags_on = super::tags::options(app);
    if tags_on.any() {
        egui::Grid::new("doc-tags")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                super::tags::rows(ui, &tags_on, &mut e.tags, "");
            });
    }
    if new_customer {
        app.sales.customer_form = Some(CustomerForm {
            for_editor: true,
            ..CustomerForm::default()
        });
    }
    ui.separator();
    lines_grid(app, ui, &mut e);
    ui.separator();
    totals(ui, &e);
    egui::Grid::new("doc-notes")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            widgets::form_label(ui, "Message");
            ui.add(
                egui::TextEdit::multiline(&mut e.message)
                    .desired_rows(2)
                    .desired_width(420.0),
            )
            .accessible_name("Message");
            ui.end_row();
            widgets::form_label(ui, "Memo");
            ui.add(egui::TextEdit::singleline(&mut e.memo).desired_width(420.0))
                .accessible_name("Memo (not printed)");
            ui.end_row();
        });
    if let Some(err) = e.error.as_ref().or(e.preview_error.as_ref()) {
        widgets::error_text(ui, err);
    }
    let action = buttons(ui, &e);
    if close {
        return;
    }
    if let Some(a) = action {
        act(app, &mut e, a);
    }
    if app.sales.editor.is_none() && !matches!(action, Some("closed")) {
        app.sales.editor = Some(e);
    }
}

fn lines_grid(app: &mut App, ui: &mut Ui, e: &mut Editor) {
    let items_on = module_on(app, "items");
    let options: Vec<String> = if items_on {
        names(&app.sales.lists.items, true)
    } else {
        accounts_where(app, |a| a.str("type") == "income")
    };
    let what = if items_on { "item" } else { "account" };
    let computed: Vec<Value> = e
        .preview
        .as_ref()
        .map(|p| p.at("totals").list("lines").to_vec())
        .unwrap_or_default();
    let mut remove = None;
    let mut swap = None;
    egui::Grid::new("doc-lines")
        .num_columns(8)
        .striped(true)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            for t in [
                if items_on { "Item" } else { "Account" },
                "Description",
                "Qty",
                "Rate",
                "Amount",
                "Taxable",
                "",
                "",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            let n = e.lines.len();
            for (i, l) in e.lines.iter_mut().enumerate() {
                let k = i + 1;
                let c = computed.get(i).cloned().unwrap_or(Value::Null);
                if l.subtotal {
                    ui.label(RichText::new("Subtotal").strong());
                    ui.add(egui::TextEdit::singleline(&mut l.description).desired_width(220.0))
                        .accessible_name(format!("Line {k} description"));
                    widgets::form_label(ui, "");
                    widgets::form_label(ui, "");
                    money_cell(ui, c.str("amount"));
                    widgets::form_label(ui, "");
                } else {
                    pick(ui, &format!("Line {k} {what}"), &mut l.what, &options, None);
                    ui.add(
                        egui::TextEdit::singleline(&mut l.description)
                            .desired_width(220.0)
                            .hint_text(c.str("description")),
                    )
                    .accessible_name(format!("Line {k} description"));
                    ui.add(
                        egui::TextEdit::singleline(&mut l.quantity)
                            .desired_width(50.0)
                            .hint_text("1"),
                    )
                    .accessible_name(format!("Line {k} quantity"));
                    ui.add(
                        egui::TextEdit::singleline(&mut l.rate)
                            .desired_width(70.0)
                            .hint_text(c.str("rate")),
                    )
                    .accessible_name(format!("Line {k} rate"));
                    ui.add(
                        egui::TextEdit::singleline(&mut l.amount)
                            .desired_width(80.0)
                            .hint_text(fmt::group(c.str("amount"))),
                    )
                    .accessible_name(format!("Line {k} amount"));
                    let mut taxable = l.taxable.unwrap_or(c.at("taxable").as_bool() == Some(true));
                    if ui
                        .checkbox(&mut taxable, "")
                        .on_hover_text("Taxable")
                        .changed()
                    {
                        l.taxable = Some(taxable);
                    }
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(i > 0, egui::Button::new("^"))
                        .on_hover_text("Move up")
                        .clicked()
                    {
                        swap = Some((i - 1, i));
                    }
                    if ui
                        .add_enabled(i + 1 < n, egui::Button::new("v"))
                        .on_hover_text("Move down")
                        .clicked()
                    {
                        swap = Some((i, i + 1));
                    }
                });
                if ui
                    .button("Remove")
                    .on_hover_text(format!("Remove line {k}"))
                    .clicked()
                {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some((a, b)) = swap {
        e.lines.swap(a, b);
    }
    if let Some(i) = remove {
        if i < e.lines.len() && e.lines.len() > 1 {
            e.lines.remove(i);
        }
    }
    ui.horizontal(|ui| {
        if ui.button("Add line").clicked() {
            e.lines.push(LineDraft::default());
        }
        if ui.button("Add subtotal").clicked() {
            e.lines.push(LineDraft {
                subtotal: true,
                ..LineDraft::default()
            });
        }
    });
}

fn totals(ui: &mut Ui, e: &Editor) {
    let Some(p) = &e.preview else {
        return;
    };
    let t = p.at("totals");
    egui::Grid::new("doc-totals")
        .num_columns(2)
        .spacing([24.0, 4.0])
        .show(ui, |ui| {
            widgets::form_label(ui, "Subtotal");
            money_cell(ui, t.str("subtotal"));
            ui.end_row();
            for x in t.list("tax") {
                ui.label(format!("{} ({}%)", x.str("name"), x.str("percent")));
                money_cell(ui, x.str("amount"));
                ui.end_row();
            }
            ui.label(RichText::new("Total").strong());
            money_cell(ui, t.str("total"));
            ui.end_row();
        });
    widgets::a11y_note(ui, &format!("Total {}", fmt::group(t.str("total"))));
}

/// The editor's buttons; returns the one clicked.
fn buttons(ui: &mut Ui, e: &Editor) -> Option<&'static str> {
    let mut out = None;
    let saved = e.id.is_some();
    let ok = e.preview.is_some();
    ui.horizontal_wrapped(|ui| {
        if e.kind == "invoice" {
            let draft = e.status == "draft";
            let void = e.status == "void";
            if draft {
                if ui
                    .add_enabled(ok, egui::Button::new("Save draft"))
                    .clicked()
                {
                    out = Some("save_draft");
                }
                if ui
                    .add_enabled(ok, crate::theme::primary("Save and finalise"))
                    .clicked()
                {
                    out = Some("finalise");
                }
            } else if !void && ui.add_enabled(ok, crate::theme::primary("Save")).clicked() {
                out = Some("save");
            }
            if saved {
                if ui.button("PDF…").clicked() {
                    out = Some("pdf");
                }
                if !draft && !void && e.status != "paid" && ui.button("Record payment…").clicked()
                {
                    out = Some("payment");
                }
                if ui.button("Duplicate").clicked() {
                    out = Some("duplicate");
                }
                if !draft && !void && ui.button("Void…").clicked() {
                    out = Some("confirm_void");
                }
                if ui.button("Delete…").clicked() {
                    out = Some("confirm_delete");
                }
            }
        } else {
            let converted = e.status == "converted";
            if !converted && ui.add_enabled(ok, crate::theme::primary("Save")).clicked() {
                out = Some("save");
            }
            if saved {
                if !converted && ui.button("Convert to invoice").clicked() {
                    out = Some("convert");
                }
                if ui.button("PDF…").clicked() {
                    out = Some("pdf");
                }
                if ui.button("Duplicate").clicked() {
                    out = Some("duplicate");
                }
                if ui.button("Delete…").clicked() {
                    out = Some("confirm_delete");
                }
            }
        }
    });
    out
}

fn act(app: &mut App, e: &mut Editor, action: &'static str) {
    let kind = e.kind;
    let id = e.id.clone().unwrap_or_default();
    let result: Result<Option<Value>, crate::UiError> = match action {
        "save_draft" | "save" | "finalise" => {
            let mut a = doc_args(app, e, false);
            match &e.id {
                Some(id) => {
                    widgets::set(&mut a, kind, json!(id));
                    let r = app.run(&format!("{kind}.update"), a);
                    match (r, action) {
                        (Ok(_), "finalise") => app
                            .run("invoice.finalize", json!({"invoice": id}))
                            .map(Some),
                        (r, _) => r.map(Some),
                    }
                }
                None => {
                    if kind == "invoice" {
                        let status = if action == "finalise" {
                            "open"
                        } else {
                            "draft"
                        };
                        widgets::set(&mut a, "status", json!(status));
                    }
                    app.run(&format!("{kind}.create"), a).map(Some)
                }
            }
        }
        "pdf" => {
            if let Some(p) = app.read(&format!("{kind}.render_pdf"), json!({kind: id})) {
                {
                    use base64::Engine;
                    match base64::engine::general_purpose::STANDARD.decode(p.str("content_base64"))
                    {
                        Ok(data) => {
                            for w in p.list("warnings") {
                                app.notify(w.as_str().unwrap_or_default().to_owned());
                            }
                            app.emit(AppEvent::SaveBytes {
                                file_name: p.str("file_name").to_owned(),
                                data,
                            });
                        }
                        Err(err) => e.error = Some(format!("The PDF could not be read: {err}")),
                    }
                }
            }
            Ok(None)
        }
        "payment" => {
            let customer = e.customer.clone();
            open_payment(app, &customer);
            Ok(None)
        }
        "duplicate" => app
            .run(
                &format!("{kind}.duplicate"),
                json!({kind: id, "date": app.today()}),
            )
            .map(Some),
        "convert" => match app.run(
            "estimate.convert",
            json!({"estimate": id, "date": app.today()}),
        ) {
            Ok(v) => {
                let inv = v.at("invoice").str("id").to_owned();
                app.notify_with(
                    format!("Converted to invoice {}", v.at("invoice").str("number")),
                    MessageAction::Undo,
                );
                open_editor(app, "invoice", &inv);
                return;
            }
            Err(err) => Err(err),
        },
        "confirm_void" => {
            e.confirm = Some("void");
            Ok(None)
        }
        "confirm_delete" => {
            e.confirm = Some("delete");
            Ok(None)
        }
        _ => Ok(None),
    };
    match result {
        Ok(Some(v)) => {
            e.error = None;
            let new_id = v.str("id").to_owned();
            app.notify_with(
                format!(
                    "{} {} saved",
                    if kind == "estimate" {
                        "Estimate"
                    } else {
                        "Invoice"
                    },
                    v.str("number")
                ),
                MessageAction::Undo,
            );
            open_editor(app, kind, &new_id);
        }
        Ok(None) => {}
        Err(err) => e.error = Some(err.display()),
    }
}

fn confirm_dialog(app: &mut App, ui: &mut Ui) {
    let Some(e) = app.sales.editor.as_mut() else {
        return;
    };
    let Some(what) = e.confirm else {
        return;
    };
    let (kind, id, number) = (e.kind, e.id.clone().unwrap_or_default(), e.number.clone());
    let noun = if kind == "estimate" {
        "estimate"
    } else {
        "invoice"
    };
    let mut go = false;
    let mut cancel = false;
    anchored(ui, "sales-confirm").show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        let verb = if what == "void" { "Void" } else { "Delete" };
        ui.heading(format!("{verb} {noun} {number}?"));
        ui.label(if what == "void" {
            "The invoice stays in the list as void and its transaction is voided."
        } else {
            "The document and its transaction are removed. You can undo this."
        });
        ui.horizontal(|ui| {
            if ui
                .add(crate::theme::primary(&format!("{verb} {noun}")))
                .clicked()
            {
                go = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        if let Some(e) = app.sales.editor.as_mut() {
            e.confirm = None;
        }
    }
    if go {
        let cmd = format!("{kind}.{what}");
        match app.run(&cmd, json!({kind: id})) {
            Ok(_) => {
                app.notify_with(
                    format!(
                        "{number} {}",
                        if what == "void" { "voided" } else { "deleted" }
                    ),
                    MessageAction::Undo,
                );
                if what == "void" {
                    open_editor(app, kind, &id);
                } else {
                    app.sales.editor = None;
                }
            }
            Err(err) => {
                if let Some(e) = app.sales.editor.as_mut() {
                    e.confirm = None;
                    e.error = Some(err.display());
                }
            }
        }
    }
}

// ----- dialogs --------------------------------------------------------------------------

pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    confirm_dialog(app, ui);
    payment_dialog(app, ui);
    deposit_dialog(app, ui);
    customer_dialog(app, ui);
    item_dialog(app, ui);
    rate_dialog(app, ui);
    pay_tax_dialog(app, ui);
    refund_dialog(app, ui);
    super::statements::dialogs(app, ui);
}

fn open_payment(app: &mut App, customer: &str) {
    app.sales.payment = Some(PaymentForm {
        customer: customer.to_owned(),
        date: fmt::date(&app.today()),
        ..PaymentForm::default()
    });
}

fn deposit_targets(app: &App) -> Vec<String> {
    accounts_where(app, |a| {
        matches!(a.str("subtype"), "bank" | "cash" | "clearing")
    })
}

fn payment_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.payment.take() else {
        return;
    };
    // Suggested applications from the backend, oldest first, until the user edits them.
    let key = format!("{}|{}|{}|{}", app.generation, f.customer, f.amount, f.date);
    if key != f.suggest_key && !f.customer.is_empty() {
        f.suggest_key = key;
        let mut a = json!({"customer": f.customer});
        put(&mut a, "amount", &amount_arg(&f.amount));
        if let Ok(Some(d)) = fmt::read_date(&f.date) {
            widgets::set(&mut a, "date", json!(d));
        }
        if let Ok(v) = app.test_invoke("payment.open_invoices", a) {
            if !f.edited {
                f.applies = v
                    .list("invoices")
                    .iter()
                    .map(|i| {
                        (
                            i.str("id").to_owned(),
                            i.str("number").to_owned(),
                            i.str("balance").to_owned(),
                            if fmt::is_zero(i.str("apply")) {
                                String::new()
                            } else {
                                i.str("apply").to_owned()
                            },
                        )
                    })
                    .collect();
            }
            f.info = Some(v);
        }
    }
    let customers = names(&app.sales.lists.customers, true);
    let targets = deposit_targets(app);
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "record-payment").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading("Record payment");
        egui::Grid::new("payment-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Customer");
                if pick(ui, "Payment customer", &mut f.customer, &customers, None) {
                    f.edited = false;
                }
                ui.end_row();
                date_row(ui, "Payment date", &mut f.date);
                if text_row(ui, "Payment amount", &mut f.amount, "0.00").changed() {
                    f.edited = false;
                }
                widgets::form_label(ui, "Method");
                let labels: Vec<&str> = METHODS.iter().map(|m| m.1).collect();
                choice(ui, "Method", &mut f.method, &labels);
                ui.end_row();
                text_row(ui, "Reference", &mut f.reference, "check number");
                widgets::form_label(ui, "Deposit to");
                pick(
                    ui,
                    "Deposit to",
                    &mut f.deposit_to,
                    &targets,
                    Some("Default (Payments to Deposit)"),
                );
                ui.end_row();
            });
        if !f.applies.is_empty() {
            ui.label(RichText::new("Apply to open invoices").strong());
            egui::ScrollArea::vertical()
                .id_salt("payment-applies")
                .auto_shrink([false, false])
                .min_scrolled_height(140.0)
                .max_height(140.0)
                .show(ui, |ui| {
                    egui::Grid::new("payment-apply-grid")
                        .num_columns(3)
                        .striped(true)
                        .show(ui, |ui| {
                            for (_, number, balance, apply) in &mut f.applies {
                                ui.label(number.as_str());
                                ui.label(format!("balance {}", fmt::group(balance)));
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(apply)
                                            .desired_width(90.0)
                                            .hint_text("0.00"),
                                    )
                                    .accessible_name(format!("Apply to {number}"))
                                    .changed()
                                {
                                    f.edited = true;
                                }
                                ui.end_row();
                            }
                        });
                });
        }
        if let Some(info) = &f.info {
            if !f.edited {
                ui.label(format!(
                    "Credit left: {}",
                    fmt::group(info.str("credit_left"))
                ));
            }
            if !fmt::is_zero(info.str("existing_credit")) {
                ui.label(widgets::secondary(
                    ui,
                    format!(
                        "The customer already has {} of credit.",
                        fmt::group(info.str("existing_credit"))
                    ),
                ));
            }
        }
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save payment")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let mut a = json!({"customer": f.customer, "date": fmt::date_arg_lenient(&f.date), "amount": amount_arg(&f.amount)});
        if let Some((m, _)) = METHODS.get(f.method) {
            widgets::set(&mut a, "method", json!(m));
        }
        put(&mut a, "reference", &f.reference);
        put(&mut a, "deposit_to", &f.deposit_to);
        let apply: Vec<Value> = f
            .applies
            .iter()
            .filter(|x| !x.3.trim().is_empty())
            .map(|x| json!({"invoice": x.0, "amount": amount_arg(&x.3)}))
            .collect();
        widgets::set(&mut a, "apply", Value::Array(apply));
        match app.run("payment.receive", a) {
            Ok(v) => {
                app.notify_with(
                    format!("Payment of {} recorded", fmt::group(v.str("amount"))),
                    MessageAction::Undo,
                );
                // Refresh an open editor's status.
                if let Some(id) = app.sales.editor.as_ref().and_then(|e| e.id.clone()) {
                    open_editor(app, "invoice", &id);
                }
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.payment = Some(f);
}

fn deposit_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.deposit.take() else {
        return;
    };
    let waiting = app
        .test_invoke("payment.list", json!({"undeposited": true}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let key = format!("{}|{:?}", app.generation, f.chosen);
    if key != f.total_key {
        f.total_key = key;
        f.total = app
            .test_invoke("deposit.preview", json!({"payments": f.chosen}))
            .map(|v| v.str("total").to_owned())
            .unwrap_or_default();
    }
    let banks = accounts_where(app, |a| matches!(a.str("subtype"), "bank" | "cash"));
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "make-deposit").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading("Make deposit");
        egui::Grid::new("deposit-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Bank account");
                pick(ui, "Bank account", &mut f.bank, &banks, None);
                ui.end_row();
                date_row(ui, "Deposit date", &mut f.date);
            });
        ui.label(RichText::new("Payments waiting to be deposited").strong());
        egui::ScrollArea::vertical()
            .id_salt("deposit-list")
            .auto_shrink([false, false])
            .min_scrolled_height(160.0)
            .max_height(160.0)
            .show(ui, |ui| {
                if waiting.is_empty() {
                    ui.label("No payments are waiting.");
                }
                for p in &waiting {
                    let id = p.str("id").to_owned();
                    let mut on = f.chosen.contains(&id);
                    let label = format!(
                        "{} {} {}",
                        fmt::date(p.str("date")),
                        p.str("customer_name"),
                        fmt::group(p.str("amount"))
                    );
                    if ui.checkbox(&mut on, label).changed() {
                        if on {
                            f.chosen.push(id);
                        } else {
                            f.chosen.retain(|x| *x != id);
                        }
                    }
                }
            });
        ui.label(format!("Deposit total {}", fmt::group(&f.total)));
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!f.chosen.is_empty(), crate::theme::primary("Save deposit"))
                .clicked()
            {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let a = json!({"bank_account": f.bank, "date": fmt::date_arg_lenient(&f.date), "payments": f.chosen});
        match app.run("deposit.create", a) {
            Ok(v) => {
                app.notify_with(
                    format!("Deposit of {} saved", fmt::group(v.str("total"))),
                    MessageAction::Undo,
                );
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.deposit = Some(f);
}

fn customer_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.customer_form.take() else {
        return;
    };
    let rates = names(&app.sales.lists.rates, true);
    let tax_on = module_on(app, "sales-tax");
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "customer-form").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading(if f.id.is_some() {
            "Edit customer"
        } else {
            "New customer"
        });
        let h = crate::layout::form_max_height(ui.ctx().content_rect().height());
        egui::ScrollArea::vertical()
            .id_salt("customer-form-body")
            .auto_shrink([false, false])
            .min_scrolled_height(h)
            .max_height(h)
            .show(ui, |ui| {
                egui::Grid::new("customer-form-grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        text_row(ui, "Customer name", &mut f.name, "");
                        text_row(ui, "Company", &mut f.company, "optional");
                        text_row(ui, "Contact", &mut f.contact, "optional");
                        text_row(ui, "Email", &mut f.email, "optional");
                        text_row(ui, "Phone", &mut f.phone, "optional");
                        widgets::form_label(ui, "Billing address");
                        ui.add(
                            egui::TextEdit::multiline(&mut f.billing)
                                .desired_rows(3)
                                .desired_width(220.0),
                        )
                        .accessible_name("Billing address");
                        ui.end_row();
                        widgets::form_label(ui, "Terms");
                        let labels: Vec<&str> = TERMS.iter().map(|t| t.0).collect();
                        choice(ui, "Customer terms", &mut f.terms, &labels);
                        ui.end_row();
                        if tax_on {
                            widgets::form_label(ui, "Tax rate");
                            pick(ui, "Customer tax rate", &mut f.tax, &rates, Some("Default"));
                            ui.end_row();
                        }
                        widgets::form_label(ui, "");
                        ui.checkbox(&mut f.exempt, "Tax exempt");
                        ui.end_row();
                        if f.exempt {
                            text_row(ui, "Exemption note", &mut f.note, "certificate number");
                        }
                        widgets::form_label(ui, "Notes");
                        ui.add(
                            egui::TextEdit::multiline(&mut f.notes)
                                .desired_rows(2)
                                .desired_width(220.0),
                        )
                        .accessible_name("Notes");
                        ui.end_row();
                    });
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save customer")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let billing: Vec<&str> = f.billing.lines().filter(|l| !l.trim().is_empty()).collect();
        let mut a = json!({
            "name": f.name, "company": f.company, "contact": f.contact, "email": f.email,
            "phone": f.phone, "billing_address": billing, "tax_exempt": f.exempt,
            "exemption_note": f.note, "notes": f.notes,
            "terms": terms_value(f.terms).unwrap_or(Value::Null),
        });
        if tax_on {
            widgets::set(&mut a, "tax_rate", json!(f.tax));
        }
        let cmd = match &f.id {
            Some(id) => {
                widgets::set(&mut a, "party", json!(id));
                "party.update"
            }
            None => "party.create",
        };
        match app.run(cmd, a) {
            Ok(v) => {
                app.notify_with(format!("{} saved", v.str("name")), MessageAction::Undo);
                if f.for_editor {
                    if let Some(e) = app.sales.editor.as_mut() {
                        e.customer = v.str("name").to_owned();
                    }
                }
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.customer_form = Some(f);
}

fn item_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.item_form.take() else {
        return;
    };
    let discount = ITEM_KINDS.get(f.kind).map(|k| k.0) == Some("discount");
    let accounts = accounts_where(app, |a| {
        a.str("type") == "income" || (discount && a.str("type") == "expense")
    });
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "item-form").show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading(if f.id.is_some() {
            "Edit item"
        } else {
            "New item"
        });
        egui::Grid::new("item-form-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                text_row(ui, "Item name", &mut f.name, "");
                widgets::form_label(ui, "Kind");
                let labels: Vec<&str> = ITEM_KINDS.iter().map(|k| k.1).collect();
                choice(ui, "Item kind", &mut f.kind, &labels);
                ui.end_row();
                text_row(ui, "Description", &mut f.description, "printed on lines");
                text_row(ui, "SKU", &mut f.sku, "optional");
                let price_label = if discount && f.percent {
                    "Percent"
                } else {
                    "Price"
                };
                text_row(ui, price_label, &mut f.price, "0.00");
                if discount {
                    widgets::form_label(ui, "");
                    ui.checkbox(&mut f.percent, "A percentage of the lines above");
                    ui.end_row();
                }
                widgets::form_label(ui, "Income account");
                pick(ui, "Income account", &mut f.account, &accounts, None);
                ui.end_row();
                widgets::form_label(ui, "");
                ui.checkbox(&mut f.taxable, "Taxable");
                ui.end_row();
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save item")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let kind = ITEM_KINDS.get(f.kind).map_or("service", |k| k.0);
        let mut a = json!({
            "name": f.name, "kind": kind, "description": f.description, "sku": f.sku,
            "percent": f.percent, "taxable": f.taxable,
        });
        put(&mut a, "price", &amount_arg(&f.price));
        put(&mut a, "income_account", &f.account);
        let cmd = match &f.id {
            Some(id) => {
                widgets::set(&mut a, "item", json!(id));
                "item.update"
            }
            None => "item.create",
        };
        match app.run(cmd, a) {
            Ok(v) => {
                app.notify_with(format!("{} saved", v.str("name")), MessageAction::Undo);
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.item_form = Some(f);
}

fn rate_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.rate_form.take() else {
        return;
    };
    let singles: Vec<String> = app
        .sales
        .lists
        .rates
        .iter()
        .filter(|r| r.str("kind") == "rate")
        .map(|r| r.str("name").to_owned())
        .collect();
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "rate-form").show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        ui.heading(match (f.group, f.id.is_some()) {
            (true, false) => "New tax group",
            (true, true) => "Edit tax group",
            (false, false) => "New tax rate",
            (false, true) => "Edit tax rate",
        });
        egui::Grid::new("rate-form-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                text_row(ui, "Rate name", &mut f.name, "");
                if f.group {
                    widgets::form_label(ui, "Member rates");
                    ui.vertical(|ui| {
                        for s in &singles {
                            let mut on = f.members.contains(s);
                            if ui.checkbox(&mut on, s).changed() {
                                if on {
                                    f.members.push(s.clone());
                                } else {
                                    f.members.retain(|m| m != s);
                                }
                            }
                        }
                    });
                    ui.end_row();
                } else {
                    text_row(ui, "Rate %", &mut f.rate, "6.25");
                    text_row(ui, "Agency", &mut f.agency, "who it is paid to");
                }
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save rate")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let mut a = json!({"name": f.name});
        if f.group {
            widgets::set(&mut a, "members", json!(f.members));
        } else {
            put(&mut a, "rate", &f.rate);
            widgets::set(&mut a, "agency", json!(f.agency));
        }
        let cmd = match &f.id {
            Some(id) => {
                widgets::set(&mut a, "tax_rate", json!(id));
                "tax_rate.update"
            }
            None => {
                widgets::set(
                    &mut a,
                    "kind",
                    json!(if f.group { "group" } else { "rate" }),
                );
                "tax_rate.create"
            }
        };
        match app.run(cmd, a) {
            Ok(v) => {
                app.notify_with(format!("{} saved", v.str("name")), MessageAction::Undo);
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.rate_form = Some(f);
}

fn pay_tax_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.pay_tax.take() else {
        return;
    };
    let from = accounts_where(app, |a| {
        matches!(a.str("subtype"), "bank" | "cash" | "credit-card")
    });
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "pay-sales-tax").show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        ui.heading("Pay sales tax");
        egui::Grid::new("pay-tax-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Pay from");
                pick(ui, "Pay from", &mut f.from, &from, None);
                ui.end_row();
                date_row(ui, "Payment date", &mut f.date);
                for (_, name, amount) in &mut f.amounts {
                    let label = format!("Amount for {name}");
                    widgets::form_label(ui, &label);
                    ui.add(egui::TextEdit::singleline(amount).desired_width(100.0))
                        .accessible_name(label);
                    ui.end_row();
                }
            });
        if f.amounts.is_empty() {
            ui.label("No sales tax is owed.");
        }
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!f.amounts.is_empty(), crate::theme::primary("Pay"))
                .clicked()
            {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let amounts: Vec<Value> = f
            .amounts
            .iter()
            .filter(|x| !x.2.trim().is_empty())
            .map(|x| json!({"rate": x.0, "amount": amount_arg(&x.2)}))
            .collect();
        let a = json!({"from_account": f.from, "date": fmt::date_arg_lenient(&f.date), "amounts": amounts});
        match app.run("sales_tax.pay", a) {
            Ok(v) => {
                app.notify_with(
                    format!("Sales tax of {} paid", fmt::group(v.str("total"))),
                    MessageAction::Undo,
                );
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.pay_tax = Some(f);
}

fn refund_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.refund.take() else {
        return;
    };
    let from = accounts_where(app, |a| {
        matches!(a.str("subtype"), "bank" | "cash" | "credit-card")
    });
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "refund").show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading(format!("Refund {}", f.customer));
        egui::Grid::new("refund-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Refund from");
                pick(ui, "Refund from", &mut f.from, &from, None);
                ui.end_row();
                text_row(ui, "Refund amount", &mut f.amount, "0.00");
                date_row(ui, "Refund date", &mut f.date);
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save refund")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        let a = json!({"customer": f.customer, "from_account": f.from,
            "amount": amount_arg(&f.amount), "date": fmt::date_arg_lenient(&f.date)});
        match app.run("customer.refund", a) {
            Ok(v) => {
                app.notify_with(
                    format!("Refund of {} saved", fmt::group(v.str("amount"))),
                    MessageAction::Undo,
                );
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.sales.refund = Some(f);
}
