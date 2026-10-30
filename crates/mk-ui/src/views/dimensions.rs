//! Accounts → Classes / Locations / Funds tabs (app-desktop revision 16): the name
//! tree with function or restriction, the active toggle and usage count; New…/Edit…;
//! and on Funds, Release from restriction… and Transfer between funds….

use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::App;
use super::sales::{anchored, choice, date_row, pick, put, text_row};
use super::widgets::{self, Json};

/// The dimension tabs: (dimension, module, tab title, singular word).
pub(crate) const DIMS: [(&str, &str, &str, &str); 3] = [
    ("class", "classes", "Classes", "class"),
    ("location", "locations", "Locations", "location"),
    ("fund", "funds", "Funds", "fund"),
];

const FUNCTIONS: [(&str, &str); 4] = [
    ("", "Not assigned"),
    ("program", "Program"),
    ("management_general", "Management and general"),
    ("fundraising", "Fundraising"),
];

const RESTRICTIONS: [(&str, &str); 2] = [
    ("without_donor_restrictions", "Without donor restrictions"),
    ("with_donor_restrictions", "With donor restrictions"),
];

/// New / Edit form.
#[derive(Debug, Clone, Default)]
pub(crate) struct DimForm {
    pub dim: String,
    /// Editing this record (id).
    pub editing: Option<String>,
    pub name: String,
    pub function: usize,
    pub restriction: usize,
    pub purpose: String,
    pub error: Option<String>,
}

/// Release from restriction / Transfer between funds.
#[derive(Debug, Clone, Default)]
pub(crate) struct FundMove {
    /// Transfer (between any funds) instead of a release.
    pub transfer: bool,
    pub from: String,
    pub to: String,
    pub amount: String,
    pub date: String,
    pub memo: String,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct DimState {
    pub form: Option<DimForm>,
    pub fund_move: Option<FundMove>,
    pub error: Option<String>,
}

fn module_of(dim: &str) -> &'static str {
    DIMS.iter().find(|d| d.0 == dim).map_or("funds", |d| d.1)
}

/// The tabs shown now (Accounts first, then each dimension whose module is on).
pub(crate) fn tabs(app: &mut App) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![("", "Chart of accounts")];
    for (dim, module, title, _) in DIMS {
        if super::sales::module_on(app, module) {
            out.push((dim, title));
        }
    }
    out
}

fn list(app: &mut App, dim: &str) -> Vec<Value> {
    super::sales::refresh_lists(app);
    let l = &app.sales.lists;
    match dim {
        "class" => l.classes.clone(),
        "location" => l.locations.clone(),
        _ => l.funds.clone(),
    }
}

/// One dimension tab.
pub(crate) fn view(app: &mut App, ui: &mut Ui, dim: &str) {
    let word = DIMS.iter().find(|d| d.0 == dim).map_or("fund", |d| d.3);
    ui.horizontal(|ui| {
        if ui
            .add(crate::theme::primary(&format!("New {word}…")))
            .clicked()
        {
            app.dims.form = Some(DimForm {
                dim: dim.to_owned(),
                ..DimForm::default()
            });
        }
        if dim == "fund" {
            if ui.button("Release from restriction…").clicked() {
                app.dims.fund_move = Some(FundMove {
                    date: crate::fmt::date(&app.today()),
                    to: "General".into(),
                    ..FundMove::default()
                });
            }
            if ui.button("Transfer between funds…").clicked() {
                app.dims.fund_move = Some(FundMove {
                    transfer: true,
                    date: crate::fmt::date(&app.today()),
                    ..FundMove::default()
                });
            }
        }
    });
    if let Some(e) = app.dims.error.clone() {
        widgets::error_text(ui, &e);
    }
    let rows = list(app, dim);
    if rows.is_empty() {
        let empty = match dim {
            "class" => "No classes yet.",
            "location" => "No locations yet.",
            _ => "No funds yet.",
        };
        ui.label(widgets::secondary(ui, empty));
    }
    let detail_title = match dim {
        "class" => "Function",
        "fund" => "Restriction",
        _ => "",
    };
    egui::Grid::new(("dimension-grid", dim))
        .num_columns(6)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            let head = match dim {
                "class" => "Class",
                "location" => "Location",
                _ => "Fund",
            };
            for t in [
                head,
                detail_title,
                "Active",
                "Used",
                if dim == "fund" { "Net assets" } else { "" },
                "",
            ] {
                widgets::form_label(ui, t);
            }
            ui.end_row();
            for r in &rows {
                let name = r.str("name").to_owned();
                let level = r.at("level").as_u64().unwrap_or(0);
                let leaf = name.rsplit(':').next().unwrap_or(&name).to_owned();
                ui.horizontal(|ui| {
                    ui.add_space(crate::layout::indent(level, 14.0));
                    ui.label(leaf).on_hover_text(&name);
                });
                let detail = match dim {
                    "class" => FUNCTIONS
                        .iter()
                        .find(|f| f.0 == r.str("function"))
                        .map_or("Not assigned", |f| f.1),
                    "fund" => RESTRICTIONS
                        .iter()
                        .find(|f| f.0 == r.str("restriction"))
                        .map_or("", |f| f.1),
                    _ => "",
                };
                ui.label(detail);
                let mut active = r.at("active").as_bool() != Some(false);
                if ui
                    .checkbox(&mut active, "")
                    .on_hover_text(
                        "Inactive names are kept on old entries but not offered for new ones",
                    )
                    .accessible_name(format!("Active {name}"))
                    .changed()
                {
                    let cmd = format!("{dim}.set_active");
                    app.dims.error = app
                        .run(&cmd, json!({"record": r.str("id"), "active": active}))
                        .err()
                        .map(|e| e.display());
                }
                ui.label(r.at("uses").as_u64().unwrap_or(0).to_string());
                if dim == "fund" {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::fmt::group(r.str("net_assets"))).monospace());
                        if r.at("overspent").as_bool() == Some(true) {
                            let over = r.str("net_assets").trim_start_matches('-').to_owned();
                            widgets::error_text(
                                ui,
                                &format!("Overspent by {}", crate::fmt::group(&over)),
                            );
                        }
                    });
                } else {
                    ui.label("");
                }
                if ui
                    .button("Edit…")
                    .accessible_name(format!("Edit {name}"))
                    .clicked()
                {
                    let function = FUNCTIONS
                        .iter()
                        .position(|f| f.0 == r.str("function"))
                        .unwrap_or(0);
                    let restriction = RESTRICTIONS
                        .iter()
                        .position(|f| f.0 == r.str("restriction"))
                        .unwrap_or(0);
                    app.dims.form = Some(DimForm {
                        dim: dim.to_owned(),
                        editing: Some(r.str("id").to_owned()),
                        name: name.clone(),
                        function,
                        restriction,
                        purpose: r.str("purpose").to_owned(),
                        error: None,
                    });
                }
                ui.end_row();
            }
        });
}

/// The dialogs (drawn from the Accounts view).
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    form_dialog(app, ui);
    move_dialog(app, ui);
}

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.dims.form.take() else {
        return;
    };
    let word = DIMS.iter().find(|d| d.0 == f.dim).map_or("fund", |d| d.3);
    let title = if f.editing.is_some() {
        format!("Edit {word}")
    } else {
        format!("New {word}")
    };
    let (mut save, mut cancel) = (false, false);
    anchored(ui, "dimension-form").show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading(&title);
        egui::Grid::new("dimension-form-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                text_row(ui, "Name", &mut f.name, "Parent:Child for a level below");
                if f.dim == "class" {
                    widgets::form_label(ui, "Function");
                    let items: Vec<&str> = FUNCTIONS.iter().map(|x| x.1).collect();
                    choice(ui, "Function", &mut f.function, &items);
                    ui.end_row();
                }
                if f.dim == "fund" {
                    widgets::form_label(ui, "Restriction");
                    let items: Vec<&str> = RESTRICTIONS.iter().map(|x| x.1).collect();
                    choice(ui, "Restriction", &mut f.restriction, &items);
                    ui.end_row();
                    text_row(ui, "Purpose", &mut f.purpose, "");
                }
            });
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        let mut a = json!({"name": f.name.trim()});
        if f.dim == "class" {
            let v = FUNCTIONS.get(f.function).map_or("", |x| x.0);
            widgets::set(&mut a, "function", json!(v));
        }
        if f.dim == "fund" {
            let v = RESTRICTIONS
                .get(f.restriction)
                .map_or("without_donor_restrictions", |x| x.0);
            widgets::set(&mut a, "restriction", json!(v));
            widgets::set(&mut a, "purpose", json!(f.purpose));
        }
        let cmd = match &f.editing {
            Some(id) => {
                widgets::set(&mut a, "record", json!(id));
                format!("{}.update", f.dim)
            }
            None => format!("{}.create", f.dim),
        };
        match app.run(&cmd, a) {
            Ok(_) => return,
            Err(e) => f.error = Some(e.display()),
        }
    }
    if !cancel {
        app.dims.form = Some(f);
    }
}

fn move_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut m) = app.dims.fund_move.take() else {
        return;
    };
    let funds = list(app, "fund");
    let restricted: Vec<String> = funds
        .iter()
        .filter(|f| {
            f.str("restriction") == "with_donor_restrictions"
                && f.at("active").as_bool() != Some(false)
        })
        .map(|f| f.str("name").to_owned())
        .collect();
    let all = super::sales::names(&funds, true);
    let title = if m.transfer {
        "Transfer between funds"
    } else {
        "Release from restriction"
    };
    let (mut save, mut cancel) = (false, false);
    anchored(ui, "fund-move").show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading(title);
        egui::Grid::new("fund-move-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                if m.transfer {
                    widgets::form_label(ui, "From fund");
                    pick(ui, "From fund", &mut m.from, &all, None);
                    ui.end_row();
                    widgets::form_label(ui, "To fund");
                    pick(ui, "To fund", &mut m.to, &all, None);
                    ui.end_row();
                } else {
                    widgets::form_label(ui, "Fund");
                    pick(ui, "Fund", &mut m.from, &restricted, None);
                    ui.end_row();
                }
                text_row(ui, "Amount", &mut m.amount, "0.00");
                date_row(ui, "Date", &mut m.date);
                text_row(ui, "Memo", &mut m.memo, "");
            });
        if !m.transfer {
            ui.label(widgets::secondary(
                ui,
                "Moves the amount from the fund's restricted net assets to General.",
            ));
        }
        if let Some(e) = &m.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            let go = if m.transfer { "Transfer" } else { "Release" };
            if ui.add(crate::theme::primary(go)).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        let mut a = json!({"amount": super::sales::amount_arg(&m.amount), "date": crate::fmt::date_arg_lenient(&m.date)});
        put(&mut a, "memo", &m.memo);
        let cmd = if m.transfer {
            widgets::set(&mut a, "from", json!(m.from));
            widgets::set(&mut a, "to", json!(m.to));
            "fund.transfer"
        } else {
            widgets::set(&mut a, "from_fund", json!(m.from));
            "fund.release"
        };
        match app.run(cmd, a) {
            Ok(_) => return,
            Err(e) => m.error = Some(e.display()),
        }
    }
    if !cancel {
        app.dims.fund_move = Some(m);
    }
}

/// Whether the module for a dimension tab is still on.
pub(crate) fn tab_on(app: &mut App, dim: &str) -> bool {
    super::sales::module_on(app, module_of(dim))
}
