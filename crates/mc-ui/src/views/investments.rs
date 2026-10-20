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

const SEC_KINDS: [(&str, &str); 6] = [
    ("stock", "Stock"),
    ("etf", "ETF"),
    ("mutual_fund", "Mutual fund"),
    ("bond", "Bond"),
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
    pub error: Option<String>,
    pub preview_key: String,
    pub preview: Option<Result<Value, String>>,
    pub confirm_delete: bool,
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
        app.inv.as_of = app.today();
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
        widgets::field(ui, "As of", &mut app.inv.as_of, 96.0);
    });
    let as_of = app.inv.as_of.trim().to_owned();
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
    let cols = holdings_cols();
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    for row in acc.list("holdings") {
        let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::click());
        let cell = |k| widgets::cell_of(rect, &spans, k);
        let sec = format!("{}  {}", row.str("symbol"), row.str("name"));
        widgets::text_cell(ui, cell(0), Align::Left, sec.as_str(), &sec);
        widgets::text_cell(ui, cell(1), Align::Right, row.str("quantity"), "");
        let priced = !row.at("price").is_null();
        if priced {
            widgets::text_cell(ui, cell(2), Align::Right, fmt::group(row.str("price")), "");
            widgets::text_cell(ui, cell(3), Align::Left, row.str("price_date"), "");
            widgets::text_cell(
                ui,
                cell(4),
                Align::Right,
                fmt::group(row.str("market_value")),
                "",
            );
        } else {
            widgets::text_cell(ui, cell(2), Align::Right, "no price", "");
        }
        widgets::text_cell(ui, cell(5), Align::Right, fmt::group(row.str("basis")), "");
        if priced {
            crate::layout::put(ui, cell(6), Align::Right, |ui| {
                widgets::amount_label(ui, row.str("gain"), false)
            });
            widgets::text_cell(ui, cell(7), Align::Right, row.str("gain_percent"), "");
            widgets::text_cell(ui, cell(8), Align::Right, row.str("weight"), "");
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
        widgets::text_cell(ui, cell(4), Align::Right, fmt::group(&value), "");
        if !basis.is_empty() {
            widgets::text_cell(ui, cell(5), Align::Right, fmt::group(&basis), "");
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
    let cols = activity_cols();
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    let rows = a.list("rows").to_vec();
    egui::ScrollArea::vertical()
        .id_salt(("activity", account))
        .auto_shrink([false, true])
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
                widgets::text_cell(ui, cell(0), Align::Left, style(r.str("date")), "");
                widgets::text_cell(ui, cell(1), Align::Left, style(&what), &what);
                widgets::text_cell(ui, cell(2), Align::Left, style(r.str("symbol")), "");
                widgets::text_cell(ui, cell(3), Align::Right, style(r.str("shares")), "");
                widgets::text_cell(
                    ui,
                    cell(4),
                    Align::Right,
                    style(&fmt::group(r.str("price"))),
                    "",
                );
                widgets::text_cell(
                    ui,
                    cell(5),
                    Align::Right,
                    style(&fmt::group(r.str("commission"))),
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
                    r.str("date"),
                    what,
                    r.str("symbol"),
                    r.str("shares"),
                    r.str("cash")
                );
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &summary));
                if resp.clicked()
                    && app.config.edit_popup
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
        date: app.today(),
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
        date: a.str("date").to_owned(),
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
    let mut a = json!({"date": f.date.trim()});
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

fn refresh_preview(app: &mut App, f: &mut ActionForm) {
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
    f.preview = Some(
        app.test_invoke("inv.preview", args)
            .map_err(|e| e.display()),
    );
    if let Some(Ok(p)) = &f.preview {
        if has(f, "total") && !f.total_edited {
            f.total = p.at("investment").str("amount").to_owned();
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
                    json!({"account": f.account, "security": f.security.trim(), "as_of": f.date.trim()}),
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

fn labelled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(label);
    add(ui);
    ui.end_row();
}

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.inv.form.take() else {
        return;
    };
    refresh_preview(app, &mut f);
    let symbols: Vec<String> = app
        .test_invoke("security.list", json!({}))
        .map(|v| {
            v.as_array()
                .map(|a| a.iter().map(|s| s.str("symbol").to_owned()).collect())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let title = format!(
        "{} {}",
        if f.editing.is_some() { "Edit" } else { "New" },
        label_of(&ACTIONS, f.action).to_lowercase()
    );
    let mut save = false;
    let mut cancel = false;
    let mut delete = false;
    let mut void = false;
    let mut create_security = false;
    let max_h = crate::layout::remaining(ui.ctx().content_rect().height(), 160.0, 200.0);
    let preview_ok = matches!(f.preview, Some(Ok(_)));
    egui::Modal::new(Id::unique("inv-action-form")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading(title);
        egui::ScrollArea::vertical()
            .id_salt("inv-form-scroll")
            .max_height(max_h)
            .show(ui, |ui| {
                egui::Grid::new("inv-form-grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        labelled(ui, "Date", |ui| {
                            widgets::field(ui, "Action date", &mut f.date, 110.0);
                        });
                        labelled(ui, "Security", |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    widgets::field(ui, "Action security", &mut f.security, 140.0);
                                    if ui.small_button("New security…").clicked() {
                                        f.new_security = Some([f.security.clone(), String::new()]);
                                    }
                                });
                                let typed = f.security.trim().to_ascii_uppercase();
                                if !symbols.contains(&typed) {
                                    ui.horizontal_wrapped(|ui| {
                                        for s in
                                            symbols.iter().filter(|s| s.starts_with(&typed)).take(8)
                                        {
                                            if ui.small_button(s).clicked() {
                                                f.security = s.clone();
                                            }
                                        }
                                    });
                                }
                                if let Some(ns) = &mut f.new_security {
                                    ui.horizontal(|ui| {
                                        widgets::field(ui, "New symbol", &mut ns[0], 80.0);
                                        widgets::field(ui, "New security name", &mut ns[1], 160.0);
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
                        if has(&f, "quantity") {
                            labelled(ui, "Shares", |ui| {
                                widgets::field(ui, "Action quantity", &mut f.quantity, 110.0);
                            });
                        }
                        if has(&f, "price") {
                            labelled(ui, "Price", |ui| {
                                widgets::field(ui, "Action price", &mut f.price, 110.0);
                            });
                        }
                        if has(&f, "commission") {
                            labelled(ui, "Commission", |ui| {
                                widgets::field(ui, "Action commission", &mut f.commission, 110.0);
                            });
                        }
                        if has(&f, "kind") {
                            labelled(ui, "Kind", |ui| {
                                let items: Vec<&str> = KINDS.iter().map(|k| k.1).collect();
                                combo(ui, "Dividend kind", &mut f.kind, &items);
                            });
                        }
                        if has(&f, "amount") {
                            labelled(ui, "Amount", |ui| {
                                widgets::field(ui, "Action amount", &mut f.total, 110.0);
                            });
                        }
                        if has(&f, "ratio") {
                            labelled(ui, "New shares", |ui| {
                                widgets::field(ui, "Ratio new", &mut f.ratio_new, 60.0);
                            });
                            labelled(ui, "For old shares", |ui| {
                                widgets::field(ui, "Ratio old", &mut f.ratio_old, 60.0);
                            });
                        }
                        if has(&f, "total") {
                            labelled(ui, "Total", |ui| {
                                let r = widgets::field(ui, "Action total", &mut f.total, 110.0)
                                    .on_hover_text("Overwrite to match the broker's statement");
                                if r.changed() {
                                    f.total_edited = !f.total.trim().is_empty();
                                }
                            });
                        }
                    });
                if f.action == "shares_in" {
                    ui.label("Lots received");
                    let n = f.lots_in.len();
                    for (i, l) in f.lots_in.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            widgets::field(ui, &format!("Lot {} acquired", i + 1), &mut l[0], 96.0);
                            widgets::field(ui, &format!("Lot {} shares", i + 1), &mut l[1], 80.0);
                            widgets::field(ui, &format!("Lot {} basis", i + 1), &mut l[2], 90.0);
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
        if let Some(Err(e)) = &f.preview {
            widgets::error_text(ui, e);
        }
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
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
                if ui
                    .add_enabled(preview_ok, crate::theme::primary("Save"))
                    .clicked()
                {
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
                Err(e) => f.error = Some(e.display()),
            }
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
            f.error = Some(e.display());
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
        .and_then(|p| p.as_ref().ok())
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
        }
    });
    if f.choose {
        egui::Grid::new("inv-lot-choice")
            .num_columns(4)
            .show(ui, |ui| {
                for t in ["Acquired", "Shares", "Basis", "Shares to sell"] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for r in f.lot_rows.iter_mut() {
                    ui.label(&r.1);
                    ui.label(&r.2);
                    ui.label(fmt::group(&r.3));
                    widgets::field(ui, &format!("Sell from lot {}", r.1), &mut r.4, 80.0);
                    ui.end_row();
                }
            });
    }
    let Some(Ok(p)) = &f.preview else {
        return;
    };
    let d = p.at("disposal");
    if d.is_null() {
        return;
    }
    egui::Grid::new("inv-lot-preview")
        .num_columns(5)
        .show(ui, |ui| {
            for t in ["Acquired", "Shares", "Basis", "Term", "Gain"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for portion in d.list("portions") {
                ui.label(portion.str("acquired"));
                ui.label(portion.str("quantity"));
                ui.label(fmt::group(portion.str("basis")));
                ui.label(if portion.str("term") == "long" {
                    "Long-term"
                } else {
                    "Short-term"
                });
                ui.label(fmt::group(portion.str("gain")));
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
    }
}

fn lots_dialog(app: &mut App, ui: &mut Ui) {
    let Some((account, symbol)) = app.inv.lots_modal.clone() else {
        return;
    };
    let as_of = app.inv.as_of.trim().to_owned();
    let data = app.read(
        "inv.lots",
        json!({"account": account, "security": symbol, "as_of": as_of}),
    );
    let mut close = false;
    egui::Modal::new(Id::unique("inv-lots")).show(ui.ctx(), |ui| {
        ui.heading(format!("Lots of {symbol}"));
        if let Some(d) = &data {
            egui::Grid::new("inv-lots-grid")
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
                        ui.label(l.str("quantity"));
                        ui.label(fmt::group(l.str("basis")));
                        ui.label(fmt::group(l.str("basis_per_share")));
                        ui.label(if l.str("term") == "long" {
                            "Long-term"
                        } else {
                            "Short-term"
                        });
                        ui.label(fmt::group(l.str("unrealized_gain")));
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
        super::home::home(app, ui);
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
            let today = app.today();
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
    });
    ui.separator();
    let cols = sec_cols();
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    for s in &list {
        let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::click());
        let id = s.str("id").to_owned();
        if app.inv.selected_security.as_deref() == Some(id.as_str()) {
            ui.painter()
                .rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
        }
        let cell = |k| widgets::cell_of(rect, &spans, k);
        widgets::text_cell(ui, cell(0), Align::Left, s.str("symbol"), "");
        widgets::text_cell(ui, cell(1), Align::Left, s.str("name"), s.str("name"));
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
                latest.str("date")
            )
        };
        widgets::text_cell(ui, cell(4), Align::Right, lp.as_str(), "");
        widgets::text_cell(ui, cell(5), Align::Right, s.str("shares"), "");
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
                        ui.label(format!("{}  {}", p.str("date"), fmt::group(p.str("price"))));
                    }
                });
        }
    }
    security_form(app, ui);
    prices_dialog(app, ui);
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
                    widgets::field(ui, &format!("Price date {sym}"), date, 100.0);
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
                json!({"security": sym, "date": date.trim(), "price": price.trim().replace(',', "")}),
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
