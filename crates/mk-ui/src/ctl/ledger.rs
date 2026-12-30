//! The General ledger on the Reports screen (general-ledger.md Part C): one line per
//! account that opens to its entries. The figures come from one `summary` call; rows
//! are read a page at a time as they come into view.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::form::set;
use super::reports::{fitted, left_out};
use super::ui::{Column, Tone, Ui, col, col_num};
use super::util::{Json, array};
use super::{App, View};
use crate::fmt;

/// Rows shown when an account opens, and added by **Show more**.
const STEP: usize = 500;
/// Rows read at a time.
const PAGE: usize = 500;
/// Table rows kept drawn before and after the first one in view.
const BEFORE: usize = 20;
const AFTER: usize = 60;
const TABLE: &str = "General ledger";
const UNSET: &str = "unset";
/// (argument, title, module and records)
const TAGS: [(&str, &str, &str); 4] = [
    ("class", "Class", "classes"),
    ("location", "Location", "locations"),
    ("fund", "Fund", "funds"),
    ("project", "Project", "projects"),
];

#[derive(Debug, Default)]
pub(crate) struct LedgerState {
    /// Accounts chosen (id, full name); empty for all.
    accounts: Vec<(String, String)>,
    payee: String,
    /// The accounts chosen come without their sub-accounts (from a statement).
    alone: bool,
    /// Tag choices by argument: a record's id or `unset`.
    tags: BTreeMap<&'static str, String>,
    /// The tags are a statement's column: without the records under them.
    exact: bool,
    inactive: bool,
    /// Open accounts and how many of their rows show.
    open: BTreeMap<String, usize>,
    /// What to open once the accounts are read (from a statement).
    arrive: Option<Arrive>,
    picker: Option<Picker>,
    first_visible: usize,
    /// (table row, serial) to scroll to.
    scroll: (i32, i32),
    /// The visit to the Reports view the place was last put back for.
    visit: u64,
    /// What `pages` were read for, and pages of rows by number.
    read_for: String,
    pages: HashMap<usize, Vec<Value>>,
}

/// What the ledger opens on when a statement's figure was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrive {
    /// Every account shown is open.
    Open,
    /// The computed retained earnings line is open and in view.
    Retained,
}

/// The key of the computed retained earnings line.
const COMPUTED: &str = "computed";

/// The Choose accounts window.
#[derive(Debug, Default)]
struct Picker {
    search: String,
    chosen: Vec<(String, String)>,
}

impl LedgerState {
    /// The choices that show the entries behind a statement's figure: `accounts` (none
    /// for the computed retained earnings line), without their sub-accounts when
    /// `alone`, and a column's record, which leaves out the records under it.
    pub(crate) fn behind(
        accounts: Vec<(String, String)>,
        alone: bool,
        tag: Option<(&'static str, String)>,
    ) -> Self {
        Self {
            arrive: Some(if accounts.is_empty() {
                Arrive::Retained
            } else {
                Arrive::Open
            }),
            accounts,
            alone,
            exact: true,
            tags: tag.into_iter().collect(),
            ..Self::default()
        }
    }

    fn filtered(&self) -> bool {
        !self.accounts.is_empty() || !self.payee.trim().is_empty() || !self.tags.is_empty()
    }

    /// Add the choices to the command's arguments.
    pub(crate) fn add_to(&self, a: &mut Value) {
        if !self.accounts.is_empty() {
            let ids: Vec<&str> = self.accounts.iter().map(|x| x.0.as_str()).collect();
            set(a, "accounts", json!(ids));
            if self.alone {
                set(a, "include_children", json!(false));
            }
        }
        super::form::put(a, "payee", &self.payee);
        for (key, v) in &self.tags {
            if self.exact && *key != "fund" && v != UNSET {
                set(a, key, json!({"id": v, "exact": true}));
            } else {
                set(a, key, json!(v));
            }
        }
        if self.inactive {
            set(a, "include_inactive", json!(true));
        }
    }
}

// ----- controls -------------------------------------------------------------------------

pub(crate) fn controls(app: &mut App, ui: &mut Ui) {
    let chosen = match app.reports.ledger.accounts.as_slice() {
        [] => "All".to_owned(),
        [(_, name)] => name.clone(),
        many => format!("{} chosen", many.len()),
    };
    if ui.button(format!("Accounts: {chosen}")).clicked() {
        app.reports.ledger.picker = Some(Picker {
            search: String::new(),
            chosen: app.reports.ledger.accounts.clone(),
        });
    }
    ui.width(170).hint("Payee");
    ui.field("Payee", &mut app.reports.ledger.payee);
    for (key, title, module) in TAGS {
        if !app.module_on(module) {
            app.reports.ledger.tags.remove(key);
            continue;
        }
        let lists = app.lists();
        let records = match key {
            "class" => &lists.classes,
            "location" => &lists.locations,
            "fund" => &lists.funds,
            _ => &lists.projects,
        };
        let mut ids = vec![String::new()];
        let mut names = vec![format!("All {module}")];
        // Splits without a fund belong to General, so a fund is never "not set".
        if key != "fund" {
            ids.push(UNSET.to_owned());
            names.push(format!("{title} not set"));
        }
        for r in records {
            ids.push(r.str("id").to_owned());
            names.push(r.str("name").to_owned());
        }
        let now = app.reports.ledger.tags.get(key);
        let mut i = now
            .and_then(|v| ids.iter().position(|x| x == v))
            .unwrap_or(0);
        ui.width(150);
        if ui.combo(title, &mut i, &names).changed() {
            app.reports.ledger.exact = false;
            match ids.get(i).filter(|x| !x.is_empty()) {
                Some(id) => app.reports.ledger.tags.insert(key, id.clone()),
                None => app.reports.ledger.tags.remove(key),
            };
        }
    }
    ui.checkbox(
        &mut app.reports.ledger.inactive,
        "Show accounts with no activity",
    );
}

pub(crate) fn clear_button(app: &mut App, ui: &mut Ui) {
    if app.reports.ledger.filtered() && ui.button("Clear filters").clicked() {
        let l = &mut app.reports.ledger;
        l.accounts.clear();
        l.payee.clear();
        l.tags.clear();
        l.alone = false;
        l.exact = false;
    }
}

/// The Choose accounts window.
pub(crate) fn picker(app: &mut App, ui: &mut Ui) {
    let Some(mut p) = app.reports.ledger.picker.take() else {
        return;
    };
    let mut close = ui.dialog_closed("ledger-accounts") || ui.key("escape");
    let accounts = array(app.read("account.list", json!({"include_archived": true})));
    let mut done = false;
    ui.dialog("ledger-accounts", "Choose accounts", 480, |ui| {
        ui.secondary("An account brings its sub-accounts. Tick none for all accounts.");
        ui.hint("Name or number").width(260);
        ui.field("Find an account", &mut p.search);
        let wanted = p.search.trim().to_lowercase();
        let found: Vec<&Value> = accounts
            .iter()
            .filter(|a| {
                a.str("full_name").to_lowercase().contains(&wanted)
                    || a.str("code").to_lowercase().starts_with(&wanted)
            })
            .collect();
        ui.table("", vec![col("")], |ui| {
            ui.visible_rows(10);
            for a in &found {
                let (id, name) = (a.str("id"), a.str("full_name"));
                ui.table_row(&format!("pick:{id}"), false, false, |ui| {
                    let mut on = p.chosen.iter().any(|c| c.0 == id);
                    let text = match a.str("code") {
                        "" => name.to_owned(),
                        code => format!("{code}  {name}"),
                    };
                    if ui.checkbox(&mut on, &text).clicked() {
                        p.chosen.retain(|c| c.0 != id);
                        if on {
                            p.chosen.push((id.to_owned(), name.to_owned()));
                        }
                    }
                });
            }
        });
        if found.is_empty() {
            ui.secondary("No accounts match.");
        }
        ui.actions(|ui| {
            if ui.button("All accounts").clicked() {
                p.chosen.clear();
                done = true;
            }
            close |= ui.button("Cancel").clicked();
            done |= ui.primary("Show").clicked();
        });
    });
    if done {
        if app.reports.ledger.accounts != p.chosen {
            app.reports.ledger.alone = false;
        }
        app.reports.ledger.accounts = p.chosen;
    } else if !close {
        app.reports.ledger.picker = Some(p);
    }
}

// ----- the table ------------------------------------------------------------------------

/// A line of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Account(usize),
    /// Account and the row within it.
    Entry(usize, usize),
    /// **Show more** of an account.
    More(usize),
    /// An open account without entries.
    Empty(usize),
    Total,
}

/// What an account is known by here: its id, or a word for the computed line.
fn key_of(a: &Value) -> String {
    a.at("account").as_str().unwrap_or(COMPUTED).to_owned()
}

fn row_count(a: &Value) -> usize {
    a.at("row_count")
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0)
}

/// The table's lines, without the rows' content.
struct Lines {
    /// Each account's first line, rows showing and all rows.
    accounts: Vec<(usize, bool, usize, usize)>,
    count: usize,
}

impl Lines {
    fn of(accounts: &[Value], open: &BTreeMap<String, usize>) -> Self {
        let mut at = 0;
        let mut out = Vec::new();
        for a in accounts {
            let all = row_count(a);
            let shown = open.get(&key_of(a)).map(|n| all.min(*n));
            out.push((at, shown.is_some(), shown.unwrap_or(0), all));
            at += 1;
            if let Some(n) = shown {
                // Show more, or the words for no entries.
                at += n + usize::from(n < all || all == 0);
            }
        }
        Self {
            accounts: out,
            count: at + 1,
        }
    }

    fn line(&self, i: usize) -> Line {
        let k = self.accounts.partition_point(|a| a.0 <= i);
        let Some((k, (first, open, shown, all))) = k
            .checked_sub(1)
            .and_then(|k| self.accounts.get(k).map(|a| (k, *a)))
        else {
            return Line::Total;
        };
        match i - first {
            0 => Line::Account(k),
            n if open && n <= shown => Line::Entry(k, n - 1),
            n if open && n == shown + 1 && shown < all => Line::More(k),
            1 if open && all == 0 => Line::Empty(k),
            _ => Line::Total,
        }
    }

    /// The place of an account's first row among all accounts' rows.
    fn rows_before(&self, k: usize) -> usize {
        self.accounts.iter().take(k).map(|a| a.3).sum()
    }
}

/// Row `n` counted across all accounts; its page is read when first needed.
fn row(app: &mut App, args: &Value, n: usize) -> Option<Value> {
    let page = n / PAGE;
    if !app.reports.ledger.pages.contains_key(&page) {
        let mut a = args.clone();
        set(&mut a, "detail", json!("full"));
        set(&mut a, "offset", json!(page * PAGE));
        set(&mut a, "limit", json!(PAGE));
        // A page that can't be read stays empty (the message band says why).
        let rows = app
            .read("report.general_ledger", a)
            .map(|v| {
                v.list("accounts")
                    .iter()
                    .flat_map(|p| p.list("rows").to_vec())
                    .collect()
            })
            .unwrap_or_default();
        app.reports.ledger.pages.insert(page, rows);
    }
    app.reports
        .ledger
        .pages
        .get(&page)
        .and_then(|p| p.get(n % PAGE))
        .cloned()
}

/// What a click asks for.
enum Ask {
    /// Open or close an account (its key), and the table row's id.
    Toggle(String, String),
    More(String),
    /// An account's register at a transaction.
    Entry(String, String),
}

pub(crate) fn view(app: &mut App, ui: &mut Ui, d: &Value, args: Value) {
    ui.no_scroll();
    let accounts = d.list("accounts");
    let key = format!("{}|{args}", app.generation);
    let l = &mut app.reports.ledger;
    if l.read_for != key {
        l.read_for = key;
        l.pages.clear();
    }
    match l.arrive.take() {
        None => {}
        Some(Arrive::Open) => {
            for a in accounts {
                l.open.entry(key_of(a)).or_insert(STEP);
            }
        }
        Some(Arrive::Retained) => {
            l.open.insert(COMPUTED.to_owned(), STEP);
            let at = accounts.iter().position(|a| key_of(a) == COMPUTED);
            l.first_visible = at.unwrap_or(0);
            l.scroll = (i32::try_from(l.first_visible).unwrap_or(0), l.scroll.1 + 1);
        }
    }
    // Come back to: the same accounts are still open; show the same place.
    if l.visit != app.visits {
        l.visit = app.visits;
        let row = i32::try_from(l.first_visible).unwrap_or(0);
        l.scroll = (row, l.scroll.1 + 1);
    }
    if d.at("partial").as_bool() == Some(true) {
        ui.secondary("Filtered: balances and totals cover only the entries shown.");
    }
    left_out(ui, d);
    if accounts.is_empty() {
        ui.secondary("No entries for these choices.");
        return;
    }
    ui.row(|ui| {
        if ui.button("Open all").clicked() {
            for a in accounts {
                app.reports.ledger.open.entry(key_of(a)).or_insert(STEP);
            }
        }
        if ui.button("Close all").clicked() {
            app.reports.ledger.open.clear();
            to_top(app);
        }
    });
    match table(app, ui, d, accounts, &args) {
        Some(Ask::Toggle(key, id)) => {
            let open = &mut app.reports.ledger.open;
            if open.remove(&key).is_none() {
                open.insert(key, STEP);
            }
            app.request_focus(&id);
        }
        Some(Ask::More(key)) => {
            *app.reports.ledger.open.entry(key).or_insert(0) += STEP;
        }
        Some(Ask::Entry(account, txn)) => {
            // A search left in the register must not hide the transaction.
            app.register.filter.clear();
            app.register.from.clear();
            app.register.to.clear();
            app.register.pending_select = Some(txn);
            app.navigate(View::Register { account });
        }
        None => {}
    }
}

/// Show the table from its top.
fn to_top(app: &mut App) {
    let l = &mut app.reports.ledger;
    l.first_visible = 0;
    l.scroll = (0, l.scroll.1 + 1);
}

/// The columns, and the width they need.
fn columns(d: &Value, accounts: &[Value]) -> (Vec<Column>, i32) {
    let amounts = || {
        accounts
            .iter()
            .flat_map(|a| ["opening_balance", "closing_balance"].map(|k| a.str(k)))
            .chain([d.str("total_debit"), d.str("total_credit")])
    };
    let amount = fitted("Balance", amounts());
    let number = fitted("Number", accounts.iter().map(|a| a.str("code"))).min(110);
    // "Opening" and the amount fit in the payee's column.
    let payee = amount + 64;
    // (title, width, smallest width, weight)
    let texts = [
        ("Account / date", 0, 150, 3),
        ("Number", number, number, 0),
        ("Payee", 0, payee, 3),
        ("Memo", 0, 90, 2),
        ("Other account", 0, 110, 2),
    ];
    let mut cols: Vec<Column> = texts
        .iter()
        .map(|(title, width, _, weight)| Column {
            width: *width,
            weight: *weight,
            ..col(title)
        })
        .collect();
    for title in ["Debit", "Credit", "Balance"] {
        cols.push(Column {
            width: amount,
            ..col_num(title)
        });
    }
    let texts: i32 = texts.iter().map(|t| t.2).sum();
    // Seven gaps, the row's padding and the scroll bar.
    (cols, texts + 3 * amount + 7 * 12 + 40)
}

fn table(app: &mut App, ui: &mut Ui, d: &Value, accounts: &[Value], args: &Value) -> Option<Ask> {
    let (cols, width) = columns(d, accounts);
    let lines = Lines::of(accounts, &app.reports.ledger.open);
    let mut ask = None;
    ui.table(TABLE, cols, |ui| {
        if let Some(first) = ui.scrolled(TABLE) {
            app.reports.ledger.first_visible = first;
        }
        let at = app.reports.ledger.first_visible.min(lines.count);
        let first = at.saturating_sub(BEFORE);
        let last = (at + AFTER).min(lines.count);
        ui.window(
            lines.count,
            first,
            app.reports.ledger.scroll,
            super::register::ROW_HEIGHT,
        );
        ui.sideways(width);
        for i in first..last {
            match lines.line(i) {
                Line::Account(k) => {
                    if let Some(a) = accounts.get(k) {
                        let key = key_of(a);
                        let open = app.reports.ledger.open.contains_key(&key);
                        if let Some(id) = account_line(ui, a, &key, open) {
                            ask = Some(Ask::Toggle(key, id));
                        }
                    }
                }
                Line::Entry(k, n) => {
                    let Some(a) = accounts.get(k) else { continue };
                    let r = row(app, args, lines.rows_before(k) + n);
                    if let Some(txn) = entry_line(ui, a, &key_of(a), n, r.as_ref()) {
                        ask = Some(Ask::Entry(a.str("account").to_owned(), txn));
                    }
                }
                Line::More(k) => {
                    let Some(a) = accounts.get(k) else { continue };
                    let key = key_of(a);
                    let left = row_count(a)
                        .saturating_sub(app.reports.ledger.open.get(&key).copied().unwrap_or(0));
                    ui.table_row(&format!("more:{key}"), false, false, |ui| {
                        ui.named(format!("Show more of {}", a.str("full_name")));
                        if ui.link("Show more").clicked() {
                            ask = Some(Ask::More(key.clone()));
                        }
                        ui.label("");
                        ui.tone(Tone::Secondary);
                        ui.one_line(format!("{} more", fmt::group(&left.to_string())));
                    });
                }
                Line::Empty(k) => {
                    let key = accounts.get(k).map(key_of).unwrap_or_default();
                    ui.table_row(&format!("none:{key}"), false, false, |ui| {
                        ui.tone(Tone::Secondary);
                        ui.one_line("No entries");
                    });
                }
                Line::Total => {
                    ui.table_row("ledger:total", false, false, |ui| {
                        ui.bold();
                        ui.label("Total");
                        for _ in 0..4 {
                            ui.label("");
                        }
                        for k in ["total_debit", "total_credit"] {
                            ui.bold();
                            ui.amount(fmt::group(d.str(k)));
                        }
                        ui.label("");
                    });
                }
            }
        }
    });
    ask
}

fn balance(ui: &mut Ui, text: &str) {
    if fmt::is_negative(text) {
        ui.tone(Tone::Decrease);
    }
}

/// An account's line; its id when it was pressed.
fn account_line(ui: &mut Ui, a: &Value, key: &str, open: bool) -> Option<String> {
    let name = a.str("full_name");
    let [opening, debits, credits, closing] = [
        "opening_balance",
        "total_debit",
        "total_credit",
        "closing_balance",
    ]
    .map(|k| fmt::group(a.str(k)));
    let r = ui.table_row(&format!("ledger:{key}"), false, true, |ui| {
        ui.row(|ui| {
            ui.icon_image(if open { "chevron-small" } else { "forward" });
            ui.bold().quiet().grow().tip(name);
            ui.one_line(name);
        });
        ui.quiet();
        ui.one_line(a.str("code"));
        ui.quiet().tip(format!("Opening balance {opening}"));
        ui.one_line(format!("Opening {opening}"));
        ui.label("");
        ui.label("");
        for v in [&debits, &credits] {
            ui.quiet().bold();
            ui.amount(v.clone());
        }
        balance(ui, a.str("closing_balance"));
        ui.quiet().bold();
        ui.amount(closing.clone());
    });
    ui.disclosure_row(
        [a.str("code"), name]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            + &format!(
                ", opening balance {opening}, debits {debits}, credits {credits}, \
                 closing balance {closing}, {}",
                if open { "open" } else { "closed" }
            ),
    );
    r.clicked().then_some(r.id)
}

/// An entry or a carry; the transaction when an entry was pressed.
fn entry_line(
    ui: &mut Ui,
    account: &Value,
    key: &str,
    n: usize,
    row: Option<&Value>,
) -> Option<String> {
    let Some(r) = row else {
        ui.table_row(&format!("entry:{key}:{n}"), false, false, |ui| {
            ui.label("");
        });
        return None;
    };
    let entry = r.str("kind") == "entry";
    let tone = if entry { Tone::Normal } else { Tone::Secondary };
    let date = fmt::date(r.str("date"));
    let other = match r.at("other").str("kind") {
        "account" => r.at("other").str("full_name").to_owned(),
        "split" => format!("Split ({})", r.at("other").at("count")),
        _ => String::new(),
    };
    let texts = [
        r.str("number").to_owned(),
        r.str("payee").to_owned(),
        r.str("memo").to_owned(),
        other.clone(),
    ];
    // An entry's row is read as a whole; a carry isn't pressed, so its texts are.
    let hush = |ui: &mut Ui| {
        ui.tone(tone);
        if entry {
            ui.quiet();
        }
    };
    let resp = ui.table_row(&format!("entry:{key}:{n}"), false, entry, |ui| {
        // Under the account's name.
        ui.row(|ui| {
            ui.width(22).quiet();
            ui.label("");
            hush(ui);
            ui.grow();
            ui.one_line(date.clone());
        });
        for t in &texts {
            hush(ui);
            ui.tip(t.clone());
            ui.one_line(t.clone());
        }
        for side in ["debit", "credit"] {
            hush(ui);
            ui.amount(fmt::group(r.str(side)));
        }
        hush(ui);
        if entry {
            balance(ui, r.str("balance"));
        }
        ui.amount(fmt::group(r.str("balance")));
    });
    let side = |k: &str| match r.str(k) {
        "" => String::new(),
        v => format!("{k} {}", fmt::group(v)),
    };
    let mut parts = vec![account.str("full_name").to_owned(), date];
    parts.extend(texts);
    parts.extend([side("debit"), side("credit")]);
    parts.push(format!("balance {}", fmt::group(r.str("balance"))));
    parts.retain(|p| !p.is_empty());
    let name = parts.join(", ");
    if entry {
        ui.keyboard_row(name);
    }
    (entry && resp.clicked()).then(|| r.str("txn").to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_open_and_closed_accounts() {
        let a = |id: &str, n: usize| json!({"account": id, "row_count": n});
        let accounts = [a("a", 3), a("b", 0), a("c", 7), a("d", 2)];
        let open = BTreeMap::from([
            ("b".to_owned(), 500),
            ("c".to_owned(), 5),
            ("d".to_owned(), 500),
        ]);
        let l = Lines::of(&accounts, &open);
        let all: Vec<Line> = (0..l.count).map(|i| l.line(i)).collect();
        let mut want = vec![Line::Account(0), Line::Account(1), Line::Empty(1)];
        want.push(Line::Account(2));
        want.extend((0..5).map(|n| Line::Entry(2, n)));
        want.push(Line::More(2));
        want.push(Line::Account(3));
        want.extend([Line::Entry(3, 0), Line::Entry(3, 1), Line::Total]);
        assert_eq!(all, want);
        assert_eq!(l.rows_before(2), 3);
        assert_eq!(l.rows_before(3), 10);
    }
}
