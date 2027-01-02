//! Saved transactions (saved-transactions.md): the Saved tab of Scheduled, the form,
//! the register's Saved… list, and choosing the account to use one in. What a saved
//! transaction comes to is worked out by `saved_txn.fill` in the pop-up.

use std::collections::HashMap;

use mk_core::Decimal;
use serde_json::{Value, json};

use super::form::{pick, set};
use super::tags::{self, Tags, TagsOn};
use super::ui::{Align, Column, Tone, Ui, col, col_num};
use super::util::{Json, array};
use super::{App, MessageAction};
use crate::View;
use crate::fmt;

/// The list gets a filter field from this many rows up.
const FILTER_FROM: usize = 10;
const ANY: &str = "Any account";
const ATTENTION: &str = "Needs attention";
/// A line's tags, by the module that shows them.
const TAG_KEYS: [(&str, &str); 4] = [
    ("class", "classes"),
    ("location", "locations"),
    ("fund", "funds"),
    ("project", "projects"),
];

#[derive(Debug, Default)]
pub(crate) struct SavedState {
    pub filter: String,
    pub form: Option<Form>,
    pub confirm_delete: Option<(String, String)>,
    /// Use on one saved for any account: which one, its name, the chosen account.
    pub choose: Option<(String, String, String)>,
    /// The register's Saved… list is open, with its filter.
    pub picker: Option<String>,
    /// Which transactions can be saved for reuse, for one account and book generation.
    can_save: (u64, String, HashMap<String, bool>),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Line {
    category: String,
    memo: String,
    amount: String,
    percent: String,
    tags: Tags,
    /// Tags of modules that are off, as stored: hidden, not dropped.
    hidden: Value,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Form {
    editing: Option<String>,
    name: String,
    payee: String,
    /// Empty: any account.
    account: String,
    money_in: bool,
    percent: bool,
    memo: String,
    /// `percent`: the usual total.
    total: String,
    lines: Vec<Line>,
    suggest: bool,
    error: Option<(Place, String)>,
}

/// Where an error of the form shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Name,
    Payee,
    Account,
    Memo,
    Total,
    Line(usize),
    Bottom,
}

/// The place a refusal is about; "Line 2: …" belongs to the second line.
fn place(message: &str) -> (Place, String) {
    if let Some((n, rest)) = message
        .strip_prefix("Line ")
        .and_then(|m| m.split_once(": "))
        && let Some(i) = n.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
    {
        let mut c = rest.chars();
        let rest = c
            .next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default();
        return (Place::Line(i), rest);
    }
    let at = if message.starts_with("The payee") {
        Place::Payee
    } else if message.starts_with("The memo") {
        Place::Memo
    } else if message.starts_with("The usual total") {
        Place::Total
    } else if message.starts_with("Account:") {
        Place::Account
    } else if message.contains("name") {
        Place::Name
    } else {
        Place::Bottom
    };
    let text = message.strip_prefix("Account: ").unwrap_or(message);
    (at, text.to_owned())
}

// ----- the list -------------------------------------------------------------------------

/// Every saved transaction, by name.
fn all(app: &mut App) -> Vec<Value> {
    array(app.ask_kept("saved_txn.list", json!({})))
}

/// Whether the book has any (the register's Saved… button).
pub(crate) fn any(app: &mut App) -> bool {
    !all(app).is_empty()
}

fn account_name(s: &Value) -> String {
    if s.at("account").is_null() {
        ANY.to_owned()
    } else {
        s.at("account").str("full_name").to_owned()
    }
}

fn problem(s: &Value) -> String {
    let all: Vec<&str> = s
        .list("problems")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    all.join(" ")
}

fn matches(s: &Value, filter: &str) -> bool {
    let f = filter.trim().to_lowercase();
    let held = [
        s.str("name"),
        s.str("payee"),
        &account_name(s),
        s.str("category"),
    ]
    .join("\n")
    .to_lowercase();
    f.is_empty() || held.contains(&f)
}

fn cell(ui: &mut Ui, text: &str) {
    ui.tip(text);
    ui.label(text);
}

pub(crate) fn tab(app: &mut App, ui: &mut Ui) {
    let list = all(app);
    if list.is_empty() {
        ui.card("", |ui| {
            ui.label(
                "Nothing saved yet. Save one here, or choose Save for reuse… on a transaction.",
            );
        });
        return;
    }
    if list.len() >= FILTER_FROM {
        ui.wrap(|ui| {
            ui.hint("Find a saved transaction").width(240);
            ui.clearable_field(
                "Find a saved transaction",
                "Clear the filter",
                &mut app.saved.filter,
            );
        });
    } else {
        app.saved.filter.clear();
    }
    let rows: Vec<&Value> = list
        .iter()
        .filter(|s| matches(s, &app.saved.filter))
        .collect();
    if rows.is_empty() {
        ui.card("", |ui| ui.label("No saved transaction matches."));
        return;
    }
    let cols = vec![
        Column {
            weight: 3,
            ..col("Name")
        },
        Column {
            weight: 3,
            ..col("Payee")
        },
        Column {
            weight: 2,
            ..col("Account")
        },
        Column {
            weight: 2,
            ..col("Category")
        },
        Column {
            width: 130,
            ..col_num("Amount")
        },
        Column {
            width: 200,
            align: Align::Center,
            ..col("Actions")
        },
    ];
    let mut action: Option<(usize, &str)> = None;
    ui.table("Saved transactions", cols, |ui| {
        for (i, s) in rows.iter().enumerate() {
            let name = s.str("name").to_owned();
            let unreadable = s.at("unreadable").as_bool() == Some(true);
            let why = problem(s);
            ui.table_row(&format!("saved:{}", s.str("id")), false, false, |ui| {
                ui.row(|ui| {
                    ui.tip(name.clone()).grow();
                    ui.label(name.clone());
                    if !why.is_empty() && !unreadable {
                        ui.tip(why.clone());
                        ui.badge(ATTENTION, Tone::Warning);
                    }
                });
                if unreadable {
                    for _ in 0..3 {
                        ui.label("");
                    }
                    ui.label("");
                } else {
                    cell(ui, s.str("payee"));
                    cell(ui, &account_name(s));
                    cell(ui, s.str("category"));
                    if s.str("total").is_empty() {
                        cell(ui, "Asks for the total");
                    } else {
                        ui.amount(fmt::group(s.str("total")));
                    }
                }
                ui.row(|ui| {
                    if !unreadable {
                        ui.named(format!("Use {name}"));
                        if ui.button("Use").clicked() {
                            action = Some((i, "use"));
                        }
                        ui.named(format!("Edit {name}"));
                        if ui.button("Edit").clicked() {
                            action = Some((i, "edit"));
                        }
                    }
                    ui.named(format!("Delete {name}"));
                    if ui.button("Delete").clicked() {
                        action = Some((i, "delete"));
                    }
                });
            });
        }
    });
    let Some((s, what)) = action.and_then(|(i, a)| rows.get(i).map(|s| ((*s).clone(), a))) else {
        return;
    };
    match what {
        "use" => use_one(app, &s),
        "edit" => edit(app, &s),
        _ => {
            app.saved.confirm_delete = Some((s.str("id").to_owned(), s.str("name").to_owned()));
        }
    }
}

// ----- using one ------------------------------------------------------------------------

/// Whether New transaction can be opened in this account's register.
fn takes_popup(app: &mut App, id: &str) -> bool {
    !super::investments::is_brokerage(app, id)
}

/// The register of its account with the pop-up filled in; asks for the account when it
/// is saved for any.
fn use_one(app: &mut App, s: &Value) {
    let id = s.str("id").to_owned();
    if s.at("account").is_null() {
        let here = app.register.header.at("account").clone();
        let last = if matches!(here.str("type"), "asset" | "liability") {
            here.str("full_name").to_owned()
        } else {
            String::new()
        };
        let last = if money_accounts(app).contains(&last) {
            last
        } else {
            String::new()
        };
        app.saved.choose = Some((id, s.str("name").to_owned(), last));
        return;
    }
    let account = s.at("account").str("id").to_owned();
    if s.at("account").str("full_name").is_empty() {
        app.notify_error(&crate::UiError::new("rejected", problem(s)));
    } else {
        open_in(app, &id, &account);
    }
}

fn open_in(app: &mut App, saved: &str, account: &str) {
    if !takes_popup(app, account) {
        app.notify("A saved transaction can't be used in a brokerage account.");
        return;
    }
    app.register.pending_use = Some((account.to_owned(), saved.to_owned()));
    app.navigate(View::Register {
        account: account.to_owned(),
    });
}

/// Accounts a saved transaction can belong to, by full name.
fn money_accounts(app: &mut App) -> Vec<String> {
    let accounts = array(app.ask_kept("account.list", json!({})));
    accounts
        .iter()
        .filter(|a| {
            a.at("placeholder").as_bool() != Some(true)
                && matches!(a.str("type"), "asset" | "liability")
                && !matches!(
                    a.str("subtype"),
                    "security" | "brokerage" | "receivable" | "payable"
                )
        })
        .map(|a| a.str("full_name").to_owned())
        .collect()
}

fn choose_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, name, mut account)) = app.saved.choose.take() else {
        return;
    };
    let accounts = money_accounts(app);
    let mut cancel = ui.dialog_closed("use-saved");
    let mut go = false;
    ui.dialog("use-saved", &format!("Use {name}"), 460, |ui| {
        ui.group(|ui| {
            ui.form("Account", |ui| {
                pick(ui, "Use in account", &mut account, &accounts, None);
            });
        });
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
            ui.enabled(!account.is_empty());
            if ui.primary("Continue").clicked() {
                go = true;
            }
        });
    });
    if cancel {
        return;
    }
    if go && let Some(a) = app.resolve_account(&account) {
        open_in(app, &id, &a);
        return;
    }
    app.saved.choose = Some((id, name, account));
}

/// "3 lines, 1,450.00", as the payee list and the Saved… list say it.
fn sum_text(lines: usize, total: &str) -> String {
    let lines = if lines == 1 {
        "1 line".to_owned()
    } else {
        format!("{lines} lines")
    };
    if total.is_empty() {
        lines
    } else {
        format!("{lines}, {}", fmt::group(total))
    }
}

/// How a payee suggestion reads: a saved transaction says what it is, and its own name
/// too when another one offered has the same payee.
pub(crate) fn suggestion_text(s: &Value, others: &[Value]) -> String {
    let payee = s.str("payee");
    let saved = s.at("saved");
    if saved.is_null() {
        return payee.to_owned();
    }
    let twins = others
        .iter()
        .filter(|o| !o.at("saved").is_null() && o.str("payee") == payee)
        .count();
    let named = if twins > 1 && saved.str("name") != payee {
        format!("{payee} ({})", saved.str("name"))
    } else {
        payee.to_owned()
    };
    let lines = saved
        .at("lines")
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or_default();
    format!("{named} — saved, {}", sum_text(lines, saved.str("total")))
}

/// The register's Saved… list: those for this account and for any account first.
fn picker_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut filter) = app.saved.picker.take() else {
        return;
    };
    if !matches!(app.view, View::Register { .. }) {
        return;
    }
    let here = app.register.header.at("account").clone();
    let money = matches!(here.str("type"), "asset" | "liability");
    let (mine, others): (Vec<Value>, Vec<Value>) = all(app)
        .into_iter()
        .filter(|s| s.at("unreadable").as_bool() != Some(true) && matches(s, &filter))
        .partition(|s| s.at("account").is_null() || s.at("account").str("id") == here.str("id"));
    let mut picked = None;
    let mut close = ui.dialog_closed("saved-list");
    if ui.key("escape") {
        close = true;
    }
    ui.dialog("saved-list", "Saved transactions", 560, |ui| {
        ui.group(|ui| {
            ui.row(|ui| {
                ui.hint("Filter").grow();
                ui.clearable_field("Filter saved", "Clear the filter", &mut filter);
            });
        });
        if mine.is_empty() && others.is_empty() {
            ui.group(|ui| ui.label("No saved transaction matches."));
        } else {
            let cols = vec![
                Column {
                    weight: 2,
                    ..col("Name")
                },
                Column {
                    weight: 3,
                    ..col("Details")
                },
            ];
            // Table rows, so the keyboard reaches them.
            ui.table("", cols, |ui| {
                for (i, s) in mine.iter().chain(&others).enumerate() {
                    let name = s.str("name");
                    let why = problem(s);
                    let mut about = Vec::new();
                    if !s.str("payee").is_empty() && s.str("payee") != name {
                        about.push(s.str("payee").to_owned());
                    }
                    if i >= mine.len() {
                        about.push(format!("in {}", account_name(s)));
                    }
                    about.push(sum_text(s.list("lines").len(), s.str("total")));
                    let about = about.join(", ");
                    let id = format!("pick:{}", s.str("id"));
                    let row = ui.table_row(&id, false, true, |ui| {
                        ui.row(|ui| {
                            ui.tip(name).grow();
                            ui.label(name);
                            if !why.is_empty() {
                                ui.tip(why.clone());
                                ui.badge(ATTENTION, Tone::Warning);
                            }
                        });
                        ui.tip(about.clone()).tone(Tone::Secondary);
                        ui.label(about.clone());
                    });
                    ui.keyboard_row(format!("Use {name}: {about}"));
                    if row.clicked() {
                        picked = Some(s.clone());
                    }
                }
            });
        }
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if let Some(s) = picked {
        if s.at("account").is_null() && money {
            open_in(app, s.str("id"), here.str("id"));
        } else {
            use_one(app, &s);
        }
    } else if !close {
        app.saved.picker = Some(filter);
    }
}

// ----- save for reuse… --------------------------------------------------------------------

/// Whether a register row's transaction can be saved for reuse: asked once per
/// transaction until the book changes.
pub(crate) fn can_save(app: &mut App, account: &str, rows: &[Value]) {
    let header = app.register.header.at("account").clone();
    let st = &mut app.saved.can_save;
    if st.0 != app.generation || st.1 != account {
        *st = (app.generation, account.to_owned(), HashMap::new());
    }
    if !matches!(header.str("type"), "asset" | "liability") {
        return;
    }
    let mut ask: Vec<String> = rows
        .iter()
        .map(|r| r.str("txn"))
        .filter(|t| !t.is_empty() && !st.2.contains_key(*t))
        .map(str::to_owned)
        .collect();
    ask.sort_unstable();
    ask.dedup();
    if ask.is_empty() {
        return;
    }
    let yes = app
        .backend
        .invoke(
            "saved_txn.can_save",
            json!({"account": account, "txns": ask}),
        )
        .unwrap_or_default();
    for t in ask {
        let on = yes.list("txns").iter().any(|x| x.as_str() == Some(&t));
        app.saved.can_save.2.insert(t, on);
    }
}

pub(crate) fn can_save_row(app: &App, txn: &str) -> bool {
    app.saved.can_save.2.get(txn) == Some(&true)
}

/// Save for reuse…: the form filled in from a transaction. Nothing is saved yet.
pub(crate) fn from_txn(app: &mut App, txn: &str) {
    let account = app.register.header.at("account").str("id").to_owned();
    let seen = app.backend.invoke(
        "saved_txn.from_txn",
        json!({"txn": txn, "account": account, "preview": true}),
    );
    match seen {
        Ok(s) => {
            let mut f = filled(app, &s);
            f.editing = None;
            app.saved.form = Some(f);
        }
        Err(e) => app.notify_error(&e),
    }
}

// ----- the form ---------------------------------------------------------------------------

pub(crate) fn open_new(app: &mut App) {
    app.saved.form = Some(Form {
        lines: vec![Line::default()],
        suggest: true,
        ..Form::default()
    });
}

fn edit(app: &mut App, s: &Value) {
    let f = filled(app, s);
    app.saved.form = Some(f);
}

fn filled(app: &mut App, s: &Value) -> Form {
    let on = tags::options(app);
    let lines = s
        .list("lines")
        .iter()
        .map(|l| {
            let mut hidden = json!({});
            for (key, module) in TAG_KEYS {
                let gone = l.at("tag_names").at(key).is_null() && !l.str(key).is_empty();
                if !app.module_on(module) && !l.at(key).is_null() && !gone {
                    set(&mut hidden, key, l.at(key).clone());
                }
            }
            if !on.billable && !l.at("billable").is_null() {
                set(&mut hidden, "billable", l.at("billable").clone());
            }
            Line {
                category: l.str("account_name").to_owned(),
                memo: l.str("memo").to_owned(),
                amount: l.str("amount").to_owned(),
                percent: l.str("percent").to_owned(),
                tags: Tags::from_names(l.at("tag_names")),
                hidden,
            }
        })
        .collect();
    let percent = s.str("amounts") == "percent";
    Form {
        editing: Some(s.str("id").to_owned()),
        name: s.str("name").to_owned(),
        payee: s.str("payee").to_owned(),
        account: s.at("account").str("full_name").to_owned(),
        money_in: s.str("direction") == "in",
        percent,
        memo: s.str("memo").to_owned(),
        total: if percent {
            s.str("total").to_owned()
        } else {
            String::new()
        },
        lines,
        suggest: s.at("suggest").as_bool() != Some(false),
        error: None,
    }
}

/// A typed number, or what is wrong with it.
fn number(text: &str) -> Result<Option<Decimal>, String> {
    fmt::parse_entry(text)
}

fn blank(l: &Line) -> bool {
    [&l.category, &l.memo, &l.amount, &l.percent]
        .iter()
        .all(|t| t.trim().is_empty())
}

/// The sum of the typed amounts or percents, when every one can be read.
fn sum(lines: &[Line], percent: bool) -> Option<Decimal> {
    lines.iter().try_fold(Decimal::ZERO, |a, l| {
        let text = if percent { &l.percent } else { &l.amount };
        a.checked_add(number(text).ok()?.unwrap_or_default())
    })
}

/// Whether the form has everything Save needs.
fn complete(f: &Form) -> bool {
    let used: Vec<&Line> = f.lines.iter().filter(|l| !blank(l)).collect();
    let named = !f.name.trim().is_empty() || !f.payee.trim().is_empty();
    let lines = !used.is_empty()
        && used.iter().all(|l| {
            let text = if f.percent { &l.percent } else { &l.amount };
            let n = number(text).ok().flatten().unwrap_or_default();
            !l.category.trim().is_empty()
                && if f.percent {
                    n > Decimal::ZERO
                } else {
                    !n.is_zero()
                }
        });
    let adds_up = sum(&f.lines, f.percent).is_some_and(|s| {
        if f.percent {
            s == Decimal::ONE_HUNDRED
        } else {
            s > Decimal::ZERO
        }
    });
    let total = !f.percent || number(&f.total).is_ok_and(|t| t.is_none_or(|t| t > Decimal::ZERO));
    named && lines && adds_up && total
}

/// Why the amounts can't become percents, if they can't.
fn no_percents(f: &Form) -> Option<&'static str> {
    let negative = f.lines.iter().any(|l| {
        number(&l.amount)
            .ok()
            .flatten()
            .is_some_and(|a| a < Decimal::ZERO)
    });
    (!f.percent && negative).then_some("A total can't be divided while a line is negative.")
}

/// Percents to two decimals from the typed amounts; the difference goes to the first
/// line.
fn to_percents(f: &mut Form) {
    let Some(total) = sum(&f.lines, false).filter(|t| *t > Decimal::ZERO) else {
        return;
    };
    let mut left = Decimal::ONE_HUNDRED;
    let mut first = None;
    for (i, l) in f.lines.iter_mut().enumerate() {
        let Some(a) = number(&l.amount).ok().flatten() else {
            continue;
        };
        let p = a
            .checked_mul(Decimal::ONE_HUNDRED)
            .and_then(|x| x.checked_div(total))
            .unwrap_or_default()
            .round_dp(2);
        left -= p;
        l.percent = p.normalize().to_string();
        first.get_or_insert((i, p));
    }
    if let Some((i, p)) = first
        && let Some(l) = f.lines.get_mut(i)
    {
        l.percent = (p + left).normalize().to_string();
    }
}

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.saved.form.take() else {
        return;
    };
    let on = tags::options(app);
    let money = money_accounts(app);
    let categories: Vec<String> = array(app.ask_kept("account.list", json!({})))
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true) && a.str("subtype") != "security")
        .map(|a| a.str("full_name").to_owned())
        .filter(|n| *n != f.account)
        .collect();
    let mut save = false;
    let mut cancel = ui.dialog_closed("saved-form");
    let title = if f.editing.is_some() {
        "Edit saved transaction"
    } else {
        "New saved transaction"
    };
    let currency = app
        .ask_kept("account.list", json!({}))
        .and_then(|l| {
            l.as_array()?
                .iter()
                .find(|a| a.str("full_name") == f.account)
                .map(|a| a.str("commodity").to_owned())
        })
        .or_else(|| {
            app.ask_kept("book.info", json!({}))
                .map(|b| b.str("base_currency").to_owned())
        })
        .unwrap_or_default();
    let dp = mk_core::currency::minor_units(&currency);
    ui.dialog("saved-form", title, 680, |ui| {
        let at = |f: &Form, p: Place| {
            f.error
                .as_ref()
                .filter(|(x, _)| *x == p)
                .map(|(_, m)| m.clone())
        };
        ui.group(|ui| {
            ui.form("Name", |ui| {
                ui.width(260)
                    .hint(f.payee.clone())
                    .error(at(&f, Place::Name));
                ui.field("Saved name", &mut f.name);
            });
            ui.form("Payee", |ui| {
                ui.width(260).error(at(&f, Place::Payee));
                ui.field("Saved payee", &mut f.payee);
            });
            ui.form("Account", |ui| {
                pick(ui, "Saved account", &mut f.account, &money, Some(ANY));
                if let Some(e) = at(&f, Place::Account) {
                    ui.error_text(e);
                }
            });
            ui.form("", |ui| {
                ui.radio(&mut f.money_in, false, "Money out");
                ui.radio(&mut f.money_in, true, "Money in");
            });
            let why = no_percents(&f);
            ui.form("Amounts", |ui| {
                ui.radio(&mut f.percent, false, "The same each time");
                let was = f.percent;
                ui.enabled(why.is_none());
                ui.radio(&mut f.percent, true, "Type the total, then divide it");
                if f.percent && !was {
                    to_percents(&mut f);
                }
            });
            if let Some(why) = why {
                ui.form("", |ui| ui.secondary(why));
            }
            ui.form("Memo", |ui| {
                ui.width(260).error(at(&f, Place::Memo));
                ui.field("Saved memo", &mut f.memo);
            });
        });
        lines_part(ui, &mut f, &on, &categories);
        ui.group(|ui| {
            let sum = sum(&f.lines, f.percent);
            if f.percent {
                let left = sum.map_or_else(
                    || "enter the percents first".to_owned(),
                    |s| format!("{} %", (Decimal::ONE_HUNDRED - s).normalize()),
                );
                ui.label(format!("Left to assign {left}"));
                ui.form("Usual total", |ui| {
                    let wrong = number(&f.total).err().or_else(|| at(&f, Place::Total));
                    ui.width(120).hint("Ask me").mono().error(wrong);
                    ui.field("Usual total", &mut f.total);
                });
            } else {
                let total = sum.map_or_else(
                    || "enter the amounts first".to_owned(),
                    |s| fmt::group(&mk_core::currency::format_amount(s, Some(dp))),
                );
                ui.label(format!("Total {total}"));
            }
            ui.checkbox(&mut f.suggest, "Offer this when I type the payee");
            if let Some(e) = at(&f, Place::Bottom) {
                ui.error_text(e);
            }
        });
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
            ui.enabled(complete(&f));
            if ui.primary("Save").clicked() {
                save = true;
            }
        });
    });
    if cancel {
        return;
    }
    if save {
        // Empty lines are left out, so "Line 2" in a refusal is the second one kept.
        f.lines.retain(|l| !blank(l));
        match save_form(app, &f, &on) {
            Ok(name) => {
                app.notify(format!("Saved {name}"));
                return;
            }
            Err(e) => f.error = Some(place(&e)),
        }
    }
    app.saved.form = Some(f);
}

fn lines_part(ui: &mut Ui, f: &mut Form, on: &TagsOn, categories: &[String]) {
    let mut remove = None;
    let many = f.lines.len() > 1;
    let (percent, error) = (f.percent, f.error.clone());
    ui.card("Lines", |ui| {
        for (i, l) in f.lines.iter_mut().enumerate() {
            let n = i + 1;
            let text = if percent {
                &mut l.percent
            } else {
                &mut l.amount
            };
            let wrong = number(text).err();
            ui.row(|ui| {
                pick(
                    ui,
                    &format!("Line {n} category"),
                    &mut l.category,
                    categories,
                    None,
                );
                ui.hint("Memo").grow();
                ui.field(&format!("Line {n} memo"), &mut l.memo);
                let word = if percent { "percent" } else { "amount" };
                ui.hint(if percent { "Percent" } else { "Amount" })
                    .width(100)
                    .mono()
                    .error(wrong);
                ui.field(&format!("Line {n} {word}"), text);
                ui.enabled(many);
                if ui
                    .icon_button("close", &format!("Remove line {n}"), false)
                    .clicked()
                {
                    remove = Some(i);
                }
            });
            if on.any() {
                tag_pickers(ui, n, on, &mut l.tags);
            }
            if let Some((_, e)) = error.as_ref().filter(|(p, _)| *p == Place::Line(i)) {
                ui.error_text(format!("Line {n}: {e}"));
            }
        }
        ui.row(|ui| {
            if ui.button("Add line").clicked() {
                f.lines.push(Line::default());
            }
        });
    });
    if let Some(i) = remove {
        f.lines.remove(i);
        f.error = None;
    }
}

/// A line's tag pickers, each with its caption, on as many rows as they need.
fn tag_pickers(ui: &mut Ui, n: usize, on: &TagsOn, t: &mut Tags) {
    ui.wrap(|ui| {
        for (title, list, v) in [
            ("class", &on.classes, &mut t.class),
            ("location", &on.locations, &mut t.location),
            ("fund", &on.funds, &mut t.fund),
        ] {
            if let Some(list) = list {
                ui.caption(title_case(title));
                tags::picker(ui, &format!("Line {n} {title}"), v, list);
            }
        }
        if let Some(list) = &on.projects {
            ui.caption("Project");
            if tags::picker(ui, &format!("Line {n} project"), &mut t.project, list) {
                tags::project_picked(on, t);
            }
            if on.billable && !t.project.is_empty() {
                ui.named(format!("Line {n} billable"));
                ui.checkbox(&mut t.billable, "Billable");
            }
        }
    });
}

fn title_case(word: &str) -> String {
    super::util::display_name(word)
}

fn save_form(app: &mut App, f: &Form, on: &TagsOn) -> Result<String, String> {
    let typed = |t: &str| -> Result<Value, String> {
        Ok(number(t)?.map_or(Value::Null, |d| json!(d.to_string())))
    };
    let mut lines = Vec::with_capacity(f.lines.len());
    for l in &f.lines {
        let mut v = json!({"account": l.category.trim(), "memo": l.memo.trim()});
        let (key, text) = if f.percent {
            ("percent", &l.percent)
        } else {
            ("amount", &l.amount)
        };
        set(&mut v, key, typed(text)?);
        l.tags.apply(&mut v, on);
        for (k, x) in l.hidden.as_object().into_iter().flatten() {
            set(&mut v, k, x.clone());
        }
        lines.push(v);
    }
    let text = |t: &str| {
        let t = t.trim();
        if t.is_empty() { Value::Null } else { json!(t) }
    };
    let name = if f.name.trim().is_empty() {
        // The payee, as the spec's default; the command shortens a long one.
        ""
    } else {
        f.name.trim()
    };
    let mut args = json!({
        "name": name,
        "payee": text(&f.payee),
        "memo": text(&f.memo),
        "account": text(&f.account),
        "direction": if f.money_in { "in" } else { "out" },
        "amounts": if f.percent { "percent" } else { "fixed" },
        "total": if f.percent { typed(&f.total)? } else { Value::Null },
        "lines": lines,
        "suggest": f.suggest,
    });
    let result = match &f.editing {
        Some(id) => {
            set(&mut args, "saved_txn", json!(id));
            app.run("saved_txn.update", args)
        }
        None => app.run("saved_txn.create", args),
    };
    result
        .map(|s| s.str("name").to_owned())
        .map_err(|e| e.display())
}

// ----- delete -----------------------------------------------------------------------------

fn delete_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, name)) = app.saved.confirm_delete.clone() else {
        return;
    };
    let mut close = ui.dialog_closed("delete-saved");
    ui.dialog("delete-saved", &format!("Delete {name}?"), 440, |ui| {
        ui.label("Transactions already entered from it stay in the books.");
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                close = true;
            }
            if ui.primary("Delete saved transaction").clicked() {
                match app.run("saved_txn.delete", json!({"saved_txn": id})) {
                    Ok(_) => app.notify_with(format!("{name} deleted"), MessageAction::Undo),
                    Err(e) => app.notify_error(&e),
                }
                close = true;
            }
        });
    });
    if close {
        app.saved.confirm_delete = None;
    }
}

/// The dialogs, over Scheduled and over a register.
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    picker_dialog(app, ui);
    form_dialog(app, ui);
    choose_dialog(app, ui);
    delete_dialog(app, ui);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn form(amounts: &[&str]) -> Form {
        Form {
            lines: amounts
                .iter()
                .map(|a| Line {
                    category: "X".into(),
                    amount: (*a).into(),
                    ..Line::default()
                })
                .collect(),
            ..Form::default()
        }
    }

    #[test]
    fn amounts_become_percents_with_the_difference_on_the_first_line() {
        let mut f = form(&["10.00", "10.00", "10.00"]);
        to_percents(&mut f);
        let p: Vec<&str> = f.lines.iter().map(|l| l.percent.as_str()).collect();
        assert_eq!(p, ["33.34", "33.33", "33.33"]);
        assert_eq!(sum(&f.lines, true), Some(Decimal::ONE_HUNDRED));
    }

    #[test]
    fn a_negative_line_rules_out_percents() {
        assert!(no_percents(&form(&["10", "-2"])).is_some());
        assert!(no_percents(&form(&["10", "2"])).is_none());
    }

    #[test]
    fn refusals_show_where_they_belong() {
        let (p, m) = place("Line 2: choose a category.");
        assert_eq!((p, m.as_str()), (Place::Line(1), "Choose a category."));
        assert_eq!(place("Give it a name.").0, Place::Name);
        assert_eq!(
            place("The percents add up to 99, not 100.").0,
            Place::Bottom
        );
        let (p, m) = place("Account: Visa is archived.");
        assert_eq!((p, m.as_str()), (Place::Account, "Visa is archived."));
    }
}
