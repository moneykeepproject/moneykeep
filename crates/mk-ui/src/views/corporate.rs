//! Corporate action forms (app-desktop.md revision 13): Merger…, Spin-off…, Symbol
//! change… and Cash in lieu…, each with a live preview of the resulting lots from
//! `inv.preview_corporate`; and the Wash groups… dialog of the Securities view.

use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::App;
use super::widgets::{self, Json};
use crate::fmt;

const MODES: [(&str, &str); 2] = [("tax_free", "Tax-free"), ("taxable", "Taxable")];

/// An open corporate action form.
#[derive(Debug, Clone, Default)]
pub(crate) struct CorpForm {
    /// `merger`, `spinoff`, `symbol_change` or `cash_in_lieu`.
    pub kind: &'static str,
    pub account: String,
    pub date: String,
    pub security: String,
    pub new_security: String,
    pub ratio_new: String,
    pub ratio_old: String,
    pub cash_per_share: String,
    pub new_share_value: String,
    pub mode: usize,
    pub new_per_parent: String,
    pub allocation_percent: String,
    pub cil_quantity: String,
    pub cil_amount: String,
    pub new_symbol: String,
    pub new_name: String,
    pub quantity: String,
    pub amount: String,
    pub preview_key: String,
    pub preview: Option<Value>,
    pub preview_error: Option<String>,
    pub error: Option<String>,
}

/// The Wash groups… dialog.
#[derive(Debug, Clone, Default)]
pub(crate) struct WashForm {
    pub security: String,
    pub group: String,
    pub error: Option<String>,
}

pub(crate) const KINDS: [(&str, &str); 4] = [
    ("merger", "Merger…"),
    ("spinoff", "Spin-off…"),
    ("symbol_change", "Symbol change…"),
    ("cash_in_lieu", "Cash in lieu…"),
];

fn title(kind: &str) -> &'static str {
    match kind {
        "merger" => "Merger",
        "spinoff" => "Spin-off",
        "symbol_change" => "Symbol change",
        _ => "Cash in lieu",
    }
}

pub(crate) fn open(app: &mut App, kind: &'static str, account: &str) {
    app.inv.corp = Some(CorpForm {
        kind,
        account: account.to_owned(),
        date: fmt::date(&app.today()),
        ratio_new: "1".into(),
        ratio_old: "1".into(),
        ..CorpForm::default()
    });
}

fn put(a: &mut Value, key: &str, text: &str) {
    let t = text.trim().replace(',', "");
    if !t.is_empty() {
        widgets::set(a, key, json!(t));
    }
}

/// The command arguments from the form.
fn args(f: &CorpForm) -> Value {
    let mut a = json!({"date": fmt::date_arg_lenient(&f.date)});
    match f.kind {
        "merger" => {
            put(&mut a, "old_security", &f.security);
            put(&mut a, "new_security", &f.new_security);
            put(&mut a, "ratio_new", &f.ratio_new);
            put(&mut a, "ratio_old", &f.ratio_old);
            put(&mut a, "cash_per_share", &f.cash_per_share);
            put(&mut a, "new_share_value", &f.new_share_value);
            widgets::set(
                &mut a,
                "mode",
                json!(MODES.get(f.mode).map_or("tax_free", |m| m.0)),
            );
        }
        "spinoff" => {
            put(&mut a, "parent", &f.security);
            put(&mut a, "new_security", &f.new_security);
            put(&mut a, "new_per_parent", &f.new_per_parent);
            put(&mut a, "allocation_percent", &f.allocation_percent);
            if !f.cil_quantity.trim().is_empty() && !f.cil_amount.trim().is_empty() {
                let mut c = json!({"account": f.account});
                put(&mut c, "quantity", &f.cil_quantity);
                put(&mut c, "amount", &f.cil_amount);
                widgets::set(&mut a, "cash_in_lieu", c);
            }
        }
        "symbol_change" => {
            put(&mut a, "security", &f.security);
            put(&mut a, "new_symbol", &f.new_symbol);
            put(&mut a, "new_name", &f.new_name);
        }
        _ => {
            widgets::set(&mut a, "account", json!(f.account));
            put(&mut a, "security", &f.security);
            put(&mut a, "quantity", &f.quantity);
            put(&mut a, "amount", &f.amount);
        }
    }
    a
}

fn refresh(app: &mut App, f: &mut CorpForm) {
    let a = args(f);
    let key = a.to_string();
    if key == f.preview_key {
        return;
    }
    f.preview_key = key;
    let mut p = a;
    widgets::set(&mut p, "action", json!(f.kind));
    match app.test_invoke("inv.preview_corporate", p) {
        Ok(v) => {
            f.preview = Some(v);
            f.preview_error = None;
        }
        Err(e) => {
            f.preview = None;
            f.preview_error = Some(e.display());
        }
    }
}

fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str) {
    ui.label(label);
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(200.0)
            .hint_text(hint),
    )
    .accessible_name(format!("{label} field"));
    ui.end_row();
}

fn anchored(ui: &Ui, name: &'static str) -> egui::Modal {
    let top = crate::layout::form_top(ui.ctx().content_rect().height());
    let area = egui::Modal::default_area(Id::unique(name))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top));
    egui::Modal::new(Id::unique(name)).area(area)
}

pub(crate) fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.inv.corp.take() else {
        return;
    };
    refresh(app, &mut f);
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "corporate-form").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading(title(f.kind));
        egui::Grid::new("corp-form-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Date");
                let w = widgets::date_width(ui).max(200.0);
                widgets::date_edit(ui, &mut f.date, w, None).accessible_name("Date field");
                ui.end_row();
                match f.kind {
                    "merger" => {
                        field(ui, "Old security", &mut f.security, "symbol");
                        field(ui, "New security", &mut f.new_security, "symbol");
                        field(ui, "New shares", &mut f.ratio_new, "1");
                        field(ui, "For old shares", &mut f.ratio_old, "2");
                        field(ui, "Cash per old share", &mut f.cash_per_share, "0.00");
                        field(ui, "Value of one new share", &mut f.new_share_value, "needed with cash");
                        ui.label("Treatment");
                        let items: Vec<&str> = MODES.iter().map(|m| m.1).collect();
                        egui::ComboBox::from_id_salt("corp-mode")
                            .selected_text(items.get(f.mode).copied().unwrap_or(""))
                            .show_ui(ui, |ui| {
                                for (i, t) in items.iter().enumerate() {
                                    ui.selectable_value(&mut f.mode, i, *t);
                                }
                            })
                            .response
                            .accessible_name("Treatment");
                        ui.end_row();
                    }
                    "spinoff" => {
                        field(ui, "Parent security", &mut f.security, "symbol");
                        field(ui, "New security", &mut f.new_security, "symbol");
                        field(ui, "New shares per parent share", &mut f.new_per_parent, "0.5");
                        field(ui, "Basis moving to the new security %", &mut f.allocation_percent, "12.5");
                        field(ui, "Cash in lieu: shares", &mut f.cil_quantity, "optional");
                        field(ui, "Cash in lieu: amount", &mut f.cil_amount, "optional");
                    }
                    "symbol_change" => {
                        field(ui, "Security", &mut f.security, "symbol");
                        field(ui, "New symbol", &mut f.new_symbol, "");
                        field(ui, "New name", &mut f.new_name, "optional");
                    }
                    _ => {
                        field(ui, "Security", &mut f.security, "symbol");
                        field(ui, "Fractional shares", &mut f.quantity, "0.5");
                        field(ui, "Cash", &mut f.amount, "0.00");
                    }
                }
            });
        if f.kind == "spinoff" {
            ui.label(widgets::secondary(
                ui,
                "The basis percentage comes from the company's published basis statement (IRS Form 8937).",
            ));
        }
        ui.separator();
        preview(ui, &f);
        if let Some(e) = f.error.as_ref().or(f.preview_error.as_ref()) {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(f.preview.is_some(), crate::theme::primary("Save"))
                .clicked()
            {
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
        let command = format!("inv.{}", f.kind);
        match app.run(&command, args(&f)) {
            Ok(_) => {
                app.notify_with(
                    format!("{} recorded", title(f.kind)),
                    super::MessageAction::Undo,
                );
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    app.inv.corp = Some(f);
}

/// The resulting lots of every account the action touches, and the gain.
fn preview(ui: &mut Ui, f: &CorpForm) {
    let Some(p) = &f.preview else {
        ui.label(widgets::secondary(
            ui,
            "Fill in the terms to see the resulting lots.",
        ));
        return;
    };
    if f.kind == "symbol_change" {
        ui.label(format!(
            "From {}: {}",
            fmt::normalise_date(&f.date).unwrap_or_else(|| f.date.trim().to_owned()),
            p.at("security").str("symbol")
        ));
        return;
    }
    ui.label(RichText::new("Resulting lots").strong());
    for acc in p.list("accounts") {
        ui.label(acc.str("full_name"));
        egui::Grid::new(("corp-preview", acc.str("account")))
            .num_columns(3)
            .spacing([18.0, 4.0])
            .show(ui, |ui| {
                for t in ["Acquired", "Shares", "Basis"] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for l in acc.list("lots") {
                    ui.label(l.str("acquired"));
                    ui.label(RichText::new(l.str("quantity")).monospace());
                    ui.label(RichText::new(fmt::group(l.str("basis"))).monospace());
                    ui.end_row();
                }
            });
        widgets::a11y_note(
            ui,
            &format!(
                "Preview lots of {}: {}",
                acc.str("symbol"),
                acc.list("lots")
                    .iter()
                    .map(|l| format!(
                        "{} shares, basis {}, acquired {}",
                        l.str("quantity"),
                        fmt::group(l.str("basis")),
                        l.str("acquired")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        );
    }
    if !fmt::is_zero(p.str("gain")) {
        ui.label(format!("Recognised gain {}", fmt::group(p.str("gain"))));
    }
}

// ----- wash groups ----------------------------------------------------------------------

pub(crate) fn wash_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut w) = app.inv.wash.take() else {
        return;
    };
    let groups = app
        .read("security.wash_groups", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let mut close = false;
    let mut unlink: Option<String> = None;
    let mut link = false;
    anchored(ui, "wash-groups").show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading("Wash groups");
        ui.label(widgets::secondary(
            ui,
            "Link securities you consider substantially identical; wash-sale checks then treat them as one. MoneyKeep makes no judgement of its own.",
        ));
        if groups.is_empty() {
            ui.label("No wash groups yet.");
        }
        for g in &groups {
            ui.label(RichText::new(g.str("name")).strong());
            for m in g.list("members") {
                ui.horizontal(|ui| {
                    ui.label(format!("{}  {}", m.str("symbol"), m.str("name")));
                    if ui
                        .small_button("Remove")
                        .on_hover_text(format!("Remove {} from {}", m.str("symbol"), g.str("name")))
                        .clicked()
                    {
                        unlink = Some(m.str("id").to_owned());
                    }
                });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            widgets::field(ui, "Security", &mut w.security, 120.0);
            widgets::field(ui, "Group name", &mut w.group, 180.0);
            if ui.button("Add to group").clicked() {
                link = true;
            }
        });
        if let Some(e) = &w.error {
            widgets::error_text(ui, e);
        }
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if let Some(id) = unlink {
        if let Err(e) = app.run("security.unlink_wash_group", json!({"securities": [id]})) {
            w.error = Some(e.display());
        }
    }
    if link {
        match app.run(
            "security.link_wash_group",
            json!({"securities": [w.security.trim()], "name": w.group.trim()}),
        ) {
            Ok(_) => {
                w.security.clear();
                w.error = None;
            }
            Err(e) => w.error = Some(e.display()),
        }
    }
    if !close {
        app.inv.wash = Some(w);
    }
}
