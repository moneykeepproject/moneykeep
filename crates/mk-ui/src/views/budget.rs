//! Budget: month or year view of the default (or chosen) budget against actuals.
//! Shown only while the `budgets` module is on.

use std::collections::HashMap;

use egui::{Id, Key, RichText, Sense, Ui};
use serde_json::{Value, json};

use super::App;
use super::widgets::{self, Json};
use crate::fmt;
use crate::layout::{Align, Col};

#[derive(Debug, Default)]
pub(crate) struct BudgetState {
    /// Month shown, YYYY-MM (empty: the current month).
    pub month: String,
    pub year_view: bool,
    /// Budget chosen in the picker (empty: the default).
    pub budget: String,
    /// Budget cell text while being edited, by account id.
    pub edits: HashMap<String, String>,
    pub suggest: Option<SuggestForm>,
    pub error: Option<String>,
    /// (generation, budget, year) → monthly reports, for the year view.
    year_cache: Option<(u64, String, i32, Vec<Value>)>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SuggestForm {
    pub months: usize,
    pub last: bool,
    /// (account id, full name, include, amount)
    pub rows: Vec<(String, String, bool, String)>,
    pub key: String,
    pub error: Option<String>,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn parse_month(m: &str) -> Option<(i32, u8)> {
    let (y, mo) = m.split_once('-')?;
    Some((y.parse().ok()?, mo.parse().ok()?))
}

fn month_text(y: i32, m: u8) -> String {
    format!("{y:04}-{m:02}")
}

fn shift(m: &str, n: i64) -> String {
    parse_month(m)
        .and_then(|(y, mo)| mk_core::Date::shift_month(y, mo, n))
        .map(|(y, mo)| month_text(y, mo))
        .unwrap_or_else(|| m.to_owned())
}

fn title(m: &str) -> String {
    match parse_month(m) {
        Some((y, mo)) => format!(
            "{} {y}",
            MONTHS
                .get(usize::from(mo).wrapping_sub(1))
                .copied()
                .unwrap_or("")
        ),
        None => m.to_owned(),
    }
}

fn current_month(app: &App) -> String {
    app.today().get(..7).unwrap_or("").to_owned()
}

fn budget_arg(app: &App) -> Value {
    if app.budget.budget.is_empty() {
        Value::Null
    } else {
        json!(app.budget.budget)
    }
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    if app.budget.month.is_empty() {
        app.budget.month = current_month(app);
    }
    let budgets = app
        .read("budget.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    ui.heading("Budget");
    if budgets.is_empty() {
        no_budget(app, ui);
        suggest_dialog(app, ui);
        return;
    }
    controls(app, ui, &budgets);
    if let Some(e) = app.budget.error.clone() {
        widgets::error_text(ui, &e);
    }
    ui.separator();
    if app.budget.year_view {
        year(app, ui);
    } else {
        month(app, ui);
    }
    suggest_dialog(app, ui);
}

fn no_budget(app: &mut App, ui: &mut Ui) {
    ui.label(
        "A budget sets how much you plan to spend and expect to earn in each category every \
         month, then shows what actually happened.",
    );
    ui.horizontal(|ui| {
        if ui
            .add(crate::theme::primary("Start from my spending"))
            .clicked()
            && create_default(app)
        {
            app.budget.suggest = Some(SuggestForm {
                months: 1,
                ..SuggestForm::default()
            });
        }
        if ui.button("Start empty").clicked() {
            create_default(app);
        }
    });
    if let Some(e) = app.budget.error.clone() {
        widgets::error_text(ui, &e);
    }
}

fn create_default(app: &mut App) -> bool {
    let month = current_month(app);
    match app.run(
        "budget.create",
        json!({"name": "Budget", "start_month": month}),
    ) {
        Ok(_) => {
            app.budget.error = None;
            true
        }
        Err(e) => {
            app.budget.error = Some(e.display());
            false
        }
    }
}

fn controls(app: &mut App, ui: &mut Ui, budgets: &[Value]) {
    ui.horizontal(|ui| {
        if ui
            .button("‹")
            .on_hover_text("Previous")
            .accessible_name("Previous month")
            .clicked()
        {
            app.budget.month = shift(
                &app.budget.month,
                if app.budget.year_view { -12 } else { -1 },
            );
        }
        let label = if app.budget.year_view {
            app.budget.month.get(..4).unwrap_or("").to_owned()
        } else {
            title(&app.budget.month)
        };
        ui.label(RichText::new(label).strong());
        if ui
            .button("›")
            .on_hover_text("Next")
            .accessible_name("Next month")
            .clicked()
        {
            app.budget.month = shift(&app.budget.month, if app.budget.year_view { 12 } else { 1 });
        }
        if ui.button("This month").clicked() {
            app.budget.month = current_month(app);
        }
        ui.separator();
        for (label, year) in [("Month", false), ("Year", true)] {
            let selected = app.budget.year_view == year;
            let resp = ui.selectable_label(selected, label);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
            if resp.clicked() {
                app.budget.year_view = year;
            }
        }
        if budgets.len() > 1 {
            ui.separator();
            let shown = if app.budget.budget.is_empty() {
                budgets
                    .iter()
                    .find(|b| b.at("default").as_bool() == Some(true))
                    .map(|b| b.str("name").to_owned())
                    .unwrap_or_default()
            } else {
                app.budget.budget.clone()
            };
            egui::ComboBox::from_id_salt("budget-picker")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for b in budgets {
                        if ui.selectable_label(false, b.str("name")).clicked() {
                            app.budget.budget = b.str("name").to_owned();
                        }
                    }
                })
                .response
                .accessible_name("Budget");
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Fill from history…").clicked() {
            app.budget.suggest = Some(SuggestForm {
                months: 1,
                ..SuggestForm::default()
            });
        }
        add_category(app, ui);
    });
}

fn add_category(app: &mut App, ui: &mut Ui) {
    let accounts = app
        .read("account.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let lined: Vec<String> = app
        .read("budget.get", json!({"budget": budget_arg(app)}))
        .map(|b| {
            b.list("lines")
                .iter()
                .map(|l| l.str("account").to_owned())
                .collect()
        })
        .unwrap_or_default();
    let mut chosen = None;
    egui::ComboBox::from_id_salt("add-category")
        .selected_text("Add category…")
        .width(180.0)
        .show_ui(ui, |ui| {
            for a in accounts.iter().filter(|a| {
                matches!(a.str("type"), "income" | "expense")
                    && !lined.iter().any(|l| l == a.str("id"))
            }) {
                if ui.selectable_label(false, a.str("full_name")).clicked() {
                    chosen = Some(a.str("id").to_owned());
                }
            }
        })
        .response
        .accessible_name("Add category…");
    if let Some(id) = chosen {
        let args = json!({"budget": budget_arg(app), "account": id, "amount": "0"});
        if let Err(e) = app.run("budget.set_line", args) {
            app.budget.error = Some(e.display());
        }
    }
}

// ----- month view ------------------------------------------------------------------

const ROW_H: f32 = 28.0;
const GAP: f32 = 6.0;

fn cols(actual: &'static str) -> [Col; 5] {
    [
        Col::flex("Category", 120.0, 3.0),
        Col::fixed("Budget", 110.0, Align::Right),
        Col::fixed(actual, 110.0, Align::Right),
        Col::fixed("Remaining", 110.0, Align::Right),
        Col::flex("Progress", 90.0, 2.0),
    ]
}

fn month(app: &mut App, ui: &mut Ui) {
    let args = json!({"budget": budget_arg(app), "month": app.budget.month});
    let Some(r) = app.read("budget.report", args) else {
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("budget-month")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (key, heading, actual) in [
                ("income", "Income", "Received"),
                ("expenses", "Expenses", "Spent"),
            ] {
                let cols = cols(actual);
                let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
                ui.add_space(6.0);
                ui.label(RichText::new(heading).strong());
                widgets::header_row(ui, &cols, &spans);
                let section = r.at(key);
                for row in section.list("rows") {
                    line_row(app, ui, row, &spans, key == "income");
                }
                totals_row(
                    ui,
                    &format!("Total {}", heading.to_lowercase()),
                    section.at("totals"),
                    &spans,
                );
            }
            let cols = cols("Spent");
            let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
            let net = r.at("net");
            let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
            let cell = |k| widgets::cell_of(rect, &spans, k);
            widgets::text_cell(
                ui,
                cell(0),
                Align::Left,
                RichText::new("Net").strong(),
                "Income minus expenses",
            );
            amount_cell(ui, cell(1), net.str("budget"), true);
            amount_cell(ui, cell(2), net.str("actual"), true);
            not_in_budget(app, ui, &r);
        });
}

fn amount_cell(ui: &mut Ui, rect: egui::Rect, amount: &str, strong: bool) -> egui::Response {
    let mut t = RichText::new(fmt::group(amount)).monospace();
    if strong {
        t = t.strong();
    }
    crate::layout::put(ui, rect, Align::Right, |ui| {
        ui.add(egui::Label::new(t).truncate())
    })
}

fn totals_row(ui: &mut Ui, label: &str, t: &Value, spans: &[(f32, f32)]) {
    let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
    let cell = |k| widgets::cell_of(rect, spans, k);
    widgets::text_cell(ui, cell(0), Align::Left, RichText::new(label).strong(), "");
    amount_cell(ui, cell(1), t.str("budget"), true);
    amount_cell(ui, cell(2), t.str("actual"), true);
    amount_cell(ui, cell(3), t.str("remaining"), true);
}

fn line_row(app: &mut App, ui: &mut Ui, row: &Value, spans: &[(f32, f32)], income: bool) {
    let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::click());
    let cell = |k| widgets::cell_of(rect, spans, k);
    let acc = row.at("account");
    let id = acc.str("id").to_owned();
    let full = acc.str("full_name").to_owned();
    let name = full.rsplit(':').next().unwrap_or(&full).to_owned();
    let depth = acc.at("depth").as_u64().unwrap_or(0);
    // Category, indented by tree depth.
    let cat = cell(0);
    let rollover = row.at("rollover").as_bool() == Some(true);
    crate::layout::put(ui, cat, Align::Left, |ui| {
        ui.add_space(crate::layout::indent(depth, 14.0));
        let r = ui
            .add(egui::Label::new(name.as_str()).truncate())
            .on_hover_text(&full);
        if rollover {
            ui.label(widgets::secondary(ui, "incl. carried"))
                .on_hover_text(format!(
                    "Carried from earlier months: {}",
                    fmt::group(row.str("carried"))
                ));
        }
        r
    });
    // Budget: editable.
    budget_cell(app, ui, cell(1), row, &id, &full);
    amount_cell(ui, cell(2), row.str("actual"), false);
    // Remaining, with "incl. carried" for rollover lines.
    let remaining = row.str("remaining");
    let rem_resp = crate::layout::put(ui, cell(3), Align::Right, |ui| {
        let mut t = RichText::new(fmt::group(remaining)).monospace();
        if remaining.starts_with('-') && !income {
            t = t.color(crate::theme::decrease_color(ui.visuals().dark_mode));
        }
        ui.add(egui::Label::new(t).truncate())
    });
    if rollover {
        rem_resp.on_hover_text(format!("incl. carried {}", fmt::group(row.str("carried"))));
    }
    progress(ui, cell(4), row, income);
    let pct = row.str("percent");
    widgets::a11y_note(
        ui,
        &format!(
            "{full}: budget {}, {} {}, remaining {}{}{}",
            fmt::group(row.str("budget")),
            if income { "received" } else { "spent" },
            fmt::group(row.str("actual")),
            fmt::group(remaining),
            if pct.is_empty() {
                String::new()
            } else {
                format!(", {pct}%")
            },
            if row.at("rollover").as_bool() == Some(true) {
                ", incl. carried"
            } else {
                ""
            },
        ),
    );
    resp.context_menu(|ui| {
        if ui.button("Use this amount every month").clicked() {
            let args = json!({"budget": budget_arg(app), "account": id, "amount": row.str("month_amount"), "overrides": {}});
            if let Err(e) = app.run("budget.set_line", args) {
                app.budget.error = Some(e.display());
            }
            ui.close();
        }
        let roll = row.at("rollover").as_bool() == Some(true);
        let label = if roll { "Stop rolling over" } else { "Roll over unspent" };
        if ui.button(label).clicked() {
            let args = json!({"budget": budget_arg(app), "account": id, "amount": row.str("default_amount"), "rollover": !roll});
            if let Err(e) = app.run("budget.set_line", args) {
                app.budget.error = Some(e.display());
            }
            ui.close();
        }
        if ui.button("Remove from budget").clicked() {
            let args = json!({"budget": budget_arg(app), "account": id});
            if let Err(e) = app.run("budget.remove_line", args) {
                app.budget.error = Some(e.display());
            }
            ui.close();
        }
    });
}

fn budget_cell(app: &mut App, ui: &mut Ui, rect: egui::Rect, row: &Value, id: &str, full: &str) {
    let month_amount = row.str("month_amount").to_owned();
    let default_amount = row.str("default_amount").to_owned();
    let edit_id = Id::unique(("budget-cell", id));
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let mut text = if focused {
        app.budget
            .edits
            .get(id)
            .cloned()
            .unwrap_or_else(|| month_amount.clone())
    } else {
        month_amount.clone()
    };
    let resp = crate::layout::put(ui, rect, Align::Right, |ui| {
        ui.add(
            egui::TextEdit::singleline(&mut text)
                .id(edit_id)
                .align(egui::Align2::RIGHT_CENTER)
                .desired_width(rect.width())
                .font(egui::TextStyle::Monospace),
        )
        .accessible_name(format!("Budget for {full}"))
    });
    if resp.has_focus() || resp.lost_focus() {
        app.budget.edits.insert(id.to_owned(), text.clone());
    }
    if resp.lost_focus() {
        app.budget.edits.remove(id);
        let (enter, tab) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Tab)));
        let amount = text.trim().replace(',', "");
        if (enter || tab) && amount != month_amount && !amount.is_empty() {
            // A month that already differs from the line's default gets its own
            // amount; otherwise the default changes.
            let args = if month_amount != default_amount {
                json!({"budget": budget_arg(app), "account": id, "month": app.budget.month, "amount": amount})
            } else {
                json!({"budget": budget_arg(app), "account": id, "amount": amount})
            };
            let cmd = if month_amount != default_amount {
                "budget.set_month"
            } else {
                "budget.set_line"
            };
            match app.run(cmd, args) {
                Ok(_) => app.budget.error = None,
                Err(e) => app.budget.error = Some(e.display()),
            }
        }
    }
}

/// A progress bar of actual ÷ available; over 100 % in the muted red with the
/// overspent amount. Remaining always shows the sign, so colour is never alone.
fn progress(ui: &mut Ui, rect: egui::Rect, row: &Value, income: bool) {
    let available: mk_core::Decimal = row.str("available").parse().unwrap_or_default();
    let actual: mk_core::Decimal = row.str("actual").parse().unwrap_or_default();
    let fraction = crate::layout::fraction(actual, available);
    let over = !income && actual > available && !available.is_zero();
    let bar = rect.shrink2(egui::vec2(2.0, 8.0));
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(bar, 3.0, visuals.text_edit_bg_color());
    let fill = if over {
        crate::theme::decrease_color(visuals.dark_mode)
    } else {
        crate::theme::accent(visuals.dark_mode)
    };
    painter.rect_filled(crate::layout::bar_part(bar, fraction), 3.0, fill);
    let pct = row.str("percent");
    let tip = if over {
        format!(
            "{pct}% — overspent by {}",
            fmt::group(row.str("remaining").trim_start_matches('-'))
        )
    } else if pct.is_empty() {
        "No budget this month".to_owned()
    } else {
        format!("{pct}%")
    };
    let resp = ui.interact(
        rect,
        Id::unique(("progress", row.at("account").str("id"))),
        Sense::hover(),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::ProgressIndicator,
            true,
            format!("Progress {} {tip}", row.at("account").str("full_name")),
        )
    });
    resp.on_hover_text(tip);
}

fn not_in_budget(app: &mut App, ui: &mut Ui, r: &Value) {
    let rows = r.list("unbudgeted").to_vec();
    if rows.is_empty() {
        return;
    }
    ui.add_space(10.0);
    ui.label(RichText::new("Not in budget").strong());
    let cols = [
        Col::flex("Category", 120.0, 3.0),
        Col::fixed("Actual", 110.0, Align::Right),
        Col::fixed("", 110.0, Align::Center),
    ];
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    for row in rows {
        let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
        let cell = |k| widgets::cell_of(rect, &spans, k);
        let full = row.str("full_name").to_owned();
        widgets::text_cell(ui, cell(0), Align::Left, full.as_str(), &full);
        amount_cell(ui, cell(1), row.str("actual"), false);
        let add = crate::layout::put(ui, cell(2), Align::Center, |ui| {
            ui.small_button("Add")
                .accessible_name(format!("Add {full} to budget"))
        });
        if add.clicked() {
            let today = app.today();
            let amount = app
                .read(
                    "budget.suggest",
                    json!({"budget": budget_arg(app), "accounts": [row.str("account")], "today": today}),
                )
                .and_then(|s| s.list("lines").first().map(|l| l.str("amount").to_owned()))
                .unwrap_or_else(|| "0".into());
            let args =
                json!({"budget": budget_arg(app), "account": row.str("account"), "amount": amount});
            if let Err(e) = app.run("budget.set_line", args) {
                app.budget.error = Some(e.display());
            }
        }
    }
}

// ----- year view -------------------------------------------------------------------

fn year(app: &mut App, ui: &mut Ui) {
    let year: i32 = app
        .budget
        .month
        .get(..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or(2026);
    let budget = app.budget.budget.clone();
    let fresh = app
        .budget
        .year_cache
        .as_ref()
        .is_some_and(|(g, b, y, _)| *g == app.generation && *b == budget && *y == year);
    if !fresh {
        let mut reports = Vec::new();
        for m in 1..=12u8 {
            let args = json!({"budget": budget_arg(app), "month": month_text(year, m)});
            reports.push(app.read("budget.report", args).unwrap_or(Value::Null));
        }
        app.budget.year_cache = Some((app.generation, budget, year, reports));
    }
    let Some((_, _, _, reports)) = app.budget.year_cache.clone() else {
        return;
    };
    // Rows from the first month's report (lines are the same every month).
    let mut lines: Vec<(String, String, u64)> = Vec::new();
    if let Some(first) = reports.first() {
        for key in ["income", "expenses"] {
            for r in first.at(key).list("rows") {
                let a = r.at("account");
                lines.push((
                    a.str("id").to_owned(),
                    a.str("full_name").to_owned(),
                    a.at("depth").as_u64().unwrap_or(0),
                ));
            }
        }
    }
    let cell = |report: &Value, id: &str| -> String {
        for key in ["income", "expenses"] {
            if let Some(r) = report
                .at(key)
                .list("rows")
                .iter()
                .find(|r| r.at("account").str("id") == id)
            {
                // Zeros show as "–" (dimmed when the whole cell is zero).
                let part = |a: &str| {
                    if a.parse::<mk_core::Decimal>().is_ok_and(|d| d.is_zero()) {
                        "–".to_owned()
                    } else {
                        fmt::group(a)
                    }
                };
                return format!("{} / {}", part(r.str("actual")), part(r.str("budget")));
            }
        }
        String::new()
    };
    ui.label(widgets::secondary(ui, "Each month shows actual / budget."));
    // Category stays on the left; the months scroll sideways (only here).
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(180.0);
            ui.add_sized(
                [180.0, 22.0],
                egui::Label::new(RichText::new("Category").strong()),
            );
            for (_, full, depth) in &lines {
                ui.horizontal(|ui| {
                    ui.set_height(ROW_H);
                    ui.add_space(crate::layout::indent(*depth, 14.0));
                    let name = full.rsplit(':').next().unwrap_or(full);
                    ui.add(egui::Label::new(name).truncate())
                        .on_hover_text(full);
                });
            }
        });
        egui::ScrollArea::horizontal()
            .id_salt("budget-year")
            .show(ui, |ui| {
                egui::Grid::new("budget-year-grid")
                    .min_col_width(130.0)
                    .min_row_height(ROW_H)
                    .show(ui, |ui| {
                        for m in SHORT {
                            ui.label(RichText::new(m).strong());
                        }
                        ui.end_row();
                        for (id, _, _) in &lines {
                            for r in &reports {
                                let text = cell(r, id);
                                let mut t = RichText::new(&text).monospace();
                                if text == "– / –" {
                                    t = RichText::new("–").monospace().color(widgets::muted(ui));
                                }
                                ui.label(t);
                            }
                            ui.end_row();
                        }
                    });
            });
    });
}

// ----- fill from history -----------------------------------------------------------

const RANGES: [(usize, &str); 3] = [
    (3, "Last 3 months"),
    (6, "Last 6 months"),
    (12, "Last 12 months"),
];

fn suggest_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.budget.suggest.take() else {
        return;
    };
    let current = current_month(app);
    let months = RANGES.get(f.months).map_or(6, |r| r.0);
    let to = shift(&current, -1);
    let from = shift(&to, 1 - i64::try_from(months).unwrap_or(6));
    let key = format!("{from}|{to}|{}|{}", f.last, app.generation);
    if f.key != key {
        f.key = key;
        let args = json!({
            "budget": budget_arg(app), "from_month": from, "to_month": to,
            "method": if f.last { "last" } else { "average" },
        });
        f.rows = app
            .read("budget.suggest", args)
            .map(|s| {
                s.list("lines")
                    .iter()
                    .map(|l| {
                        (
                            l.str("account").to_owned(),
                            l.str("full_name").to_owned(),
                            true,
                            l.str("amount").to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    let mut apply = false;
    let mut cancel = false;
    egui::Modal::new(Id::unique("budget-suggest")).show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        ui.heading("Fill from history");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("suggest-range")
                .selected_text(RANGES.get(f.months).map_or("", |r| r.1))
                .show_ui(ui, |ui| {
                    for (i, (_, label)) in RANGES.iter().enumerate() {
                        ui.selectable_value(&mut f.months, i, *label);
                    }
                })
                .response
                .accessible_name("Range");
            ui.radio_value(&mut f.last, false, "Average");
            ui.radio_value(&mut f.last, true, "Last month");
        });
        if f.rows.is_empty() {
            ui.label("No spending or income in that range.");
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                egui::Grid::new("suggest-grid")
                    .num_columns(3)
                    .show(ui, |ui| {
                        for (_, name, on, amount) in &mut f.rows {
                            ui.checkbox(on, "").widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::CheckBox,
                                    true,
                                    *on,
                                    format!("Include {name}"),
                                )
                            });
                            ui.label(name.as_str());
                            ui.add(
                                egui::TextEdit::singleline(amount)
                                    .desired_width(90.0)
                                    .align(egui::Align2::RIGHT_CENTER),
                            )
                            .accessible_name(format!("Amount for {name}"));
                            ui.end_row();
                        }
                    });
            });
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Apply")).clicked() {
                apply = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if apply {
        let lines: Vec<Value> = f
            .rows
            .iter()
            .filter(|r| r.2)
            .map(|r| json!({"account": r.0, "amount": r.3.trim().replace(',', "")}))
            .collect();
        match app.run(
            "budget.apply_suggestion",
            json!({"budget": budget_arg(app), "lines": lines}),
        ) {
            Ok(_) => {
                app.notify("Budget filled from history");
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.budget.suggest = Some(f);
}
