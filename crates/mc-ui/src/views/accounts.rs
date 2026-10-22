//! Accounts: tree with create, edit, move, archive, unarchive and delete.

use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};
use crate::layout::{Align, Col};

/// Friendly account kinds → (type, subtype).
pub(crate) const KINDS: [(&str, &str, &str); 13] = [
    ("Bank account", "asset", "bank"),
    ("Cash", "asset", "cash"),
    ("Credit card", "liability", "credit-card"),
    ("Brokerage account", "asset", "brokerage"),
    ("Money owed to me", "asset", "receivable"),
    ("Property or equipment", "asset", "fixed-asset"),
    ("Other asset", "asset", "other-asset"),
    ("Loan", "liability", "loan"),
    ("Other debt", "liability", "other-liability"),
    ("Income category", "income", "income"),
    ("Expense category", "expense", "expense"),
    ("Equity", "equity", "owner-equity"),
    ("Cost of goods sold", "expense", "cost-of-goods"),
];

#[derive(Debug, Default, Clone)]
pub(crate) struct NewAccount {
    pub name: String,
    pub kind: usize,
    pub parent: String,
    pub opening: String,
    pub opening_date: String,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct AccountsState {
    pub new: Option<NewAccount>,
    pub moving: Option<(String, String)>,
    pub renaming: Option<(String, String)>,
    pub error: Option<String>,
    /// The tab: "" for accounts, else a dimension (class, location, fund).
    pub tab: String,
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("Accounts");
    let tabs = super::dimensions::tabs(app);
    if !tabs.iter().any(|t| t.0 == app.accounts.tab) {
        app.accounts.tab.clear();
    }
    if tabs.len() > 1 {
        ui.horizontal(|ui| {
            for (dim, title) in &tabs {
                let selected = app.accounts.tab == *dim;
                let resp = ui.selectable_label(selected, *title);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, true, selected, *title)
                });
                if resp.clicked() {
                    app.accounts.tab = (*dim).to_owned();
                }
            }
        });
        ui.separator();
    }
    if !app.accounts.tab.is_empty() {
        let dim = app.accounts.tab.clone();
        if super::dimensions::tab_on(app, &dim) {
            super::dimensions::view(app, ui, &dim);
        }
        super::dimensions::dialogs(app, ui);
        return;
    }
    let investments = super::investments::enabled(app);
    ui.horizontal(|ui| {
        if ui.add(crate::theme::primary("New account…")).clicked() {
            app.accounts.new = Some(NewAccount::default());
        }
        if investments && ui.button("Securities").clicked() {
            app.navigate(super::View::Securities);
        }
        if ui.button("Export IIF…").clicked() {
            super::iif::open_export(app);
        }
    });
    if let Some(e) = app.accounts.error.clone() {
        widgets::error_text(ui, &e);
    }
    account_tree(app, ui);
    new_account_dialog(app, ui);
    small_dialogs(app, ui);
}

/// Accounts-view groups: the sidebar's, with Categories split into Income and
/// Expenses.
const TREE_GROUPS: [&str; 8] = [
    "Cash & bank",
    "Credit cards",
    "Investments",
    "Other assets",
    "Loans & other debts",
    "Equity",
    "Income",
    "Expenses",
];

fn tree_group(a: &Value) -> usize {
    match super::home::group_of(a) {
        6 if a.str("type") == "income" => 6,
        6 => 7,
        g => g,
    }
}

/// A friendly kind label; never the internal type or subtype slug.
pub(crate) fn kind_label(a: &Value) -> &'static str {
    if a.at("placeholder").as_bool() == Some(true) {
        return "Group";
    }
    match (a.str("type"), a.str("subtype")) {
        (_, "bank") => "Bank",
        (_, "cash") => "Cash",
        (_, "credit-card") => "Credit card",
        (_, "brokerage") => "Brokerage",
        (_, "security") => "Security",
        (_, "receivable") => "Money owed to me",
        (_, "fixed-asset") => "Property or equipment",
        (_, "loan") => "Loan",
        (_, "other-liability") => "Other debt",
        (_, "opening-balances") => "Opening balances",
        (_, "owner-equity") => "Equity",
        (_, "cost-of-goods") => "Cost of goods sold",
        ("asset", _) => "Other asset",
        ("liability", _) => "Debt",
        ("equity", _) => "Equity",
        ("income", _) => "Income",
        _ => "Expense",
    }
}

const TREE_COLS: [Col; 4] = [
    Col::flex("Account", 120.0, 1.0),
    Col::fixed("Kind", 160.0, Align::Left),
    Col::fixed("Balance", 130.0, Align::Right),
    Col::fixed("Actions", 64.0, Align::Center),
];
const TREE_GAP: f32 = 8.0;
const TREE_ROW_H: f32 = 26.0;

fn account_tree(app: &mut App, ui: &mut Ui) {
    let (list, balances) = super::home::accounts_with_balances(app, true);
    let feeds = super::connections::linked_accounts(app);
    let spans = crate::layout::columns_in(ui, &TREE_COLS, ui.available_width(), TREE_GAP);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    for (c, span) in TREE_COLS.iter().zip(&spans) {
        crate::layout::put(ui, crate::layout::cell(rect, *span), c.align, |ui| {
            ui.add(egui::Label::new(RichText::new(c.title).strong()).truncate())
        });
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (gi, group) in TREE_GROUPS.iter().enumerate() {
                let members = super::home::members_where(&list, |a| tree_group(a) == gi);
                if members.is_empty() {
                    continue;
                }
                ui.add_space(6.0);
                ui.label(RichText::new(*group).strong());
                for a in members {
                    let bal = balances
                        .iter()
                        .find(|(id, _)| id == a.str("id"))
                        .map_or_else(|| "0".to_owned(), |(_, b)| b.clone());
                    let feed = feeds.iter().find(|f| f.0 == a.str("id")).cloned();
                    tree_row(
                        app,
                        ui,
                        a,
                        &super::home::at_scale(&bal, a.str("commodity")),
                        &spans,
                        feed.as_ref(),
                    );
                }
            }
        });
}

fn tree_row(
    app: &mut App,
    ui: &mut Ui,
    a: &Value,
    balance: &str,
    spans: &[(f32, f32)],
    feed: Option<&super::connections::Linked>,
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), TREE_ROW_H),
        egui::Sense::hover(),
    );
    let cell = |k: usize| crate::layout::cell(rect, spans.get(k).copied().unwrap_or((0.0, 0.0)));
    let depth = a.at("depth").as_u64().unwrap_or(0);
    let full = a.str("full_name").to_owned();
    crate::layout::put(ui, cell(0), Align::Left, |ui| {
        ui.add_space(crate::layout::indent(depth, 14.0));
        let mut name = RichText::new(a.str("name"));
        if a.at("archived").as_bool() == Some(true) {
            name = name.color(widgets::muted(ui)).italics();
        }
        if a.at("placeholder").as_bool() == Some(true) {
            name = name.strong();
        }
        let r = ui
            .add(egui::Label::new(name).truncate())
            .on_hover_text(&full);
        if let Some((_, _, label, last)) = feed {
            let when = if last.is_empty() {
                "not synced yet".to_owned()
            } else {
                format!(
                    "last sync {}",
                    crate::fmt::date(&last.get(..16).unwrap_or(last).replace('T', " "))
                )
            };
            ui.label(widgets::secondary(ui, "feed"))
                .on_hover_text(format!("Bank feed {label}, {when}"))
                .widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Feed for {full}"))
                });
        }
        let note = a.str("note");
        if !note.is_empty() {
            // connectivity-processors.md R2.4: money kept at the processor.
            ui.label(widgets::secondary(ui, note)).widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{full}: {note}"))
            });
        }
        r
    });
    crate::layout::put(ui, cell(1), Align::Left, |ui| {
        ui.add(egui::Label::new(widgets::secondary(ui, kind_label(a))).truncate())
    });
    crate::layout::put(ui, cell(2), Align::Right, |ui| {
        widgets::amount_label(ui, balance, false)
            .accessible_name(format!("Balance of {full}: {}", crate::fmt::group(balance)))
            .on_hover_text(format!("{full} balance"))
    });
    crate::layout::put(ui, cell(3), Align::Center, |ui| actions(app, ui, a));
}

fn actions(app: &mut App, ui: &mut Ui, a: &Value) -> egui::Response {
    let id = a.str("id").to_owned();
    let full = a.str("full_name").to_owned();
    let run = |app: &mut App, cmd: &str| {
        if let Err(e) = app.run(cmd, json!({"account": id})) {
            app.accounts.error = Some(e.display());
        } else {
            app.accounts.error = None;
        }
    };
    ui.menu_button("…", |ui| {
        if ui.button("Open register").clicked() {
            app.navigate(View::Register {
                account: id.clone(),
            });
            ui.close();
        }
        if ui.button("Rename…").clicked() {
            app.accounts.renaming = Some((id.clone(), a.str("name").to_owned()));
            ui.close();
        }
        if ui.button("Move to…").clicked() {
            app.accounts.moving = Some((id.clone(), String::new()));
            ui.close();
        }
        if a.at("archived").as_bool() == Some(true) {
            if ui.button("Unarchive").clicked() {
                run(app, "account.unarchive");
                ui.close();
            }
        } else if ui.button("Archive").clicked() {
            run(app, "account.archive");
            ui.close();
        }
        if ui.button("Delete").clicked() {
            run(app, "account.delete");
            ui.close();
        }
    })
    .response
    .accessible_name(format!("Actions for {full}"))
}

fn new_account_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut d) = app.accounts.new.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(Id::unique("new-account")).show(ui.ctx(), |ui| {
        ui.heading("New account");
        widgets::form_row(ui, "Account name", &mut d.name);
        ui.horizontal(|ui| {
            ui.label("Kind");
            egui::ComboBox::from_id_salt("kind")
                .selected_text(KINDS.get(d.kind).map_or("", |k| k.0))
                .show_ui(ui, |ui| {
                    for (i, k) in KINDS.iter().enumerate() {
                        ui.selectable_value(&mut d.kind, i, k.0);
                    }
                })
                .response
                .accessible_name("Account kind");
        });
        widgets::form_row(ui, "Parent account (optional)", &mut d.parent);
        widgets::form_row(ui, "Opening balance (optional)", &mut d.opening);
        ui.horizontal(|ui| {
            let l = ui.label("Opening balance date");
            let w = widgets::date_width(ui).max(220.0);
            widgets::date_edit(ui, &mut d.opening_date, w, None).labelled_by(l.id);
        });
        if let Some(e) = &d.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Create account")).clicked() {
                match create(app, &d) {
                    Ok(()) => close = true,
                    Err(e) => d.error = Some(e),
                }
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    app.accounts.new = if close { None } else { Some(d) };
}

/// Create the account, then (if given) the opening transaction against Opening
/// Balances. Both are ordinary commands.
fn create(app: &mut App, d: &NewAccount) -> Result<(), String> {
    let (_, ty, sub) = KINDS.get(d.kind).copied().ok_or("choose a kind")?;
    let mut args = json!({"name": d.name, "type": ty, "subtype": sub});
    if !d.parent.trim().is_empty() {
        widgets::set(&mut args, "parent", json!(d.parent.trim()));
    }
    let opening = crate::fmt::parse_entry(&d.opening)?;
    let date = crate::fmt::date_arg(&d.opening_date)?;
    if opening.is_some() && date.is_empty() {
        return Err("Give the opening balance a date.".into());
    }
    let created = app.run("account.create", args).map_err(|e| e.display())?;
    if let Some(amount) = opening.filter(|a| !a.is_zero()) {
        let opening_id = app
            .read("book.info", json!({}))
            .map(|i| i.str("opening_balances_account").to_owned())
            .unwrap_or_default();
        // A positive opening balance raises the displayed balance.
        let raw = if matches!(ty, "asset" | "expense") {
            amount
        } else {
            -amount
        };
        let res = app.run(
            "txn.create",
            json!({"date": date, "payee": "Opening balance", "splits": [
            {"account": created.str("id"), "value": raw.to_string()},
            {"account": opening_id, "value": (-raw).to_string()}]}),
        );
        if let Err(e) = res {
            return Err(format!(
                "The account was created, but its opening balance was not: {}",
                e.display()
            ));
        }
    }
    Ok(())
}

fn small_dialogs(app: &mut App, ui: &mut Ui) {
    if let Some((id, mut name)) = app.accounts.renaming.clone() {
        let mut close = false;
        egui::Modal::new(Id::unique("rename")).show(ui.ctx(), |ui| {
            widgets::form_row(ui, "New name", &mut name);
            ui.horizontal(|ui| {
                if ui.button("Rename").clicked() {
                    match app.run("account.update", json!({"account": id, "name": name})) {
                        Ok(_) => close = true,
                        Err(e) => app.accounts.error = Some(e.display()),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        app.accounts.renaming = if close { None } else { Some((id, name)) };
    }
    if let Some((id, mut parent)) = app.accounts.moving.clone() {
        let mut close = false;
        egui::Modal::new(Id::unique("move")).show(ui.ctx(), |ui| {
            widgets::form_row(ui, "New parent (empty for top level)", &mut parent);
            ui.horizontal(|ui| {
                if ui.button("Move").clicked() {
                    let p = if parent.trim().is_empty() {
                        Value::Null
                    } else {
                        json!(parent.trim())
                    };
                    match app.run("account.move", json!({"account": id, "parent": p})) {
                        Ok(_) => close = true,
                        Err(e) => app.accounts.error = Some(e.display()),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        app.accounts.moving = if close { None } else { Some((id, parent)) };
    }
}
