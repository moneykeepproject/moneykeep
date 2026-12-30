//! History: what was changed, in plain words, with Undo and Redo, and a window with
//! the details of one change (spec: history-page.md).

use std::collections::HashSet;

use serde_json::{Value, json};

use super::ui::{Align, Column, Tone, Ui};
use super::util::Json;
use super::{App, View};
use crate::fmt;

/// Rows shown at first, and added by **Show older**.
const ROWS: usize = 100;
/// The most rows asked for at a time.
const MOST: usize = 200;
/// Records shown at first in the details window, and added by **Show 50 more**.
const RECORDS: usize = 50;

const SMALL_STEPS: &str = "Show small steps";
const SMALL_STEPS_TIP: &str =
    "Ticks while reconciling, import choices, layout changes and syncs that found nothing";
const NAMES_NOW: &str =
    "Names shown are the ones used now, except where this change renamed something.";

#[derive(Debug, Default)]
pub(crate) struct HistoryState {
    /// Show small steps, such as ticks while reconciling.
    small: bool,
    /// Rows to show.
    want: usize,
    /// What `entries` were read for: the book's generation and the two filters.
    read_for: Option<(u64, bool, bool)>,
    entries: Vec<Value>,
    /// Where the next older rows start; `None` when nothing older is left.
    next: Option<i64>,
    /// The page could not be read (the message band says why).
    failed: bool,
    open: Option<Open>,
}

/// The details window.
#[derive(Debug, Clone)]
struct Open {
    /// `history.detail`'s answer, with the records read so far.
    detail: Value,
    /// The row that gets the focus back.
    row: String,
    /// Records (by position) whose unchanged fields show.
    unchanged: HashSet<usize>,
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.title("History");
    ui.toolbar(|ui| {
        let tip = undo_tip(app);
        ui.enabled(app.undo_hint.is_some()).tip(tip);
        if ui.button("Undo").clicked() {
            app.undo();
        }
        let tip = redo_tip(app);
        ui.enabled(app.redo_hint.is_some()).tip(tip);
        if ui.button("Redo").clicked() {
            app.redo();
        }
        super::ai::history_filter(app, ui);
        ui.tip(SMALL_STEPS_TIP);
        if ui.toggle(SMALL_STEPS, app.history.small).clicked() {
            app.history.small = !app.history.small;
        }
    });
    load(app);
    let clicked = table(app, ui);
    if app.history.entries.is_empty() && !app.history.failed {
        ui.secondary(if app.ai.history_only {
            "No changes by AI assistants."
        } else {
            "Nothing has been changed yet."
        });
    }
    if app.history.next.is_some() && ui.button("Show older").clicked() {
        app.history.want = app.history.want.saturating_add(ROWS);
    }
    if let Some((seq, row)) = clicked {
        open(app, &seq, row);
    }
    details_window(app, ui);
}

/// The top bar's words for its Undo button.
pub(crate) fn undo_tip(app: &App) -> String {
    app.undo_hint
        .as_ref()
        .map_or_else(|| "Nothing to undo".to_owned(), |h| format!("Undo {h}"))
}

pub(crate) fn redo_tip(app: &App) -> String {
    app.redo_hint
        .as_ref()
        .map_or_else(|| "Nothing to redo".to_owned(), |h| format!("Redo {h}"))
}

// ----- the list ----------------------------------------------------------------------

/// Read the rows when the book or a filter changed, or older ones were asked for.
fn load(app: &mut App) {
    let key = (app.generation, app.ai.history_only, app.history.small);
    let st = &mut app.history;
    if st.read_for != Some(key) {
        // After a change to the book as many rows show as before; another filter
        // starts from the top.
        let same_filter = st.read_for.is_some_and(|k| (k.1, k.2) == (key.1, key.2));
        if !same_filter || st.want == 0 {
            st.want = ROWS;
        }
        st.read_for = Some(key);
        st.entries.clear();
        st.next = None;
        st.failed = false;
    } else if st.failed || st.next.is_none() || st.entries.len() >= st.want {
        return;
    }
    while app.history.entries.len() < app.history.want {
        let left = app.history.want.saturating_sub(app.history.entries.len());
        let mut args = json!({"limit": left.min(MOST), "small_steps": key.2});
        if let Some(o) = args.as_object_mut() {
            if key.1 {
                o.insert("actor_prefix".into(), json!("mcp:"));
            }
            if let Some(n) = app.history.next {
                o.insert("before".into(), json!(n));
            }
        }
        let Some(page) = app.read("history.page", args) else {
            app.history.failed = true;
            app.history.next = None;
            return;
        };
        let st = &mut app.history;
        st.entries.extend_from_slice(page.list("entries"));
        st.next = page.at("next").as_i64();
        if st.next.is_none() {
            return;
        }
    }
}

/// The rows; the entry clicked and its row's id.
fn table(app: &App, ui: &mut Ui) -> Option<(Value, String)> {
    if app.history.entries.is_empty() {
        return None;
    }
    let fixed = |title: &str, width| Column {
        title: title.into(),
        width,
        ..Column::default()
    };
    let cols = vec![
        fixed("When", 150),
        fixed("What", 290),
        Column {
            title: "Details".into(),
            ..Column::default()
        },
        fixed("Who", 140),
        // The words that say a row opens (the whole row does).
        fixed("", 56),
    ];
    let mut clicked = None;
    ui.table("History", cols, |ui| {
        for e in &app.history.entries {
            let undone = e.at("undone").as_bool() == Some(true);
            let when = moment(app, e.str("at"), false);
            let who = who(e.str("actor"));
            let details = details_line(e);
            let name = [&when, e.str("title"), &details, &who]
                .into_iter()
                .chain(undone.then_some("undone"))
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let r = ui.table_row(&format!("history:{}", e.at("seq")), false, true, |ui| {
                ui.label(when);
                ui.row(|ui| {
                    ui.label(e.str("title"));
                    if undone {
                        ui.badge("Undone", Tone::Secondary);
                        ui.spacer();
                    }
                });
                if undone {
                    ui.tone(Tone::Secondary);
                }
                ui.one_line(details);
                ui.one_line(who);
                ui.quiet().tone(Tone::Accent);
                ui.label("Details");
            });
            ui.keyboard_row(name);
            if r.clicked() {
                clicked = Some((e.at("seq").clone(), r.id.clone()));
            }
        }
    });
    clicked
}

/// Where a change came from.
fn who(actor: &str) -> String {
    match actor {
        "app" => "MoneyKeep app".into(),
        "cli" => "Command line".into(),
        "watch" => "Watched folder".into(),
        "schedule" => "Schedule".into(),
        a => match a.strip_prefix("mcp:") {
            Some(name) => format!("AI assistant: {name}"),
            None => a.to_owned(),
        },
    }
}

/// A stored UTC time in the computer's time zone and the chosen date style; UTC, and
/// saying so, when the zone can't be told. `long` has seconds and the zone.
fn moment(app: &App, at: &str, long: bool) -> String {
    match local_time(at, app.local_offset) {
        Some((day, secs, offset)) => {
            let day = fmt::date(&day.to_string());
            let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
            let zone = match offset {
                None => " UTC".to_owned(),
                Some(o) if long => {
                    let sign = if o < 0 { '-' } else { '+' };
                    let a = o.unsigned_abs();
                    format!(" (UTC{sign}{:02}:{:02})", a / 3600, a / 60 % 60)
                }
                Some(_) => String::new(),
            };
            if long {
                format!("{day} {h:02}:{m:02}:{s:02}{zone}")
            } else {
                format!("{day} {h:02}:{m:02}{zone}")
            }
        }
        None => at.to_owned(),
    }
}

/// The day, the second of that day and the offset used, for `YYYY-MM-DDTHH:MM:SSZ`.
fn local_time(
    at: &str,
    offset: fn(i64) -> Option<i32>,
) -> Option<(mk_core::Date, i64, Option<i32>)> {
    let day: mk_core::Date = at.get(..10)?.parse().ok()?;
    let part = |a: usize, b: usize| at.get(a..b)?.parse::<i64>().ok();
    let secs = part(11, 13)? * 3600 + part(14, 16)? * 60 + part(17, 19)?;
    let epoch: mk_core::Date = "1970-01-01".parse().ok()?;
    let found = offset(epoch.days_until(day) * 86_400 + secs);
    let shifted = secs + i64::from(found.unwrap_or(0));
    let day = day.add_days(i32::try_from(shifted.div_euclid(86_400)).ok()?)?;
    Some((day, shifted.rem_euclid(86_400), found))
}

// ----- values ------------------------------------------------------------------------

/// A typed value as text; an empty one is `none`.
fn value(v: &Value, none: &str) -> String {
    match v.str("type") {
        "amount" => match v.str("currency") {
            "" => v.str("text").to_owned(),
            code => format!("{} {code}", v.str("text")),
        },
        "date" => fmt::date(v.str("date")),
        "flag" => if v.at("value").as_bool() == Some(true) {
            "Yes"
        } else {
            "No"
        }
        .to_owned(),
        "none" | "" => none.to_owned(),
        _ => v.str("text").to_owned(),
    }
}

/// An entry's details: its parts, joined with " · ".
fn details_line(e: &Value) -> String {
    let parts: Vec<String> = e.list("details").iter().map(part).collect();
    parts.join(" · ")
}

fn part(p: &Value) -> String {
    let v = |key: &str| value(p.at(key), "none");
    match p.str("type") {
        "labelled" => format!("{} {}", p.str("label"), v("value")),
        "at" => format!("{} at {}", v("quantity"), v("price")),
        "change" => format!("{} {} → {}", p.str("field"), v("before"), v("after"))
            .trim_start()
            .to_owned(),
        "dates" => format!("{} to {}", fmt::date(p.str("from")), fmt::date(p.str("to"))),
        _ => value(p, "none"),
    }
}

// ----- the details window ------------------------------------------------------------

fn open(app: &mut App, seq: &Value, row: String) {
    if let Some(detail) = app.read("history.detail", json!({"seq": seq, "limit": RECORDS})) {
        app.history.open = Some(Open {
            detail,
            row,
            unchanged: HashSet::new(),
        });
        app.request_focus("dialog:history/Close");
    }
}

/// What the window asks for.
enum Ask {
    More,
    Account(String, Option<String>),
}

fn details_window(app: &mut App, ui: &mut Ui) {
    let Some(mut o) = app.history.open.take() else {
        return;
    };
    let mut close = ui.dialog_closed("history") || ui.key("escape");
    let mut ask = None;
    let title = o.detail.str("title").to_owned();
    ui.dialog("history", &title, 720, |ui| {
        ui.close_label("Close details");
        facts(app, ui, &o.detail);
        let shown = o.detail.list("records").len();
        if shown > 0 {
            ui.group(|ui| ui.heading("What changed"));
        }
        for (i, r) in o.detail.list("records").iter().enumerate() {
            let mut all = o.unchanged.contains(&i);
            if let Some(a) = record(ui, i, r, &mut all) {
                ask = Some(a);
            }
            if all {
                o.unchanged.insert(i);
            } else {
                o.unchanged.remove(&i);
            }
        }
        ui.group(|ui| {
            let total = o.detail.at("total_records").as_u64().unwrap_or(0);
            let total = usize::try_from(total).unwrap_or(shown);
            if total > shown {
                ui.row(|ui| {
                    ui.label(format!(
                        "and {} more",
                        fmt::group(&total.saturating_sub(shown).to_string())
                    ));
                    if ui.button(format!("Show {RECORDS} more")).clicked() {
                        ask = Some(Ask::More);
                    }
                });
            }
            let each = o.detail.list("records").iter();
            if o.detail.at("other_changed").as_bool() == Some(true)
                && !each
                    .clone()
                    .any(|r| r.at("other_changed").as_bool() == Some(true))
            {
                ui.secondary("Other details changed.");
            }
            match o.detail.at("supporting").as_u64().unwrap_or(0) {
                0 => {}
                1 => ui.secondary("1 supporting record was also updated."),
                n => ui.secondary(format!(
                    "{} supporting records were also updated.",
                    fmt::group(&n.to_string())
                )),
            }
            if o.detail.at("names_now").as_bool() == Some(true) {
                ui.secondary(NAMES_NOW);
            }
        });
        ui.actions(|ui| close |= ui.button("Close").clicked());
    });
    match ask {
        Some(Ask::More) => more_records(app, &mut o.detail),
        Some(Ask::Account(account, txn)) => {
            // A search left in the register must not hide the transaction.
            app.register.filter.clear();
            app.register.from.clear();
            app.register.to.clear();
            app.register.pending_select = txn;
            app.navigate(View::Register { account });
            return;
        }
        None => {}
    }
    if close {
        app.request_focus(&o.row);
    } else {
        app.history.open = Some(o);
    }
}

fn more_records(app: &mut App, detail: &mut Value) {
    let args = json!({
        "seq": detail.at("seq"),
        "offset": detail.list("records").len(),
        "limit": RECORDS,
    });
    let Some(more) = app.read("history.detail", args) else {
        return;
    };
    let names_now = more.at("names_now").as_bool() == Some(true);
    let Some(d) = detail.as_object_mut() else {
        return;
    };
    if let Some(all) = d.get_mut("records").and_then(Value::as_array_mut) {
        all.extend_from_slice(more.list("records"));
    }
    if names_now {
        d.insert("names_now".into(), json!(true));
    }
}

/// When, who, the details in full, the state and the file.
fn facts(app: &App, ui: &mut Ui, d: &Value) {
    ui.group(|ui| {
        ui.form("When", |ui| ui.label(moment(app, d.str("at"), true)));
        ui.form("Who", |ui| ui.label(who(d.str("actor"))));
        let line = details_line(d);
        if !line.is_empty() {
            ui.form("Details", |ui| ui.label(line));
        }
        let original = d.str("original_at");
        let state = [
            (d.str("undone_at"), "Undone on"),
            (
                if d.at("undoes").is_null() {
                    ""
                } else {
                    original
                },
                "Undid the change made on",
            ),
            (
                if d.at("redoes").is_null() {
                    ""
                } else {
                    original
                },
                "Redid the change made on",
            ),
        ];
        for (at, words) in state {
            if !at.is_empty() {
                ui.form("State", |ui| {
                    ui.label(format!("{words} {}", moment(app, at, true)));
                });
            }
        }
        if !d.str("file").is_empty() {
            ui.form("File", |ui| ui.label(d.str("file")));
        }
        if !d.str("sha256").is_empty() {
            ui.form("SHA-256", |ui| {
                ui.named("SHA-256").grow();
                ui.selectable(d.str("sha256"));
            });
        }
    });
}

fn plain(title: &str) -> Column {
    Column {
        title: title.into(),
        ..Column::default()
    }
}

/// One record: its heading, its fields and its lines.
fn record(ui: &mut Ui, i: usize, r: &Value, all: &mut bool) -> Option<Ask> {
    let mut ask = None;
    let (kind, heading) = (r.str("kind"), r.str("heading"));
    let name = if heading.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind}: {heading}")
    };
    let change = r.str("change");
    let changed = change == "changed";
    ui.group(|ui| {
        ui.row(|ui| {
            ui.next().grow();
            ui.heading(name.clone());
            let to = r.at("open");
            if !to.is_null() {
                let txn = to.at("transaction").as_str().map(str::to_owned);
                let text = if txn.is_some() {
                    "Open in register"
                } else {
                    "Open account"
                };
                ui.id(format!("open:{i}")).tip(format!("{text}: {heading}"));
                if ui.button(text).clicked() {
                    ask = Some(Ask::Account(to.str("account").to_owned(), txn));
                }
            }
        });
        if change == "deleted" {
            ui.label("This was deleted. It held:");
        }
    });
    let is_changed = |f: &&Value| f.at("changed").as_bool() == Some(true);
    let fields: Vec<&Value> = r
        .list("fields")
        .iter()
        .filter(|f| !changed || *all || is_changed(f))
        .collect();
    if !fields.is_empty() {
        let cols = if changed {
            vec![plain("Field"), plain("Before"), plain("After")]
        } else {
            let mut held = plain("Value");
            held.weight = 2;
            vec![plain("Field"), held]
        };
        ui.table("", cols, |ui| {
            for f in fields {
                ui.table_row(f.str("label"), false, false, |ui| {
                    ui.label(f.str("label"));
                    if changed {
                        ui.label(value(f.at("before"), "none"));
                        ui.label(value(f.at("after"), "none"));
                    } else if change == "deleted" {
                        ui.label(value(f.at("before"), ""));
                    } else {
                        ui.label(value(f.at("after"), ""));
                    }
                });
            }
        });
    }
    let lines = r.at("lines");
    let lines_changed = lines.at("changed").as_bool() == Some(true);
    if changed && lines_changed {
        lines_table(ui, "Lines before", lines, "before");
        lines_table(ui, "Lines after", lines, "after");
    } else if !changed || *all {
        let key = if change == "deleted" {
            "before"
        } else {
            "after"
        };
        lines_table(ui, "Lines", lines, key);
    }
    let same_lines = changed && !lines.is_null() && !lines_changed;
    ui.group(|ui| {
        if r.at("other_changed").as_bool() == Some(true) {
            ui.secondary("Other details changed.");
        }
        if changed && (same_lines || r.list("fields").iter().any(|f| !is_changed(&f))) {
            ui.id(format!("unchanged:{i}"));
            ui.checkbox(all, "Show unchanged fields");
        }
    });
    ask
}

fn lines_table(ui: &mut Ui, title: &str, lines: &Value, key: &str) {
    let rows = lines.list(key);
    if rows.is_empty() {
        return;
    }
    let number = |i: usize| {
        rows.iter()
            .filter_map(|r| r.as_array()?.get(i))
            .any(|v| matches!(v.str("type"), "amount" | "number"))
    };
    let cols = lines
        .list("columns")
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut col = plain(c.as_str().unwrap_or(""));
            if number(i) {
                col.align = Align::Right;
                col.width = 120;
            }
            col
        })
        .collect();
    ui.table(title, cols, |ui| {
        for (i, r) in rows.iter().enumerate() {
            ui.table_row(&format!("line:{i}"), false, false, |ui| {
                for v in r.as_array().into_iter().flatten() {
                    let text = value(v, "");
                    if matches!(v.str("type"), "amount" | "number") {
                        ui.amount(text);
                    } else {
                        ui.label(text);
                    }
                }
            });
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// New York: summer time from 8 March to 1 November 2026.
    fn new_york(unix: i64) -> Option<i32> {
        Some(if (1_772_953_200..1_793_512_800).contains(&unix) {
            -4 * 3600
        } else {
            -5 * 3600
        })
    }

    fn local(at: &str) -> String {
        let (day, secs, _) = local_time(at, new_york).unwrap();
        format!("{day} {:02}:{:02}", secs / 3600, secs / 60 % 60)
    }

    /// Acceptance 7: each entry has the time of the clock on the wall that day.
    #[test]
    fn times_are_local_for_their_own_day() {
        assert_eq!(local("2026-07-02T01:30:00Z"), "2026-07-01 21:30");
        assert_eq!(local("2026-12-02T01:30:00Z"), "2026-12-01 20:30");
        assert_eq!(local("2027-01-01T04:59:59Z"), "2026-12-31 23:59");
        let utc = local_time("2026-12-02T01:30:00Z", |_| None).unwrap();
        assert_eq!((utc.0.to_string().as_str(), utc.2), ("2026-12-02", None));
        assert!(local_time("yesterday", new_york).is_none());
    }

    #[test]
    fn parts_read_as_one_line() {
        let amount =
            |t: &str, c: Value| json!({"type": "amount", "amount": "1", "text": t, "currency": c});
        let e = json!({"details": [
            {"type": "text", "text": "Corner Market"},
            {"type": "change", "field": "amount", "before": amount("45.20", Value::Null), "after": amount("52.40", json!("EUR"))},
            {"type": "change", "field": "", "before": {"type": "none"}, "after": {"type": "flag", "value": true}},
            {"type": "at", "quantity": {"type": "number", "text": "25"}, "price": {"type": "number", "text": "41.20"}},
            {"type": "labelled", "label": "cash", "value": amount("5.00", Value::Null)},
        ]});
        assert_eq!(
            details_line(&e),
            "Corner Market · amount 45.20 → 52.40 EUR · none → Yes · 25 at 41.20 · cash 5.00"
        );
        assert_eq!(who("mcp:Helper"), "AI assistant: Helper");
        assert_eq!(who("import-tool"), "import-tool");
    }
}
