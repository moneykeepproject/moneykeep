//! Scheduled: upcoming occurrences (Overdue / Due soon / Later this month), all
//! schedules, and the one schedule form (new, edit, "Repeat this…").

use egui::{Id, RichText, Sense, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, MessageAction};
use crate::fmt;
use crate::layout::{Align, Col};

#[derive(Debug, Default)]
pub(crate) struct ScheduledState {
    pub all: bool,
    pub form: Option<ScheduleForm>,
    pub estimate: Option<EstimateForm>,
    pub confirm_delete: Option<(String, String)>,
    pub error: Option<String>,
    /// (generation|today, rows) for Home's Coming up.
    pub coming: Option<(String, Vec<Value>)>,
}

/// The Repeats choices, in order.
pub(crate) const REPEATS: [&str; 8] = [
    "Once",
    "Every week",
    "Every 2 weeks",
    "Twice a month",
    "Every month",
    "Every 3 months",
    "Every year",
    "Custom…",
];

const FREQUENCIES: [(&str, &str); 5] = [
    ("daily", "Daily"),
    ("weekly", "Weekly"),
    ("semi_monthly", "Twice a month"),
    ("monthly", "Monthly"),
    ("yearly", "Yearly"),
];

const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

const WEEKS: [&str; 5] = ["1", "2", "3", "4", "last"];

const ENDS: [&str; 3] = ["Never", "After N times", "On date"];

const WEEKEND: [(&str, &str); 3] = [
    ("none", "None"),
    ("before", "Friday before"),
    ("after", "Monday after"),
];

#[derive(Debug, Clone, Default)]
pub(crate) struct ScheduleForm {
    /// Schedule being edited.
    pub editing: Option<String>,
    /// Transaction being repeated ("Repeat this…").
    pub from_txn: Option<String>,
    pub name: String,
    pub payee: String,
    pub account: String,
    pub category: String,
    pub amount: String,
    /// Money goes out of the account (Spent / Charge / Increase / Decrease).
    pub out: bool,
    pub memo: String,
    /// Class / location / fund of the category split (revision 16).
    pub tags: super::tags::Tags,
    /// Original splits of a template with more than two splits (kept as they are).
    pub multi: Option<Vec<Value>>,
    pub repeats: usize,
    pub frequency: usize,
    pub interval: String,
    pub day: String,
    pub by_weekday: bool,
    pub weekday: usize,
    pub week: usize,
    pub day2: String,
    pub start: String,
    pub end_kind: usize,
    pub end_after: String,
    pub end_on: String,
    pub weekend: usize,
    pub estimate: bool,
    pub auto: bool,
    pub remind: String,
    pub error: Option<String>,
    /// (arguments, summary, next due dates) of the last preview.
    pub preview: Option<(String, String, Vec<String>)>,
    pub payee_sugg: Vec<Value>,
    pub payee_query: String,
    /// The form as first filled (to tell whether "Repeat this…" was changed).
    pub original: Option<Box<ScheduleForm>>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct EstimateForm {
    pub schedule: String,
    pub nominal: String,
    pub payee: String,
    pub date: String,
    pub amount: String,
    pub memo: String,
    pub splits: Vec<Value>,
    pub error: Option<String>,
    pub focused: bool,
}

// ----- view ------------------------------------------------------------------------

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.heading("Scheduled");
        ui.separator();
        for (label, all) in [("Upcoming", false), ("All schedules", true)] {
            let selected = app.scheduled.all == all;
            let resp = ui.selectable_label(selected, label);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
            if resp.clicked() {
                app.scheduled.all = all;
            }
        }
        ui.separator();
        if ui.add(crate::theme::primary("New schedule…")).clicked() {
            app.scheduled.form = Some(new_form(app));
        }
    });
    if let Some(e) = app.scheduled.error.clone() {
        widgets::error_text(ui, &e);
    }
    ui.separator();
    if app.scheduled.all {
        all_schedules(app, ui);
    } else {
        upcoming(app, ui);
    }
}

const ROW_H: f32 = 28.0;
const GAP: f32 = 6.0;

const UPCOMING_COLS: [Col; 7] = [
    Col::fixed("Due", 92.0, Align::Left),
    Col::flex("Payee", 70.0, 3.0),
    Col::flex("Account", 60.0, 2.0),
    Col::flex("Category", 60.0, 2.0),
    Col::fixed("Amount", 110.0, Align::Right),
    Col::fixed("Repeats", 110.0, Align::Left),
    Col::fixed("Actions", 168.0, Align::Center),
];

/// Repeats gets priority over Payee, Account and Category: it is as wide as its
/// longest summary (within limits), and the other text columns shrink first.
fn with_repeats_width<const N: usize>(ui: &Ui, cols: &[Col; N], summaries: &[&str]) -> [Col; N] {
    let widest = summaries
        .iter()
        .map(|t| crate::layout::text_width(ui, t, 12.0))
        .fold(110.0, f32::max)
        .min(300.0);
    // Repeats has priority only until the other text columns reach their minimum
    // (8 characters, header readable); then it truncates (full text in the tooltip).
    let width = crate::layout::leftover(
        ui,
        cols,
        "Repeats",
        ui.available_width(),
        GAP,
        widest,
        crate::layout::text_floor(ui, "Repeats"),
    );
    let mut out = *cols;
    for c in &mut out {
        if c.title == "Repeats" {
            *c = Col::fixed("Repeats", width, Align::Left);
        }
    }
    out
}

fn shift_days(date: &str, days: i32) -> String {
    date.parse::<mc_core::Date>()
        .ok()
        .and_then(|d| d.add_days(days))
        .map(|d| d.to_string())
        .unwrap_or_default()
}

/// Occurrences from `schedule.upcoming` for the Scheduled view and Home.
pub(crate) fn upcoming_rows(app: &mut App) -> Vec<Value> {
    let today = app.today();
    let to = shift_days(&today, 30);
    app.read("schedule.upcoming", json!({"today": today, "to": to}))
        .map(|v| v.list("occurrences").to_vec())
        .unwrap_or_default()
}

/// The next five pending occurrences that are not overdue, however far ahead
/// (Home's Coming up). Looks up to two years ahead; cached per book change.
pub(crate) fn coming_up(app: &mut App) -> Vec<Value> {
    let today = app.today();
    let key = format!("{}|{today}", app.generation);
    if let Some((k, rows)) = &app.scheduled.coming {
        if *k == key {
            return rows.clone();
        }
    }
    let to = shift_days(&today, 731);
    let rows: Vec<Value> = app
        .read("schedule.upcoming", json!({"today": today, "to": to}))
        .map(|v| v.list("occurrences").to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter(|o| o.str("when") != "overdue")
        .take(5)
        .collect();
    app.scheduled.coming = Some((key, rows.clone()));
    rows
}

fn amount_text(o: &Value) -> String {
    let amount = fmt::group(o.at("money").str("amount"));
    let amount = if amount.is_empty() {
        fmt::group(o.str("amount"))
    } else {
        amount
    };
    if o.str("amount_kind") == "estimate" {
        format!("about {amount}")
    } else {
        amount
    }
}

fn upcoming(app: &mut App, ui: &mut Ui) {
    let rows = upcoming_rows(app);
    if rows.is_empty() {
        ui.label("Nothing is scheduled in the next 30 days.");
        return;
    }
    let summaries: Vec<&str> = rows.iter().map(|r| r.str("summary")).collect();
    let mut base = UPCOMING_COLS;
    widgets::fit_date_cols(ui, &mut base);
    let cols = with_repeats_width(ui, &base, &summaries);
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    let soon_days: Vec<u64> = rows
        .iter()
        .filter(|r| r.str("when") == "due_soon")
        .filter_map(|r| r.at("remind_days").as_u64())
        .collect();
    let soon_title = match soon_days.first() {
        Some(n) if soon_days.iter().all(|x| x == n) => format!("Due in the next {n} days"),
        _ => "Due soon".to_owned(),
    };
    egui::ScrollArea::vertical()
        .id_salt("upcoming")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (when, title) in [
                ("overdue", "Overdue".to_owned()),
                ("due_soon", soon_title),
                ("later", "Later this month".to_owned()),
            ] {
                let group: Vec<&Value> = rows.iter().filter(|r| r.str("when") == when).collect();
                if group.is_empty() {
                    continue;
                }
                ui.add_space(4.0);
                ui.label(RichText::new(title).strong());
                for o in group {
                    upcoming_row(app, ui, o, &spans);
                }
            }
        });
}

fn upcoming_row(app: &mut App, ui: &mut Ui, o: &Value, spans: &[(f32, f32)]) {
    let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
    let cell = |k| widgets::cell_of(rect, spans, k);
    let payee = if o.str("payee").is_empty() {
        o.str("name")
    } else {
        o.str("payee")
    };
    let money = o.at("money");
    let account = money.at("account").str("full_name");
    let category = money.str("category");
    let amount = amount_text(o);
    widgets::text_cell(ui, cell(0), Align::Left, fmt::date(o.str("due")), "");
    widgets::text_cell(ui, cell(1), Align::Left, payee, payee);
    widgets::text_cell(ui, cell(2), Align::Left, account, account);
    widgets::text_cell(ui, cell(3), Align::Left, category, category);
    crate::layout::put(ui, cell(4), Align::Right, |ui| {
        ui.add(egui::Label::new(RichText::new(&amount).monospace()).truncate())
    });
    widgets::text_cell(ui, cell(5), Align::Left, o.str("summary"), o.str("summary"));
    widgets::a11y_note(
        ui,
        &format!(
            "Scheduled {payee} due {}, {amount}, {}",
            fmt::date(o.str("due")),
            o.str("when")
        ),
    );
    let due = fmt::date(o.str("due"));
    crate::layout::put(ui, cell(6), Align::Center, |ui| {
        ui.horizontal(|ui| {
            if ui
                .small_button("Enter")
                .accessible_name(format!("Enter {payee} due {due}"))
                .clicked()
            {
                enter(app, o);
            }
            if ui
                .small_button("Skip")
                .accessible_name(format!("Skip {payee} due {due}"))
                .clicked()
            {
                skip(app, o.str("schedule"), o.str("nominal"));
            }
            ui.small_button("Edit")
                .accessible_name(format!("Edit {payee} due {due}"))
        })
        .inner
    })
    .clicked()
    .then(|| edit(app, o.str("schedule")));
}

/// Enter an occurrence: directly for a fixed amount, through the amount form for
/// an estimate.
pub(crate) fn enter(app: &mut App, o: &Value) {
    let schedule = o.str("schedule").to_owned();
    let nominal = o.str("nominal").to_owned();
    if o.str("amount_kind") == "estimate" {
        let Some(s) = app.read("schedule.get", json!({"schedule": schedule})) else {
            return;
        };
        let amount = o
            .at("money")
            .str("amount")
            .trim_start_matches('-')
            .to_owned();
        app.scheduled.estimate = Some(EstimateForm {
            schedule,
            nominal,
            payee: o.str("payee").to_owned(),
            date: fmt::date(o.str("due")),
            amount: if amount.is_empty() {
                o.str("amount").trim_start_matches('-').to_owned()
            } else {
                amount
            },
            memo: s.at("template").str("memo").to_owned(),
            splits: s.at("template").list("splits").to_vec(),
            error: None,
            focused: false,
        });
        return;
    }
    match app.run(
        "schedule.enter",
        json!({"schedule": schedule, "date": nominal}),
    ) {
        Ok(t) => app.notify(format!(
            "Entered {} on {}",
            o.str("name"),
            fmt::date(t.str("date"))
        )),
        Err(e) => app.scheduled.error = Some(e.display()),
    }
}

pub(crate) fn skip(app: &mut App, schedule: &str, nominal: &str) {
    match app.run(
        "schedule.skip",
        json!({"schedule": schedule, "date": nominal}),
    ) {
        Ok(_) => app.notify_with("Skipped —", MessageAction::Undo),
        Err(e) => app.scheduled.error = Some(e.display()),
    }
}

const ALL_COLS: [Col; 7] = [
    Col::flex("Name", 80.0, 3.0),
    Col::flex("Account", 60.0, 2.0),
    Col::fixed("Amount", 110.0, Align::Right),
    Col::fixed("Repeats", 110.0, Align::Left),
    Col::fixed("Next due", 92.0, Align::Left),
    Col::fixed("Status", 64.0, Align::Left),
    Col::fixed("Actions", 190.0, Align::Center),
];

fn all_schedules(app: &mut App, ui: &mut Ui) {
    let list = app
        .read("schedule.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if list.is_empty() {
        ui.label("No schedules yet. Use New schedule… or Repeat this… on a register row.");
        return;
    }
    let summaries: Vec<&str> = list.iter().map(|r| r.str("summary")).collect();
    let mut base = ALL_COLS;
    widgets::fit_date_cols(ui, &mut base);
    let cols = with_repeats_width(ui, &base, &summaries);
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    egui::ScrollArea::vertical()
        .id_salt("all-schedules")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for s in &list {
                schedule_row(app, ui, s, &spans);
            }
        });
}

fn schedule_row(app: &mut App, ui: &mut Ui, s: &Value, spans: &[(f32, f32)]) {
    let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
    let cell = |k| widgets::cell_of(rect, spans, k);
    let name = s.str("name").to_owned();
    let id = s.str("id").to_owned();
    let account = s.at("account").str("full_name");
    widgets::text_cell(ui, cell(0), Align::Left, name.as_str(), &name);
    widgets::text_cell(ui, cell(1), Align::Left, account, account);
    let amount = fmt::group(s.str("amount"));
    crate::layout::put(ui, cell(2), Align::Right, |ui| {
        ui.add(egui::Label::new(RichText::new(&amount).monospace()).truncate())
    });
    widgets::text_cell(ui, cell(3), Align::Left, s.str("summary"), s.str("summary"));
    let next = s.at("next_due").str("due");
    widgets::text_cell(
        ui,
        cell(4),
        Align::Left,
        if next.is_empty() {
            "Ended".to_owned()
        } else {
            fmt::date(next)
        },
        "",
    );
    let paused = s.str("status") == "paused";
    widgets::text_cell(
        ui,
        cell(5),
        Align::Left,
        if paused { "Paused" } else { "Active" },
        "",
    );
    crate::layout::put(ui, cell(6), Align::Center, |ui| {
        ui.horizontal(|ui| {
            let (label, cmd) = if paused {
                ("Resume", "schedule.resume")
            } else {
                ("Pause", "schedule.pause")
            };
            if ui
                .small_button(label)
                .accessible_name(format!("{label} {name}"))
                .clicked()
            {
                if let Err(e) = app.run(cmd, json!({"schedule": id})) {
                    app.scheduled.error = Some(e.display());
                }
            }
            if ui
                .small_button("Edit")
                .accessible_name(format!("Edit {name}"))
                .clicked()
            {
                edit(app, &id);
            }
            if ui
                .small_button("Delete")
                .accessible_name(format!("Delete {name}"))
                .clicked()
            {
                app.scheduled.confirm_delete = Some((id.clone(), name.clone()));
            }
        })
        .response
    });
}

// ----- the form --------------------------------------------------------------------

fn new_form(app: &App) -> ScheduleForm {
    ScheduleForm {
        out: true,
        repeats: 4,
        frequency: 3,
        interval: "1".into(),
        start: fmt::date(&app.today()),
        remind: "7".into(),
        end_after: "12".into(),
        ..ScheduleForm::default()
    }
}

/// Open the form on an existing schedule.
pub(crate) fn edit(app: &mut App, id: &str) {
    let Some(s) = app.read("schedule.get", json!({"schedule": id})) else {
        return;
    };
    let mut f = new_form(app);
    f.editing = Some(id.to_owned());
    f.name = s.str("name").to_owned();
    f.start = fmt::date(s.str("start"));
    fill_template(app, &mut f, s.at("template"));
    fill_recurrence(&mut f, s.at("recurrence"));
    match s.at("end") {
        Value::Object(o) if o.contains_key("after") => {
            f.end_kind = 1;
            f.end_after = s.at("end").at("after").to_string();
        }
        Value::Object(o) if o.contains_key("on") => {
            f.end_kind = 2;
            f.end_on = fmt::date(s.at("end").str("on"));
        }
        _ => f.end_kind = 0,
    }
    f.weekend = WEEKEND
        .iter()
        .position(|(k, _)| *k == s.str("weekend"))
        .unwrap_or(0);
    f.estimate = s.str("amount_kind") == "estimate";
    f.auto = s.at("auto_enter").as_bool() == Some(true);
    f.remind = s.at("remind_days").to_string();
    app.scheduled.form = Some(f);
}

/// Open the form pre-filled from a register row ("Repeat this…").
pub(crate) fn repeat_txn(app: &mut App, txn: &str) {
    let Some(t) = app.read("txn.get", json!({"id": txn})) else {
        return;
    };
    let mut f = new_form(app);
    f.from_txn = Some(txn.to_owned());
    f.name = t.str("payee").to_owned();
    fill_template(app, &mut f, &t);
    let after = t.str("date").to_owned();
    if let Ok(p) = app.run(
        "schedule.preview",
        json!({"recurrence": {"frequency": "monthly"}, "after": after}),
    ) {
        f.start = fmt::date(p.str("start"));
    }
    f.original = Some(Box::new(f.clone()));
    app.scheduled.form = Some(f);
}

fn is_money_type(t: &str) -> bool {
    matches!(t, "asset" | "liability")
}

fn fill_template(app: &mut App, f: &mut ScheduleForm, t: &Value) {
    let accounts = app
        .read("account.list", json!({"include_archived": true}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let type_of = |id: &str| {
        accounts
            .iter()
            .find(|a| a.str("id") == id)
            .map(|a| a.str("type").to_owned())
            .unwrap_or_default()
    };
    let name_of = |id: &str| {
        accounts
            .iter()
            .find(|a| a.str("id") == id)
            .map(|a| a.str("full_name").to_owned())
            .unwrap_or_default()
    };
    f.payee = t.str("payee").to_owned();
    f.memo = t.str("memo").to_owned();
    let splits = t.list("splits");
    let money = splits
        .iter()
        .find(|s| is_money_type(&type_of(s.str("account"))));
    if let Some(m) = money {
        f.account = name_of(m.str("account"));
        let v = m.str("value");
        f.out = v.starts_with('-');
        f.amount = v.trim_start_matches('-').to_owned();
    }
    let others: Vec<&Value> = splits
        .iter()
        .filter(|s| money.is_none_or(|m| !std::ptr::eq(*s, m)))
        .collect();
    match others.as_slice() {
        [one] => {
            f.category = name_of(one.str("account"));
            super::sales::refresh_lists(app);
            f.tags = super::tags::Tags::from_ids(one, app);
        }
        _ => {
            f.multi = Some(splits.to_vec());
            f.category = format!("Split ({})", others.len());
        }
    }
}

fn fill_recurrence(f: &mut ScheduleForm, r: &Value) {
    let freq = r.str("frequency");
    let interval = r.at("interval").as_u64().unwrap_or(1);
    let plain = r.at("day").is_null() && r.at("weekday").is_null() && r.at("month").is_null();
    f.repeats = match (freq, interval) {
        ("once", _) => 0,
        ("weekly", 1) => 1,
        ("weekly", 2) => 2,
        ("semi_monthly", _) if r.at("days") == &json!([1, 15]) => 3,
        ("monthly", 1) if plain => 4,
        ("monthly", 3) if plain => 5,
        ("yearly", 1) if plain => 6,
        _ => 7,
    };
    f.frequency = FREQUENCIES
        .iter()
        .position(|(k, _)| *k == freq)
        .unwrap_or(3);
    f.interval = interval.to_string();
    let day_text = |v: &Value| match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    f.day = day_text(r.at("day"));
    if let Some(days) = r.at("days").as_array() {
        f.day = days.first().map(day_text).unwrap_or_default();
        f.day2 = days.get(1).map(day_text).unwrap_or_default();
    }
    f.by_weekday = !r.at("weekday").is_null();
    f.weekday = WEEKDAYS
        .iter()
        .position(|w| *w == r.str("weekday"))
        .unwrap_or(0);
    f.week = WEEKS
        .iter()
        .position(|w| *w == day_text(r.at("week")))
        .unwrap_or(0);
}

fn day_value(s: &str) -> Value {
    let t = s.trim();
    match t.parse::<u64>() {
        Ok(n) => json!(n),
        Err(_) if t.is_empty() => Value::Null,
        Err(_) => json!(t.to_lowercase()),
    }
}

/// The recurrence the form describes.
fn recurrence(f: &ScheduleForm) -> Value {
    match f.repeats {
        0 => json!({"frequency": "once"}),
        1 => json!({"frequency": "weekly"}),
        2 => json!({"frequency": "weekly", "interval": 2}),
        3 => json!({"frequency": "semi_monthly", "days": [1, 15]}),
        4 => json!({"frequency": "monthly"}),
        5 => json!({"frequency": "monthly", "interval": 3}),
        6 => json!({"frequency": "yearly"}),
        _ => {
            let freq = FREQUENCIES.get(f.frequency).map_or("monthly", |x| x.0);
            let mut r = json!({"frequency": freq});
            let interval = f.interval.trim().parse::<u64>().unwrap_or(1);
            if matches!(freq, "daily" | "weekly" | "monthly" | "yearly") && interval != 1 {
                widgets::set(&mut r, "interval", json!(interval));
            }
            match freq {
                "semi_monthly" => {
                    widgets::set(
                        &mut r,
                        "days",
                        json!([day_value(&f.day), day_value(&f.day2)]),
                    );
                }
                "monthly" if f.by_weekday => {
                    widgets::set(
                        &mut r,
                        "weekday",
                        json!(WEEKDAYS.get(f.weekday).copied().unwrap_or("monday")),
                    );
                    widgets::set(
                        &mut r,
                        "week",
                        day_value(WEEKS.get(f.week).copied().unwrap_or("1")),
                    );
                }
                "monthly" | "yearly" => {
                    let d = day_value(&f.day);
                    if !d.is_null() {
                        widgets::set(&mut r, "day", d);
                    }
                }
                _ => {}
            }
            r
        }
    }
}

fn end_value(f: &ScheduleForm) -> Value {
    match f.end_kind {
        1 => json!({"after": f.end_after.trim().parse::<u64>().unwrap_or(0)}),
        2 => json!({"on": fmt::date_arg_lenient(&f.end_on)}),
        _ => json!("never"),
    }
}

fn weekend_value(f: &ScheduleForm) -> &'static str {
    WEEKEND.get(f.weekend).map_or("none", |x| x.0)
}

/// Schedule arguments from the form (without `schedule`/id).
fn schedule_args(app: &mut App, f: &ScheduleForm) -> Result<Value, String> {
    let template = match &f.multi {
        Some(splits) => json!({
            "payee": f.payee.trim(), "memo": f.memo.trim(),
            "splits": splits.iter().map(|s| json!({"account": s.str("account"), "value": s.str("value"),
                "memo": s.at("memo"), "class": s.at("class"), "location": s.at("location"), "fund": s.at("fund")})).collect::<Vec<_>>(),
        }),
        None => {
            let amount = f.amount.trim().replace(',', "");
            if amount.is_empty() {
                return Err("Enter an amount.".into());
            }
            if f.account.trim().is_empty() || f.category.trim().is_empty() {
                return Err("Choose an account and a category.".into());
            }
            let neg = format!("-{amount}");
            let (money, other) = if f.out {
                (neg, amount.clone())
            } else {
                (amount.clone(), neg)
            };
            let mut cat = json!({"account": f.category.trim(), "value": other});
            let on = super::tags::options(app);
            if let Some(m) = super::tags::missing(&on, &f.tags) {
                return Err(m);
            }
            f.tags.apply_given(&mut cat, &on);
            json!({
                "payee": f.payee.trim(), "memo": f.memo.trim(),
                "splits": [cat, {"account": f.account.trim(), "value": money}],
            })
        }
    };
    Ok(json!({
        "name": f.name.trim(),
        "template": template,
        "recurrence": recurrence(f),
        "start": fmt::date_arg_lenient(&f.start),
        "end": end_value(f),
        "weekend": weekend_value(f),
        "amount_kind": if f.estimate { "estimate" } else { "fixed" },
        "auto_enter": f.auto,
        "remind_days": f.remind.trim().parse::<u64>().unwrap_or(7),
    }))
}

/// Refresh the live summary and next three due dates when the recurrence changed.
fn refresh_preview(app: &mut App, f: &mut ScheduleForm) {
    let args = json!({
        "recurrence": recurrence(f),
        "start": fmt::date_arg_lenient(&f.start),
        "end": end_value(f),
        "weekend": weekend_value(f),
        "count": 3,
    });
    let key = args.to_string();
    if f.preview.as_ref().is_some_and(|p| p.0 == key) {
        return;
    }
    let (summary, next) = match app.backend.invoke("schedule.preview", args) {
        Ok(p) => (
            p.str("summary").to_owned(),
            p.list("next")
                .iter()
                .map(|d| d.str("due").to_owned())
                .collect(),
        ),
        Err(e) => (e.display(), Vec::new()),
    };
    f.preview = Some((key, summary, next));
}

fn combo(ui: &mut Ui, name: &str, selected: &mut usize, items: &[&str]) {
    egui::ComboBox::from_id_salt(name)
        .selected_text(items.get(*selected).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, label) in items.iter().enumerate() {
                ui.selectable_value(selected, i, *label);
            }
        })
        .response
        .accessible_name(name);
}

fn account_combo(ui: &mut Ui, name: &str, value: &mut String, choices: &[String]) {
    egui::ComboBox::from_id_salt(name)
        .width(220.0)
        .selected_text(if value.is_empty() {
            "Choose…"
        } else {
            value.as_str()
        })
        .show_ui(ui, |ui| {
            for c in choices {
                if ui.selectable_label(c == value, c).clicked() {
                    value.clone_from(c);
                }
            }
        })
        .response
        .accessible_name(name);
}

/// A combo box named by a visible label (so the name is not duplicated).
fn combo_by(ui: &mut Ui, salt: &str, label: Id, selected: &mut usize, items: &[&str]) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(items.get(*selected).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, item) in items.iter().enumerate() {
                ui.selectable_value(selected, i, *item);
            }
        })
        .response
        .labelled_by(label);
}

/// A grid row whose widget is named by the row's label.
fn named_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui, Id)) {
    let l = ui.label(label);
    add(ui, l.id);
    ui.end_row();
}

fn labelled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(label);
    add(ui);
    ui.end_row();
}

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.scheduled.form.take() else {
        return;
    };
    refresh_preview(app, &mut f);
    let tags_on = super::tags::options(app);
    // Payee suggestions while typing.
    if f.payee != f.payee_query {
        f.payee_query = f.payee.clone();
        f.payee_sugg = if f.payee.trim().is_empty() {
            Vec::new()
        } else {
            app.backend
                .invoke(
                    "payee.suggest",
                    json!({"prefix": f.payee.trim(), "limit": 5}),
                )
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s.str("payee") != f.payee)
                .collect()
        };
    }
    let accounts = app
        .backend
        .invoke("account.list", json!({}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let usable: Vec<&Value> = accounts
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true))
        .collect();
    let money: Vec<String> = usable
        .iter()
        .filter(|a| is_money_type(a.str("type")))
        .map(|a| a.str("full_name").to_owned())
        .collect();
    let categories: Vec<String> = usable
        .iter()
        .map(|a| a.str("full_name").to_owned())
        .filter(|n| *n != f.account)
        .collect();
    // Money out of the account (a credit on its books) is always the first
    // direction: Spent, Charge, Increase (other liabilities) or Decrease.
    let (out_label, in_label, _) = accounts
        .iter()
        .find(|a| a.str("full_name") == f.account)
        .map_or(("Spent", "Received", false), |a| {
            super::register::directions(a.str("type"), a.str("subtype"))
        });
    let mut save = false;
    let mut cancel = false;
    let title = if f.editing.is_some() {
        "Edit schedule"
    } else {
        "New schedule"
    };
    egui::Modal::new(Id::unique("schedule-form")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading(title);
        egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
            egui::Grid::new("schedule-grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    labelled(ui, "Payee", |ui| {
                        ui.vertical(|ui| {
                            widgets::field(ui, "Schedule payee", &mut f.payee, 220.0);
                            for sugg in f.payee_sugg.clone() {
                                let p = sugg.str("payee").to_owned();
                                if ui
                                    .link(&p)
                                    .on_hover_text("Use this payee")
                                    .clicked()
                                {
                                    f.payee = p.clone();
                                    f.payee_query = p;
                                    f.payee_sugg.clear();
                                    if f.category.is_empty() {
                                        f.category = sugg.at("other").str("full_name").to_owned();
                                    }
                                    if f.amount.is_empty() {
                                        f.amount = sugg.str("amount").trim_start_matches('-').to_owned();
                                    }
                                }
                            }
                        });
                    });
                    labelled(ui, "Name", |ui| {
                        widgets::field(ui, "Schedule name", &mut f.name, 220.0);
                    });
                    labelled(ui, "Account", |ui| {
                        account_combo(ui, "Schedule account", &mut f.account, &money);
                    });
                    labelled(ui, "Category", |ui| {
                        if f.multi.is_some() {
                            ui.label(&f.category)
                                .on_hover_text("The schedule keeps its split lines; edit them in the register.");
                        } else {
                            account_combo(ui, "Schedule category", &mut f.category, &categories);
                        }
                    });
                    labelled(ui, "Amount", |ui| {
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                f.multi.is_none(),
                                egui::TextEdit::singleline(&mut f.amount)
                                    .desired_width(110.0)
                                    .hint_text("0.00"),
                            )
                            .accessible_name("Schedule amount");
                            ui.radio_value(&mut f.out, true, out_label);
                            ui.radio_value(&mut f.out, false, in_label);
                        });
                    });
                    labelled(ui, "Memo", |ui| {
                        widgets::field(ui, "Schedule memo", &mut f.memo, 220.0);
                    });
                    if f.multi.is_none() {
                        super::tags::rows(ui, &tags_on, &mut f.tags, "Schedule");
                    }
                    named_row(ui, "Repeats", |ui, l| combo_by(ui, "repeats", l, &mut f.repeats, &REPEATS));
                    if f.repeats == 7 {
                        let names: Vec<&str> = FREQUENCIES.iter().map(|x| x.1).collect();
                        named_row(ui, "Frequency", |ui, l| combo_by(ui, "frequency", l, &mut f.frequency, &names));
                        let freq = FREQUENCIES.get(f.frequency).map_or("monthly", |x| x.0);
                        if freq != "semi_monthly" {
                            labelled(ui, "Every", |ui| {
                                widgets::field(ui, "Interval", &mut f.interval, 50.0);
                            });
                        }
                        match freq {
                            "semi_monthly" => labelled(ui, "Days", |ui| {
                                ui.horizontal(|ui| {
                                    widgets::field(ui, "First day", &mut f.day, 50.0);
                                    widgets::field(ui, "Second day", &mut f.day2, 50.0);
                                });
                            }),
                            "monthly" => {
                                labelled(ui, "On", |ui| {
                                    ui.horizontal(|ui| {
                                        ui.radio_value(&mut f.by_weekday, false, "Day of month");
                                        ui.radio_value(&mut f.by_weekday, true, "Weekday");
                                    });
                                });
                                if f.by_weekday {
                                    labelled(ui, "Week", |ui| {
                                        ui.horizontal(|ui| {
                                            combo(ui, "Week of month", &mut f.week, &WEEKS);
                                            combo(ui, "Weekday", &mut f.weekday, &WEEKDAYS);
                                        });
                                    });
                                } else {
                                    labelled(ui, "Day", |ui| {
                                        widgets::field(ui, "Day of month", &mut f.day, 50.0);
                                    });
                                }
                            }
                            "yearly" => labelled(ui, "Day", |ui| {
                                widgets::field(ui, "Day of month", &mut f.day, 50.0);
                            }),
                            _ => {}
                        }
                    }
                    named_row(ui, "Start date", |ui, l| {
                        let w = widgets::date_width(ui).max(110.0);
                        widgets::date_edit(ui, &mut f.start, w, None).labelled_by(l);
                    });
                    named_row(ui, "Ends", |ui, l| {
                        ui.horizontal(|ui| {
                            combo_by(ui, "ends", l, &mut f.end_kind, &ENDS);
                            match f.end_kind {
                                1 => {
                                    widgets::field(ui, "End after times", &mut f.end_after, 50.0);
                                }
                                2 => {
                                    let w = widgets::date_width(ui).max(110.0);
                                    widgets::date_field(ui, "End date", &mut f.end_on, w);
                                }
                                _ => {}
                            }
                        });
                    });
                    let names: Vec<&str> = WEEKEND.iter().map(|x| x.1).collect();
                    named_row(ui, "If it falls on a weekend", |ui, l| {
                        combo_by(ui, "weekend", l, &mut f.weekend, &names);
                    });
                    labelled(ui, "", |ui| {
                        ui.checkbox(&mut f.estimate, "Amount changes each time");
                    });
                    labelled(ui, "", |ui| {
                        ui.checkbox(&mut f.auto, "Enter automatically");
                    });
                    labelled(ui, "Remind me", |ui| {
                        ui.horizontal(|ui| {
                            widgets::field(ui, "Remind me days before", &mut f.remind, 40.0);
                            ui.label("days before");
                        });
                    });
                });
            if let Some((_, summary, next)) = &f.preview {
                ui.add_space(6.0);
                ui.label(RichText::new(summary).strong());
                if !next.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Next:");
                        for d in next {
                            ui.label(fmt::date(d));
                        }
                    });
                }
            }
            if let Some(e) = &f.error {
                widgets::error_text(ui, e);
            }
        });
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save schedule")).clicked() {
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
        match save_form(app, &f) {
            Ok(name) => {
                app.notify(format!("Saved schedule {name}"));
                return;
            }
            Err(e) => f.error = Some(e),
        }
    }
    app.scheduled.form = Some(f);
}

fn unchanged_template(f: &ScheduleForm) -> bool {
    f.original.as_ref().is_some_and(|o| {
        o.payee == f.payee
            && o.account == f.account
            && o.category == f.category
            && o.amount == f.amount
            && o.out == f.out
            && o.memo == f.memo
    })
}

fn save_form(app: &mut App, f: &ScheduleForm) -> Result<String, String> {
    let mut args = schedule_args(app, f)?;
    if f.name.trim().is_empty() {
        if let Some(o) = args.as_object_mut() {
            o.remove("name");
        }
    }
    let result = match (&f.editing, &f.from_txn) {
        (Some(id), _) => {
            widgets::set(&mut args, "schedule", json!(id));
            app.run("schedule.update", args)
        }
        // "Repeat this…" unchanged: copy the transaction exactly (all its splits).
        (None, Some(txn)) if unchanged_template(f) => {
            let mut a = json!({
                "txn": txn,
                "recurrence": args.at("recurrence").clone(),
                "start": args.at("start").clone(),
                "end": args.at("end").clone(),
                "weekend": args.at("weekend").clone(),
                "amount_kind": args.at("amount_kind").clone(),
                "auto_enter": args.at("auto_enter").clone(),
                "remind_days": args.at("remind_days").clone(),
            });
            if !f.name.trim().is_empty() {
                widgets::set(&mut a, "name", json!(f.name.trim()));
            }
            app.run("schedule.from_txn", a)
        }
        _ => app.run("schedule.create", args),
    };
    result
        .map(|s| s.str("name").to_owned())
        .map_err(|e| e.display())
}

fn estimate_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.scheduled.estimate.take() else {
        return;
    };
    let mut confirm = false;
    let mut cancel = false;
    egui::Modal::new(Id::unique("estimate-form")).show(ui.ctx(), |ui| {
        ui.heading(format!("Enter {}", f.payee));
        ui.label("This amount changes each time. Check it against the bill.");
        egui::Grid::new("estimate-grid")
            .num_columns(2)
            .show(ui, |ui| {
                labelled(ui, "Date", |ui| {
                    let w = widgets::date_width(ui).max(110.0);
                    widgets::date_field(ui, "Entry date", &mut f.date, w);
                });
                labelled(ui, "Amount", |ui| {
                    let out = egui::TextEdit::singleline(&mut f.amount)
                        .desired_width(110.0)
                        .show(ui);
                    let resp = out
                        .response
                        .response
                        .clone()
                        .accessible_name("Actual amount");
                    if !f.focused {
                        resp.request_focus();
                        // Pre-filled and selected, so typing replaces it.
                        let mut state = out.state;
                        let len = f.amount.chars().count();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(len),
                            )));
                        state.store(ui.ctx(), resp.id);
                        f.focused = true;
                    }
                });
                labelled(ui, "Memo", |ui| {
                    widgets::field(ui, "Entry memo", &mut f.memo, 220.0);
                });
            });
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Enter transaction")).clicked() {
                confirm = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if confirm {
        let amount = f.amount.trim().replace(',', "");
        let mut args = json!({
            "schedule": f.schedule, "date": f.nominal,
            "entry_date": fmt::date_arg_lenient(&f.date), "memo": f.memo.trim(),
        });
        // A two-line bill: both lines take the new amount, keeping their signs.
        if f.splits.len() == 2 {
            let splits: Vec<Value> = f
                .splits
                .iter()
                .map(|s| {
                    let v = if s.str("value").starts_with('-') {
                        format!("-{amount}")
                    } else {
                        amount.clone()
                    };
                    json!({"account": s.str("account"), "value": v})
                })
                .collect();
            widgets::set(&mut args, "splits", json!(splits));
        }
        match app.run("schedule.enter", args) {
            Ok(t) => {
                app.notify(format!(
                    "Entered {} on {}",
                    f.payee,
                    fmt::date(t.str("date"))
                ));
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.scheduled.estimate = Some(f);
}

fn delete_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, name)) = app.scheduled.confirm_delete.clone() else {
        return;
    };
    egui::Modal::new(Id::unique("delete-schedule")).show(ui.ctx(), |ui| {
        ui.heading(format!("Delete schedule {name}?"));
        ui.label("Transactions already entered from it stay in the books.");
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Delete schedule")).clicked() {
                if let Err(e) = app.run("schedule.delete", json!({"schedule": id})) {
                    app.scheduled.error = Some(e.display());
                }
                app.scheduled.confirm_delete = None;
            }
            if ui.button("Cancel").clicked() {
                app.scheduled.confirm_delete = None;
            }
        });
    });
}

/// Dialogs that can open from any view (the register's "Repeat this…").
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    form_dialog(app, ui);
    estimate_dialog(app, ui);
    delete_dialog(app, ui);
}
