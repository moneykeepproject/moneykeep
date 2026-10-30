//! Investment screens (app-desktop.md revision 10): the brokerage account view with
//! Holdings and Activity tabs, the action forms (live totals and the Sell form's
//! lot preview come from `inv.preview`), the Lots modal and the Securities view.
//! Shown only while the `investments` module is on. Every number comes from a
//! command; the UI only collects text.

use egui::{Id, RichText, Sense, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, MessageAction, View};
use crate::fmt;
use crate::layout::{Align, Col};

const ROW_H: f32 = 24.0;
const GAP: f32 = 6.0;
const NOTE: &str = "MoneyKeep keeps records; it does not give tax advice.";

/// Actions: command suffix and button/title label.
pub(crate) const ACTIONS: [(&str, &str); 10] = [
    ("buy", "Buy"),
    ("sell", "Sell"),
    ("dividend", "Dividend"),
    ("reinvest", "Reinvest"),
    ("interest", "Interest"),
    ("fee", "Fee"),
    ("shares_in", "Shares in"),
    ("shares_out", "Shares out"),
    ("split", "Split"),
    ("return_of_capital", "Return of capital"),
];

const KINDS: [(&str, &str); 5] = [
    ("ordinary", "Ordinary"),
    ("qualified", "Qualified"),
    ("capital_gain_long", "Capital gain, long-term"),
    ("capital_gain_short", "Capital gain, short-term"),
    ("tax_exempt", "Tax-exempt"),
];

const SEC_KINDS: [(&str, &str); 7] = [
    ("stock", "Stock"),
    ("etf", "ETF"),
    ("mutual_fund", "Mutual fund"),
    ("bond", "Bond"),
    ("cd", "CD"),
    ("money_market", "Money market"),
    ("other", "Other"),
];

const METHODS: [(&str, &str); 3] = [
    ("fifo", "First in, first out"),
    ("average", "Average cost"),
    ("specific", "Specific lots"),
];

fn label_of(table: &[(&str, &str)], key: &str) -> String {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key.to_owned(), |(_, l)| (*l).to_owned())
}

fn index_of(table: &[(&str, &str)], key: &str) -> usize {
    table.iter().position(|(k, _)| *k == key).unwrap_or(0)
}

/// One action form (new or editing an investment transaction).
#[derive(Debug, Clone, Default)]
pub(crate) struct ActionForm {
    pub action: &'static str,
    pub editing: Option<String>,
    pub account: String,
    pub date: String,
    pub security: String,
    pub quantity: String,
    pub price: String,
    pub commission: String,
    /// Total (buy, sell, reinvest) or amount (the others).
    pub total: String,
    pub total_edited: bool,
    pub kind: usize,
    pub ratio_new: String,
    pub ratio_old: String,
    /// Shares in: (acquired, quantity, basis).
    pub lots_in: Vec<[String; 3]>,
    /// Sell / shares out: choose lots.
    pub choose: bool,
    /// (lot id, acquired, shares available, basis, shares to sell).
    pub lot_rows: Vec<(String, String, String, String, String)>,
    pub lots_key: String,
    pub new_security: Option<[String; 2]>,
    pub new_kind: usize,
    /// A save error, with the field it concerns.
    pub error: Option<(Option<&'static str>, String)>,
    pub preview_key: String,
    pub preview: Option<Value>,
    pub preview_error: Option<(Option<&'static str>, String)>,
    /// Sell / move out: securities held on the form's date (symbol, shares).
    pub held: Vec<(String, String)>,
    pub held_key: String,
    /// The single qualifying security was preselected (once, on opening).
    pub preselected: bool,
    pub confirm_delete: bool,
    /// Sell at a loss: `inv.wash_check` for the 30-day notice.
    pub wash: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SecForm {
    pub editing: Option<String>,
    pub symbol: String,
    pub name: String,
    pub kind: usize,
    pub method: usize,
    pub cusip: String,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct InvState {
    /// (generation, module on).
    enabled: (u64, bool),
    /// (generation, account id) → is a brokerage account.
    brokerage: Vec<(u64, String, bool)>,
    pub tab: usize,
    pub as_of: String,
    pub form: Option<ActionForm>,
    pub lots_modal: Option<(String, String)>,
    pub selected_security: Option<String>,
    pub sec_form: Option<SecForm>,
    /// Update prices…: (symbol, date, price).
    pub prices: Option<Vec<(String, String, String)>>,
    pub prices_error: Option<String>,
    pub more_open: bool,
    /// An open corporate action form.
    pub corp: Option<super::corporate::CorpForm>,
    /// The Wash groups… dialog.
    pub wash: Option<super::corporate::WashForm>,
    /// (generation, holdings for the sidebar).
    sidebar: Option<(u64, Value)>,
}

/// Whether the investments module is on (cached per generation).
pub(crate) fn enabled(app: &mut App) -> bool {
    if app.inv.enabled.0 != app.generation {
        let on = app
            .test_invoke(
                "setting.get",
                json!({"module": "investments", "key": "enabled"}),
            )
            .ok()
            .is_some_and(|v| v.at("value").as_bool() == Some(true));
        app.inv.enabled = (app.generation, on);
    }
    app.inv.enabled.1
}

/// Whether `account` is a brokerage account shown with the investment view.
pub(crate) fn is_brokerage(app: &mut App, account: &str) -> bool {
    if !enabled(app) {
        return false;
    }
    let generation = app.generation;
    app.inv.brokerage.retain(|(g, ..)| *g == generation);
    if let Some((_, _, b)) = app.inv.brokerage.iter().find(|(_, a, _)| a == account) {
        return *b;
    }
    let b = app
        .test_invoke("account.get", json!({"account": account}))
        .ok()
        .is_some_and(|a| a.str("subtype") == "brokerage");
    app.inv.brokerage.push((generation, account.to_owned(), b));
    b
}

/// Holdings of every brokerage account (today), for the sidebar.
pub(crate) fn sidebar_holdings(app: &mut App) -> Option<Value> {
    if !enabled(app) {
        return None;
    }
    if let Some((g, v)) = &app.inv.sidebar {
        if *g == app.generation {
            return Some(v.clone());
        }
    }
    let today = app.today();
    let v = app
        .test_invoke("inv.holdings", json!({"as_of": today}))
        .ok()?;
    app.inv.sidebar = Some((app.generation, v.clone()));
    Some(v)
}

// ----- brokerage account view ------------------------------------------------------

pub(crate) fn view(app: &mut App, ui: &mut Ui, account: &str) {
    let Some(acc) = app.read("account.get", json!({"account": account})) else {
        return;
    };
    if app.inv.as_of.trim().is_empty() {
        app.inv.as_of = fmt::date(&app.today());
    }
    ui.horizontal_wrapped(|ui| {
        ui.heading(acc.str("full_name"));
        ui.separator();
        for (key, label) in ACTIONS.iter().take(4) {
            if ui.button(*label).clicked() {
                open_form(app, key, account);
            }
        }
        let more = ui.button("More…");
        if more.clicked() {
            app.inv.more_open = !app.inv.more_open;
        }
        if ui.button("Securities").clicked() {
            app.navigate(View::Securities);
        }
    });
    if app.inv.more_open {
        ui.horizontal_wrapped(|ui| {
            for (key, label) in ACTIONS.iter().skip(4) {
                if ui.button(*label).clicked() {
                    open_form(app, key, account);
                    app.inv.more_open = false;
                }
            }
            for (key, label) in super::corporate::KINDS {
                if ui.button(label).clicked() {
                    super::corporate::open(app, key, account);
                    app.inv.more_open = false;
                }
            }
        });
    }
    ui.horizontal(|ui| {
        for (i, t) in ["Holdings", "Activity"].iter().enumerate() {
            let selected = app.inv.tab == i;
            let resp = ui.selectable_label(selected, *t);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, *t));
            if resp.clicked() {
                app.inv.tab = i;
            }
        }
    });
    ui.separator();
    if app.inv.tab == 0 {
        holdings_tab(app, ui, account);
    } else {
        activity_tab(app, ui, account);
    }
    form_dialog(app, ui);
    lots_dialog(app, ui);
    super::corporate::form_dialog(app, ui);
}

fn holdings_cols() -> [Col; 9] {
    [
        Col::flex("Security", 120.0, 3.0),
        Col::fixed("Shares", 80.0, Align::Right),
        Col::fixed("Price", 80.0, Align::Right),
        Col::fixed("Price date", 92.0, Align::Left),
        Col::fixed("Market value", 100.0, Align::Right),
        Col::fixed("Cost basis", 100.0, Align::Right),
        Col::fixed("Gain", 90.0, Align::Right),
        Col::fixed("Gain %", 64.0, Align::Right),
        Col::fixed("Weight", 64.0, Align::Right),
    ]
}

fn holdings_tab(app: &mut App, ui: &mut Ui, account: &str) {
    ui.horizontal(|ui| {
        let w = widgets::date_width(ui).max(96.0);
        widgets::date_field(ui, "As of", &mut app.inv.as_of, w);
    });
    let as_of = fmt::date_arg_lenient(&app.inv.as_of);
    let Some(h) = app.read(
        "inv.holdings",
        json!({"accounts": [account], "as_of": as_of}),
    ) else {
        return;
    };
    let acc = h
        .at("accounts")
        .as_array()
        .and_then(|a| a.first().cloned())
        .unwrap_or(Value::Null);
    let mut cols = holdings_cols();
    widgets::fit_date_cols(ui, &mut cols);
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    for row in acc.list("holdings") {
        let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::click());
        let cell = |k| widgets::cell_of(rect, &spans, k);
        let sec = format!("{}  {}", row.str("symbol"), row.str("name"));
        widgets::text_cell(ui, cell(0), Align::Left, sec.as_str(), &sec);
        widgets::text_cell(ui, cell(1), Align::Right, mono(row.str("quantity")), "");
        let priced = !row.at("price").is_null();
        if priced {
            widgets::text_cell(
                ui,
                cell(2),
                Align::Right,
                mono(fmt::group(row.str("price"))),
                "",
            );
            let when = if row.at("price_note").is_string() {
                row.str("price_note")
            } else {
                &fmt::date(row.str("price_date"))
            };
            widgets::text_cell(ui, cell(3), Align::Left, when, "");
            widgets::text_cell(
                ui,
                cell(4),
                Align::Right,
                mono(fmt::group(row.str("market_value"))),
                "",
            );
        } else {
            widgets::text_cell(ui, cell(2), Align::Right, "no price", "");
        }
        widgets::text_cell(
            ui,
            cell(5),
            Align::Right,
            mono(fmt::group(row.str("basis"))),
            "",
        );
        if priced {
            crate::layout::put(ui, cell(6), Align::Right, |ui| {
                widgets::amount_label(ui, row.str("gain"), false)
            });
            widgets::text_cell(ui, cell(7), Align::Right, mono(row.str("gain_percent")), "");
            widgets::text_cell(ui, cell(8), Align::Right, mono(row.str("weight")), "");
        }
        let summary = format!(
            "Holding {}: {} shares, market value {}",
            row.str("symbol"),
            row.str("quantity"),
            row.str("market_value")
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &summary));
        if resp.clicked() {
            app.inv.lots_modal = Some((account.to_owned(), row.str("symbol").to_owned()));
        }
    }
    for (title, value, basis) in [
        ("Cash", acc.str("cash").to_owned(), String::new()),
        (
            "Total",
            acc.str("total").to_owned(),
            acc.str("basis").to_owned(),
        ),
    ] {
        let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
        let cell = |k| widgets::cell_of(rect, &spans, k);
        widgets::text_cell(ui, cell(0), Align::Left, RichText::new(title).strong(), "");
        widgets::text_cell(ui, cell(4), Align::Right, mono(fmt::group(&value)), "");
        if !basis.is_empty() {
            widgets::text_cell(ui, cell(5), Align::Right, mono(fmt::group(&basis)), "");
        }
    }
    if acc.at("unpriced").as_bool() == Some(true) {
        ui.label(widgets::secondary(
            ui,
            "Holdings without a price are left out of the totals.",
        ));
    }
}

fn activity_cols() -> [Col; 8] {
    [
        Col::fixed("Date", 92.0, Align::Left),
        Col::fixed("Action", 110.0, Align::Left),
        Col::flex("Security", 80.0, 2.0),
        Col::fixed("Shares", 80.0, Align::Right),
        Col::fixed("Price", 80.0, Align::Right),
        Col::fixed("Commission", 90.0, Align::Right),
        Col::fixed("Cash amount", 100.0, Align::Right),
        Col::fixed("Cash balance", 100.0, Align::Right),
    ]
}

fn activity_tab(app: &mut App, ui: &mut Ui, account: &str) {
    let Some(a) = app.read("inv.activity", json!({"account": account})) else {
        return;
    };
    let mut cols = activity_cols();
    widgets::fit_date_cols(ui, &mut cols);
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    // The command lists oldest first with running cash balances; Sort transactions
    // by date (revision 27) only changes the order they are shown in. Opening shows
    // the newest: the top when newest first, the bottom (kept there) otherwise.
    let mut rows = a.list("rows").to_vec();
    let newest_first = app.config.date_order == super::DateOrder::Descending;
    if newest_first {
        rows.reverse();
    }
    egui::ScrollArea::vertical()
        .id_salt(("activity", account, newest_first))
        .auto_shrink([false, true])
        .stick_to_bottom(!newest_first)
        .show(ui, |ui| {
            for r in &rows {
                let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::click());
                let cell = |k| widgets::cell_of(rect, &spans, k);
                let voided = r.at("voided").as_bool() == Some(true);
                let style = |t: &str| {
                    let rt = RichText::new(t);
                    if voided { rt.strikethrough() } else { rt }
                };
                let what = if r.at("action").is_null() {
                    format!("Transfer {}", r.str("other"))
                } else {
                    r.str("label").to_owned()
                };
                widgets::text_cell(
                    ui,
                    cell(0),
                    Align::Left,
                    style(&fmt::date(r.str("date"))),
                    "",
                );
                widgets::text_cell(ui, cell(1), Align::Left, style(&what), &what);
                widgets::text_cell(ui, cell(2), Align::Left, style(r.str("symbol")), "");
                widgets::text_cell(
                    ui,
                    cell(3),
                    Align::Right,
                    style(r.str("shares")).monospace(),
                    "",
                );
                widgets::text_cell(
                    ui,
                    cell(4),
                    Align::Right,
                    style(&fmt::group(r.str("price"))).monospace(),
                    "",
                );
                widgets::text_cell(
                    ui,
                    cell(5),
                    Align::Right,
                    style(&fmt::group(r.str("commission"))).monospace(),
                    "",
                );
                crate::layout::put(ui, cell(6), Align::Right, |ui| {
                    widgets::amount_label(ui, r.str("cash"), voided)
                });
                crate::layout::put(ui, cell(7), Align::Right, |ui| {
                    widgets::amount_label(ui, r.str("balance"), voided)
                });
                let summary = format!(
                    "Activity {} {} {} {}, cash {}",
                    fmt::date(r.str("date")),
                    what,
                    r.str("symbol"),
                    r.str("shares"),
                    r.str("cash")
                );
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &summary));
                // A click opens the edit form (revision 24: always, as if the
                // old Edit with Pop-Up setting were on).
                if resp.clicked()
                    && !r.at("action").is_null()
                    && !voided
                    && r.at("reconciled").as_bool() != Some(true)
                {
                    open_edit(app, r.str("txn"), account);
                }
            }
        });
}

// ----- action forms ----------------------------------------------------------------

pub(crate) fn open_form(app: &mut App, action: &str, account: &str) {
    let action = ACTIONS
        .iter()
        .find(|(k, _)| *k == action)
        .map_or("buy", |(k, _)| *k);
    app.inv.form = Some(ActionForm {
        action,
        account: account.to_owned(),
        date: fmt::date(&app.today()),
        lots_in: vec![[String::new(), String::new(), String::new()]],
        ratio_new: "2".into(),
        ratio_old: "1".into(),
        ..ActionForm::default()
    });
}

/// Open an investment transaction's form pre-filled from its stored arguments.
fn open_edit(app: &mut App, txn: &str, account: &str) {
    let Some(m) = app.read("inv.get", json!({"txn": txn})) else {
        return;
    };
    let a = m.at("args");
    let action = ACTIONS
        .iter()
        .find(|(k, _)| *k == m.str("action"))
        .map_or("buy", |(k, _)| *k);
    let security = app
        .test_invoke("security.get", json!({"security": a.str("security")}))
        .map(|s| s.str("symbol").to_owned())
        .unwrap_or_else(|_| a.str("security").to_owned());
    let lots = a.list("lots").to_vec();
    let mut f = ActionForm {
        action,
        editing: Some(txn.to_owned()),
        account: account.to_owned(),
        date: fmt::date(a.str("date")),
        security,
        quantity: a.str("quantity").to_owned(),
        price: a.str("price").to_owned(),
        commission: a.str("commission").to_owned(),
        total: a.str("amount").to_owned(),
        total_edited: !a.str("amount").is_empty() && matches!(action, "buy" | "sell" | "reinvest"),
        kind: index_of(&KINDS, a.str("kind")),
        ratio_new: a.str("ratio_new").to_owned(),
        ratio_old: a.str("ratio_old").to_owned(),
        ..ActionForm::default()
    };
    if action == "shares_in" {
        f.lots_in = lots
            .iter()
            .map(|l| {
                [
                    l.str("acquired").to_owned(),
                    l.str("quantity").to_owned(),
                    l.str("basis").to_owned(),
                ]
            })
            .collect();
    } else if !lots.is_empty() {
        f.choose = true;
        f.lot_rows = lots
            .iter()
            .map(|l| {
                (
                    l.str("lot").to_owned(),
                    String::new(),
                    String::new(),
                    String::new(),
                    l.str("quantity").to_owned(),
                )
            })
            .collect();
    }
    app.inv.form = Some(f);
}

fn has(f: &ActionForm, field: &str) -> bool {
    let a = f.action;
    match field {
        "quantity" => matches!(a, "buy" | "sell" | "reinvest" | "shares_in" | "shares_out"),
        "price" => matches!(a, "buy" | "sell" | "reinvest"),
        "commission" => matches!(a, "buy" | "sell"),
        "total" => matches!(a, "buy" | "sell" | "reinvest"),
        "amount" => matches!(a, "dividend" | "interest" | "fee" | "return_of_capital"),
        "kind" => matches!(a, "dividend" | "reinvest"),
        "ratio" => a == "split",
        _ => false,
    }
}

/// The command arguments from the form's text.
fn form_args(f: &ActionForm) -> Value {
    let mut a = json!({"date": fmt::date_arg_lenient(&f.date)});
    let put = |a: &mut Value, k: &str, v: &str| {
        let v = v.trim().replace(',', "");
        if !v.is_empty() {
            widgets::set(a, k, json!(v));
        }
    };
    if f.action != "split" {
        put(&mut a, "account", &f.account);
    }
    put(&mut a, "security", &f.security);
    if has(f, "quantity") {
        put(&mut a, "quantity", &f.quantity);
    }
    if has(f, "price") {
        put(&mut a, "price", &f.price);
    }
    if has(f, "commission") {
        put(&mut a, "commission", &f.commission);
    }
    if (has(f, "total") && f.total_edited) || has(f, "amount") {
        put(&mut a, "amount", &f.total);
    }
    if has(f, "kind") {
        widgets::set(
            &mut a,
            "kind",
            json!(KINDS.get(f.kind).map_or("ordinary", |k| k.0)),
        );
    }
    if has(f, "ratio") {
        put(&mut a, "ratio_new", &f.ratio_new);
        put(&mut a, "ratio_old", &f.ratio_old);
    }
    if f.action == "shares_in" {
        let lots: Vec<Value> = f
            .lots_in
            .iter()
            .filter(|l| l.iter().any(|x| !x.trim().is_empty()))
            .map(|l| {
                json!({"acquired": l[0].trim(), "quantity": l[1].trim().replace(',', ""),
                       "basis": l[2].trim().replace(',', "")})
            })
            .collect();
        widgets::set(&mut a, "lots", json!(lots));
    }
    if matches!(f.action, "sell" | "shares_out") && f.choose {
        let lots: Vec<Value> = f
            .lot_rows
            .iter()
            .filter(|r| !r.4.trim().is_empty())
            .map(|r| json!({"lot": r.0, "quantity": r.4.trim().replace(',', "")}))
            .collect();
        widgets::set(&mut a, "lots", json!(lots));
    }
    a
}

/// Plain hints for the form fields (revision 10a).
pub(crate) const HINTS: [(&str, &str); 8] = [
    ("date", "YYYY-MM-DD"),
    ("security", "Symbol or name"),
    ("quantity", "Number of shares"),
    ("price", "Per share"),
    ("commission", "0.00"),
    ("total", "Calculated"),
    ("amount", "0.00"),
    ("ratio", "1"),
];

fn hint(key: &str) -> &'static str {
    HINTS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or("", |(_, h)| *h)
}

/// Form titles (revision 10a).
const TITLES: [(&str, &str); 10] = [
    ("buy", "Buy shares"),
    ("sell", "Sell shares"),
    ("dividend", "Record a dividend"),
    ("reinvest", "Reinvest a dividend"),
    ("interest", "Record interest"),
    ("fee", "Record a fee"),
    ("shares_in", "Move shares in"),
    ("shares_out", "Move shares out"),
    ("split", "Record a stock split"),
    ("return_of_capital", "Record a return of capital"),
];

pub(crate) fn form_title(action: &str, editing: bool) -> String {
    let t = label_of(&TITLES, action);
    if editing { format!("Edit — {t}") } else { t }
}

/// Lot tables: every column is at least as wide as its widest header plus a
/// space, and columns are a gap apart, so numbers never touch (revision 10b).
const LOT_COL_W: f32 = 96.0;
const LOT_COL_GAP: f32 = 16.0;

/// Field width in the form's field column.
const FIELD_W: f32 = 300.0;

/// A form input: plain hint, accessible name, numbers right-aligned in the number
/// font.
fn input(ui: &mut Ui, name: &str, hint: &str, text: &mut String, numeric: bool) -> egui::Response {
    let mut e = egui::TextEdit::singleline(text)
        .hint_text(hint)
        .desired_width(FIELD_W);
    if numeric {
        e = e
            .align(egui::Align2::RIGHT_CENTER)
            .font(egui::TextStyle::Monospace);
    }
    ui.add(e).accessible_name(name)
}

/// A number in the number font.
fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace()
}

/// A number in a grid cell: number font, right-aligned.
fn num_label(ui: &mut Ui, text: &str) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(RichText::new(text).monospace());
    });
}

fn needs_security(f: &ActionForm) -> bool {
    !matches!(f.action, "interest" | "fee")
}

/// The first required field still empty, with a plain message for it.
fn missing(f: &ActionForm) -> Option<(&'static str, &'static str)> {
    let empty = |s: &str| s.trim().is_empty();
    if needs_security(f) && empty(&f.security) {
        return Some(("security", "Choose a security"));
    }
    if has(f, "quantity") && empty(&f.quantity) {
        return Some(("quantity", "Enter the number of shares"));
    }
    if has(f, "price") && empty(&f.price) && !f.total_edited {
        return Some(("price", "Enter the price per share"));
    }
    if has(f, "amount") && empty(&f.total) {
        return Some(("amount", "Enter the amount"));
    }
    if has(f, "ratio") && (empty(&f.ratio_new) || empty(&f.ratio_old)) {
        return Some(("ratio", "Enter the split ratio"));
    }
    if f.action == "shares_in" && f.lots_in.iter().all(|l| l.iter().all(|x| empty(x))) {
        return Some(("lots", "Enter the lots received"));
    }
    None
}

/// A command error in plain words, with the field it concerns.
fn plain_error(e: &crate::UiError, f: &ActionForm) -> (Option<&'static str>, String) {
    let msg = e.message.as_str();
    if e.code == "insufficient_shares" {
        let held = msg
            .rsplit_once(": ")
            .map(|(_, h)| h.trim_end_matches(" held").to_owned())
            .unwrap_or_default();
        let sym = f.security.trim().to_ascii_uppercase();
        return (
            Some("quantity"),
            format!("You hold {held} shares of {sym} in this account on that date"),
        );
    }
    let m = msg.strip_prefix("invalid arguments: ").unwrap_or(msg);
    let pick = [
        ("give a quantity", "quantity", "Enter the number of shares"),
        (
            "the quantity must be",
            "quantity",
            "Enter a number of shares above zero",
        ),
        ("give a price", "price", "Enter the price per share"),
        ("the price must be", "price", "Enter a price above zero"),
        ("give the security", "security", "Choose a security"),
        ("security \"", "security", "No security has that symbol"),
        ("give the amount", "amount", "Enter the amount"),
        ("the amount must be", "amount", "Enter an amount above zero"),
        ("date", "date", ""),
    ];
    for (needle, field, text) in pick {
        if m.contains(needle) {
            // Dates are asked for in the chosen format (revision 20).
            let text = if field == "date" {
                fmt::date_style().error()
            } else {
                text.to_owned()
            };
            return (Some(field), text);
        }
    }
    let mut c = m.chars();
    let text = c.next().map_or(String::new(), |x| {
        x.to_uppercase().collect::<String>() + c.as_str()
    });
    (None, text)
}

fn refresh_preview(app: &mut App, f: &mut ActionForm) {
    // Securities held in the account on the form's date (Sell, Move shares out).
    if matches!(f.action, "sell" | "shares_out") {
        let hkey = format!("{}|{}|{}", app.generation, f.account, f.date.trim());
        if hkey != f.held_key {
            f.held_key = hkey;
            f.held = app
                .test_invoke(
                    "inv.holdings",
                    json!({"accounts": [f.account], "as_of": fmt::date_arg_lenient(&f.date)}),
                )
                .map(|h| {
                    h.at("accounts")
                        .as_array()
                        .and_then(|a| a.first().cloned())
                        .map(|a| {
                            a.list("holdings")
                                .iter()
                                .filter(|x| x.str("quantity") != "0")
                                .map(|x| (x.str("symbol").to_owned(), x.str("quantity").to_owned()))
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .unwrap_or_default();
        }
    }
    if missing(f).is_some() {
        f.preview = None;
        f.preview_key.clear();
        f.preview_error = None;
        return;
    }
    let mut args = form_args(f);
    widgets::set(&mut args, "action", json!(f.action));
    if let Some(t) = &f.editing {
        widgets::set(&mut args, "txn", json!(t));
    }
    let key = format!("{}|{args}", app.generation);
    if key == f.preview_key {
        return;
    }
    f.preview_key = key;
    match app.test_invoke("inv.preview", args) {
        Ok(p) => {
            if has(f, "total") && !f.total_edited {
                f.total = p.at("investment").str("amount").to_owned();
            }
            // A sale at a loss: purchases in the last 30 days (wash-sale notice).
            let loss = f.action == "sell" && fmt::is_negative(p.at("disposal").str("gain"));
            f.wash = if loss {
                app.test_invoke(
                    "inv.wash_check",
                    json!({"security": f.security.trim(), "date": fmt::date_arg_lenient(&f.date),
                           "quantity": f.quantity.trim()}),
                )
                .ok()
            } else {
                None
            };
            f.preview = Some(p);
            f.preview_error = None;
        }
        Err(e) => {
            f.preview = None;
            f.preview_error = Some(plain_error(&e, f));
        }
    }
    // Choose lots…: the open lots on the sale date.
    if matches!(f.action, "sell" | "shares_out") && f.choose {
        let lkey = format!("{}|{}|{}|{}", app.generation, f.account, f.security, f.date);
        if lkey != f.lots_key && !f.security.trim().is_empty() {
            f.lots_key = lkey;
            let open = app
                .test_invoke(
                    "inv.lots",
                    json!({"account": f.account, "security": f.security.trim(), "as_of": fmt::date_arg_lenient(&f.date)}),
                )
                .map(|v| v.list("lots").to_vec())
                .unwrap_or_default();
            let old = std::mem::take(&mut f.lot_rows);
            f.lot_rows = open
                .iter()
                .map(|l| {
                    let typed = old
                        .iter()
                        .find(|o| o.0 == l.str("lot"))
                        .map(|o| o.4.clone())
                        .unwrap_or_default();
                    (
                        l.str("lot").to_owned(),
                        l.str("acquired").to_owned(),
                        l.str("quantity").to_owned(),
                        l.str("basis").to_owned(),
                        typed,
                    )
                })
                .collect();
        }
    }
}

/// The error shown next to `key`, if any.
fn field_error(f: &ActionForm, key: &str) -> Option<String> {
    let from_preview = f
        .preview_error
        .as_ref()
        .filter(|(k, _)| *k == Some(key))
        .map(|(_, m)| m.clone());
    let from_save = f
        .error
        .as_ref()
        .filter(|(k, _)| *k == Some(key))
        .map(|(_, m)| m.clone());
    from_save.or(from_preview)
}

fn labelled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(label);
    add(ui);
    ui.end_row();
}

fn labelled_field(ui: &mut Ui, f: &ActionForm, key: &str, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(label);
    add(ui);
    ui.end_row();
    if let Some(e) = field_error(f, key) {
        ui.label("");
        widgets::error_text(ui, &e);
        ui.end_row();
    }
}

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.inv.form.take() else {
        return;
    };
    refresh_preview(app, &mut f);
    let held_only = matches!(f.action, "sell" | "shares_out");
    // The Security dropdown (revision 10b): held securities for Sell and Move
    // shares out, every security otherwise; a single choice is preselected.
    let mut items: Vec<(String, String)> = if held_only {
        f.held
            .iter()
            .map(|(sym, q)| (sym.clone(), format!("{sym} — {q} held")))
            .collect()
    } else {
        app.test_invoke("security.list", json!({}))
            .map(|v| {
                v.as_array()
                    .map(|a| {
                        a.iter()
                            .map(|s| {
                                (
                                    s.str("symbol").to_owned(),
                                    format!("{} — {}", s.str("symbol"), s.str("name")),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    };
    if !f.preselected && f.editing.is_none() && f.security.trim().is_empty() {
        let qualifying = if held_only { items.len() } else { 0 };
        if qualifying == 1 {
            if let Some((sym, _)) = items.first() {
                f.security = sym.clone();
            }
        }
    }
    f.preselected = true;
    if !needs_security(&f) {
        items.insert(0, (String::new(), "No security".to_owned()));
    }
    let title = form_title(f.action, f.editing.is_some());
    let mut save = false;
    let mut cancel = false;
    let mut delete = false;
    let mut void = false;
    let mut create_security = false;
    let screen_h = ui.ctx().content_rect().height();
    let top = crate::layout::form_top(screen_h);
    let max_h = crate::layout::form_max_height(screen_h);
    let ready = f.preview.is_some();
    // Anchored by its top edge: the form does not move as its content grows.
    let area = egui::Modal::default_area(Id::unique("inv-action-form"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top));
    egui::Modal::new(Id::unique("inv-action-form"))
        .area(area)
        .show(ui.ctx(), |ui| {
            ui.set_width(560.0);
            ui.heading(title);
            egui::ScrollArea::vertical()
                .id_salt("inv-form-scroll")
                .max_height(max_h)
                .show(ui, |ui| {
                    egui::Grid::new("inv-form-grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            let snapshot = f.clone();
                            labelled_field(ui, &snapshot, "date", "Date", |ui| {
                                widgets::date_edit(ui, &mut f.date, FIELD_W, None)
                                    .accessible_name("Date field");
                            });
                            let snapshot = f.clone();
                            labelled_field(ui, &snapshot, "security", "Security", |ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let chosen = items
                                            .iter()
                                            .find(|(sym, _)| {
                                                !sym.is_empty()
                                                    && sym.eq_ignore_ascii_case(f.security.trim())
                                            })
                                            .map_or_else(
                                                || "Choose a security".to_owned(),
                                                |(_, l)| l.clone(),
                                            );
                                        egui::ComboBox::from_id_salt("inv-form-security")
                                            .width(FIELD_W)
                                            .selected_text(chosen)
                                            .show_ui(ui, |ui| {
                                                for (sym, label) in &items {
                                                    let on =
                                                        sym.eq_ignore_ascii_case(f.security.trim());
                                                    if ui.selectable_label(on, label).clicked() {
                                                        f.security = sym.clone();
                                                    }
                                                }
                                            })
                                            .response
                                            .accessible_name("Security field");
                                        if !held_only && ui.small_button("New security…").clicked()
                                        {
                                            f.new_security = Some([String::new(), String::new()]);
                                        }
                                    });
                                    if held_only && f.held.is_empty() {
                                        ui.label(widgets::secondary(
                                            ui,
                                            "No shares are held in this account on that date.",
                                        ));
                                    }
                                    if let Some(ns) = &mut f.new_security {
                                        ui.horizontal(|ui| {
                                            widgets::field(ui, "New symbol", &mut ns[0], 80.0);
                                            widgets::field(
                                                ui,
                                                "New security name",
                                                &mut ns[1],
                                                200.0,
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            let items: Vec<&str> =
                                                SEC_KINDS.iter().map(|k| k.1).collect();
                                            combo(ui, "New security kind", &mut f.new_kind, &items);
                                            if ui.button("Create security").clicked() {
                                                create_security = true;
                                            }
                                        });
                                    }
                                });
                            });
                            let snapshot = f.clone();
                            if has(&f, "quantity") {
                                labelled_field(ui, &snapshot, "quantity", "Shares", |ui| {
                                    input(
                                        ui,
                                        "Shares field",
                                        hint("quantity"),
                                        &mut f.quantity,
                                        true,
                                    );
                                });
                            }
                            if has(&f, "price") {
                                labelled_field(ui, &snapshot, "price", "Price", |ui| {
                                    input(ui, "Price field", hint("price"), &mut f.price, true);
                                });
                            }
                            if has(&f, "commission") {
                                labelled_field(ui, &snapshot, "commission", "Commission", |ui| {
                                    input(
                                        ui,
                                        "Commission field",
                                        hint("commission"),
                                        &mut f.commission,
                                        true,
                                    );
                                });
                            }
                            if has(&f, "kind") {
                                labelled_field(ui, &snapshot, "kind", "Kind", |ui| {
                                    let items: Vec<&str> = KINDS.iter().map(|k| k.1).collect();
                                    combo(ui, "Dividend kind", &mut f.kind, &items);
                                });
                            }
                            if has(&f, "amount") {
                                labelled_field(ui, &snapshot, "amount", "Amount", |ui| {
                                    input(ui, "Amount field", hint("amount"), &mut f.total, true);
                                });
                            }
                            if has(&f, "ratio") {
                                labelled_field(ui, &snapshot, "ratio", "New shares", |ui| {
                                    input(
                                        ui,
                                        "New shares field",
                                        hint("ratio"),
                                        &mut f.ratio_new,
                                        true,
                                    );
                                });
                                labelled_field(
                                    ui,
                                    &snapshot,
                                    "ratio_old",
                                    "For old shares",
                                    |ui| {
                                        input(
                                            ui,
                                            "Old shares field",
                                            hint("ratio"),
                                            &mut f.ratio_old,
                                            true,
                                        );
                                    },
                                );
                            }
                            if has(&f, "total") {
                                labelled_field(ui, &snapshot, "total", "Total", |ui| {
                                    let r =
                                        input(ui, "Total field", hint("total"), &mut f.total, true)
                                            .on_hover_text(
                                                "Overwrite to match the broker's statement",
                                            );
                                    if r.changed() {
                                        f.total_edited = !f.total.trim().is_empty();
                                    }
                                });
                            }
                        });
                    if f.action == "shares_in" {
                        ui.label("Lots received");
                        if let Some(e) = field_error(&f, "lots") {
                            widgets::error_text(ui, &e);
                        }
                        let n = f.lots_in.len();
                        for (i, l) in f.lots_in.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                widgets::field(
                                    ui,
                                    &format!("Lot {} acquired", i + 1),
                                    &mut l[0],
                                    110.0,
                                );
                                widgets::field(
                                    ui,
                                    &format!("Lot {} shares", i + 1),
                                    &mut l[1],
                                    100.0,
                                );
                                widgets::field(
                                    ui,
                                    &format!("Lot {} basis", i + 1),
                                    &mut l[2],
                                    110.0,
                                );
                            });
                        }
                        if ui.button("Add lot").clicked() || n == 0 {
                            f.lots_in
                                .push([String::new(), String::new(), String::new()]);
                        }
                    }
                    if matches!(f.action, "sell" | "shares_out") {
                        sell_preview(ui, &mut f);
                    }
                });
            let general = f
                .error
                .as_ref()
                .filter(|(k, _)| k.is_none())
                .or(f.preview_error.as_ref().filter(|(k, _)| k.is_none()))
                .map(|(_, m)| m.clone());
            if let Some(e) = general {
                widgets::error_text(ui, &e);
            }
            if f.confirm_delete {
                ui.label("Delete this transaction? You can undo it afterwards.");
                ui.horizontal(|ui| {
                    if ui.button("Delete transaction").clicked() {
                        delete = true;
                    }
                    if ui.button("Keep it").clicked() {
                        f.confirm_delete = false;
                    }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if f.editing.is_some() {
                    if ui.button("Delete…").clicked() {
                        f.confirm_delete = true;
                    }
                    if ui.button("Void").clicked() {
                        void = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    if ui.add(crate::theme::primary("Save")).clicked() {
                        save = true;
                    }
                });
            });
        });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel = true;
    }
    if create_security {
        if let Some(ns) = f.new_security.clone() {
            let kind = SEC_KINDS.get(f.new_kind).map_or("stock", |k| k.0);
            match app.run(
                "security.create",
                json!({"symbol": ns[0].trim(), "name": ns[1].trim(), "kind": kind}),
            ) {
                Ok(s) => {
                    f.security = s.str("symbol").to_owned();
                    f.new_security = None;
                    f.error = None;
                }
                Err(e) => f.error = Some(plain_error(&e, &f)),
            }
        }
    }
    if save {
        if let Some((key, text)) = missing(&f) {
            f.error = Some((Some(key), text.to_owned()));
            save = false;
        } else if !ready {
            save = false;
        }
    }
    let txn = f.editing.clone().unwrap_or_default();
    let result = if delete {
        Some(app.run("txn.delete", json!({"id": txn})))
    } else if void {
        Some(app.run("txn.void", json!({"id": txn})))
    } else if save {
        let mut args = form_args(&f);
        match &f.editing {
            Some(t) => {
                widgets::set(&mut args, "txn", json!(t));
                widgets::set(&mut args, "action", json!(f.action));
                Some(app.run("inv.update", args))
            }
            None => Some(app.run(&format!("inv.{}", f.action), args)),
        }
    } else {
        None
    };
    match result {
        Some(Ok(_)) => {
            app.notify_with(
                format!("{} saved.", label_of(&ACTIONS, f.action)),
                MessageAction::Undo,
            );
        }
        Some(Err(e)) => {
            f.error = Some(plain_error(&e, &f));
            app.inv.form = Some(f);
        }
        None if cancel => {}
        None => app.inv.form = Some(f),
    }
}

fn combo(ui: &mut Ui, label: &str, selected: &mut usize, items: &[&str]) {
    egui::ComboBox::from_id_salt(("inv", label))
        .selected_text(items.get(*selected).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                ui.selectable_value(selected, i, *t);
            }
        })
        .response
        .accessible_name(label);
}

/// The Sell form's lots and estimated gains (from `inv.preview`).
fn sell_preview(ui: &mut Ui, f: &mut ActionForm) {
    let method = f
        .preview
        .as_ref()
        .map(|p| p.at("investment").str("method").to_owned())
        .unwrap_or_default();
    ui.separator();
    ui.horizontal(|ui| {
        if f.choose {
            ui.label("Method: chosen lots");
        } else if !method.is_empty() {
            ui.label(format!("Method: {}", label_of(&METHODS, &method)));
        }
        let mut choose = f.choose;
        if ui.checkbox(&mut choose, "Choose lots…").changed() {
            f.choose = choose;
            f.lots_key.clear();
            f.preview_key.clear();
        }
    });
    if f.choose {
        egui::Grid::new("inv-lot-choice")
            .min_col_width(LOT_COL_W)
            .spacing([LOT_COL_GAP, 4.0])
            .num_columns(4)
            .show(ui, |ui| {
                ui.label(RichText::new("Acquired").strong());
                for t in ["Shares", "Basis", "Shares to sell"] {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(t).strong());
                    });
                }
                ui.end_row();
                for r in f.lot_rows.iter_mut() {
                    ui.label(&r.1);
                    num_label(ui, &r.2);
                    num_label(ui, &fmt::group(&r.3));
                    ui.add(
                        egui::TextEdit::singleline(&mut r.4)
                            .hint_text("0")
                            .desired_width(100.0)
                            .align(egui::Align2::RIGHT_CENTER)
                            .font(egui::TextStyle::Monospace),
                    )
                    .accessible_name(format!("Sell from lot {}", r.1));
                    ui.end_row();
                }
            });
    }
    let Some(p) = &f.preview else {
        return;
    };
    let d = p.at("disposal");
    if d.is_null() {
        return;
    }
    egui::Grid::new("inv-lot-preview")
        .min_col_width(LOT_COL_W)
        .spacing([LOT_COL_GAP, 4.0])
        .num_columns(5)
        .show(ui, |ui| {
            ui.label(RichText::new("Acquired").strong());
            for t in ["Shares", "Basis"] {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(t).strong());
                });
            }
            ui.label(RichText::new("Term").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("Gain").strong());
            });
            ui.end_row();
            for portion in d.list("portions") {
                ui.label(portion.str("acquired"));
                num_label(ui, portion.str("quantity"));
                num_label(ui, &fmt::group(portion.str("basis")));
                ui.label(if portion.str("term") == "long" {
                    "Long-term"
                } else {
                    "Short-term"
                });
                num_label(ui, &fmt::group(portion.str("gain")));
                ui.end_row();
            }
        });
    if f.action == "sell" {
        ui.label(format!(
            "Short-term gain {}",
            fmt::group(d.str("short_term_gain"))
        ));
        ui.label(format!(
            "Long-term gain {}",
            fmt::group(d.str("long_term_gain"))
        ));
        ui.label(widgets::secondary(ui, NOTE));
        if let Some(w) = &f.wash {
            ui.group(|ui| {
                ui.label(RichText::new("Possible wash sale").strong());
                let recent = w.list("recent");
                if recent.is_empty() {
                    ui.label(
                        "No purchases of this security (or its wash group) in the last 30 days.",
                    );
                } else {
                    ui.label("Purchases in the last 30 days:");
                    for r in recent {
                        ui.label(format!(
                            "{}  {} shares of {}  ({})",
                            fmt::date(r.str("date")),
                            r.str("quantity"),
                            r.str("symbol"),
                            r.str("account")
                        ));
                    }
                }
                ui.label(w.str("warning"));
            });
        }
    }
}

fn lots_dialog(app: &mut App, ui: &mut Ui) {
    let Some((account, symbol)) = app.inv.lots_modal.clone() else {
        return;
    };
    let as_of = fmt::date_arg_lenient(&app.inv.as_of);
    let data = app.read(
        "inv.lots",
        json!({"account": account, "security": symbol, "as_of": as_of}),
    );
    let mut close = false;
    egui::Modal::new(Id::unique("inv-lots")).show(ui.ctx(), |ui| {
        ui.heading(format!("Lots of {symbol}"));
        if let Some(d) = &data {
            egui::Grid::new("inv-lots-grid")
                .min_col_width(LOT_COL_W)
                .spacing([LOT_COL_GAP, 4.0])
                .num_columns(6)
                .show(ui, |ui| {
                    for t in [
                        "Acquired",
                        "Shares",
                        "Basis",
                        "Per share",
                        "Term",
                        "Unrealised gain",
                    ] {
                        ui.label(RichText::new(t).strong());
                    }
                    ui.end_row();
                    for l in d.list("lots") {
                        ui.label(l.str("acquired"));
                        num_label(ui, l.str("quantity"));
                        num_label(ui, &fmt::group(l.str("basis")));
                        num_label(ui, &fmt::group(l.str("basis_per_share")));
                        ui.label(if l.str("term") == "long" {
                            "Long-term"
                        } else {
                            "Short-term"
                        });
                        num_label(ui, &fmt::group(l.str("unrealized_gain")));
                        ui.end_row();
                    }
                });
        }
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.inv.lots_modal = None;
    }
}

// ----- securities ------------------------------------------------------------------

fn sec_cols() -> [Col; 6] {
    [
        Col::fixed("Symbol", 80.0, Align::Left),
        Col::flex("Name", 120.0, 3.0),
        Col::fixed("Kind", 100.0, Align::Left),
        Col::fixed("Basis method", 130.0, Align::Left),
        Col::fixed("Latest price", 150.0, Align::Right),
        Col::fixed("Shares held", 90.0, Align::Right),
    ]
}

pub(crate) fn securities_view(app: &mut App, ui: &mut Ui) {
    if !enabled(app) {
        super::dashboard::view(app, ui, None);
        return;
    }
    ui.heading("Securities");
    let list = app
        .read("security.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        if ui.button("New security…").clicked() {
            app.inv.sec_form = Some(SecForm::default());
        }
        let sel = app.inv.selected_security.clone();
        if ui
            .add_enabled(sel.is_some(), egui::Button::new("Edit…"))
            .clicked()
        {
            if let Some(s) = list.iter().find(|s| Some(s.str("id").to_owned()) == sel) {
                app.inv.sec_form = Some(SecForm {
                    editing: Some(s.str("id").to_owned()),
                    symbol: s.str("symbol").to_owned(),
                    name: s.str("name").to_owned(),
                    kind: index_of(&SEC_KINDS, s.str("kind")),
                    method: index_of(&METHODS, s.str("basis_method")),
                    cusip: s.str("cusip").to_owned(),
                    error: None,
                });
            }
        }
        if ui.button("Update prices…").clicked() {
            let today = fmt::date(&app.today());
            app.inv.prices = Some(
                list.iter()
                    .filter(|s| !s.str("shares").is_empty() && s.str("shares") != "0")
                    .map(|s| (s.str("symbol").to_owned(), today.clone(), String::new()))
                    .collect(),
            );
            app.inv.prices_error = None;
        }
        if ui.button("Import prices…").clicked() {
            app.emit(AppEvent::ChoosePriceFile);
        }
        if ui.button("Wash groups…").clicked() {
            app.inv.wash = Some(super::corporate::WashForm::default());
        }
    });
    ui.separator();
    let cols = sec_cols();
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    let from = super::definitions::provenance(app);
    for s in &list {
        let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::click());
        let id = s.str("id").to_owned();
        if app.inv.selected_security.as_deref() == Some(id.as_str()) {
            ui.painter()
                .rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
        }
        let cell = |k| widgets::cell_of(rect, &spans, k);
        widgets::text_cell(ui, cell(0), Align::Left, s.str("symbol"), "");
        let name = match from.get(&("security".to_owned(), id.to_lowercase())) {
            Some(pkg) => format!("{}  · from {pkg}", s.str("name")),
            None => s.str("name").to_owned(),
        };
        widgets::text_cell(ui, cell(1), Align::Left, name.as_str(), &name);
        widgets::text_cell(
            ui,
            cell(2),
            Align::Left,
            label_of(&SEC_KINDS, s.str("kind")),
            "",
        );
        widgets::text_cell(
            ui,
            cell(3),
            Align::Left,
            label_of(&METHODS, s.str("basis_method")),
            "",
        );
        let latest = s.at("latest_price");
        let lp = if latest.is_null() {
            "no price".to_owned()
        } else {
            format!(
                "{}  {}",
                fmt::group(latest.str("price")),
                fmt::date(latest.str("date"))
            )
        };
        widgets::text_cell(ui, cell(4), Align::Right, mono(lp.as_str()), "");
        widgets::text_cell(ui, cell(5), Align::Right, mono(s.str("shares")), "");
        let summary = format!("Security {} {}", s.str("symbol"), s.str("name"));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &summary));
        if resp.clicked() {
            app.inv.selected_security = Some(id);
        }
    }
    if let Some(sel) = app.inv.selected_security.clone() {
        if let Some(s) = list.iter().find(|s| s.str("id") == sel) {
            ui.separator();
            ui.label(RichText::new(format!("Price history: {}", s.str("symbol"))).strong());
            let prices = app
                .read("price.list", json!({"security": sel}))
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            egui::ScrollArea::vertical()
                .id_salt("price-history")
                .max_height(200.0)
                .show(ui, |ui| {
                    for p in prices.iter().rev() {
                        ui.label(mono(format!(
                            "{}  {}",
                            fmt::date(p.str("date")),
                            fmt::group(p.str("price"))
                        )));
                    }
                });
        }
    }
    security_form(app, ui);
    prices_dialog(app, ui);
    super::corporate::wash_dialog(app, ui);
}

fn security_form(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.inv.sec_form.take() else {
        return;
    };
    let mut save = false;
    let mut cancel = false;
    egui::Modal::new(Id::unique("security-form")).show(ui.ctx(), |ui| {
        ui.heading(if f.editing.is_some() {
            "Edit security"
        } else {
            "New security"
        });
        egui::Grid::new("security-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                labelled(ui, "Symbol", |ui| {
                    widgets::field(ui, "Security symbol", &mut f.symbol, 100.0);
                });
                labelled(ui, "Name", |ui| {
                    widgets::field(ui, "Security name", &mut f.name, 220.0);
                });
                labelled(ui, "Kind", |ui| {
                    let items: Vec<&str> = SEC_KINDS.iter().map(|k| k.1).collect();
                    combo(ui, "Security kind", &mut f.kind, &items);
                });
                labelled(ui, "Basis method", |ui| {
                    let items: Vec<&str> = METHODS.iter().map(|k| k.1).collect();
                    combo(ui, "Basis method", &mut f.method, &items);
                });
                labelled(ui, "CUSIP", |ui| {
                    widgets::field(ui, "Security CUSIP", &mut f.cusip, 120.0);
                });
            });
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save security")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        let kind = SEC_KINDS.get(f.kind).map_or("stock", |k| k.0);
        let method = METHODS.get(f.method).map_or("fifo", |k| k.0);
        let mut args = json!({"symbol": f.symbol.trim(), "name": f.name.trim(), "kind": kind,
                              "basis_method": method});
        if !f.cusip.trim().is_empty() {
            widgets::set(&mut args, "cusip", json!(f.cusip.trim()));
        }
        let r = match &f.editing {
            Some(id) => {
                widgets::set(&mut args, "security", json!(id));
                app.run("security.update", args)
            }
            None => app.run("security.create", args),
        };
        match r {
            Ok(_) => return,
            Err(e) => f.error = Some(e.display()),
        }
    }
    if !cancel {
        app.inv.sec_form = Some(f);
    }
}

fn prices_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut rows) = app.inv.prices.take() else {
        return;
    };
    let mut save = false;
    let mut cancel = false;
    let error = app.inv.prices_error.clone();
    egui::Modal::new(Id::unique("update-prices")).show(ui.ctx(), |ui| {
        ui.heading("Update prices");
        if rows.is_empty() {
            ui.label("No security is held.");
        }
        egui::Grid::new("prices-grid")
            .num_columns(3)
            .show(ui, |ui| {
                for t in ["Security", "Date", "Price"] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for (sym, date, price) in rows.iter_mut() {
                    ui.label(sym.as_str());
                    let w = widgets::date_width(ui).max(100.0);
                    widgets::date_field(ui, &format!("Price date {sym}"), date, w);
                    widgets::field(ui, &format!("Price {sym}"), price, 100.0);
                    ui.end_row();
                }
            });
        if let Some(e) = &error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save prices")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        let mut saved = 0;
        for (sym, date, price) in &rows {
            if price.trim().is_empty() {
                continue;
            }
            match app.run(
                "price.set",
                json!({"security": sym, "date": fmt::date_arg_lenient(date), "price": price.trim().replace(',', "")}),
            ) {
                Ok(_) => saved += 1,
                Err(e) => {
                    app.inv.prices_error = Some(format!("{sym}: {}", e.display()));
                    app.inv.prices = Some(rows);
                    return;
                }
            }
        }
        app.notify(format!("Saved {saved} price(s)."));
        return;
    }
    if !cancel {
        app.inv.prices = Some(rows);
    }
}

/// Import prices from a CSV file chosen in the app's file dialog.
pub(crate) fn import_prices(app: &mut App, name: &str, bytes: &[u8]) {
    use base64::Engine;
    let content = base64::engine::general_purpose::STANDARD.encode(bytes);
    match app.run(
        "price.import",
        json!({"file_name": name, "content_base64": content}),
    ) {
        Ok(v) => {
            let warnings: Vec<String> = v
                .list("warnings")
                .iter()
                .filter_map(|w| w.as_str().map(str::to_owned))
                .collect();
            let mut text = format!(
                "Imported {} price(s) from {name}; {} row(s) skipped.",
                v.at("stored"),
                v.at("skipped")
            );
            if !warnings.is_empty() {
                text.push(' ');
                text.push_str(&warnings.join(" "));
            }
            app.notify(text);
        }
        Err(e) => app.notify_error(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AT76: no hint text mentions "Action"; every action has a plain title.
    #[test]
    fn hints_and_titles_are_plain() {
        for (_, h) in HINTS {
            assert!(!h.contains("Action"), "{h}");
        }
        for (key, _) in ACTIONS {
            let t = form_title(key, false);
            assert!(!t.contains("Action") && !t.is_empty(), "{t}");
            assert!(form_title(key, true).starts_with("Edit"), "{key}");
        }
    }
}
