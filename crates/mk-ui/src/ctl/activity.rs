//! A brokerage account's Activity (app-desktop.md revision 44): filters, a menu on
//! every row, the form for cash and transfer rows, and the activity an import could
//! not record (connectivity-brokerage.md revision 4) with Record as…, It's already
//! entered… and Ignore, which import review shows too.

use serde_json::{Value, json};

use super::form::set;
use super::ui::{Column, Tone, Ui, col, col_num};
use super::util::{Json, array};
use super::{App, MessageAction, View};
use crate::fmt;

const RECONCILED: &str = "Reconciled: undo the reconciliation to change it";
/// Transactions offered by It's already entered….
const NEAREST: usize = 30;

/// What the table shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Trades,
    Income,
    Cash,
    NotRecorded,
}

#[derive(Debug, Default)]
pub(crate) struct ActivityState {
    /// The account the filter was chosen in.
    account: String,
    filter: Filter,
    show_ignored: bool,
    confirm: Option<Confirm>,
    cash: Option<CashForm>,
    link: Option<LinkForm>,
}

/// Void… or Delete…, asked first.
#[derive(Debug, Clone)]
struct Confirm {
    void: bool,
    txn: String,
    what: String,
    error: Option<String>,
}

/// The form of a cash or transfer row, or of an activity recorded as cash.
#[derive(Debug, Clone, Default)]
struct CashForm {
    record: Option<String>,
    /// The transaction as stored, when one is edited.
    stored: Value,
    account: String,
    date: String,
    payee: String,
    category: String,
    search: String,
    amount: String,
    memo: String,
    error: Option<String>,
}

/// Choosing the transaction an activity was already entered as.
#[derive(Debug, Clone, Default)]
struct LinkForm {
    row: String,
    what: String,
    /// (transaction, its line).
    options: Vec<(String, String)>,
    chosen: Option<String>,
    error: Option<String>,
}

/// An account's activity that is not recorded, and what of it is ignored.
#[derive(Debug, Default)]
pub(crate) struct Loose {
    open: Vec<Value>,
    ignored: Vec<Value>,
}

impl Loose {
    pub(crate) fn load(app: &mut App, account: &str) -> Loose {
        if account.is_empty() || !super::investments::enabled(app) {
            return Loose::default();
        }
        let mut get = |ignored: bool| {
            array(app.read(
                "inv.unrecorded",
                json!({"account": account, "ignored": ignored}),
            ))
        };
        Loose {
            open: get(false),
            ignored: get(true),
        }
    }
}

/// Open an account's Activity on Not recorded (Home → Attention).
pub(crate) fn open_unrecorded(app: &mut App, account: &str) {
    app.inv.tab = 1;
    app.inv.act.account = account.to_owned();
    app.inv.act.filter = Filter::NotRecorded;
    app.inv.act.show_ignored = false;
    app.navigate(View::Register {
        account: account.to_owned(),
    });
}

fn filter_of(r: &Value) -> Filter {
    match r.str("action") {
        "" => Filter::Cash,
        "dividend" | "interest" | "fee" | "return_of_capital" | "bond_interest" | "crypto_fee"
        | "crypto_reward" => Filter::Income,
        _ => Filter::Trades,
    }
}

fn money(ui: &mut Ui, text: &str) {
    ui.tone(if fmt::is_negative(text) {
        Tone::Decrease
    } else {
        Tone::Normal
    });
    ui.amount(fmt::group(text));
}

fn sized(width: i32, c: Column) -> Column {
    Column { width, ..c }
}

pub(crate) fn tab(app: &mut App, ui: &mut Ui, account: &str) {
    let Some(a) = app.read("inv.activity", json!({"account": account})) else {
        return;
    };
    let id = a.str("account").to_owned();
    if app.inv.act.account != id {
        app.inv.act.account = id.clone();
        app.inv.act.filter = Filter::All;
        app.inv.act.show_ignored = false;
    }
    let loose = Loose::load(app, &id);
    let n = loose.open.len();
    // Ignored activity stays in reach, so that it can be brought back.
    let offered = n > 0 || !loose.ignored.is_empty();
    if !offered && app.inv.act.filter == Filter::NotRecorded {
        app.inv.act.filter = Filter::All;
    }
    ui.row(|ui| {
        let mut filters = vec![
            (Filter::All, "All".to_owned()),
            (Filter::Trades, "Trades".to_owned()),
            (Filter::Income, "Income and fees".to_owned()),
            (Filter::Cash, "Cash and transfers".to_owned()),
        ];
        if offered {
            filters.push((Filter::NotRecorded, format!("Not recorded ({n})")));
        }
        for (f, label) in filters {
            if ui.toggle(label, app.inv.act.filter == f).clicked() {
                app.inv.act.filter = f;
            }
        }
    });
    if app.inv.act.filter == Filter::NotRecorded {
        not_recorded(app, ui, &loose);
    } else {
        recorded(app, ui, &id, &a);
    }
    dialogs(app, ui);
}

/// What a row's menu or a click on it asks for.
enum Ask {
    Open(Value),
    Confirm(bool, String, String),
    Restore(String),
    Reconciled,
}

fn recorded(app: &mut App, ui: &mut Ui, account: &str, a: &Value) {
    // The command lists oldest first with running cash balances; Sort transactions
    // by date (revision 27) only changes the order they are shown in.
    let filter = app.inv.act.filter;
    let mut rows: Vec<Value> = a
        .list("rows")
        .iter()
        .filter(|r| filter == Filter::All || filter_of(r) == filter)
        .cloned()
        .collect();
    if app.config.date_order == crate::DateOrder::Descending {
        rows.reverse();
    }
    let cols = vec![
        sized(110, col("Date")),
        sized(130, col("Action")),
        Column {
            weight: 2,
            ..col("Security")
        },
        sized(90, col_num("Shares")),
        sized(90, col_num("Price")),
        sized(100, col_num("Commission")),
        sized(120, col_num("Cash amount")),
        sized(120, col_num("Cash balance")),
        sized(48, col("")),
    ];
    let mut ask = None;
    ui.table("Activity", cols, |ui| {
        for r in &rows {
            if let Some(x) = recorded_row(ui, r) {
                ask = Some(x);
            }
        }
    });
    if rows.is_empty() {
        ui.secondary("Nothing here.");
    }
    match ask {
        Some(Ask::Open(r)) if r.at("voided").as_bool() == Some(true) => {
            app.notify("This transaction is voided: restore it to change it.");
        }
        Some(Ask::Open(r)) => open_row(app, account, &r),
        Some(Ask::Confirm(void, txn, what)) => {
            app.inv.act.confirm = Some(Confirm {
                void,
                txn,
                what,
                error: None,
            });
        }
        Some(Ask::Restore(txn)) => match app.run("txn.unvoid", json!({"id": txn})) {
            Ok(_) => app.notify_with("Transaction restored.", MessageAction::Undo),
            Err(e) => app.notify(super::inv_more::plain(&e.display())),
        },
        Some(Ask::Reconciled) => app.notify(format!("{RECONCILED}.")),
        None => {}
    }
}

fn recorded_row(ui: &mut Ui, r: &Value) -> Option<Ask> {
    let voided = r.at("voided").as_bool() == Some(true);
    let reconciled = r.at("reconciled").as_bool() == Some(true);
    let what = if r.at("action").is_null() {
        format!("Transfer {}", r.str("other"))
    } else {
        r.str("label").to_owned()
    };
    let words = format!(
        "{} {} {} {}, cash {}",
        fmt::date(r.str("date")),
        what,
        r.str("symbol"),
        r.str("shares"),
        r.str("cash")
    );
    let entries: &[&str] = if reconciled {
        &[RECONCILED]
    } else if voided {
        &["Restore", "Delete…"]
    } else {
        &["Edit…", "Void…", "Delete…"]
    };
    let mut picked = None;
    let resp = ui.table_row(&format!("Activity {words}"), false, true, |ui| {
        ui.strike(voided);
        ui.label(fmt::date(r.str("date")));
        ui.strike(voided).tip(what.clone());
        ui.label(what.clone());
        ui.strike(voided);
        ui.label(r.str("symbol"));
        ui.strike(voided).mono();
        ui.amount(r.str("shares"));
        ui.strike(voided).mono();
        ui.amount(fmt::group(r.str("price")));
        ui.strike(voided).mono();
        ui.amount(fmt::group(r.str("commission")));
        ui.strike(voided);
        money(ui, r.str("cash"));
        ui.strike(voided);
        money(ui, r.str("balance"));
        let names: Vec<String> = entries.iter().map(|e| (*e).to_owned()).collect();
        ui.named(format!(
            "Actions for {} {} {what}, cash {}",
            fmt::date(r.str("date")),
            r.str("symbol"),
            r.str("cash")
        ));
        picked = ui.menu("…", &names).chosen;
    });
    ui.row_menu(entries);
    if let Some(Some(i)) = resp.secondary {
        picked = Some(i);
    }
    let txn = r.str("txn").to_owned();
    if let Some(entry) = picked.and_then(|i| entries.get(i)) {
        return Some(match *entry {
            "Edit…" => Ask::Open(r.clone()),
            "Void…" => Ask::Confirm(true, txn, words),
            "Delete…" => Ask::Confirm(false, txn, words),
            "Restore" => Ask::Restore(txn),
            _ => Ask::Reconciled,
        });
    }
    // A click (or Enter) opens the row (revision 24).
    resp.clicked().then(|| {
        if reconciled {
            Ask::Reconciled
        } else {
            Ask::Open(r.clone())
        }
    })
}

/// Open a row's form: the action's own, the cash form, or the split editor.
fn open_row(app: &mut App, account: &str, r: &Value) {
    let txn = r.str("txn").to_owned();
    let action = r.str("action");
    if !action.is_empty() {
        if super::inv_more::open_edit(app, &txn, account) {
            return;
        }
        if super::investments::ACTIONS
            .iter()
            .any(|(k, _)| *k == action)
        {
            super::investments::open_edit(app, &txn, account);
            return;
        }
    }
    let Some(t) = app.read("txn.get", json!({"id": txn})) else {
        return;
    };
    let splits = t.list("splits");
    let mine = splits.iter().find(|s| s.str("account") == account);
    let other = splits.iter().find(|s| s.str("account") != account);
    // Two splits in one currency fit the form; anything else is edited as splits.
    if action.is_empty()
        && splits.len() == 2
        && let (Some(mine), Some(other)) = (mine, other)
        && splits.iter().all(|s| s.at("value") == s.at("quantity"))
    {
        app.inv.act.cash = Some(CashForm {
            account: account.to_owned(),
            date: fmt::date(t.str("date")),
            payee: t.str("payee").to_owned(),
            category: full_name(app, other.str("account")),
            amount: mine.str("value").to_owned(),
            memo: t.str("memo").to_owned(),
            stored: t.clone(),
            ..CashForm::default()
        });
        return;
    }
    let register = splits
        .iter()
        .map(|s| s.str("account").to_owned())
        .find(|a| a != account && !super::investments::is_brokerage(app, a));
    super::inv_more::show_splits(app, &txn, register);
}

fn full_name(app: &mut App, account: &str) -> String {
    app.read("account.get", json!({"account": account}))
        .map(|a| a.str("full_name").to_owned())
        .unwrap_or_default()
}

// ----- not recorded -----------------------------------------------------------------

/// An activity in a few words, for accessible names.
fn words(r: &Value) -> String {
    let mut out = fmt::date(r.str("date"));
    for part in [r.str("symbol").to_owned(), fmt::group(r.str("amount"))] {
        if !part.is_empty() {
            out.push(' ');
            out.push_str(&part);
        }
    }
    out
}

fn not_recorded(app: &mut App, ui: &mut Ui, loose: &Loose) {
    let ignored = app.inv.act.show_ignored;
    ui.secondary("Your brokerage sent this activity, but MoneyKeep could not record it by itself.");
    let cols = vec![
        sized(110, col("Date")),
        sized(90, col("Security")),
        sized(80, col_num("Shares")),
        sized(80, col_num("Price")),
        sized(110, col_num("Amount")),
        Column {
            weight: 2,
            ..col("Why")
        },
        sized(390, col("")),
    ];
    let rows = if ignored { &loose.ignored } else { &loose.open };
    ui.table("Not recorded", cols, |ui| {
        for r in rows {
            let label = format!("Not recorded {}: {}", words(r), r.str("reason"));
            ui.table_row(&label, false, false, |ui| {
                ui.label(fmt::date(r.str("date")));
                ui.label(r.str("symbol"));
                ui.mono();
                ui.amount(r.str("quantity"));
                ui.mono();
                ui.amount(fmt::group(r.str("price")));
                money(ui, r.str("amount"));
                ui.tip(r.str("reason"));
                ui.label(r.str("reason"));
                ui.row(|ui| actions(app, ui, r, ignored));
            });
        }
    });
    if rows.is_empty() {
        ui.secondary("Nothing here.");
    }
    ui.row(|ui| {
        ui.checkbox(&mut app.inv.act.show_ignored, "Show ignored");
    });
}

/// Record as…, It's already entered… and Ignore; Bring back for an ignored one.
fn actions(app: &mut App, ui: &mut Ui, r: &Value, ignored: bool) {
    let row = r.str("row").to_owned();
    let w = words(r);
    if ignored {
        ui.named(format!("Bring back {w}"));
        if ui.button("Bring back").clicked() {
            ignore(app, &row, false);
        }
        return;
    }
    // A bond or CD past its maturity: redeeming it comes first.
    let redeem = r.str("suggested") == "bond_redeem";
    let names: Vec<String> = redeem
        .then_some("Matured: record the redemption")
        .into_iter()
        .chain(std::iter::once("Cash"))
        .chain(super::investments::ACTIONS.iter().map(|(_, l)| *l))
        .chain(super::inv_more::GROUPS.iter().map(|(_, l)| *l))
        .map(str::to_owned)
        .collect();
    ui.named(format!("Record {w} as…"));
    if let Some(i) = ui.menu("Record as…", &names).chosen {
        match (redeem, i.checked_sub(1)) {
            (true, None) => open_redemption(app, r),
            (true, Some(rest)) => open_record(app, r, rest),
            (false, _) => open_record(app, r, i),
        }
    }
    ui.named(format!("{w} is already entered…"));
    if ui.button("It's already entered…").clicked() {
        open_link(app, r);
    }
    ui.named(format!("Ignore {w}"));
    if ui.button("Ignore").clicked() {
        ignore(app, &row, true);
    }
}

/// The same actions under a "Not supported" row of an import review.
pub(crate) fn import_actions(app: &mut App, ui: &mut Ui, loose: &Loose, r: &Value, label: &str) {
    let fingerprint = r.str("fingerprint");
    let find = |list: &[Value]| {
        list.iter()
            .find(|l| !fingerprint.is_empty() && l.str("fingerprint") == fingerprint)
            .cloned()
    };
    let open = find(&loose.open);
    let ignored = open.is_none();
    let Some(found) = open.or_else(|| find(&loose.ignored)) else {
        return;
    };
    ui.table_row(&format!("{label} actions"), false, false, |ui| {
        ui.label("");
        ui.row(|ui| actions(app, ui, &found, ignored));
    });
}

fn ignore(app: &mut App, row: &str, ignored: bool) {
    match app.run("inv.ignore_row", json!({"row": row, "ignored": ignored})) {
        Ok(_) if ignored => app.notify_with("Activity ignored.", MessageAction::Undo),
        Ok(_) => app.notify_with("Activity brought back.", MessageAction::Undo),
        Err(e) => app.notify_error(&e),
    }
}

/// Run `inv.record_row`: what the action forms do when they record an activity.
pub(crate) fn record(
    app: &mut App,
    row: &str,
    action: &str,
    args: Value,
) -> Result<Value, crate::UiError> {
    app.run(
        "inv.record_row",
        json!({"row": row, "action": action, "args": args}),
    )
}

/// The redemption form of a matured bond or CD, for this activity.
fn open_redemption(app: &mut App, r: &Value) {
    super::inv_more::open_redeem(app, r.str("account"), r.str("symbol"));
    if let Some(f) = &mut app.inv.obc {
        f.record = Some(r.str("row").to_owned());
        f.date = fmt::date(r.str("date"));
    }
}

/// Open the form for entry `choice` of Record as…, filled in from the activity.
fn open_record(app: &mut App, r: &Value, choice: usize) {
    let row = Some(r.str("row").to_owned());
    let account = r.str("account").to_owned();
    let date = fmt::date(r.str("date"));
    let Some(choice) = choice.checked_sub(1) else {
        app.inv.act.cash = Some(CashForm {
            record: row,
            account,
            date,
            amount: r.str("amount").to_owned(),
            ..CashForm::default()
        });
        return;
    };
    // Only a security the book knows can be filled in.
    let security = match r.str("symbol") {
        "" => String::new(),
        s => app
            .backend
            .invoke("security.get", json!({"security": s}))
            .map(|s| s.str("symbol").to_owned())
            .unwrap_or_default(),
    };
    let nonzero = |key: &str| {
        let t = r.str(key).trim_start_matches('-');
        if fmt::is_zero(t) {
            String::new()
        } else {
            t.to_owned()
        }
    };
    let (quantity, price, amount) = (nonzero("quantity"), nonzero("price"), nonzero("amount"));
    let core = super::investments::ACTIONS.len();
    if let Some((key, _)) = super::investments::ACTIONS.get(choice) {
        super::investments::open_form(app, key, &account);
        if let Some(f) = &mut app.inv.form {
            f.record = row;
            f.date = date;
            f.security = security;
            f.quantity = quantity;
            f.price = price;
            f.total_edited = !amount.is_empty() && matches!(*key, "buy" | "sell" | "reinvest");
            f.total = amount;
        }
    } else if let Some((key, _)) = choice
        .checked_sub(core)
        .and_then(|i| super::inv_more::GROUPS.get(i))
    {
        super::inv_more::open(app, key, &account);
        if let Some(f) = &mut app.inv.obc {
            f.record = row;
            f.date = date;
            f.security = security;
            f.quantity = quantity;
            f.price = price;
            f.amount = amount;
        }
    }
}

/// The transactions an activity may already be entered as, nearest date first.
fn open_link(app: &mut App, r: &Value) {
    let Some(a) = app.read("inv.activity", json!({"account": r.str("account")})) else {
        return;
    };
    let day = |s: &str| s.parse::<mk_core::Date>().ok();
    let at = day(r.str("date"));
    let mut near: Vec<(i64, String, String)> = a
        .list("rows")
        .iter()
        .filter(|x| {
            x.at("voided").as_bool() != Some(true) && x.at("imported").as_bool() != Some(true)
        })
        .map(|x| {
            let away = match (at, day(x.str("date"))) {
                (Some(a), Some(b)) => a.days_until(b).abs(),
                _ => i64::MAX,
            };
            let what = match x.str("payee") {
                "" if x.at("action").is_null() => format!("Transfer {}", x.str("other")),
                "" => format!("{} {}", x.str("label"), x.str("symbol")),
                p => p.to_owned(),
            };
            let line = format!(
                "{}  {}  {}",
                fmt::date(x.str("date")),
                what.trim(),
                fmt::group(x.str("cash"))
            );
            (away, x.str("txn").to_owned(), line)
        })
        .collect();
    near.sort_by_key(|(away, ..)| *away);
    app.inv.act.link = Some(LinkForm {
        row: r.str("row").to_owned(),
        what: words(r),
        options: near
            .into_iter()
            .take(NEAREST)
            .map(|(_, t, l)| (t, l))
            .collect(),
        ..LinkForm::default()
    });
}

// ----- dialogs -----------------------------------------------------------------------

pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    cash_dialog(app, ui);
    link_dialog(app, ui);
    confirm_dialog(app, ui);
}

fn confirm_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut c) = app.inv.act.confirm.take() else {
        return;
    };
    let mut close = ui.dialog_closed("activity-confirm") || ui.key("escape");
    let mut go = false;
    let (verb, question, command, done) = if c.void {
        (
            "Void transaction",
            "Void this transaction? It stays in the list, crossed out, and stops counting.",
            "txn.void",
            "Transaction voided.",
        )
    } else {
        (
            "Delete transaction",
            "Delete this transaction? You can undo it afterwards.",
            "txn.delete",
            "Transaction deleted.",
        )
    };
    ui.dialog("activity-confirm", verb, 460, |ui| {
        ui.label(question);
        ui.secondary(c.what.clone());
        if let Some(e) = c.error.clone() {
            ui.error_text(e);
        }
        ui.actions(|ui| {
            if ui.button("Keep it").clicked() {
                close = true;
            }
            if ui.primary(verb).clicked() {
                go = true;
            }
        });
    });
    if go {
        match app.run(command, json!({"id": c.txn})) {
            Ok(_) => {
                app.notify_with(done, MessageAction::Undo);
                return;
            }
            Err(e) => c.error = Some(super::inv_more::plain(&e.display())),
        }
    }
    if !close {
        app.inv.act.confirm = Some(c);
    }
}

fn link_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.inv.act.link.take() else {
        return;
    };
    let mut close = ui.dialog_closed("activity-link") || ui.key("escape");
    let mut go = false;
    ui.dialog("activity-link", "It's already entered", 560, |ui| {
        ui.label(format!("Which transaction is {}?", f.what));
        if f.options.is_empty() {
            ui.secondary("This account has no transaction entered by hand.");
        }
        for (txn, line) in &f.options {
            ui.radio(&mut f.chosen, Some(txn.clone()), line);
        }
        if let Some(e) = f.error.clone() {
            ui.error_text(e);
        }
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                close = true;
            }
            ui.enabled(f.chosen.is_some());
            if ui.primary("Use this transaction").clicked() {
                go = true;
            }
        });
    });
    if go && let Some(txn) = &f.chosen {
        match app.run("inv.link_row", json!({"row": f.row, "txn": txn})) {
            Ok(_) => {
                app.notify_with("Activity linked.", MessageAction::Undo);
                return;
            }
            Err(e) => f.error = Some(super::inv_more::plain(&e.display())),
        }
    }
    if !close {
        app.inv.act.link = Some(f);
    }
}

/// The category (or other account) drop-down with its search box.
fn category_row(ui: &mut Ui, f: &mut CashForm, names: &[String]) {
    ui.form("Category or account", |ui| {
        let mut idx = names
            .iter()
            .position(|n| *n == f.category)
            .unwrap_or(usize::MAX);
        ui.width(300);
        if ui
            .combo_search(
                "Category or account",
                &mut idx,
                names,
                &mut f.search,
                "Search categories and accounts",
            )
            .changed()
            && let Some(n) = names.get(idx)
        {
            f.category = n.clone();
            f.search.clear();
        }
        if let Some(it) = ui.last() {
            it.value = if f.category.is_empty() {
                "Choose…".to_owned()
            } else {
                f.category.clone()
            };
        }
    });
}

fn cash_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.inv.act.cash.take() else {
        return;
    };
    let q = f.search.trim().to_lowercase();
    let names: Vec<String> = array(app.read("account.list", json!({})))
        .iter()
        .filter(|a| {
            a.at("placeholder").as_bool() != Some(true)
                && a.str("subtype") != "security"
                && a.str("id") != f.account
        })
        .map(|a| a.str("full_name").to_owned())
        .filter(|n| q.is_empty() || n.to_lowercase().contains(&q))
        .collect();
    let mut close = ui.dialog_closed("activity-cash") || ui.key("escape");
    let mut save = false;
    let title = if f.record.is_some() {
        "Record as cash"
    } else {
        "Edit transaction"
    };
    ui.dialog("activity-cash", title, 560, |ui| {
        ui.group(|ui| {
            super::form::date_row(ui, "Date", &mut f.date);
            super::form::text_row(ui, "Payee", &mut f.payee, "");
            category_row(ui, &mut f, &names);
            super::form::text_row(ui, "Amount", &mut f.amount, "0.00");
            ui.form("", |ui| {
                ui.secondary("With a minus sign when money left this account.");
            });
            super::form::text_row(ui, "Memo", &mut f.memo, "");
        });
        if let Some(e) = f.error.clone() {
            ui.error_text(e);
        }
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                close = true;
            }
            if ui.primary("Save").clicked() {
                save = true;
            }
        });
    });
    if save {
        match save_cash(app, &f) {
            Ok(()) => {
                app.notify_with("Transaction saved.", MessageAction::Undo);
                return;
            }
            Err(e) => f.error = Some(e),
        }
    }
    if !close {
        app.inv.act.cash = Some(f);
    }
}

fn save_cash(app: &mut App, f: &CashForm) -> Result<(), String> {
    let date = fmt::date_arg(&f.date)?;
    let amount = fmt::parse_entry(&f.amount)?
        .filter(|a| !a.is_zero())
        .ok_or("Enter the amount")?;
    if f.category.is_empty() {
        return Err("Choose a category or account".into());
    }
    let mut args = json!({"date": date});
    super::form::put(&mut args, "payee", &f.payee);
    super::form::put(&mut args, "memo", &f.memo);
    let result = if let Some(row) = &f.record {
        set(&mut args, "amount", json!(amount.to_string()));
        set(&mut args, "other_account", json!(f.category));
        record(app, row, "cash", args)
    } else {
        for k in ["id", "currency", "number"] {
            let v = f.stored.at(k);
            if !v.is_null() {
                set(&mut args, k, v.clone());
            }
        }
        let splits: Vec<Value> = f
            .stored
            .list("splits")
            .iter()
            .map(|s| {
                let (account, value) = if s.str("account") == f.account {
                    (f.account.as_str(), amount)
                } else {
                    (f.category.as_str(), -amount)
                };
                let mut v = json!({"account": account, "value": value.to_string()});
                if !s.str("memo").is_empty() {
                    set(&mut v, "memo", s.at("memo").clone());
                }
                v
            })
            .collect();
        set(&mut args, "splits", json!(splits));
        app.run("txn.update", args)
    };
    result
        .map(|_| ())
        .map_err(|e| super::inv_more::plain(&e.display()))
}
