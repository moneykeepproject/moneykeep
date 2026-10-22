//! Purchases (app-desktop.md revision 15): bills, bill payments and the Pay bills
//! run, purchase orders with Receive…, vendors with the vendor view, and 1099 with the
//! threshold editor. Numbers and rules come from the commands (`bill.preview`,
//! `bill.open`, `report.1099`, …); this module collects input and shows results.

use egui::{RichText, Ui};
use mc_core::Decimal;
use serde_json::{Value, json};

use super::sales::{
    TERMS, accounts_where, amount_arg, anchored, choice, date_row, money_cell, names, pick, put,
    refresh_lists, terms_index, terms_value, text_row,
};
use super::widgets::{self, Json};
use super::{App, AppEvent, MessageAction};
use crate::fmt;

const TABS: [(&str, Option<&str>); 5] = [
    ("Bills", None),
    ("Payments", None),
    ("Purchase orders", Some("purchase-orders")),
    ("Vendors", None),
    ("1099", Some("1099")),
];

const METHODS: [(&str, &str); 5] = [
    ("check", "Check"),
    ("bank_transfer", "Bank transfer"),
    ("card", "Card"),
    ("cash", "Cash"),
    ("other", "Other"),
];

const BILL_FILTERS: [&str; 4] = ["All", "Open", "Overdue", "Due in 7 days"];

const MISC_BOXES: [(&str, &str); 5] = [
    ("rents", "Box 1 Rents"),
    ("royalties", "Box 2 Royalties"),
    ("other_income", "Box 3 Other income"),
    ("medical", "Box 6 Medical and health care"),
    (
        "attorney_gross_proceeds",
        "Box 10 Gross proceeds to an attorney",
    ),
];

/// One editor line as typed.
#[derive(Debug, Clone, Default)]
pub(crate) struct LineDraft {
    /// An item line (else an expense line).
    pub item_line: bool,
    /// Item name or account full name.
    pub what: String,
    pub description: String,
    pub quantity: String,
    pub cost: String,
    pub amount: String,
    /// The line's own class / location / fund (kept through edits).
    pub tags: super::tags::Tags,
}

/// The bill / purchase order editor.
#[derive(Debug, Clone, Default)]
pub(crate) struct Editor {
    /// `bill` or `po`.
    pub kind: &'static str,
    pub id: Option<String>,
    pub status: String,
    pub vendor: String,
    pub number: String,
    pub date: String,
    pub terms: usize,
    pub due_date: String,
    pub expected: String,
    pub ship_to: String,
    pub memo: String,
    pub message: String,
    pub lines: Vec<LineDraft>,
    pub preview_key: String,
    pub preview: Option<Value>,
    pub preview_error: Option<String>,
    pub error: Option<String>,
    pub confirm: Option<&'static str>,
    /// Document class / location / fund (revision 16).
    pub tags: super::tags::Tags,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PayForm {
    pub vendor: String,
    /// Bill id → amount (the bill being paid from the editor).
    pub bill: Option<(String, String)>,
    pub from: String,
    pub date: String,
    pub method: usize,
    pub check: String,
    pub amount: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RunForm {
    pub from: String,
    pub date: String,
    pub method: usize,
    pub check: String,
    pub due_by: String,
    pub overdue_only: bool,
    /// (bill id, chosen, amount)
    pub chosen: Vec<(String, bool, String)>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ReceiveForm {
    pub po: String,
    pub date: String,
    pub bill_number: String,
    /// (line number, label, amount typed, by quantity)
    pub lines: Vec<(usize, String, String, bool)>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct VendorForm {
    pub id: Option<String>,
    pub name: String,
    pub company: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    pub terms: usize,
    pub expense: String,
    pub account_number: String,
    pub tracks: bool,
    pub misc: bool,
    pub misc_box: usize,
    pub tin: bool,
    pub for_editor: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct VendorRefund {
    pub vendor: String,
    pub to: String,
    pub amount: String,
    pub date: String,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct PurchasesState {
    pub tab: usize,
    pub filter: usize,
    pub vendor_filter: String,
    pub editor: Option<Editor>,
    pub pay: Option<PayForm>,
    pub run: Option<RunForm>,
    pub receive: Option<ReceiveForm>,
    pub vendor: Option<String>,
    pub vendor_form: Option<VendorForm>,
    pub refund: Option<VendorRefund>,
    pub void_payment: Option<(String, String)>,
    pub year: String,
    pub include_below: bool,
    /// Threshold editor: (year, form key, amount text).
    pub thresholds: Vec<(String, String)>,
    pub thresholds_year: String,
    pub thresholds_error: Option<String>,
}

fn on(app: &App, m: &str) -> bool {
    app.sales.lists.modules.iter().any(|x| x == m)
}

fn vendor_names(app: &App) -> Vec<String> {
    names(&app.sales.lists.vendors, true)
}

fn pay_accounts(app: &App) -> Vec<String> {
    accounts_where(app, |a| {
        matches!(a.str("subtype"), "bank" | "cash" | "credit-card")
    })
}

fn line_accounts(app: &App) -> Vec<String> {
    accounts_where(app, |a| {
        matches!(a.str("type"), "expense" | "asset" | "liability") && a.str("subtype") != "payable"
    })
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    refresh_lists(app);
    ui.heading("Purchases");
    let tabs: Vec<&str> = TABS
        .iter()
        .filter(|(_, m)| m.is_none_or(|m| on(app, m)))
        .map(|t| t.0)
        .collect();
    if app.purchases.tab >= tabs.len() {
        app.purchases.tab = 0;
    }
    ui.horizontal(|ui| {
        for (i, t) in tabs.iter().enumerate() {
            let selected = app.purchases.tab == i && app.purchases.editor.is_none();
            let resp = ui.selectable_label(selected, *t);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, *t));
            if resp.clicked() {
                app.purchases.tab = i;
                app.purchases.editor = None;
                app.purchases.vendor = None;
            }
        }
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("purchases-body")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if app.purchases.editor.is_some() {
                editor(app, ui);
                return;
            }
            match tabs.get(app.purchases.tab).copied().unwrap_or("Bills") {
                "Payments" => payments_tab(app, ui),
                "Purchase orders" => pos_tab(app, ui),
                "Vendors" => match app.purchases.vendor.clone() {
                    Some(id) => vendor_view(app, ui, &id),
                    None => vendors_tab(app, ui),
                },
                "1099" => ten99_tab(app, ui),
                _ => bills_tab(app, ui),
            }
        });
    dialogs(app, ui);
}

// ----- lists ----------------------------------------------------------------------------

fn status_label(s: &str) -> &'static str {
    match s {
        "open" => "Open",
        "partial" => "Partly paid",
        "paid" => "Paid",
        "void" => "Void",
        "partly_received" => "Partly received",
        "received" => "Received",
        "closed" => "Closed",
        "cancelled" => "Cancelled",
        _ => "",
    }
}

fn new_editor(app: &mut App, kind: &'static str, vendor: &str) {
    app.purchases.editor = Some(Editor {
        kind,
        status: "open".into(),
        vendor: vendor.to_owned(),
        date: fmt::date(&app.today()),
        lines: vec![LineDraft::default()],
        ..Editor::default()
    });
}

fn open_editor(app: &mut App, kind: &'static str, id: &str) {
    let cmd = if kind == "po" { "po.get" } else { "bill.get" };
    let key = if kind == "po" { "po" } else { "bill" };
    let Some(d) = app.read(cmd, json!({key: id})) else {
        return;
    };
    let lines = d
        .list("computed")
        .iter()
        .zip(d.list("lines"))
        .map(|(c, l)| LineDraft {
            item_line: !c.at("item").is_null(),
            what: if c.at("item").is_null() {
                c.str("account_name").to_owned()
            } else {
                c.str("item_name").to_owned()
            },
            description: l.str("description").to_owned(),
            quantity: l.str("quantity").to_owned(),
            cost: l.str("cost").to_owned(),
            amount: l.str("amount").to_owned(),
            tags: super::tags::Tags::from_fields(l),
        })
        .collect();
    app.purchases.editor = Some(Editor {
        kind,
        id: Some(d.str("id").to_owned()),
        status: d.str("status").to_owned(),
        vendor: d.str("vendor_name").to_owned(),
        number: d.str("number").to_owned(),
        date: fmt::date(d.str("date")),
        terms: if d.at("terms").is_null() {
            0
        } else {
            terms_index(d.at("terms"))
        },
        due_date: fmt::date(d.str("due_date")),
        expected: fmt::date(d.str("expected_date")),
        ship_to: d
            .list("ship_to")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        memo: d.str("memo").to_owned(),
        message: d.str("message").to_owned(),
        lines,
        ..Editor::default()
    });
}

fn bills_tab(app: &mut App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        if ui.add(crate::theme::primary("New bill")).clicked() {
            new_editor(app, "bill", "");
        }
        if ui.button("Pay bills…").clicked() {
            app.purchases.run = Some(RunForm {
                date: fmt::date(&app.today()),
                ..RunForm::default()
            });
        }
        choice(ui, "Bill filter", &mut app.purchases.filter, &BILL_FILTERS);
        let vendors = vendor_names(app);
        pick(
            ui,
            "Vendor filter",
            &mut app.purchases.vendor_filter,
            &vendors,
            Some("All vendors"),
        );
    });
    let today = app.today();
    let mut args = json!({"as_of": today});
    put(&mut args, "vendor", &app.purchases.vendor_filter);
    match app.purchases.filter {
        1 => widgets::set(&mut args, "status", json!("open")),
        2 => widgets::set(&mut args, "overdue", json!(true)),
        3 => {
            let week = today
                .parse::<mc_core::Date>()
                .ok()
                .and_then(|d| d.add_days(7))
                .map(|d| d.to_string())
                .unwrap_or_default();
            widgets::set(&mut args, "due_before", json!(week));
        }
        _ => {}
    }
    let rows = app
        .read("bill.list", args)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if rows.is_empty() {
        widgets::form_label(ui, "No bills.");
        return;
    }
    let mut open = None;
    egui::Grid::new("bill-list")
        .num_columns(7)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in [
                "Vendor", "Number", "Date", "Due", "Total", "Balance", "Status",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rows {
                if ui
                    .link(r.str("vendor_name"))
                    .on_hover_text("Open the bill")
                    .clicked()
                {
                    open = Some(r.str("id").to_owned());
                }
                ui.label(r.str("number"));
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
        open_editor(app, "bill", &id);
    }
}

fn payments_tab(app: &mut App, ui: &mut Ui) {
    let rows = app
        .read("bill_payment.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if rows.is_empty() {
        widgets::form_label(ui, "No bill payments yet.");
        return;
    }
    egui::Grid::new("bill-payment-list")
        .num_columns(7)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in [
                "Date",
                "Vendor",
                "Method",
                "Check",
                "Amount",
                "Unapplied",
                "",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rows {
                ui.label(fmt::date(r.str("date")));
                ui.label(r.str("vendor_name"));
                ui.label(
                    METHODS
                        .iter()
                        .find(|m| m.0 == r.str("method"))
                        .map_or("", |m| m.1),
                );
                ui.label(
                    r.at("check_number")
                        .as_i64()
                        .map(|n| n.to_string())
                        .unwrap_or_default(),
                );
                money_cell(ui, r.str("amount"));
                money_cell(ui, r.str("unapplied"));
                if r.at("void").as_bool() == Some(true) {
                    widgets::chip(ui, "Void");
                } else if ui
                    .button("Void…")
                    .on_hover_text("Void this payment; its bills reopen")
                    .clicked()
                {
                    let label = match r.at("check_number").as_i64() {
                        Some(n) => format!("check {n}"),
                        None => format!("the payment of {}", fmt::group(r.str("amount"))),
                    };
                    app.purchases.void_payment = Some((r.str("id").to_owned(), label));
                }
                ui.end_row();
            }
        });
}

fn pos_tab(app: &mut App, ui: &mut Ui) {
    if ui
        .add(crate::theme::primary("New purchase order"))
        .clicked()
    {
        new_editor(app, "po", "");
    }
    let rows = app
        .read("po.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if rows.is_empty() {
        widgets::form_label(ui, "No purchase orders yet.");
        return;
    }
    let mut open = None;
    egui::Grid::new("po-list")
        .num_columns(6)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Number", "Vendor", "Date", "Expected", "Total", "Status"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for r in &rows {
                if ui.link(r.str("number")).clicked() {
                    open = Some(r.str("id").to_owned());
                }
                ui.label(r.str("vendor_name"));
                ui.label(fmt::date(r.str("date")));
                ui.label(fmt::date(r.str("expected_date")));
                money_cell(ui, r.str("total"));
                widgets::chip(ui, status_label(r.str("status")));
                ui.end_row();
            }
        });
    if let Some(id) = open {
        open_editor(app, "po", &id);
    }
}

fn vendors_tab(app: &mut App, ui: &mut Ui) {
    if ui.add(crate::theme::primary("New vendor…")).clicked() {
        app.purchases.vendor_form = Some(VendorForm::default());
    }
    let balances = app
        .read("report.vendor_balances", json!({"as_of": app.today()}))
        .unwrap_or(Value::Null);
    let vendors = app.sales.lists.vendors.clone();
    if vendors.is_empty() {
        widgets::form_label(ui, "No vendors yet.");
        return;
    }
    let mut open = None;
    egui::Grid::new("vendor-list")
        .num_columns(4)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["Name", "Open balance", "Overdue", "Credit"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for v in &vendors {
                let b = balances
                    .list("vendors")
                    .iter()
                    .find(|x| x.str("vendor") == v.str("id"))
                    .cloned()
                    .unwrap_or(Value::Null);
                if ui.link(v.str("name")).clicked() {
                    open = Some(v.str("id").to_owned());
                }
                let or_zero = |s: &str| {
                    if s.is_empty() {
                        "0.00".to_owned()
                    } else {
                        s.to_owned()
                    }
                };
                money_cell(ui, &or_zero(b.str("open")));
                money_cell(ui, &or_zero(b.str("overdue")));
                money_cell(ui, &or_zero(b.str("credits").trim_start_matches('-')));
                ui.end_row();
            }
        });
    if open.is_some() {
        app.purchases.vendor = open;
    }
}

fn vendor_form_from(app: &App, v: &Value) -> VendorForm {
    let expense = v
        .at("default_expense_account")
        .as_str()
        .and_then(|id| app.sales.lists.accounts.iter().find(|a| a.str("id") == id))
        .map(|a| a.str("full_name").to_owned())
        .unwrap_or_default();
    VendorForm {
        id: Some(v.str("id").to_owned()),
        name: v.str("name").to_owned(),
        company: v.str("company").to_owned(),
        email: v.str("email").to_owned(),
        phone: v.str("phone").to_owned(),
        address: v
            .list("billing_address")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        terms: if v.at("vendor_terms").is_null() {
            0
        } else {
            terms_index(v.at("vendor_terms"))
        },
        expense,
        account_number: v.str("account_number_at_vendor").to_owned(),
        tracks: v.at("tracks_1099").as_bool() == Some(true),
        misc: v.str("form_1099") == "misc",
        misc_box: MISC_BOXES
            .iter()
            .position(|b| b.0 == v.str("misc_box"))
            .unwrap_or(2),
        tin: v.at("tin_on_file").as_bool() == Some(true),
        for_editor: false,
        error: None,
    }
}

fn vendor_view(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(s) = app.read("vendor.summary", json!({"party": id})) else {
        app.purchases.vendor = None;
        return;
    };
    let v = s.at("vendor").clone();
    ui.horizontal(|ui| {
        if ui.button("< Vendors").clicked() {
            app.purchases.vendor = None;
        }
        ui.heading(v.str("name"));
    });
    let tracks = v.at("tracks_1099").as_bool() == Some(true);
    let form = if v.str("form_1099") == "misc" {
        format!(
            "1099-MISC, {}",
            MISC_BOXES
                .iter()
                .find(|b| b.0 == v.str("misc_box"))
                .map_or("", |b| b.1)
        )
    } else {
        "1099-NEC".to_owned()
    };
    egui::Grid::new("vendor-details")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for (k, val) in [
                ("Company", v.str("company").to_owned()),
                ("Email", v.str("email").to_owned()),
                ("Phone", v.str("phone").to_owned()),
                (
                    "Address",
                    v.list("billing_address")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                (
                    "Our account number",
                    v.str("account_number_at_vendor").to_owned(),
                ),
                (
                    "1099",
                    if tracks {
                        form
                    } else {
                        "Not tracked".to_owned()
                    },
                ),
                (
                    "TIN on file",
                    if v.at("tin_on_file").as_bool() == Some(true) {
                        "Yes"
                    } else {
                        "No"
                    }
                    .to_owned(),
                ),
            ] {
                ui.label(widgets::secondary(ui, k));
                ui.label(val);
                ui.end_row();
            }
        });
    ui.horizontal(|ui| {
        if ui.button("Edit…").clicked() {
            app.purchases.vendor_form = Some(vendor_form_from(app, &v));
        }
        if ui.button("New bill").clicked() {
            new_editor(app, "bill", v.str("name"));
        }
        let credit = s.str("credit").to_owned();
        if ui
            .add_enabled(
                !fmt::is_zero(&credit),
                egui::Button::new("Refund received…"),
            )
            .clicked()
        {
            app.purchases.refund = Some(VendorRefund {
                vendor: v.str("name").to_owned(),
                amount: credit,
                date: fmt::date(&app.today()),
                ..VendorRefund::default()
            });
        }
    });
    ui.separator();
    ui.label(format!(
        "Open balance {}   Overdue {}   Credit {}",
        fmt::group(s.str("balance")),
        fmt::group(s.str("overdue")),
        fmt::group(s.str("credit"))
    ));
    ui.label(RichText::new("Open bills").strong());
    let mut open = None;
    egui::Grid::new("vendor-open")
        .num_columns(5)
        .striped(true)
        .show(ui, |ui| {
            for r in s.list("open_bills") {
                let label = if r.str("number").is_empty() {
                    fmt::date(r.str("date"))
                } else {
                    r.str("number").to_owned()
                };
                if ui.link(label).clicked() {
                    open = Some(r.str("id").to_owned());
                }
                ui.label(fmt::date(r.str("due_date")));
                money_cell(ui, r.str("balance"));
                widgets::chip(ui, status_label(r.str("status")));
                ui.end_row();
            }
        });
    ui.label(RichText::new("Payments").strong());
    egui::Grid::new("vendor-payments")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            for p in s.list("payments") {
                ui.label(fmt::date(p.str("date")));
                ui.label(
                    p.at("check_number")
                        .as_i64()
                        .map(|n| format!("Check {n}"))
                        .unwrap_or_default(),
                );
                money_cell(ui, p.str("amount"));
                ui.label(if p.at("void").as_bool() == Some(true) {
                    "void"
                } else {
                    ""
                });
                ui.end_row();
            }
            for t in s.list("tax_payments") {
                ui.label(fmt::date(t.str("date")));
                ui.label("Sales tax");
                money_cell(ui, t.str("amount"));
                ui.label("");
                ui.end_row();
            }
        });
    if let Some(b) = open {
        open_editor(app, "bill", &b);
    }
}

fn ten99_tab(app: &mut App, ui: &mut Ui) {
    if app.purchases.year.is_empty() {
        app.purchases.year = app.today().get(..4).unwrap_or("2026").to_owned();
    }
    ui.horizontal(|ui| {
        widgets::form_label(ui, "Year");
        ui.add(egui::TextEdit::singleline(&mut app.purchases.year).desired_width(60.0))
            .accessible_name("Year");
        ui.checkbox(
            &mut app.purchases.include_below,
            "Include vendors below the threshold",
        );
    });
    let Ok(year) = app.purchases.year.trim().parse::<i32>() else {
        widgets::error_text(ui, "Type a year such as 2026.");
        return;
    };
    let args = json!({"year": year, "include_below_threshold": app.purchases.include_below});
    let Some(r) = app.read("report.1099", args.clone()) else {
        return;
    };
    ui.label(widgets::secondary(ui, r.str("note")));
    if ui.button("Export CSV…").clicked() {
        if let Some(e) = app.read(
            "report.export",
            json!({"report": "1099", "args": args, "format": "csv"}),
        ) {
            app.emit(AppEvent::SaveFile {
                file_name: e.str("file_name").to_owned(),
                content: e.str("content").to_owned(),
            });
        }
    }
    egui::Grid::new("ten99-table")
        .num_columns(7)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in [
                "Vendor",
                "Form",
                "Box",
                "Paid",
                "Card payments (excluded)",
                "TIN on file",
                "Flags",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for v in r.list("vendors") {
                ui.label(v.str("vendor_name"));
                ui.label(v.str("form"));
                ui.label(v.str("box"));
                money_cell(ui, v.str("total"));
                money_cell(ui, v.str("excluded_card"));
                ui.label(if v.at("tin_on_file").as_bool() == Some(true) {
                    "Yes"
                } else {
                    "No"
                });
                ui.horizontal(|ui| {
                    for f in v.list("flags") {
                        let t = match f.as_str().unwrap_or_default() {
                            "file" => "File 1099",
                            other => other,
                        };
                        widgets::chip(ui, t);
                    }
                });
                ui.end_row();
                widgets::a11y_note(
                    ui,
                    &format!(
                        "{} paid {}, card payments excluded {}{}",
                        v.str("vendor_name"),
                        fmt::group(v.str("total")),
                        fmt::group(v.str("excluded_card")),
                        if v.at("file").as_bool() == Some(true) {
                            ", flagged to file"
                        } else {
                            ""
                        }
                    ),
                );
            }
        });
    ui.separator();
    ui.label(RichText::new(format!("Thresholds for {year}")).strong());
    if app.purchases.thresholds_year != app.purchases.year {
        app.purchases.thresholds_year = app.purchases.year.clone();
        app.purchases.thresholds = r
            .at("thresholds")
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        app.purchases.thresholds_error = None;
    }
    egui::Grid::new("ten99-thresholds")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for (k, v) in &mut app.purchases.thresholds {
                let label = match k.as_str() {
                    "nec" => "NEC nonemployee compensation".to_owned(),
                    other => MISC_BOXES
                        .iter()
                        .find(|b| b.0 == other)
                        .map_or(other.to_owned(), |b| format!("MISC {}", b.1)),
                };
                widgets::form_label(ui, &label);
                ui.add(egui::TextEdit::singleline(v).desired_width(100.0))
                    .accessible_name(format!("Threshold {label}"));
                ui.end_row();
            }
        });
    if let Some(e) = &app.purchases.thresholds_error {
        widgets::error_text(ui, e);
    }
    if ui.button("Save thresholds").clicked() {
        let mut table = app
            .test_invoke("module.settings", json!({"module": "1099"}))
            .ok()
            .and_then(|s| {
                s.list("settings")
                    .iter()
                    .find(|x| x.str("key") == "1099.thresholds")
                    .and_then(|x| x.at("value").as_object().cloned())
            })
            .unwrap_or_default();
        let row: serde_json::Map<String, Value> = app
            .purchases
            .thresholds
            .iter()
            .map(|(k, v)| (k.clone(), json!(amount_arg(v))))
            .collect();
        table.insert(year.to_string(), Value::Object(row));
        match app.run(
            "module.set_setting",
            json!({"key": "1099.thresholds", "value": Value::Object(table)}),
        ) {
            Ok(_) => {
                app.purchases.thresholds_error = None;
                app.purchases.thresholds_year.clear();
                app.notify_with(format!("Thresholds for {year} saved"), MessageAction::Undo);
            }
            Err(e) => app.purchases.thresholds_error = Some(e.display()),
        }
    }
}

// ----- editor ---------------------------------------------------------------------------

fn doc_args(app: &App, e: &Editor, full: bool) -> Value {
    let tags_on = super::tags::options_of(app);
    let lines: Vec<Value> = e
        .lines
        .iter()
        .map(|l| {
            let mut v = json!({});
            put(
                &mut v,
                if l.item_line { "item" } else { "account" },
                &l.what,
            );
            put(&mut v, "description", &l.description);
            put(&mut v, "quantity", &amount_arg(&l.quantity));
            put(&mut v, "cost", &amount_arg(&l.cost));
            put(&mut v, "amount", &amount_arg(&l.amount));
            l.tags.apply_given(&mut v, &tags_on);
            v
        })
        .collect();
    let mut a = json!({"lines": lines});
    put(&mut a, "vendor", &e.vendor);
    put(&mut a, "date", &fmt::date_arg_lenient(&e.date));
    if e.kind == "bill" {
        put(&mut a, "due_date", &fmt::date_arg_lenient(&e.due_date));
        if let Some(t) = terms_value(e.terms) {
            widgets::set(&mut a, "terms", t);
        }
    } else {
        put(&mut a, "expected_date", &fmt::date_arg_lenient(&e.expected));
        let ship: Vec<&str> = e.ship_to.lines().filter(|l| !l.trim().is_empty()).collect();
        widgets::set(&mut a, "ship_to", json!(ship));
    }
    if full {
        put(&mut a, "number", &e.number);
        widgets::set(&mut a, "memo", json!(e.memo));
        if e.kind == "po" {
            widgets::set(&mut a, "message", json!(e.message));
        }
        e.tags.apply(&mut a, &tags_on);
    }
    a
}

fn refresh_preview(app: &mut App, e: &mut Editor) {
    if e.vendor.trim().is_empty() {
        e.preview = None;
        e.preview_error = None;
        return;
    }
    let mut a = doc_args(app, e, false);
    widgets::set(&mut a, "kind", json!(e.kind));
    if let Some(id) = &e.id {
        widgets::set(&mut a, "bill", json!(id));
    }
    let key = format!("{}|{a}", app.generation);
    if key == e.preview_key {
        return;
    }
    e.preview_key = key;
    match app.test_invoke("bill.preview", a) {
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
    let Some(mut e) = app.purchases.editor.take() else {
        return;
    };
    refresh_preview(app, &mut e);
    let title = if e.kind == "po" {
        "Purchase order"
    } else {
        "Bill"
    };
    let mut close = false;
    ui.horizontal(|ui| {
        if ui.button("< Back").clicked() {
            close = true;
        }
        let heading = match (&e.id, e.number.is_empty()) {
            (Some(_), false) => format!("{title} {}", e.number),
            (Some(_), true) => title.to_owned(),
            (None, _) => format!("New {}", title.to_lowercase()),
        };
        ui.heading(heading);
        if e.id.is_some() {
            widgets::chip(ui, status_label(&e.status));
        }
    });
    let vendors = vendor_names(app);
    let mut new_vendor = false;
    egui::Grid::new("bill-head")
        .num_columns(4)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            widgets::form_label(ui, "Vendor");
            ui.horizontal(|ui| {
                pick(ui, "Vendor", &mut e.vendor, &vendors, None);
                if ui.button("New vendor…").clicked() {
                    new_vendor = true;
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
            if e.kind == "bill" {
                widgets::form_label(ui, "Terms");
                let labels: Vec<&str> = TERMS
                    .iter()
                    .map(|t| if t.1.is_none() { "Vendor default" } else { t.0 })
                    .collect();
                choice(ui, "Terms", &mut e.terms, &labels);
                ui.end_row();
                widgets::form_label(ui, "Due date");
                let hint = e
                    .preview
                    .as_ref()
                    .map(|p| fmt::date(p.str("due_date")))
                    .unwrap_or_default();
                // Empty, the computed due date is the placeholder; otherwise the date
                // format guide applies.
                if e.due_date.is_empty() && !hint.is_empty() {
                    ui.add(
                        egui::TextEdit::singleline(&mut e.due_date)
                            .desired_width(date_w)
                            .hint_text(hint),
                    )
                    .accessible_name("Due date");
                } else {
                    widgets::date_field(ui, "Due date", &mut e.due_date, date_w);
                }
            } else {
                widgets::form_label(ui, "Expected");
                widgets::date_field(ui, "Expected date", &mut e.expected, date_w);
                ui.end_row();
                widgets::form_label(ui, "Ship to");
                ui.add(
                    egui::TextEdit::multiline(&mut e.ship_to)
                        .desired_rows(2)
                        .desired_width(220.0),
                )
                .accessible_name("Ship to");
                if e.id.is_some() {
                    widgets::form_label(ui, "Status");
                    let opts = ["Open", "Closed", "Cancelled"];
                    let vals = ["open", "closed", "cancelled"];
                    let mut i = vals.iter().position(|v| *v == e.status).unwrap_or(0);
                    let before = i;
                    choice(ui, "Order status", &mut i, &opts);
                    if i != before {
                        if let Some(s) = vals.get(i) {
                            match app.run("po.set_status", json!({"po": e.id, "status": s})) {
                                Ok(v) => e.status = v.str("status").to_owned(),
                                Err(err) => e.error = Some(err.display()),
                            }
                        }
                    }
                }
            }
            ui.end_row();
        });
    let tags_on = super::tags::options(app);
    if tags_on.any() {
        egui::Grid::new("bill-tags")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                super::tags::rows(ui, &tags_on, &mut e.tags, "");
            });
    }
    if new_vendor {
        app.purchases.vendor_form = Some(VendorForm {
            for_editor: true,
            ..VendorForm::default()
        });
    }
    ui.separator();
    lines_grid(app, ui, &mut e);
    if let Some(p) = &e.preview {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Total").strong());
            ui.label(
                RichText::new(fmt::group(p.str("total")))
                    .monospace()
                    .strong(),
            );
        });
        widgets::a11y_note(ui, &format!("Total {}", fmt::group(p.str("total"))));
    }
    egui::Grid::new("bill-notes")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            if e.kind == "po" {
                widgets::form_label(ui, "Message");
                ui.add(
                    egui::TextEdit::multiline(&mut e.message)
                        .desired_rows(2)
                        .desired_width(420.0),
                )
                .accessible_name("Message");
                ui.end_row();
            }
            widgets::form_label(ui, "Memo");
            ui.add(egui::TextEdit::singleline(&mut e.memo).desired_width(420.0))
                .accessible_name("Memo");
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
    if app.purchases.editor.is_none() {
        app.purchases.editor = Some(e);
    }
}

fn lines_grid(app: &mut App, ui: &mut Ui, e: &mut Editor) {
    let items_on = on(app, "items");
    let items: Vec<String> = names(&app.sales.lists.items, true);
    let accounts = line_accounts(app);
    let computed: Vec<Value> = e
        .preview
        .as_ref()
        .map(|p| p.list("lines").to_vec())
        .unwrap_or_default();
    let mut remove = None;
    egui::Grid::new("bill-lines")
        .num_columns(7)
        .striped(true)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            for t in [
                "Item or account",
                "Description",
                "Qty",
                "Cost",
                "Amount",
                "",
                "",
            ] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for (i, l) in e.lines.iter_mut().enumerate() {
                let k = i + 1;
                let c = computed.get(i).cloned().unwrap_or(Value::Null);
                if l.item_line {
                    pick(ui, &format!("Line {k} item"), &mut l.what, &items, None);
                } else {
                    pick(
                        ui,
                        &format!("Line {k} account"),
                        &mut l.what,
                        &accounts,
                        None,
                    );
                }
                ui.add(
                    egui::TextEdit::singleline(&mut l.description)
                        .desired_width(200.0)
                        .hint_text(c.str("description")),
                )
                .accessible_name(format!("Line {k} description"));
                if l.item_line {
                    ui.add(
                        egui::TextEdit::singleline(&mut l.quantity)
                            .desired_width(50.0)
                            .hint_text("1"),
                    )
                    .accessible_name(format!("Line {k} quantity"));
                    ui.add(
                        egui::TextEdit::singleline(&mut l.cost)
                            .desired_width(70.0)
                            .hint_text(c.str("cost")),
                    )
                    .accessible_name(format!("Line {k} cost"));
                } else {
                    ui.label("");
                    ui.label("");
                }
                ui.add(
                    egui::TextEdit::singleline(&mut l.amount)
                        .desired_width(90.0)
                        .hint_text(fmt::group(c.str("amount"))),
                )
                .accessible_name(format!("Line {k} amount"));
                if items_on {
                    let mut item = l.item_line;
                    if ui
                        .checkbox(&mut item, "Item")
                        .on_hover_text("An item line")
                        .changed()
                    {
                        l.item_line = item;
                        l.what.clear();
                    }
                } else {
                    ui.label("");
                }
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
    if let Some(i) = remove {
        if i < e.lines.len() && e.lines.len() > 1 {
            e.lines.remove(i);
        }
    }
    ui.horizontal(|ui| {
        if ui.button("Add expense line").clicked() {
            e.lines.push(LineDraft::default());
        }
        if items_on && ui.button("Add item line").clicked() {
            e.lines.push(LineDraft {
                item_line: true,
                ..LineDraft::default()
            });
        }
    });
}

fn buttons(ui: &mut Ui, e: &Editor) -> Option<&'static str> {
    let mut out = None;
    let ok = e.preview.is_some();
    let saved = e.id.is_some();
    ui.horizontal_wrapped(|ui| {
        let void = e.status == "void";
        if !void && ui.add_enabled(ok, crate::theme::primary("Save")).clicked() {
            out = Some("save");
        }
        if !saved {
            return;
        }
        if e.kind == "bill" {
            if !void && e.status != "paid" && ui.button("Pay…").clicked() {
                out = Some("pay");
            }
            if ui.button("Duplicate").clicked() {
                out = Some("duplicate");
            }
            if !void && ui.button("Void…").clicked() {
                out = Some("confirm_void");
            }
        } else {
            if matches!(e.status.as_str(), "open" | "partly_received")
                && ui.button("Receive…").clicked()
            {
                out = Some("receive");
            }
            if ui.button("PDF…").clicked() {
                out = Some("pdf");
            }
        }
        if ui.button("Delete…").clicked() {
            out = Some("confirm_delete");
        }
    });
    out
}

fn act(app: &mut App, e: &mut Editor, action: &'static str) {
    let kind = e.kind;
    let key = if kind == "po" { "po" } else { "bill" };
    let id = e.id.clone().unwrap_or_default();
    match action {
        "save" => {
            let mut a = doc_args(app, e, true);
            let cmd = match &e.id {
                Some(id) => {
                    widgets::set(&mut a, "bill", json!(id));
                    format!("{key}.update")
                }
                None => format!("{key}.create"),
            };
            match app.run(&cmd, a) {
                Ok(v) => {
                    e.error = None;
                    let noun = if kind == "po" {
                        "Purchase order"
                    } else {
                        "Bill"
                    };
                    app.notify_with(format!("{noun} saved"), MessageAction::Undo);
                    open_editor(app, kind, v.str("id"));
                }
                Err(err) => e.error = Some(err.display()),
            }
        }
        "pay" => {
            let balance = e
                .preview
                .as_ref()
                .map(|_| String::new())
                .unwrap_or_default();
            let bal = app
                .read("bill.get", json!({"bill": id}))
                .map(|b| b.str("balance").to_owned())
                .unwrap_or(balance);
            open_pay(app, &e.vendor.clone(), Some((id, bal)));
        }
        "duplicate" => match app.run("bill.duplicate", json!({"bill": id, "date": app.today()})) {
            Ok(v) => {
                app.notify_with("Bill copied", MessageAction::Undo);
                open_editor(app, "bill", v.str("id"));
            }
            Err(err) => e.error = Some(err.display()),
        },
        "receive" => {
            if let Some(po) = app.read("po.get", json!({"po": id})) {
                let received = po.list("received").to_vec();
                let lines = po
                    .list("computed")
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        let by_qty = !l.at("item").is_null();
                        let ordered: Decimal = if by_qty {
                            l.str("quantity").parse().unwrap_or_default()
                        } else {
                            l.str("amount").parse().unwrap_or_default()
                        };
                        let got: Decimal = received
                            .get(i)
                            .and_then(Value::as_str)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or_default();
                        let left = ordered
                            .checked_sub(got)
                            .unwrap_or_default()
                            .max(Decimal::ZERO);
                        (
                            i + 1,
                            l.str("description").to_owned(),
                            left.normalize().to_string(),
                            by_qty,
                        )
                    })
                    .collect();
                app.purchases.receive = Some(ReceiveForm {
                    po: id,
                    date: fmt::date(&app.today()),
                    lines,
                    ..ReceiveForm::default()
                });
            }
        }
        "pdf" => {
            if let Some(p) = app.read("po.render_pdf", json!({"po": id})) {
                use base64::Engine;
                match base64::engine::general_purpose::STANDARD.decode(p.str("content_base64")) {
                    Ok(data) => app.emit(AppEvent::SaveBytes {
                        file_name: p.str("file_name").to_owned(),
                        data,
                    }),
                    Err(err) => e.error = Some(format!("The PDF could not be read: {err}")),
                }
            }
        }
        "confirm_void" => e.confirm = Some("void"),
        "confirm_delete" => e.confirm = Some("delete"),
        _ => {}
    }
}

// ----- dialogs --------------------------------------------------------------------------

fn dialogs(app: &mut App, ui: &mut Ui) {
    confirm_dialog(app, ui);
    void_payment_dialog(app, ui);
    pay_dialog(app, ui);
    run_dialog(app, ui);
    receive_dialog(app, ui);
    vendor_dialog(app, ui);
    refund_dialog(app, ui);
}

fn confirm_dialog(app: &mut App, ui: &mut Ui) {
    let Some(e) = app.purchases.editor.as_ref() else {
        return;
    };
    let Some(what) = e.confirm else {
        return;
    };
    let (kind, id) = (e.kind, e.id.clone().unwrap_or_default());
    let noun = if kind == "po" {
        "purchase order"
    } else {
        "bill"
    };
    let key = if kind == "po" { "po" } else { "bill" };
    let mut go = false;
    let mut cancel = false;
    anchored(ui, "purchases-confirm").show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        let verb = if what == "void" { "Void" } else { "Delete" };
        ui.heading(format!("{verb} this {noun}?"));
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
        if let Some(e) = app.purchases.editor.as_mut() {
            e.confirm = None;
        }
    }
    if go {
        match app.run(&format!("{key}.{what}"), json!({key: id})) {
            Ok(_) => {
                app.notify_with(format!("The {noun} was {what}ed"), MessageAction::Undo);
                if what == "void" {
                    open_editor(app, kind, &id);
                } else {
                    app.purchases.editor = None;
                }
            }
            Err(err) => {
                if let Some(e) = app.purchases.editor.as_mut() {
                    e.confirm = None;
                    e.error = Some(err.display());
                }
            }
        }
    }
}

fn void_payment_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, label)) = app.purchases.void_payment.clone() else {
        return;
    };
    let mut go = false;
    let mut cancel = false;
    anchored(ui, "void-bill-payment").show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        ui.heading(format!("Void {label}?"));
        ui.label("Its bills reopen. A check number stays used and shows as void.");
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Void payment")).clicked() {
                go = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        app.purchases.void_payment = None;
    }
    if go {
        app.purchases.void_payment = None;
        match app.run("bill_payment.void", json!({"payment": id})) {
            Ok(_) => app.notify_with(format!("Voided {label}"), MessageAction::Undo),
            Err(e) => app.notify_error(&e),
        }
    }
}

fn method_for(app: &App, from: &str) -> usize {
    let subtype = app
        .sales
        .lists
        .accounts
        .iter()
        .find(|a| a.str("full_name") == from)
        .map(|a| a.str("subtype").to_owned())
        .unwrap_or_default();
    match subtype.as_str() {
        "credit-card" => 2,
        "cash" => 3,
        _ => 0,
    }
}

fn next_check(app: &mut App, from: &str) -> String {
    app.test_invoke("bill_payment.next_check", json!({"account": from}))
        .ok()
        .and_then(|v| v.at("next").as_i64())
        .map(|n| n.to_string())
        .unwrap_or_default()
}

fn open_pay(app: &mut App, vendor: &str, bill: Option<(String, String)>) {
    let amount = bill.as_ref().map(|b| b.1.clone()).unwrap_or_default();
    app.purchases.pay = Some(PayForm {
        vendor: vendor.to_owned(),
        bill,
        date: fmt::date(&app.today()),
        amount,
        ..PayForm::default()
    });
}

fn pay_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.purchases.pay.take() else {
        return;
    };
    let from = pay_accounts(app);
    let mut save = false;
    let mut cancel = false;
    let mut from_changed = false;
    anchored(ui, "pay-bill").show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        ui.heading(format!("Pay {}", f.vendor));
        egui::Grid::new("pay-bill-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Pay from");
                from_changed = pick(ui, "Pay from", &mut f.from, &from, None);
                ui.end_row();
                date_row(ui, "Payment date", &mut f.date);
                widgets::form_label(ui, "Method");
                let labels: Vec<&str> = METHODS.iter().map(|m| m.1).collect();
                choice(ui, "Method", &mut f.method, &labels);
                ui.end_row();
                if f.method == 0 {
                    text_row(
                        ui,
                        "Check number",
                        &mut f.check,
                        "first check: type its number",
                    );
                }
                text_row(ui, "Payment amount", &mut f.amount, "0.00");
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Pay")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if from_changed {
        f.method = method_for(app, &f.from);
        f.check = next_check(app, &f.from);
    }
    if cancel {
        return;
    }
    if save {
        let mut a = json!({"vendor": f.vendor, "date": fmt::date_arg_lenient(&f.date), "amount": amount_arg(&f.amount)});
        put(&mut a, "from_account", &f.from);
        if let Some((m, _)) = METHODS.get(f.method) {
            widgets::set(&mut a, "method", json!(m));
        }
        if f.method == 0 {
            if let Ok(n) = f.check.trim().parse::<i64>() {
                widgets::set(&mut a, "check_number", json!(n));
            }
        }
        if let Some((bill, _)) = &f.bill {
            widgets::set(
                &mut a,
                "apply",
                json!([{"bill": bill, "amount": amount_arg(&f.amount)}]),
            );
        }
        match app.run("bill.pay", a) {
            Ok(v) => {
                let check = v
                    .at("check_number")
                    .as_i64()
                    .map(|n| format!(" with check {n}"))
                    .unwrap_or_default();
                app.notify_with(
                    format!("Paid {}{check}", fmt::group(v.str("amount"))),
                    MessageAction::Undo,
                );
                if let Some(id) = app.purchases.editor.as_ref().and_then(|e| e.id.clone()) {
                    open_editor(app, "bill", &id);
                }
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.purchases.pay = Some(f);
}

fn run_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.purchases.run.take() else {
        return;
    };
    let today = app.today();
    let mut args = json!({"as_of": today});
    if f.overdue_only {
        widgets::set(&mut args, "overdue", json!(true));
    }
    if let Ok(Some(d)) = fmt::read_date(&f.due_by) {
        widgets::set(&mut args, "due_before", json!(d));
    }
    let bills: Vec<Value> = app
        .test_invoke("bill.list", args)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|b| matches!(b.str("status"), "open" | "partial"))
        .collect();
    for b in &bills {
        if !f.chosen.iter().any(|c| c.0 == b.str("id")) {
            f.chosen
                .push((b.str("id").to_owned(), false, b.str("balance").to_owned()));
        }
    }
    let from = pay_accounts(app);
    let mut save = false;
    let mut cancel = false;
    let mut from_changed = false;
    anchored(ui, "pay-bills").show(ui.ctx(), |ui| {
        ui.set_width(640.0);
        ui.heading("Pay bills");
        egui::Grid::new("pay-run-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Pay from");
                from_changed = pick(ui, "Pay from", &mut f.from, &from, None);
                ui.end_row();
                date_row(ui, "Payment date", &mut f.date);
                widgets::form_label(ui, "Method");
                let labels: Vec<&str> = METHODS.iter().map(|m| m.1).collect();
                choice(ui, "Method", &mut f.method, &labels);
                ui.end_row();
                if f.method == 0 {
                    text_row(ui, "First check number", &mut f.check, "");
                }
            });
        ui.horizontal(|ui| {
            widgets::form_label(ui, "Due by");
            let w = widgets::date_width(ui).max(100.0);
            widgets::date_field(ui, "Due by", &mut f.due_by, w);
            ui.checkbox(&mut f.overdue_only, "Overdue");
        });
        egui::ScrollArea::vertical()
            .id_salt("pay-run-bills")
            .auto_shrink([false, false])
            .min_scrolled_height(200.0)
            .max_height(200.0)
            .show(ui, |ui| {
                if bills.is_empty() {
                    widgets::form_label(ui, "No bills to pay.");
                }
                egui::Grid::new("pay-run-table")
                    .num_columns(5)
                    .striped(true)
                    .show(ui, |ui| {
                        for b in &bills {
                            let Some(c) = f.chosen.iter_mut().find(|c| c.0 == b.str("id")) else {
                                continue;
                            };
                            let label = format!(
                                "Pay {} {} due {} balance {}",
                                b.str("vendor_name"),
                                b.str("number"),
                                fmt::date(b.str("due_date")),
                                fmt::group(b.str("balance"))
                            );
                            ui.checkbox(&mut c.1, "").accessible_name(label.trim());
                            ui.label(b.str("vendor_name"));
                            ui.label(b.str("number"));
                            ui.label(fmt::date(b.str("due_date")));
                            ui.add(egui::TextEdit::singleline(&mut c.2).desired_width(90.0))
                                .accessible_name(format!("Amount for {}", label.trim()));
                            ui.end_row();
                        }
                    });
            });
        let total = f
            .chosen
            .iter()
            .filter(|c| c.1 && bills.iter().any(|b| b.str("id") == c.0))
            .filter_map(|c| amount_arg(&c.2).parse::<Decimal>().ok())
            .fold(Decimal::ZERO, |s, x| s.checked_add(x).unwrap_or(s));
        ui.label(format!(
            "Total {}",
            fmt::group(&total.round_dp(2).to_string())
        ));
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Pay selected")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if from_changed {
        f.method = method_for(app, &f.from);
        f.check = next_check(app, &f.from);
    }
    if cancel {
        return;
    }
    if save {
        let chosen: Vec<Value> = f
            .chosen
            .iter()
            .filter(|c| c.1 && bills.iter().any(|b| b.str("id") == c.0))
            .map(|c| json!({"bill": c.0, "amount": amount_arg(&c.2)}))
            .collect();
        let mut a = json!({"date": fmt::date_arg_lenient(&f.date), "bills": chosen});
        put(&mut a, "from_account", &f.from);
        if let Some((m, _)) = METHODS.get(f.method) {
            widgets::set(&mut a, "method", json!(m));
        }
        if f.method == 0 {
            if let Ok(n) = f.check.trim().parse::<i64>() {
                widgets::set(&mut a, "first_check_number", json!(n));
            }
        }
        match app.run("bill.pay_many", a) {
            Ok(v) => {
                let n = v.list("payments").len();
                app.notify_with(format!("Recorded {n} payment(s)"), MessageAction::Undo);
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.purchases.run = Some(f);
}

fn receive_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.purchases.receive.take() else {
        return;
    };
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "receive-po").show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading("Receive");
        egui::Grid::new("receive-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                date_row(ui, "Received date", &mut f.date);
                text_row(ui, "Vendor invoice number", &mut f.bill_number, "optional");
                for (n, label, amount, by_qty) in &mut f.lines {
                    let what = if *by_qty { "Quantity" } else { "Amount" };
                    let name = format!("{what} received for line {n}");
                    widgets::form_label(ui, &format!("{n}. {label}"));
                    ui.add(egui::TextEdit::singleline(amount).desired_width(90.0))
                        .accessible_name(name);
                    ui.end_row();
                }
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Create bill")).clicked() {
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
        let lines: Vec<Value> = f
            .lines
            .iter()
            .filter(|l| {
                amount_arg(&l.2)
                    .parse::<Decimal>()
                    .is_ok_and(|d| d > Decimal::ZERO)
            })
            .map(|(n, _, amount, by_qty)| {
                let key = if *by_qty { "quantity" } else { "amount" };
                json!({"po_line": n, key: amount_arg(amount)})
            })
            .collect();
        let mut a = json!({"po": f.po, "date": fmt::date_arg_lenient(&f.date), "lines": lines});
        put(&mut a, "bill_number", &f.bill_number);
        match app.run("po.receive", a) {
            Ok(v) => {
                for w in v.list("warnings") {
                    app.notify(w.as_str().unwrap_or_default().to_owned());
                }
                if v.list("warnings").is_empty() {
                    app.notify_with(
                        format!("Bill of {} created", fmt::group(v.at("bill").str("total"))),
                        MessageAction::Undo,
                    );
                }
                let po = f.po.clone();
                open_editor(app, "po", &po);
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.purchases.receive = Some(f);
}

fn vendor_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.purchases.vendor_form.take() else {
        return;
    };
    let accounts = line_accounts(app);
    let ten99 = on(app, "1099");
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "vendor-form").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading(if f.id.is_some() { "Edit vendor" } else { "New vendor" });
        let h = crate::layout::form_max_height(ui.ctx().content_rect().height());
        egui::ScrollArea::vertical()
            .id_salt("vendor-form-body")
            .auto_shrink([false, false])
            .min_scrolled_height(h)
            .max_height(h)
            .show(ui, |ui| {
                egui::Grid::new("vendor-form-grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        text_row(ui, "Vendor name", &mut f.name, "");
                        text_row(ui, "Company", &mut f.company, "optional");
                        text_row(ui, "Email", &mut f.email, "optional");
                        text_row(ui, "Phone", &mut f.phone, "optional");
                        widgets::form_label(ui, "Address");
                        ui.add(egui::TextEdit::multiline(&mut f.address).desired_rows(3).desired_width(220.0))
                            .accessible_name("Address");
                        ui.end_row();
                        widgets::form_label(ui, "Terms");
                        let labels: Vec<&str> = TERMS
                            .iter()
                            .map(|t| if t.1.is_none() { "Default bill terms" } else { t.0 })
                            .collect();
                        choice(ui, "Vendor terms", &mut f.terms, &labels);
                        ui.end_row();
                        widgets::form_label(ui, "Default expense account");
                        pick(ui, "Default expense account", &mut f.expense, &accounts, Some("None"));
                        ui.end_row();
                        text_row(ui, "Our account number", &mut f.account_number, "optional");
                        if ten99 {
                            ui.label("");
                            ui.checkbox(&mut f.tracks, "Track for 1099");
                            ui.end_row();
                            if f.tracks {
                                widgets::form_label(ui, "Form");
                                let mut i = usize::from(f.misc);
                                choice(ui, "1099 form", &mut i, &["1099-NEC", "1099-MISC"]);
                                f.misc = i == 1;
                                ui.end_row();
                                if f.misc {
                                    widgets::form_label(ui, "Box");
                                    let labels: Vec<&str> = MISC_BOXES.iter().map(|b| b.1).collect();
                                    choice(ui, "MISC box", &mut f.misc_box, &labels);
                                    ui.end_row();
                                }
                                ui.label("");
                                ui.checkbox(&mut f.tin, "TIN on file");
                                ui.end_row();
                            }
                        }
                    });
                ui.label(widgets::secondary(
                    ui,
                    "MoneyKeep never stores the taxpayer id number itself; it only records that you have it on file.",
                ));
            });
        if let Some(err) = &f.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save vendor")).clicked() {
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
        let address: Vec<&str> = f.address.lines().filter(|l| !l.trim().is_empty()).collect();
        let mut a = json!({
            "name": f.name, "company": f.company, "email": f.email, "phone": f.phone,
            "billing_address": address, "vendor_terms": terms_value(f.terms).unwrap_or(Value::Null),
            "default_expense_account": f.expense, "account_number_at_vendor": f.account_number,
        });
        if ten99 {
            widgets::set(&mut a, "tracks_1099", json!(f.tracks));
            widgets::set(
                &mut a,
                "form_1099",
                json!(if f.misc { "misc" } else { "nec" }),
            );
            if f.misc {
                if let Some((b, _)) = MISC_BOXES.get(f.misc_box) {
                    widgets::set(&mut a, "misc_box", json!(b));
                }
            }
            widgets::set(&mut a, "tin_on_file", json!(f.tin));
        }
        let cmd = match &f.id {
            Some(id) => {
                widgets::set(&mut a, "party", json!(id));
                "party.update"
            }
            None => {
                widgets::set(&mut a, "roles", json!(["vendor"]));
                "party.create"
            }
        };
        match app.run(cmd, a) {
            Ok(v) => {
                app.notify_with(format!("{} saved", v.str("name")), MessageAction::Undo);
                if f.for_editor {
                    if let Some(e) = app.purchases.editor.as_mut() {
                        e.vendor = v.str("name").to_owned();
                    }
                }
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.purchases.vendor_form = Some(f);
}

fn refund_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.purchases.refund.take() else {
        return;
    };
    let to = accounts_where(app, |a| matches!(a.str("subtype"), "bank" | "cash"));
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "vendor-refund").show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading(format!("Refund from {}", f.vendor));
        egui::Grid::new("vendor-refund-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Deposit to");
                pick(ui, "Deposit to", &mut f.to, &to, None);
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
        let a = json!({"vendor": f.vendor, "to_account": f.to, "amount": amount_arg(&f.amount), "date": fmt::date_arg_lenient(&f.date)});
        match app.run("vendor.refund_received", a) {
            Ok(v) => {
                app.notify_with(
                    format!("Refund of {} recorded", fmt::group(v.str("amount"))),
                    MessageAction::Undo,
                );
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.purchases.refund = Some(f);
}
