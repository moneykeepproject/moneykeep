//! Register: one account's transactions with running balances, a keyboard-first
//! entry row, row menu and split editor. Balances always come from
//! `account.register`; the UI only maps typed amounts to signed split values.

use std::collections::HashMap;

use egui::{Id, Key, Modifiers, RichText, Sense, Ui};
use mc_core::{Date, Decimal};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};
use crate::fmt;
use crate::layout::{Align, Col};

mod popup;

const PAGE: usize = 200;
const FILTER_LIMIT: usize = 5000;

/// Entry fields, in Tab order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Date,
    Number,
    Payee,
    Category,
    Memo,
    Decrease,
    Increase,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Entry {
    pub date: String,
    pub number: String,
    pub payee: String,
    pub category: String,
    pub memo: String,
    pub decrease: String,
    pub increase: String,
    /// Editing an existing transaction (id) instead of creating one.
    pub editing: Option<String>,
    pub error: Option<String>,
    pub error_field: Option<Field>,
    pub payee_sugg: Vec<Value>,
    pub payee_hl: Option<usize>,
    pub payee_query: String,
    pub cat_sugg: Vec<Value>,
    pub cat_hl: Option<usize>,
    pub cat_query: String,
    pub focus: Option<Field>,
    pub dirty: bool,
    /// The entry field that last had focus: its suggestion list stays open until
    /// another entry field takes focus, so clicking a suggestion works.
    pub last_focus: Option<Field>,
    /// Text for which the user closed the list with Esc (reopens on new typing).
    pub payee_closed: String,
    pub cat_closed: String,
    /// Class / location / fund of the category split (revision 16).
    pub tags: super::tags::Tags,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SplitLine {
    pub category: String,
    pub memo: String,
    pub amount: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SplitEditor {
    pub lines: Vec<SplitLine>,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct RegisterState {
    account: String,
    key: String,
    header: Value,
    pages: HashMap<usize, Vec<Value>>,
    filtered: Option<Vec<Value>>,
    accounts: Vec<Value>,
    pub filter: String,
    pub from: String,
    pub to: String,
    pub desc: bool,
    pub selected: Option<usize>,
    pub entry: Entry,
    pub last_date: Option<String>,
    pub split: Option<SplitEditor>,
    pub confirm_delete: Option<String>,
    pub reverse: Option<(String, String)>,
    pub focus_filter: bool,
    /// "Show scheduled" is off.
    pub hide_scheduled: bool,
    /// Pending occurrences for this account with projected balances, and the key
    /// they were loaded for.
    scheduled: Vec<Value>,
    scheduled_key: String,
    pub scheduled_selected: Option<usize>,
    /// The "Edit with Pop-Up" window, when open.
    pub popup: Option<popup::Popup>,
    /// The Vendor column (1099 module): vendor names and transaction → vendor name,
    /// loaded once per generation.
    vendor_gen: u64,
    vendor_on: bool,
    vendors: Vec<String>,
    vendor_links: HashMap<String, String>,
}

/// The date a new entry starts with: the last saved date, else today (in the chosen
/// style).
fn default_entry_date(st: &RegisterState) -> String {
    fmt::date(&st.last_date.clone().unwrap_or_else(today))
}

pub(crate) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = i32::try_from(secs / 86_400).unwrap_or(0);
    "1970-01-01"
        .parse::<Date>()
        .ok()
        .and_then(|d| d.add_days(days))
        .map(|d| d.to_string())
        .unwrap_or_default()
}

fn field_id(account: &str, f: Field) -> Id {
    Id::unique(("entry", account, f as u8))
}

/// The two amount columns by account kind (revision 8): the first and second
/// titles, and whether the first column holds increases of the displayed balance.
/// On a liability the first column is what raises the amount owed.
pub(crate) fn directions(kind: &str, subtype: &str) -> (&'static str, &'static str, bool) {
    match (kind, subtype) {
        (_, "bank" | "cash") => ("Spent", "Received", false),
        (_, "credit-card") => ("Charge", "Payment", true),
        ("liability", _) => ("Increase", "Payment", true),
        _ => ("Decrease", "Increase", false),
    }
}

/// The register's two amount columns: first title, second title, and whether
/// the first holds increases.
fn titles(header: &Value) -> (&'static str, &'static str, bool) {
    let a = header.at("account");
    directions(a.str("type"), a.str("subtype"))
}

/// The amount column (6 or 7) for a display increase or decrease.
fn amount_col(first_inc: bool, increase: bool) -> usize {
    if increase == first_inc { 6 } else { 7 }
}

/// An amount without its sign: the column already says which way it moved.
fn unsigned(text: &str) -> &str {
    let t = text.trim();
    t.strip_prefix('-')
        .or_else(|| t.strip_prefix('\u{2212}'))
        .unwrap_or(t)
}

fn debit_normal(header: &Value) -> bool {
    matches!(header.at("account").str("type"), "asset" | "expense")
}

/// Map a display-signed change of this account to its stored (debit-positive) value.
fn to_raw(header: &Value, display: Decimal) -> Decimal {
    if debit_normal(header) {
        display
    } else {
        -display
    }
}

fn scale(header: &Value) -> u32 {
    mc_core::currency::minor_units(header.at("account").str("commodity"))
}

// ----- data ----------------------------------------------------------------------

fn args(st: &RegisterState, offset: usize, limit: usize) -> Value {
    let mut a = json!({
        "account": st.account, "offset": offset, "limit": limit,
        "order": if st.desc { "desc" } else { "asc" },
    });
    // Range fields apply once they read as dates (revision 20).
    if let Ok(Some(d)) = fmt::read_date(&st.from) {
        widgets::set(&mut a, "from", json!(d));
    }
    if let Ok(Some(d)) = fmt::read_date(&st.to) {
        widgets::set(&mut a, "to", json!(d));
    }
    a
}

/// Reload when the book, account or arguments changed.
fn sync(app: &mut App, account: &str) {
    let key = format!(
        "{}|{account}|{}|{}|{}|{}",
        app.generation, app.register.filter, app.register.from, app.register.to, app.register.desc
    );
    if app.register.key == key {
        return;
    }
    if app.register.account != account {
        app.register.selected = None;
        app.register.entry = Entry::default();
        app.register.split = None;
        app.register.popup = None;
    }
    app.register.account = account.to_owned();
    app.register.key = key;
    app.register.pages.clear();
    app.register.filtered = None;
    let filter = app.register.filter.trim().to_lowercase();
    let limit = if filter.is_empty() {
        PAGE
    } else {
        FILTER_LIMIT
    };
    let a = args(&app.register, 0, limit);
    let Some(h) = app.read("account.register", a) else {
        app.register.header = Value::Null;
        return;
    };
    let rows = h.list("rows").to_vec();
    if filter.is_empty() {
        app.register.pages.insert(0, rows);
    } else {
        let names = |r: &Value| {
            format!(
                "{} {} {}",
                r.str("payee"),
                r.str("memo"),
                category_text(&app.register.accounts, r)
            )
            .to_lowercase()
        };
        app.register.filtered = Some(
            rows.into_iter()
                .filter(|r| names(r).contains(&filter))
                .collect(),
        );
    }
    app.register.header = h;
    app.register.accounts = app
        .read("account.list", json!({"include_archived": true}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if app.register.entry.date.is_empty() {
        app.register.entry.date = default_entry_date(&app.register);
    }
}

fn total(st: &RegisterState) -> usize {
    match &st.filtered {
        Some(f) => f.len(),
        None => st
            .header
            .at("total_rows")
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0),
    }
}

fn row(app: &mut App, i: usize) -> Option<Value> {
    if let Some(f) = &app.register.filtered {
        return f.get(i).cloned();
    }
    let page = i / PAGE * PAGE;
    if !app.register.pages.contains_key(&page) {
        let a = args(&app.register, page, PAGE);
        let rows = app
            .read("account.register", a)
            .map(|h| h.list("rows").to_vec())
            .unwrap_or_default();
        app.register.pages.insert(page, rows);
    }
    app.register
        .pages
        .get(&page)
        .and_then(|p| p.get(i - page))
        .cloned()
}

fn account_type(accounts: &[Value], id: &str) -> String {
    accounts
        .iter()
        .find(|a| a.str("id") == id)
        .map(|a| a.str("type").to_owned())
        .unwrap_or_default()
}

/// What the Category column shows for a row.
fn category_text(accounts: &[Value], r: &Value) -> String {
    let other = r.at("other");
    match other.str("kind") {
        "account" => {
            let name = other.str("full_name");
            if matches!(
                account_type(accounts, other.str("account")).as_str(),
                "asset" | "liability"
            ) {
                format!("Transfer: {name}")
            } else {
                name.to_owned()
            }
        }
        "split" => format!("Split ({})", other.at("count")),
        _ => String::new(),
    }
}

fn split_index(r: &Value) -> Option<(String, usize)> {
    let (t, i) = r.str("split").rsplit_once(':')?;
    Some((t.to_owned(), i.parse().ok()?))
}

// ----- view ---------------------------------------------------------------------

pub(crate) fn view(app: &mut App, ui: &mut Ui, account: &str) {
    sync(app, account);
    if app.register.header.is_null() {
        ui.label("This account cannot be shown.");
        return;
    }
    let header = app.register.header.clone();
    let (first_title, second_title, _) = titles(&header);
    ui.horizontal_wrapped(|ui| {
        ui.heading(header.at("account").str("full_name"));
        ui.separator();
        let f = ui
            .add(
                egui::TextEdit::singleline(&mut app.register.filter)
                    .desired_width(160.0)
                    .hint_text("Filter"),
            )
            .accessible_name("Filter");
        if app.register.focus_filter {
            f.request_focus();
            app.register.focus_filter = false;
        }
        let w = widgets::date_width(ui);
        widgets::date_field(ui, "From date", &mut app.register.from, w);
        widgets::date_field(ui, "To date", &mut app.register.to, w);
        ui.checkbox(&mut app.register.desc, "Newest first");
        let mut show = !app.register.hide_scheduled;
        if ui.checkbox(&mut show, "Show scheduled").changed() {
            app.register.hide_scheduled = !show;
        }
        // A linked account syncs its connection on request (revision 17).
        let id = header.at("account").str("id").to_owned();
        let feed = super::connections::linked_accounts(app)
            .into_iter()
            .find(|f| f.0 == id);
        if let Some((_, conn, label, _)) = feed {
            if let Some(job) = super::connections::job_of(app, &conn) {
                super::connections::syncing_row(app, ui, job, &label);
            } else if ui
                .button("Sync now")
                .on_hover_text(format!("Fetch new transactions from {label}"))
                .clicked()
            {
                super::connections::sync_now(app, &conn);
            }
        }
    });
    load_scheduled(app, account);
    keys(app, ui);
    ui.separator();
    load_vendors(app);
    let mut cols = cols(first_title, second_title).to_vec();
    // The Date column fits the longest date in the chosen style (revision 20).
    if let Some(c) = cols.first_mut() {
        // Values plus the field's margins, and the pattern (the placeholder and
        // the guide) inside the text area.
        let values = widgets::date_width_with(ui, 16.0, false);
        let pattern = widgets::date_width_with(ui, 8.0, true);
        c.min = values.max(pattern).max(c.min);
    }
    // The amount columns are as wide as their content (layout rule 1): the longest
    // amount loaded, at least a five-digit one, and their header.
    let (amount_w, balance_w) = amount_widths(ui, &app.register);
    for (k, c) in cols.iter_mut().enumerate().skip(6) {
        let content = if k == 8 { balance_w } else { amount_w };
        c.min = content.max(crate::layout::text_width(ui, c.title, 8.0));
    }
    if app.register.vendor_on {
        cols.push(Col::fixed("Vendor", 130.0, Align::Left));
    }
    let spans = spans(ui, &cols);
    header_row(ui, &cols, &spans);
    let row_h = app.config.density.row_height();
    let n = total(&app.register);
    // Scheduled rows follow the last real row (they lead when newest is first).
    let sched: Vec<Value> = if app.register.hide_scheduled || app.register.filtered.is_some() {
        Vec::new()
    } else {
        app.register.scheduled.clone()
    };
    let m = sched.len();
    let entry_first = app.register.desc;
    if entry_first {
        entry_row(app, ui, &header, &cols, &spans);
    }
    ui.spacing_mut().scroll = scroll_style();
    egui::ScrollArea::vertical()
        .id_salt(("register", account))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .max_height(crate::layout::remaining(
            ui.available_height(),
            120.0,
            crate::layout::rows(row_h, 3.0),
        ))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, n + m, |ui, range| {
            for i in range {
                let (real, s) = if entry_first {
                    (i.checked_sub(m), (i < m).then_some(i))
                } else {
                    ((i < n).then_some(i), i.checked_sub(n))
                };
                match (real, s.and_then(|k| sched.get(k).map(|o| (k, o)))) {
                    (Some(ri), _) if ri < n => {
                        if let Some(r) = row(app, ri) {
                            row_ui(app, ui, ri, &r, row_h, &cols, &spans);
                        }
                    }
                    (_, Some((k, o))) => scheduled_row(app, ui, k, o, row_h, &spans),
                    _ => {}
                }
            }
        });
    scheduled_actions(app, ui);
    if !entry_first {
        entry_row(app, ui, &header, &cols, &spans);
    }
    ui.separator();
    ui.horizontal(|ui| {
        for (label, key) in [
            ("Closing balance", "closing_balance"),
            ("Cleared balance", "cleared_balance"),
            ("Reconciled balance", "reconciled_balance"),
        ] {
            let v = header.str(key);
            ui.label(format!("{label} {}", fmt::group(v)));
            ui.separator();
        }
    });
    popup::show(app, ui, &header);
    split_editor(app, ui, &header);
    confirm_dialogs(app, ui);
}

/// The Vendor column's lists (revision 15), refreshed once per generation.
fn load_vendors(app: &mut App) {
    if app.register.vendor_gen == app.generation {
        return;
    }
    app.register.vendor_gen = app.generation;
    app.register.vendor_on = super::sales::module_on(app, "1099");
    if !app.register.vendor_on {
        return;
    }
    app.register.vendors = app
        .test_invoke("party.list", json!({"role": "vendor", "active": true}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|p| p.str("name").to_owned())
        .collect();
    app.register.vendor_links = app
        .test_invoke("txn.vendor_links", json!({}))
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
        .into_iter()
        .map(|(t, v)| (t, v.str("vendor_name").to_owned()))
        .collect();
}

/// The Vendor picker of an expense row.
fn vendor_cell(app: &mut App, ui: &mut Ui, rect: egui::Rect, i: usize, r: &Value) {
    let other = r.at("other");
    let expense = other.str("kind") == "split"
        || account_type(&app.register.accounts, other.str("account")) == "expense";
    if !expense || r.str("txn").is_empty() {
        return;
    }
    let txn = r.str("txn").to_owned();
    let current = app
        .register
        .vendor_links
        .get(&txn)
        .cloned()
        .unwrap_or_default();
    let mut picked: Option<String> = None;
    let vendors = app.register.vendors.clone();
    crate::layout::put(ui, rect, Align::Left, |ui| {
        egui::ComboBox::from_id_salt(("register-vendor", txn.as_str()))
            .selected_text(if current.is_empty() {
                "—"
            } else {
                current.as_str()
            })
            .width(rect.width())
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_empty(), "No vendor")
                    .clicked()
                {
                    picked = Some(String::new());
                }
                for v in &vendors {
                    if ui.selectable_label(*v == current, v).clicked() {
                        picked = Some(v.clone());
                    }
                }
            })
            .response
            .accessible_name(format!("Vendor for row {}", i + 1))
    });
    if let Some(v) = picked.filter(|v| *v != current) {
        let vendor = if v.is_empty() { Value::Null } else { json!(v) };
        if let Err(e) = app.run("txn.set_vendor", json!({"txn": txn, "vendor": vendor})) {
            app.notify_error(&e);
        }
    }
}

/// Register columns, shared by the header, every row and the entry row.
/// Date, No., Status and amounts keep their width; Payee, Category and Memo share
/// the rest and truncate.
fn cols(first: &'static str, second: &'static str) -> [Col; 9] {
    [
        Col::fixed("Date", 92.0, Align::Left),
        Col::fixed("No.", 46.0, Align::Left),
        Col::flex("Payee", 90.0, 3.0),
        Col::flex("Category", 90.0, 3.0),
        Col::flex("Memo", 60.0, 2.0),
        Col::fixed("Status", 46.0, Align::Center),
        Col::fixed(first, 92.0, Align::Right),
        Col::fixed(second, 92.0, Align::Right),
        Col::fixed("Balance", 100.0, Align::Right),
    ]
}

const GAP: f32 = 6.0;

/// The register's column spans for the current width.
/// The rows' scroll bar has its own gutter (revision 9): no column is drawn under it.
fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle::solid()
}

/// The register's column spans for the current width, leaving the scroll bar's
/// gutter free. At large text sizes Payee, Category and Memo give way below their
/// usual 8-character minimum so that the amounts and Balance stay in the window.
fn spans(ui: &Ui, cols: &[Col]) -> Vec<(f32, f32)> {
    let width =
        crate::layout::remaining(ui.available_width(), scroll_style().allocated_width(), 0.0);
    let hard_min = crate::layout::text_width(ui, "abc", 6.0);
    crate::layout::columns_fitting(ui, cols, width, GAP, hard_min)
}

/// Widths of the amount columns and of Balance: the longest amount loaded (rows and
/// scheduled rows, as shown), at least `99,999.99` / `-99,999.99`, plus padding.
fn amount_widths(ui: &Ui, st: &RegisterState) -> (f32, f32) {
    let (mut amount, mut balance) = (9, 10);
    let rows = st
        .pages
        .values()
        .flatten()
        .chain(st.filtered.iter().flatten())
        .chain(st.scheduled.iter());
    for r in rows {
        amount = amount.max(fmt::group(unsigned(r.str("amount"))).chars().count());
        balance = balance.max(fmt::group(r.str("balance")).chars().count());
    }
    (
        crate::layout::mono_width(ui, amount, 12.0),
        crate::layout::mono_width(ui, balance, 12.0),
    )
}

fn header_row(ui: &mut Ui, cols: &[Col], spans: &[(f32, f32)]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::hover());
    for (c, span) in cols.iter().zip(spans) {
        let cell = crate::layout::cell(rect, *span);
        crate::layout::put(ui, cell, c.align, |ui| {
            ui.add(egui::Label::new(RichText::new(c.title).strong()).truncate())
        });
    }
}

/// A truncating text cell with the full text as a tooltip.
fn text_cell(ui: &mut Ui, rect: egui::Rect, align: Align, text: RichText, full: &str) {
    // Not selectable: a click anywhere on a row belongs to the row.
    let resp = crate::layout::put(ui, rect, align, |ui| {
        ui.add(egui::Label::new(text).truncate().selectable(false))
    });
    if !full.is_empty() {
        resp.on_hover_text(full);
    }
}

#[allow(clippy::too_many_arguments)]
fn row_ui(
    app: &mut App,
    ui: &mut Ui,
    i: usize,
    r: &Value,
    h: f32,
    cols: &[Col],
    spans: &[(f32, f32)],
) {
    let first_inc = titles(&app.register.header).2;
    let voided = r.str("status") == "voided";
    let muted = widgets::muted(ui);
    let style = move |t: &str| {
        let rt = RichText::new(t);
        if voided {
            rt.strikethrough().color(muted)
        } else {
            rt
        }
    };
    let category = category_text(&app.register.accounts, r);
    let amount = r.str("amount").to_owned();
    let increase = r.at("increase").as_bool() == Some(true);
    let selected = app.register.selected == Some(i);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
    }
    let cell = |k: usize| crate::layout::cell(rect, spans.get(k).copied().unwrap_or((0.0, 0.0)));
    text_cell(
        ui,
        cell(0),
        Align::Left,
        style(&fmt::date(r.str("date"))),
        "",
    );
    text_cell(
        ui,
        cell(1),
        Align::Left,
        style(r.str("number")),
        r.str("number"),
    );
    let payee = r.str("payee");
    let release = r.at("release_for").is_string();
    let payee_text = if r.at("imported").as_bool() == Some(true) {
        format!("{payee}  · imported")
    } else if release {
        format!("{payee}  · for an expense")
    } else {
        payee.to_owned()
    };
    let tip = if r.at("imported").as_bool() == Some(true) {
        format!("{payee} (added from a bank file)")
    } else if release {
        format!(
            "{payee}: made automatically for a restricted-fund expense (right-click: Show expense)"
        )
    } else {
        payee.to_owned()
    };
    text_cell(ui, cell(2), Align::Left, style(&payee_text), &tip);
    text_cell(ui, cell(3), Align::Left, style(&category), &category);
    text_cell(
        ui,
        cell(4),
        Align::Left,
        style(r.str("memo")),
        r.str("memo"),
    );
    crate::layout::put(ui, cell(5), Align::Center, |ui| {
        if voided {
            ui.label(style("Void"))
        } else {
            widgets::status_mark(ui, r.str("reconcile"))
        }
    });
    let k = amount_col(first_inc, increase);
    let amount = unsigned(&amount).to_owned();
    crate::layout::put(ui, cell(k), Align::Right, |ui| {
        widgets::plain_amount_label(ui, &amount, voided)
    });
    crate::layout::put(ui, cell(8), Align::Right, |ui| {
        widgets::amount_label(ui, r.str("balance"), voided)
    });
    if cols.len() > 9 {
        vendor_cell(app, ui, cell(9), i, r);
    }
    let status = if voided {
        "void"
    } else {
        widgets::status_word(r.str("reconcile"))
    };
    let money = format!("{} {amount}", cols.get(k).map_or("", |c| c.title));
    let summary = format!(
        "Row {}: {} {} {}, {money}, status {status}, balance {}",
        i + 1,
        fmt::date(r.str("date")),
        payee,
        category,
        r.str("balance")
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &summary));
    if resp.clicked() {
        app.register.selected = Some(i);
        if popup::eligible(app, r) {
            // The pop-up starts in the field of the clicked column.
            let col = resp
                .interact_pointer_pos()
                .and_then(|p| {
                    spans.iter().position(|s| {
                        let c = crate::layout::cell(rect, *s);
                        c.min.x <= p.x && p.x < c.max.x
                    })
                })
                .unwrap_or(2);
            popup::open(app, i, r, col);
        }
    }
    if resp.double_clicked() && app.register.popup.is_none() {
        start_edit(app, r);
    }
    resp.context_menu(|ui| row_menu(app, ui, i, r));
}

/// Open the register of an automatic release's expense (its first expense split).
fn show_expense(app: &mut App, txn: &str) {
    let Some(t) = app.read("txn.get", json!({"id": txn})) else {
        return;
    };
    let accounts = app.register.accounts.clone();
    let expense = t
        .list("splits")
        .iter()
        .find(|s| {
            accounts
                .iter()
                .any(|a| a.str("id") == s.str("account") && a.str("type") == "expense")
        })
        .or_else(|| t.list("splits").first())
        .map(|s| s.str("account").to_owned());
    if let Some(a) = expense {
        app.navigate(View::Register { account: a });
    }
}

fn row_menu(app: &mut App, ui: &mut Ui, i: usize, r: &Value) {
    app.register.selected = Some(i);
    let voided = r.str("status") == "voided";
    let txn = r.str("txn").to_owned();
    if ui.button("Edit").clicked() {
        if popup::eligible(app, r) {
            popup::open(app, i, r, 2);
        } else {
            start_edit(app, r);
        }
        ui.close();
    }
    if let Some(expense) = r.at("release_for").as_str() {
        if ui.button("Show expense").clicked() {
            show_expense(app, expense);
            ui.close();
        }
    }
    if ui.button("Split…").clicked() {
        start_edit(app, r);
        open_split_editor(app);
        ui.close();
    }
    let mark = if r.str("reconcile") == "n" {
        "Mark cleared"
    } else {
        "Mark uncleared"
    };
    if ui.button(mark).clicked() {
        toggle_status(app, r);
        ui.close();
    }
    let (label, cmd) = if voided {
        ("Unvoid", "txn.unvoid")
    } else {
        ("Void", "txn.void")
    };
    if ui.button(label).clicked() {
        if let Err(e) = app.run(cmd, json!({"id": txn})) {
            app.notify_error(&e);
        }
        ui.close();
    }
    if ui.button("Repeat this…").clicked() {
        super::scheduled::repeat_txn(app, &txn);
        ui.close();
    }
    if ui.button("Reverse…").clicked() {
        app.register.reverse = Some((txn.clone(), fmt::date(&today())));
        ui.close();
    }
    if ui.button("Delete").clicked() {
        app.register.confirm_delete = Some(txn.clone());
        ui.close();
    }
    if ui.button("Copy as text").clicked() {
        let text = format!(
            "{}\t{}\t{}\t{}\t{}",
            fmt::date(r.str("date")),
            r.str("payee"),
            category_text(&app.register.accounts, r),
            r.str("amount"),
            r.str("balance")
        );
        ui.ctx().copy_text(text);
        ui.close();
    }
    let other = r.at("other");
    if other.str("kind") == "account" && ui.button("Open other account").clicked() {
        app.navigate(View::Register {
            account: other.str("account").to_owned(),
        });
        ui.close();
    }
}

fn toggle_status(app: &mut App, r: &Value) {
    match r.str("reconcile") {
        "r" => app.notify(
            "Reconciled transactions keep their status here; undo the reconciliation to change it.",
        ),
        state => {
            let Some((txn, idx)) = split_index(r) else {
                return;
            };
            let next = if state == "c" { "n" } else { "c" };
            if let Err(e) = app.run(
                "txn.set_reconcile",
                json!({"splits": [{"id": txn, "split": idx, "state": next}]}),
            ) {
                app.notify_error(&e);
            }
        }
    }
}

/// Register keys when no text field is being edited.
fn keys(app: &mut App, ui: &Ui) {
    let ctx = ui.ctx().clone();
    let account = app.register.account.clone();
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
        app.register.entry = Entry {
            date: default_entry_date(&app.register),
            ..Entry::default()
        };
        app.register.entry.focus = Some(Field::Date);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
        app.register.focus_filter = true;
    }
    if ctx.text_edit_focused()
        || app.register.popup.is_some()
        || app.register.split.is_some()
        || app.register.confirm_delete.is_some()
    {
        return;
    }
    let n = total(&app.register);
    let (up, down, enter, space, delete) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Space),
            i.consume_key(Modifiers::NONE, Key::Delete),
        )
    });
    if n > 0 && (up || down) {
        let cur = app
            .register
            .selected
            .unwrap_or(if down { usize::MAX } else { n });
        app.register.selected = Some(if down {
            cur.wrapping_add(1).min(n - 1)
        } else {
            cur.saturating_sub(1)
        });
    }
    let Some(sel) = app.register.selected else {
        return;
    };
    let Some(r) = row(app, sel) else { return };
    if enter {
        if popup::eligible(app, &r) {
            popup::open(app, sel, &r, 2);
        } else {
            start_edit(app, &r);
        }
        let _ = &account;
    }
    if space {
        toggle_status(app, &r);
    }
    if delete {
        app.register.confirm_delete = Some(r.str("txn").to_owned());
    }
}

/// Load a row's transaction into the entry row (two splits) or the split editor.
fn start_edit(app: &mut App, r: &Value) {
    let Some((e, lines)) = load_entry(app, r) else {
        return;
    };
    app.register.entry = e;
    if let Some(lines) = lines {
        app.register.split = Some(SplitEditor { lines, error: None });
    }
}

/// A row's transaction as an entry, plus the other side's lines when it has more
/// than one other split.
fn load_entry(app: &mut App, r: &Value) -> Option<(Entry, Option<Vec<SplitLine>>)> {
    let t = app.read("txn.get", json!({"id": r.str("txn")}))?;
    let header = app.register.header.clone();
    let account = app.register.account.clone();
    let splits = t.list("splits").to_vec();
    let mine = splits.iter().find(|s| {
        s.str("account") == account || header.at("account").str("id") == s.str("account")
    });
    let mine = mine?;
    let raw: Decimal = mine.str("value").parse().unwrap_or_default();
    let display = to_raw(&header, raw);
    let mut e = Entry {
        date: fmt::date(t.str("date")),
        number: t.str("number").to_owned(),
        payee: t.str("payee").to_owned(),
        memo: t.str("memo").to_owned(),
        editing: Some(t.str("id").to_owned()),
        dirty: true,
        focus: Some(Field::Payee),
        ..Entry::default()
    };
    if display.is_sign_negative() {
        e.decrease = (-display).to_string();
    } else {
        e.increase = display.to_string();
    }
    let others: Vec<&Value> = splits.iter().filter(|s| !std::ptr::eq(*s, mine)).collect();
    if let [one] = others.as_slice() {
        e.category = one.str("account_name").to_owned();
        e.tags = super::tags::Tags::from_names(one.at("tag_names"));
        Some((e, None))
    } else {
        let sign = if display.is_sign_negative() {
            -Decimal::ONE
        } else {
            Decimal::ONE
        };
        let lines = others
            .iter()
            .map(|s| {
                let v: Decimal = s.str("value").parse().unwrap_or_default();
                let line = to_raw(&header, -v) * sign;
                SplitLine {
                    category: s.str("account_name").to_owned(),
                    memo: s.str("memo").to_owned(),
                    amount: line.to_string(),
                }
            })
            .collect();
        Some((e, Some(lines)))
    }
}

// ----- entry row ----------------------------------------------------------------

/// The entry field under the first amount column.
fn first_amount_field(header: &Value) -> Field {
    if titles(header).2 {
        Field::Increase
    } else {
        Field::Decrease
    }
}

fn entry_amount(e: &Entry) -> Result<Option<Decimal>, String> {
    let dec = fmt::parse_entry(&e.decrease)?;
    let inc = fmt::parse_entry(&e.increase)?;
    Ok(match (dec, inc) {
        (Some(d), _) => Some(-d.abs()),
        (None, Some(i)) => Some(i.abs()),
        (None, None) => None,
    })
}

fn entry_row(app: &mut App, ui: &mut Ui, header: &Value, cols: &[Col], spans: &[(f32, f32)]) {
    let account = app.register.account.clone();
    let focus = app.register.entry.focus.take();
    let mut save = false;
    let mut cancel = false;
    // Date: + and - change by a day while focused.
    let date_id = field_id(&account, Field::Date);
    if ui.memory(|m| m.has_focus(date_id)) {
        // `-` is also a date separator: it moves the date only when the field holds a
        // complete date as the chosen style writes it (otherwise it is typed).
        let current = app.register.entry.date.trim().to_owned();
        let complete = fmt::normalise_date(&current).is_some_and(|d| d == current);
        let step = ui.ctx().input_mut(|i| {
            let mut step = 0;
            i.events.retain(|ev| match ev {
                egui::Event::Text(t) if t == "+" || t == "=" => {
                    step += 1;
                    false
                }
                egui::Event::Text(t) if t == "-" && complete => {
                    step -= 1;
                    false
                }
                _ => true,
            });
            step
        });
        if step != 0 {
            // Read and written in the chosen style (revision 20).
            if let Some(d) = fmt::shift_date(&app.register.entry.date, step) {
                app.register.entry.date = d;
                app.register.entry.dirty = true;
            }
        }
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::hover());
    let cell = |k: usize| crate::layout::cell(rect, spans.get(k).copied().unwrap_or((0.0, 0.0)));
    let title = |k: usize| cols.get(k).map_or("", |c| c.title);
    // The amount fields follow the columns: on a liability the first is the increase.
    let (first, second) = if titles(header).2 {
        (Field::Increase, Field::Decrease)
    } else {
        (Field::Decrease, Field::Increase)
    };
    let fields = [
        (Field::Date, 0, title(0)),
        (Field::Number, 1, title(1)),
        (Field::Payee, 2, title(2)),
        (Field::Category, 3, title(3)),
        (Field::Memo, 4, title(4)),
        (first, 6, title(6)),
        (second, 7, title(7)),
    ];
    let mut rects = Vec::new();
    for (f, k, name) in fields {
        let r = cell(k);
        let resp = crate::layout::put(ui, r, Align::Left, |ui| {
            entry_field(app, ui, &account, f, name, r.width())
        });
        rects.push((f, resp.rect));
        if focus == Some(f) {
            resp.request_focus();
        }
        if resp.changed() {
            // Typing in one amount clears the other.
            match f {
                Field::Decrease if !app.register.entry.decrease.is_empty() => {
                    app.register.entry.increase.clear()
                }
                Field::Increase if !app.register.entry.increase.is_empty() => {
                    app.register.entry.decrease.clear()
                }
                _ => {}
            }
        }
        after_field(
            &mut app.register.entry,
            ui,
            f,
            &resp,
            &mut save,
            &mut cancel,
        );
    }
    // Split and Save sit in the Balance column, so they are always inside the window.
    let label = if app.register.entry.editing.is_some() {
        "Save"
    } else {
        "Add"
    };
    let mut split = false;
    let save_btn = crate::layout::put(ui, cell(8), Align::Right, |ui| {
        let add = ui
            .add(crate::theme::primary(label))
            .on_hover_text("Save this entry (Enter)")
            .accessible_name(if label == "Add" {
                "Add entry"
            } else {
                "Save entry"
            });
        if ui
            .small_button("Split…")
            .on_hover_text("Split this transaction")
            .clicked()
        {
            split = true;
        }
        add
    });
    if split {
        open_split_editor(app);
    }
    if save_btn.clicked() {
        save = true;
    }
    let mut e = std::mem::take(&mut app.register.entry);
    suggestions(app, &mut e, ui, &rects, egui::Order::Foreground);
    app.register.entry = e;
    let tags_on = super::tags::options(app);
    if tags_on.any() && app.register.split.is_none() {
        ui.horizontal_wrapped(|ui| {
            let mut t = std::mem::take(&mut app.register.entry.tags);
            for (title, list, v) in [
                ("Class", &tags_on.classes, &mut t.class),
                ("Location", &tags_on.locations, &mut t.location),
                ("Fund", &tags_on.funds, &mut t.fund),
            ] {
                if let Some(list) = list {
                    widgets::form_label(ui, title);
                    super::tags::picker(ui, &format!("Entry {}", title.to_lowercase()), v, list);
                }
            }
            app.register.entry.tags = t;
        });
    }
    if let Some(err) = app.register.entry.error.clone() {
        widgets::error_text(ui, &err).on_hover_text("Entry error");
    }
    if cancel {
        let date = app.register.entry.date.clone();
        app.register.entry = Entry {
            date,
            ..Entry::default()
        };
    }
    if save {
        save_entry(app, header, None);
    }
}

fn entry_text(e: &mut Entry, f: Field) -> &mut String {
    match f {
        Field::Date => &mut e.date,
        Field::Number => &mut e.number,
        Field::Payee => &mut e.payee,
        Field::Category => &mut e.category,
        Field::Memo => &mut e.memo,
        Field::Decrease => &mut e.decrease,
        Field::Increase => &mut e.increase,
    }
}

fn entry_field(
    app: &mut App,
    ui: &mut Ui,
    account: &str,
    f: Field,
    name: &str,
    w: f32,
) -> egui::Response {
    let highlighted = app.register.entry.error_field == Some(f);
    if f == Field::Date {
        let color = crate::theme::decrease_color(ui.visuals().dark_mode);
        let resp = widgets::date_edit_with(
            ui,
            &mut app.register.entry.date,
            w,
            Some(field_id(account, f)),
            false,
            |e| if highlighted { e.text_color(color) } else { e },
        )
        .accessible_name(format!("Entry {}", name.to_lowercase()));
        return entry_field_after(app, ui, f, resp);
    }
    let mut edit = egui::TextEdit::singleline(entry_text(&mut app.register.entry, f))
        .id(field_id(account, f))
        .desired_width(w)
        .hint_text(name);
    if matches!(f, Field::Decrease | Field::Increase) {
        edit = edit
            .align(egui::Align2::RIGHT_CENTER)
            .font(egui::TextStyle::Monospace);
    }
    if highlighted {
        edit = edit.text_color(crate::theme::decrease_color(ui.visuals().dark_mode));
    }
    let resp = ui
        .add(edit)
        .accessible_name(format!("Entry {}", name.to_lowercase()));
    entry_field_after(app, ui, f, resp)
}

fn entry_field_after(app: &mut App, ui: &mut Ui, f: Field, resp: egui::Response) -> egui::Response {
    if resp.has_focus() {
        app.register.entry.last_focus = Some(f);
    }
    if resp.changed() {
        app.register.entry.dirty = true;
    }
    if resp.gained_focus() && matches!(f, Field::Date | Field::Decrease | Field::Increase) {
        // Select everything so typing replaces the value.
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
            let n = entry_text(&mut app.register.entry, f).chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(n),
                )));
            state.store(ui.ctx(), resp.id);
        }
    }
    resp
}

fn after_field(
    e: &mut Entry,
    ui: &Ui,
    f: Field,
    resp: &egui::Response,
    save: &mut bool,
    cancel: &mut bool,
) {
    let (enter, tab, esc, down, up) = ui.input(|i| {
        (
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Tab) && !i.modifiers.shift,
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::ArrowUp),
        )
    });
    if resp.has_focus() {
        match f {
            Field::Payee if !e.payee_sugg.is_empty() => {
                move_hl(&mut e.payee_hl, e.payee_sugg.len(), down, up)
            }
            Field::Category if !e.cat_sugg.is_empty() => {
                move_hl(&mut e.cat_hl, e.cat_sugg.len(), down, up)
            }
            _ => {}
        }
    }
    if resp.has_focus() && esc {
        // Esc first closes an open suggestion list, then cancels the edit.
        let list_open = match f {
            Field::Payee => !e.payee_sugg.is_empty(),
            Field::Category => !e.cat_sugg.is_empty(),
            _ => false,
        };
        if list_open {
            e.payee_sugg.clear();
            e.cat_sugg.clear();
            e.payee_closed = e.payee.clone();
            e.cat_closed = e.category.clone();
        } else {
            *cancel = true;
        }
        return;
    }
    if resp.lost_focus() {
        if esc {
            // egui drops focus on Esc; with a list open, Esc only closes the list
            // and the field keeps focus.
            let list_open = match f {
                Field::Payee => !e.payee_sugg.is_empty(),
                Field::Category => !e.cat_sugg.is_empty(),
                _ => false,
            };
            if list_open {
                e.payee_sugg.clear();
                e.cat_sugg.clear();
                e.payee_closed = e.payee.clone();
                e.cat_closed = e.category.clone();
                resp.request_focus();
            }
            return;
        }
        let accepted = match f {
            Field::Payee if tab || enter => e
                .payee_hl
                .and_then(|i| e.payee_sugg.get(i).cloned())
                .map(|s| accept_payee(e, &s))
                .is_some(),
            Field::Category if tab || enter => {
                // An exact typed name wins over the highlight.
                let exact = e
                    .cat_sugg
                    .iter()
                    .any(|s| s.str("full_name").eq_ignore_ascii_case(e.category.trim()));
                let pick = e.cat_hl.filter(|_| !exact);
                pick.and_then(|i| e.cat_sugg.get(i).cloned())
                    .map(|s| {
                        e.category = s.str("full_name").to_owned();
                        e.cat_sugg.clear();
                        e.cat_hl = None;
                    })
                    .is_some()
            }
            _ => false,
        };
        if enter && !accepted {
            *save = true;
        } else if enter && accepted {
            e.focus = Some(if f == Field::Payee {
                Field::Category
            } else {
                Field::Memo
            });
        }
    }
}

fn move_hl(hl: &mut Option<usize>, n: usize, down: bool, up: bool) {
    if down {
        *hl = Some(hl.map_or(0, |i| (i + 1).min(n - 1)));
    } else if up {
        *hl = Some(hl.map_or(0, |i| i.saturating_sub(1)));
    }
}

fn accept_payee(e: &mut Entry, s: &Value) {
    e.payee = s.str("payee").to_owned();
    if !s.at("other").is_null() {
        e.category = s.at("other").str("full_name").to_owned();
    }
    if let Some(amount) = s
        .at("amount")
        .as_str()
        .and_then(|a| a.parse::<Decimal>().ok())
    {
        if amount.is_sign_negative() {
            e.decrease = (-amount).to_string();
            e.increase.clear();
        } else {
            e.increase = amount.to_string();
            e.decrease.clear();
        }
    }
    e.payee_sugg.clear();
    e.payee_hl = None;
    // A pre-filled Category opens no suggestion list until the user types there.
    e.payee_query = e.payee.clone();
    e.cat_query = e.category.clone();
    e.cat_closed = e.category.clone();
    e.cat_sugg.clear();
    e.cat_hl = None;
    e.dirty = true;
}

/// Refresh and draw autocomplete dropdowns directly under the Payee and Category
/// fields (up to 8 entries).
fn suggestions(
    app: &mut App,
    e: &mut Entry,
    ui: &mut Ui,
    rects: &[(Field, egui::Rect)],
    order: egui::Order,
) {
    let account = app.register.account.clone();
    let last = e.last_focus;
    let payee_focused = last == Some(Field::Payee);
    let cat_focused = last == Some(Field::Category);
    let payee_query = (payee_focused && e.payee_query != e.payee && e.payee != e.payee_closed)
        .then(|| e.payee.clone());
    let cat_query = (cat_focused && e.cat_query != e.category && e.category != e.cat_closed)
        .then(|| e.category.clone());
    if let Some(q) = payee_query {
        e.payee_sugg = if q.trim().is_empty() {
            Vec::new()
        } else {
            app.read(
                "payee.suggest",
                json!({"prefix": q, "account": account, "limit": 8}),
            )
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
        };
        e.payee_hl = (!e.payee_sugg.is_empty()).then_some(0);
        e.payee_query = q;
    }
    if let Some(q) = cat_query {
        e.cat_sugg = if q.trim().is_empty() {
            Vec::new()
        } else {
            app.read("account.suggest", json!({"prefix": q.trim(), "limit": 8}))
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
        };
        e.cat_hl = (!e.cat_sugg.is_empty()).then_some(0);
        e.cat_query = q;
    }
    let rect_of = |f: Field| rects.iter().find(|(x, _)| *x == f).map(|(_, r)| *r);
    let mut picked_payee = None;
    let mut picked_cat = None;
    if payee_focused && !e.payee_sugg.is_empty() {
        if let Some(r) = rect_of(Field::Payee) {
            let items: Vec<String> = e
                .payee_sugg
                .iter()
                .map(|s| s.str("payee").to_owned())
                .collect();
            if let Some(i) = dropdown(
                ui,
                order,
                "payee-suggestions",
                r,
                &items,
                e.payee_hl,
                "Payee suggestion",
            ) {
                picked_payee = e.payee_sugg.get(i).cloned();
            }
        }
    }
    if cat_focused && !e.cat_sugg.is_empty() {
        if let Some(r) = rect_of(Field::Category) {
            let items: Vec<String> = e
                .cat_sugg
                .iter()
                .map(|s| s.str("full_name").to_owned())
                .collect();
            if let Some(i) = dropdown(
                ui,
                order,
                "category-suggestions",
                r,
                &items,
                e.cat_hl,
                "Category suggestion",
            ) {
                picked_cat = items.get(i).cloned();
            }
        }
    }
    if let Some(s) = picked_payee {
        accept_payee(e, &s);
        e.focus = Some(Field::Category);
    }
    if let Some(c) = picked_cat {
        e.category = c;
        e.cat_sugg.clear();
        e.focus = Some(Field::Memo);
    }
}

/// A list floating directly under `anchor`; returns the clicked index.
fn dropdown(
    ui: &Ui,
    order: egui::Order,
    id: &str,
    anchor: egui::Rect,
    items: &[String],
    hl: Option<usize>,
    name: &str,
) -> Option<usize> {
    let mut picked = None;
    egui::Area::new(egui::Id::unique(("dropdown", id)))
        .order(order)
        .fixed_pos(anchor.left_bottom())
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(anchor.width());
                for (i, text) in items.iter().take(8).enumerate() {
                    let resp = ui
                        .selectable_label(hl == Some(i), text)
                        .accessible_name(format!("{name} {text}"));
                    if resp.clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
    picked
}

type FieldError = (String, Option<Field>);

/// The command and arguments that save `e` (`txn.create` / `txn.update`). With
/// split lines, the other side is those lines.
fn txn_args(
    header: &Value,
    e: &Entry,
    lines: Option<&[SplitLine]>,
) -> Result<(&'static str, Value), FieldError> {
    let account = header.at("account").str("id").to_owned();
    let display = match entry_amount(e) {
        Ok(Some(d)) => d,
        Ok(None) => return Err(("Enter an amount.".into(), Some(first_amount_field(header)))),
        Err(m) => return Err((m, Some(first_amount_field(header)))),
    };
    let raw = to_raw(header, display);
    let mut splits = vec![json!({"account": account, "value": raw.to_string()})];
    match lines {
        Some(lines) => {
            let sign = if display.is_sign_negative() {
                -Decimal::ONE
            } else {
                Decimal::ONE
            };
            for l in lines
                .iter()
                .filter(|l| !l.amount.trim().is_empty() || !l.category.trim().is_empty())
            {
                let amt = match fmt::parse_entry(&l.amount) {
                    Ok(Some(a)) => a,
                    Ok(None) => Decimal::ZERO,
                    Err(m) => return Err((m, None)),
                };
                splits.push(json!({"account": l.category.trim(), "value": (-to_raw(header, amt * sign)).to_string(), "memo": l.memo}));
            }
        }
        None => {
            if e.category.trim().is_empty() {
                return Err(("Choose a category.".into(), Some(Field::Category)));
            }
            splits.push(json!({"account": e.category.trim(), "value": (-raw).to_string()}));
        }
    }
    let date = fmt::date_arg(&e.date).map_err(|m| (m, Some(Field::Date)))?;
    let mut args = json!({"date": date, "number": e.number, "payee": e.payee, "memo": e.memo, "splits": splits});
    let cmd = match &e.editing {
        Some(id) => {
            widgets::set(&mut args, "id", json!(id));
            "txn.update"
        }
        None => "txn.create",
    };
    Ok((cmd, args))
}

/// The field a command error concerns.
fn error_field(msg: &str) -> Option<Field> {
    if msg.contains("date") || msg.contains("closed period") {
        Some(Field::Date)
    } else if msg.contains("split 1") || msg.contains("account") {
        Some(Field::Category)
    } else {
        None
    }
}

/// Save the entry row (`txn.create` / `txn.update`). With split lines, the other side
/// is those lines.
fn save_entry(app: &mut App, header: &Value, lines: Option<&[SplitLine]>) -> bool {
    let e = app.register.entry.clone();
    let fail = |app: &mut App, msg: String, field: Option<Field>| {
        app.register.entry.error = Some(msg);
        app.register.entry.error_field = field;
        false
    };
    let (cmd, mut args) = match txn_args(header, &e, lines) {
        Ok(x) => x,
        Err((m, f)) => return fail(app, m, f),
    };
    let tags_on = super::tags::options(app);
    if lines.is_none() && tags_on.any() {
        if let Some(m) = super::tags::missing(&tags_on, &e.tags) {
            return fail(app, m, None);
        }
        if let Some(split) = args.get_mut("splits").and_then(|s| s.get_mut(1)) {
            e.tags.apply(split, &tags_on);
        }
    }
    match app.run(cmd, args) {
        Ok(_) => {
            let iso = fmt::date_arg(&e.date).unwrap_or_default();
            app.register.last_date = Some(iso.clone());
            app.register.entry = Entry {
                date: fmt::date(&iso),
                focus: Some(Field::Date),
                ..Entry::default()
            };
            true
        }
        Err(err) => {
            let msg = err.display();
            let field = error_field(&msg);
            fail(app, msg, field)
        }
    }
}

// ----- split editor and dialogs -------------------------------------------------

fn open_split_editor(app: &mut App) {
    if app.register.split.is_some() {
        return;
    }
    let e = &app.register.entry;
    let first = SplitLine {
        category: e.category.clone(),
        memo: String::new(),
        amount: if e.decrease.is_empty() {
            e.increase.clone()
        } else {
            e.decrease.clone()
        },
    };
    app.register.split = Some(SplitEditor {
        lines: vec![first, SplitLine::default()],
        error: None,
    });
}

fn split_editor(app: &mut App, ui: &mut Ui, header: &Value) {
    let Some(mut ed) = app.register.split.take() else {
        return;
    };
    let total = entry_amount(&app.register.entry)
        .ok()
        .flatten()
        .map(|d| d.abs());
    let mut sum = Decimal::ZERO;
    let mut bad = false;
    for l in &ed.lines {
        match fmt::parse_entry(&l.amount) {
            Ok(Some(a)) => sum += a,
            Ok(None) => {}
            Err(_) => bad = true,
        }
    }
    let left = total.map(|t| t - sum);
    let left_text = left.map_or_else(
        || "enter the total first".into(),
        |l| mc_core::currency::format_amount(l, Some(scale(header))),
    );
    let balanced = !bad && left.is_some_and(|l| l.is_zero());
    let (first_title, second_title, first_inc) = titles(header);
    let mut keep = true;
    let mut do_save = false;
    egui::Modal::new(Id::unique("split-editor")).show(ui.ctx(), |ui| {
        ui.heading("Split transaction");
        ui.horizontal(|ui| {
            let e = &mut app.register.entry;
            let (a, b) = if first_inc {
                (&mut e.increase, &mut e.decrease)
            } else {
                (&mut e.decrease, &mut e.increase)
            };
            widgets::field(ui, first_title, a, 90.0);
            widgets::field(ui, second_title, b, 90.0);
        });
        for (i, l) in ed.lines.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                widgets::field(
                    ui,
                    &format!("Line {} category", i + 1),
                    &mut l.category,
                    180.0,
                );
                widgets::field(ui, &format!("Line {} memo", i + 1), &mut l.memo, 140.0);
                widgets::field(ui, &format!("Line {} amount", i + 1), &mut l.amount, 90.0);
            });
        }
        if ui.button("Add line").clicked() {
            ed.lines.push(SplitLine::default());
        }
        ui.label(format!("Left to assign {left_text}"));
        if let Some(err) = &ed.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(balanced, crate::theme::primary("Save split"))
                .clicked()
            {
                do_save = true;
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
    });
    if do_save {
        let lines = ed.lines.clone();
        if save_entry(app, header, Some(&lines)) {
            keep = false;
        } else {
            ed.error = app.register.entry.error.clone();
        }
    }
    if keep {
        app.register.split = Some(ed);
    }
}

fn confirm_dialogs(app: &mut App, ui: &mut Ui) {
    if let Some(txn) = app.register.confirm_delete.clone() {
        egui::Modal::new(Id::unique("confirm-delete")).show(ui.ctx(), |ui| {
            ui.label("Delete this transaction? You can undo it afterwards.");
            ui.horizontal(|ui| {
                if ui.button("Delete transaction").clicked() {
                    if let Err(e) = app.run("txn.delete", json!({"id": txn})) {
                        app.notify_error(&e);
                    }
                    app.register.confirm_delete = None;
                    app.register.selected = None;
                }
                if ui.button("Keep it").clicked() {
                    app.register.confirm_delete = None;
                }
            });
        });
    }
    if let Some((txn, mut date)) = app.register.reverse.clone() {
        let mut close = false;
        egui::Modal::new(Id::unique("reverse")).show(ui.ctx(), |ui| {
            ui.label("Create a reversing transaction dated:");
            let w = widgets::date_width(ui);
            widgets::date_field(ui, "Reversal date", &mut date, w);
            ui.horizontal(|ui| {
                if ui.button("Reverse").clicked() {
                    match fmt::date_arg(&date) {
                        Ok(d) => {
                            if let Err(e) = app.run("txn.reverse", json!({"id": txn, "date": d})) {
                                app.notify_error(&e);
                            }
                            close = true;
                        }
                        Err(m) => app.notify(m),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        app.register.reverse = if close { None } else { Some((txn, date)) };
    }
}

// ----- scheduled rows --------------------------------------------------------------

fn shift(date: &str, days: i32) -> String {
    date.parse::<Date>()
        .ok()
        .and_then(|d| d.add_days(days))
        .map(|d| d.to_string())
        .unwrap_or_default()
}

/// Pending occurrences for the account in the next 30 days (and overdue ones), with
/// the projected balance after each from `schedule.forecast`.
fn load_scheduled(app: &mut App, account: &str) {
    let today = app.today();
    let key = format!("{}|{account}|{today}", app.generation);
    if app.register.scheduled_key == key {
        return;
    }
    app.register.scheduled_key = key;
    app.register.scheduled.clear();
    app.register.scheduled_selected = None;
    let to = shift(&today, 30);
    let Ok(f) = app.backend.invoke(
        "schedule.forecast",
        json!({"account": account, "to": to, "today": today}),
    ) else {
        return;
    };
    let upcoming = app
        .backend
        .invoke(
            "schedule.upcoming",
            json!({"account": account, "to": to, "today": today}),
        )
        .map(|v| v.list("occurrences").to_vec())
        .unwrap_or_default();
    app.register.scheduled = f
        .list("rows")
        .iter()
        .map(|r| {
            let mut v = r.clone();
            if let Some(o) = upcoming.iter().find(|o| {
                o.str("schedule") == r.str("schedule") && o.str("nominal") == r.str("nominal")
            }) {
                widgets::set(&mut v, "category", o.at("category").clone());
                widgets::set(&mut v, "summary", o.at("summary").clone());
                widgets::set(&mut v, "amount_kind", o.at("amount_kind").clone());
                widgets::set(&mut v, "when", o.at("when").clone());
                widgets::set(&mut v, "money", json!({"amount": r.str("amount")}));
            }
            v
        })
        .collect();
}

fn scheduled_row(app: &mut App, ui: &mut Ui, k: usize, o: &Value, h: f32, spans: &[(f32, f32)]) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::click());
    if app.register.scheduled_selected == Some(k) {
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
    }
    let muted = widgets::muted(ui);
    let (first_title, second_title, first_inc) = titles(&app.register.header);
    let style = |t: &str| RichText::new(t).italics().color(muted);
    let cell = |c: usize| crate::layout::cell(rect, spans.get(c).copied().unwrap_or((0.0, 0.0)));
    let payee = if o.str("payee").is_empty() {
        o.str("name")
    } else {
        o.str("payee")
    };
    text_cell(
        ui,
        cell(0),
        Align::Left,
        style(&fmt::date(o.str("date"))),
        "",
    );
    text_cell(ui, cell(2), Align::Left, style(payee), payee);
    text_cell(
        ui,
        cell(3),
        Align::Left,
        style(o.str("category")),
        o.str("category"),
    );
    text_cell(
        ui,
        cell(4),
        Align::Left,
        style(o.str("summary")),
        o.str("summary"),
    );
    crate::layout::put(ui, cell(5), Align::Center, widgets::clock_mark);
    let amount = o.str("amount");
    let increase = !amount.starts_with('-');
    // Unsigned like real rows: the column says which way the money moves.
    let shown = unsigned(amount).to_owned();
    let prefix = if o.str("amount_kind") == "estimate" {
        "about "
    } else {
        ""
    };
    text_cell(
        ui,
        cell(amount_col(first_inc, increase)),
        Align::Right,
        style(&format!("{prefix}{}", fmt::group(&shown))),
        "",
    );
    text_cell(
        ui,
        cell(8),
        Align::Right,
        style(&fmt::group(o.str("balance"))),
        "",
    );
    let label = format!(
        "Scheduled row: due {} {payee}, {} {shown}, projected balance {}",
        fmt::date(o.str("date")),
        if amount_col(first_inc, increase) == 6 {
            first_title
        } else {
            second_title
        },
        o.str("balance")
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Row, true, label.clone()));
    if resp.clicked() {
        app.register.scheduled_selected = Some(k);
        app.register.selected = None;
    }
}

/// Enter and Skip for the selected scheduled row (scheduled rows are not edited in
/// place).
fn scheduled_actions(app: &mut App, ui: &mut Ui) {
    let Some(o) = app
        .register
        .scheduled_selected
        .and_then(|k| app.register.scheduled.get(k).cloned())
    else {
        return;
    };
    let payee = if o.str("payee").is_empty() {
        o.str("name")
    } else {
        o.str("payee")
    }
    .to_owned();
    ui.horizontal(|ui| {
        ui.label(format!(
            "Scheduled: {payee} due {}",
            fmt::date(o.str("due"))
        ));
        if ui
            .button("Enter")
            .accessible_name(format!("Enter scheduled {payee}"))
            .clicked()
        {
            super::scheduled::enter(app, &o);
            app.register.scheduled_selected = None;
        }
        if ui
            .button("Skip")
            .accessible_name(format!("Skip scheduled {payee}"))
            .clicked()
        {
            super::scheduled::skip(app, o.str("schedule"), o.str("nominal"));
            app.register.scheduled_selected = None;
        }
    });
}

#[cfg(test)]
mod direction_tests {
    use super::{amount_col, directions, unsigned};

    #[test]
    fn per_kind_columns_revision_8() {
        assert_eq!(directions("asset", "bank"), ("Spent", "Received", false));
        assert_eq!(directions("asset", "cash"), ("Spent", "Received", false));
        assert_eq!(
            directions("liability", "credit-card"),
            ("Charge", "Payment", true)
        );
        assert_eq!(
            directions("liability", "loan"),
            ("Increase", "Payment", true)
        );
        assert_eq!(directions("liability", ""), ("Increase", "Payment", true));
        assert_eq!(directions("asset", ""), ("Decrease", "Increase", false));
        // A charge (display increase on a card) goes in the first column.
        assert_eq!(amount_col(true, true), 6);
        assert_eq!(amount_col(true, false), 7);
        // A bank decrease goes in the first column.
        assert_eq!(amount_col(false, false), 6);
        assert_eq!(amount_col(false, true), 7);
        assert_eq!(unsigned("-1,003.15"), "1,003.15");
        assert_eq!(unsigned("35.94"), "35.94");
    }
}
