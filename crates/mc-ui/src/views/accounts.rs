//! Accounts: tree with create, edit, move, archive, unarchive and delete.

use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};

/// Friendly account kinds → (type, subtype).
pub(crate) const KINDS: [(&str, &str, &str); 12] = [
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
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("Accounts");
    if ui.add(crate::theme::primary("New account…")).clicked() {
        app.accounts.new = Some(NewAccount::default());
    }
    if let Some(e) = app.accounts.error.clone() {
        widgets::error_text(ui, &e);
    }
    let list = app
        .read("account.list", json!({"include_archived": true}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    egui::ScrollArea::vertical().show(ui, |ui| {
        for a in &list {
            ui.horizontal(|ui| {
                ui.add_space(crate::layout::indent(
                    a.at("depth").as_u64().unwrap_or(0),
                    14.0,
                ));
                let mut name = RichText::new(a.str("name"));
                if a.at("archived").as_bool() == Some(true) {
                    name = name.color(widgets::muted(ui)).italics();
                }
                ui.label(name);
                ui.label(
                    RichText::new(a.str("subtype"))
                        .small()
                        .color(widgets::muted(ui)),
                );
                actions(app, ui, a);
            });
        }
    });
    new_account_dialog(app, ui);
    small_dialogs(app, ui);
}

fn actions(app: &mut App, ui: &mut Ui, a: &Value) {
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
    .accessible_name(format!("Actions for {full}"));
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
        widgets::form_row(ui, "Opening balance date", &mut d.opening_date);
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
    let date = d.opening_date.trim();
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
