//! Reconcile: start dialog, money-out and money-in candidate lists with checkboxes,
//! a footer with the difference, finish (with optional adjustment), cancel, history.

use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};
use crate::fmt;

#[derive(Debug, Default)]
pub(crate) struct ReconcileState {
    pub date: String,
    pub balance: String,
    pub adjust: Option<String>,
    pub error: Option<String>,
}

impl App {
    /// Start reconciling `account` from a captured statement (import's "Reconcile now").
    pub(crate) fn reconcile_start_statement(&mut self, account: &str, statement: &str) {
        match self.run(
            "reconcile.start",
            json!({"account": account, "statement": statement}),
        ) {
            Ok(_) => self.navigate(View::Reconcile {
                account: account.to_owned(),
            }),
            Err(e) => self.notify_error(&e),
        }
    }
}

pub(crate) fn view(app: &mut App, ui: &mut Ui, account: &str) {
    let info = app.read("account.get", json!({"account": account}));
    let name = info
        .as_ref()
        .map(|i| i.str("full_name").to_owned())
        .unwrap_or_default();
    ui.heading(format!("Reconcile {name}"));
    match app
        .backend
        .invoke("reconcile.get", json!({"account": account}))
    {
        Ok(session) => open_session(app, ui, account, &session),
        Err(_) => start(app, ui, account),
    }
    ui.separator();
    history(app, ui, account);
}

fn start(app: &mut App, ui: &mut Ui, account: &str) {
    // Captured statements for this account come first.
    let batches = app
        .read("import.list", json!({"status": "committed"}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let mut offered = false;
    for b in batches {
        if let Some(full) = app.read("import.get", json!({"batch": b.str("id")})) {
            for s in full.list("sections") {
                if s.str("account") == account && !s.at("statement").is_null() {
                    let c = s.at("closing");
                    let file = if b.str("source").is_empty() {
                        "an imported file"
                    } else {
                        b.str("source")
                    };
                    let label = format!(
                        "Use statement from {file} ({}, {})",
                        fmt::date(c.str("date")),
                        fmt::group(c.str("amount"))
                    );
                    offered = true;
                    if ui.button(label).clicked() {
                        app.reconcile_start_statement(account, s.str("statement"));
                    }
                }
            }
        }
    }
    // The "Or …" line only makes sense under a captured-statement choice.
    if offered {
        ui.label("Or enter the statement's closing date and balance:");
    }
    if app.reconcile.date.is_empty() {
        app.reconcile.date = fmt::date(&super::register::today());
    }
    // Label/field pairs in a grid so the fields share one left edge.
    egui::Grid::new("reconcile-start")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            let l = ui.label("Statement date");
            let w = widgets::date_width(ui).max(160.0);
            widgets::date_edit(ui, &mut app.reconcile.date, w, None).labelled_by(l.id);
            ui.end_row();
            hinted_row(
                ui,
                "Statement balance",
                "e.g. 1,234.56",
                &mut app.reconcile.balance,
            );
        });
    if let Some(e) = app.reconcile.error.clone() {
        widgets::error_text(ui, &e);
    }
    if ui.add(crate::theme::primary("Start reconciling")).clicked() {
        let args = json!({"account": account, "statement_date": fmt::date_arg_lenient(&app.reconcile.date), "statement_balance": app.reconcile.balance.trim().replace(',', "")});
        match app.run("reconcile.start", args) {
            Ok(_) => app.reconcile.error = None,
            Err(e) => app.reconcile.error = Some(e.display()),
        }
    }
}

/// A labelled field with a format hint.
/// One grid row: label, then the field.
fn hinted_row(ui: &mut Ui, name: &str, hint: &str, text: &mut String) {
    let l = ui.label(name);
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(160.0)
            .hint_text(hint),
    )
    .labelled_by(l.id);
    ui.end_row();
}

fn candidate_list(app: &mut App, ui: &mut Ui, account: &str, title: &str, items: &[Value]) {
    ui.vertical(|ui| {
        ui.label(RichText::new(title).strong());
        for c in items {
            let mut ticked = c.at("selected").as_bool() == Some(true);
            let label = format!(
                "{} {} {}",
                fmt::date(c.str("date")),
                c.str("payee"),
                fmt::group(c.str("amount"))
            );
            if ui.checkbox(&mut ticked, label).changed() {
                let cmd = if ticked {
                    "reconcile.select"
                } else {
                    "reconcile.unselect"
                };
                if let Err(e) =
                    app.run(cmd, json!({"account": account, "splits": [c.str("split")]}))
                {
                    app.reconcile.error = Some(e.display());
                }
            }
        }
    });
}

fn open_session(app: &mut App, ui: &mut Ui, account: &str, s: &Value) {
    let cands = s.list("candidates");
    let (out, inn): (Vec<Value>, Vec<Value>) = cands
        .iter()
        .cloned()
        .partition(|c| fmt::is_negative(c.str("amount")));
    let narrow = ui.available_width() < 700.0;
    egui::ScrollArea::vertical()
        .max_height(crate::layout::remaining(
            ui.available_height(),
            140.0,
            120.0,
        ))
        .show(ui, |ui| {
            if narrow {
                candidate_list(app, ui, account, "Money out", &out);
                candidate_list(app, ui, account, "Money in", &inn);
            } else {
                ui.columns(2, |cols| {
                    if let [left, right] = cols {
                        candidate_list(app, left, account, "Money out", &out);
                        candidate_list(app, right, account, "Money in", &inn);
                    }
                });
            }
        });
    ui.separator();
    let diff = s.str("difference");
    let balanced = fmt::is_zero(diff);
    let ticked: mk_core::Decimal = cands
        .iter()
        .filter(|c| c.at("selected").as_bool() == Some(true))
        .filter_map(|c| c.str("amount").parse::<mk_core::Decimal>().ok())
        .sum();
    ui.horizontal(|ui| {
        ui.label(format!(
            "Statement balance {}",
            fmt::group(s.str("statement_balance"))
        ));
        ui.separator();
        ui.label(format!(
            "Starting balance {}",
            fmt::group(s.str("opening_balance"))
        ));
        ui.separator();
        ui.label(format!("Ticked total {}", fmt::group(&ticked.to_string())));
    });
    let diff_text = if balanced {
        "Balanced".to_owned()
    } else {
        format!("Difference {}", fmt::group(diff))
    };
    ui.label(RichText::new(&diff_text).size(22.0).strong());
    if let Some(e) = app.reconcile.error.clone() {
        widgets::error_text(ui, &e);
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(balanced, crate::theme::primary("Finish"))
            .clicked()
        {
            match app.run("reconcile.finish", json!({"account": account})) {
                Ok(_) => {
                    app.reconcile.error = None;
                    app.notify("Reconciliation finished.");
                }
                Err(e) => app.reconcile.error = Some(e.display()),
            }
        }
        if !balanced && ui.button("Finish with an adjustment…").clicked() {
            app.reconcile.adjust = Some(String::new());
        }
        if ui.button("Cancel reconciliation").clicked() {
            if let Err(e) = app.run("reconcile.cancel", json!({"account": account})) {
                app.reconcile.error = Some(e.display());
            }
        }
    });
    if let Some(mut acc) = app.reconcile.adjust.clone() {
        let mut close = false;
        egui::Modal::new(Id::unique("adjust")).show(ui.ctx(), |ui| {
            ui.label(format!("Record an adjustment of {} to balance this reconciliation.", fmt::group(diff)));
            widgets::form_row(ui, "Adjustment account", &mut acc);
            ui.horizontal(|ui| {
                if ui.button("Confirm adjustment").clicked() {
                    match app.run("reconcile.finish", json!({"account": account, "adjust": true, "adjustment_account": acc.trim()})) {
                        Ok(_) => close = true,
                        Err(e) => app.reconcile.error = Some(e.display()),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        app.reconcile.adjust = if close { None } else { Some(acc) };
    }
}

fn history(app: &mut App, ui: &mut Ui, account: &str) {
    let past = app
        .read("reconcile.history", json!({"account": account}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    ui.label(RichText::new("Past reconciliations").strong());
    if past.is_empty() {
        ui.label("None yet.");
        return;
    }
    for p in &past {
        ui.label(format!(
            "{}  statement balance {}",
            fmt::date(p.str("statement_date")),
            fmt::group(p.str("statement_balance"))
        ));
    }
    if ui.button("Undo last reconciliation").clicked() {
        if let Err(e) = app.run("reconcile.undo_last", json!({"account": account})) {
            app.reconcile.error = Some(e.display());
        }
    }
}
