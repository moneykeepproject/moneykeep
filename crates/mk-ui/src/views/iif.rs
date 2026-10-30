//! IIF files (app-desktop revision 16): the import review's "Accounts in this file"
//! mapping table with classes and names, the file's lists, and File → Export IIF….

use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::sales::{anchored, date_row};
use super::widgets::{self, Json};
use super::{App, AppEvent};

/// Account types offered for "Create as": (argument, label).
const CREATE_AS: [(&str, &str); 5] = [
    ("asset", "Asset"),
    ("liability", "Liability"),
    ("equity", "Equity"),
    ("income", "Income"),
    ("expense", "Expense"),
];

/// The limitations stated before an IIF export is saved.
pub(crate) const EXPORT_LIMITS: &str = "IIF keeps dates, accounts, payee names, classes and amounts only: no memos, check numbers or document details. Characters outside ASCII are written as '?'. Transactions in another currency or with securities are left out.";

#[derive(Debug, Clone, Default)]
pub(crate) struct ExportForm {
    pub from: String,
    pub to: String,
    /// Account full names to limit to (empty: all).
    pub accounts: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct IifState {
    pub export: Option<ExportForm>,
    /// List records chosen for creation (indexes into the batch's lists).
    pub lists_chosen: Vec<usize>,
    pub error: Option<String>,
}

fn map(app: &mut App, batch: &str, args: Value) {
    let mut a = args;
    widgets::set(&mut a, "batch", json!(batch));
    app.iif.error = app.run("import.map_name", a).err().map(|e| e.display());
}

/// The mapping panel of an IIF batch (shown above the rows).
pub(crate) fn mapping(app: &mut App, ui: &mut Ui, b: &Value, accounts: &[Value]) {
    let batch = b.str("id").to_owned();
    let names = b.list("names").to_vec();
    let staged = b.str("status") == "staged";
    let account_names: Vec<String> = accounts
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true))
        .map(|a| a.str("full_name").to_owned())
        .collect();
    ui.label(RichText::new("Accounts in this file").strong());
    egui::Grid::new("iif-accounts")
        .num_columns(4)
        .striped(true)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for t in ["In the file", "In MoneyKeep", "Map to", "Or create as"] {
                widgets::form_label(ui, t);
            }
            ui.end_row();
            for n in names.iter().filter(|n| n.str("kind") == "account") {
                let name = n.str("name").to_owned();
                ui.label(&name);
                let mapped = n.str("mapped_name");
                if mapped.is_empty() {
                    widgets::error_text(ui, "Not mapped");
                } else {
                    ui.label(mapped);
                }
                ui.add_enabled_ui(staged, |ui| {
                    let mut chosen = String::new();
                    egui::ComboBox::from_id_salt(("iif-map", name.as_str()))
                        .selected_text("Choose…")
                        .width(200.0)
                        .show_ui(ui, |ui| {
                            for a in &account_names {
                                ui.selectable_value(&mut chosen, a.clone(), a);
                            }
                        })
                        .response
                        .accessible_name(format!("Map {name}"));
                    if !chosen.is_empty() {
                        map(app, &batch, json!({"name": name, "to": chosen}));
                    }
                });
                ui.add_enabled_ui(staged, |ui| {
                    let mut kind = String::new();
                    egui::ComboBox::from_id_salt(("iif-create", name.as_str()))
                        .selected_text("Create…")
                        .show_ui(ui, |ui| {
                            for (k, l) in CREATE_AS {
                                ui.selectable_value(&mut kind, k.to_owned(), l);
                            }
                        })
                        .response
                        .accessible_name(format!("Create {name} as"));
                    if !kind.is_empty() {
                        map(app, &batch, json!({"name": name, "create": kind}));
                    }
                });
                ui.end_row();
            }
        });
    let classes: Vec<&Value> = names.iter().filter(|n| n.str("kind") == "class").collect();
    if !classes.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Classes in this file").strong());
        let options = super::sales::names(&app.sales.lists.classes, true);
        let on = super::sales::module_on(app, "classes");
        if !on {
            ui.label(widgets::secondary(
                ui,
                "Turn on Classes in Settings, Features, to keep the file's classes.",
            ));
        }
        egui::Grid::new("iif-classes")
            .num_columns(3)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                for n in &classes {
                    let name = n.str("name").to_owned();
                    ui.label(&name);
                    let shown = n.str("mapped_name");
                    let mut chosen = String::new();
                    ui.add_enabled_ui(staged && on, |ui| {
                        egui::ComboBox::from_id_salt(("iif-class", name.as_str()))
                            .selected_text(if shown.is_empty() {
                                "Not mapped"
                            } else {
                                shown
                            })
                            .show_ui(ui, |ui| {
                                for c in &options {
                                    ui.selectable_value(&mut chosen, c.clone(), c);
                                }
                            })
                            .response
                            .accessible_name(format!("Class for {name}"));
                    });
                    if !chosen.is_empty() {
                        map(
                            app,
                            &batch,
                            json!({"name": name, "kind": "class", "to": chosen}),
                        );
                    }
                    if ui
                        .add_enabled(
                            staged && on && shown.is_empty(),
                            egui::Button::new("Create class"),
                        )
                        .on_hover_text(format!("Create the class {name}"))
                        .clicked()
                    {
                        map(
                            app,
                            &batch,
                            json!({"name": name, "kind": "class", "create": "class"}),
                        );
                    }
                    ui.end_row();
                }
            });
    }
    let parties: Vec<&Value> = names.iter().filter(|n| n.str("kind") == "name").collect();
    if !parties.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Names in this file").strong());
        let mut options = super::sales::names(&app.sales.lists.customers, true);
        options.extend(super::sales::names(&app.sales.lists.vendors, true));
        options.sort();
        options.dedup();
        egui::Grid::new("iif-names")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                for n in &parties {
                    let name = n.str("name").to_owned();
                    ui.label(&name);
                    let shown = n.str("mapped_name");
                    let mut chosen = String::new();
                    ui.add_enabled_ui(staged && !options.is_empty(), |ui| {
                        egui::ComboBox::from_id_salt(("iif-name", name.as_str()))
                            .selected_text(if shown.is_empty() {
                                "Payee only"
                            } else {
                                shown
                            })
                            .show_ui(ui, |ui| {
                                for c in &options {
                                    ui.selectable_value(&mut chosen, c.clone(), c);
                                }
                            })
                            .response
                            .accessible_name(format!("Customer or vendor for {name}"));
                    });
                    if !chosen.is_empty() {
                        map(
                            app,
                            &batch,
                            json!({"name": name, "kind": "name", "to": chosen}),
                        );
                    }
                    ui.end_row();
                }
            });
    }
    lists(app, ui, b, staged);
    if let Some(e) = app.iif.error.clone() {
        widgets::error_text(ui, &e);
    }
    ui.separator();
}

/// The file's list records (accounts, customers, vendors, classes) to create.
fn lists(app: &mut App, ui: &mut Ui, b: &Value, staged: bool) {
    let items = b.list("lists").to_vec();
    if items.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Lists in this file").strong());
    for (i, it) in items.iter().enumerate() {
        let mut on = app.iif.lists_chosen.contains(&i);
        let kind = match it.str("kind") {
            "account" => "Account",
            "customer" => "Customer",
            "vendor" => "Vendor",
            _ => "Class",
        };
        let extra = if it.str("account_type").is_empty() {
            String::new()
        } else {
            format!(" ({})", it.str("account_type"))
        };
        if ui
            .checkbox(&mut on, format!("{kind} {}{extra}", it.str("name")))
            .changed()
        {
            if on {
                app.iif.lists_chosen.push(i);
            } else {
                app.iif.lists_chosen.retain(|x| *x != i);
            }
        }
    }
    if ui
        .add_enabled(
            staged && !app.iif.lists_chosen.is_empty(),
            egui::Button::new("Create selected"),
        )
        .clicked()
    {
        let chosen = app.iif.lists_chosen.clone();
        match app.run(
            "import.create_lists",
            json!({"batch": b.str("id"), "items": chosen}),
        ) {
            Ok(_) => {
                app.iif.lists_chosen.clear();
                app.iif.error = None;
            }
            Err(e) => app.iif.error = Some(e.display()),
        }
    }
}

pub(crate) fn open_export(app: &mut App) {
    let to = app.today();
    let from = format!("{}-01-01", to.get(..4).unwrap_or("2026"));
    app.iif.export = Some(ExportForm {
        from: crate::fmt::date(&from),
        to: crate::fmt::date(&to),
        ..ExportForm::default()
    });
}

/// File → Export IIF…: dates and accounts, the limitations, then a save dialog.
pub(crate) fn export_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.iif.export.take() else {
        return;
    };
    super::sales::refresh_lists(app);
    let all = super::sales::accounts_where(app, |_| true);
    let (mut save, mut close) = (false, false);
    anchored(ui, "export-iif").show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading("Export IIF");
        egui::Grid::new("export-iif-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                date_row(ui, "From date", &mut f.from);
                date_row(ui, "To date", &mut f.to);
                widgets::form_label(ui, "Accounts");
                ui.vertical(|ui| {
                    if f.accounts.is_empty() {
                        ui.label("All accounts");
                    }
                    let mut remove = None;
                    for (i, a) in f.accounts.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(a);
                            if ui
                                .small_button("Remove")
                                .on_hover_text(format!("Remove {a}"))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        f.accounts.remove(i);
                    }
                    let mut add = String::new();
                    egui::ComboBox::from_id_salt("export-iif-add")
                        .selected_text("Add an account…")
                        .show_ui(ui, |ui| {
                            for a in all.iter().filter(|a| !f.accounts.contains(a)) {
                                ui.selectable_value(&mut add, a.clone(), a);
                            }
                        })
                        .response
                        .accessible_name("Add an account");
                    if !add.is_empty() {
                        f.accounts.push(add);
                    }
                });
                ui.end_row();
            });
        ui.label(widgets::secondary(ui, EXPORT_LIMITS));
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Export…")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if save {
        let mut a = json!({"from": crate::fmt::date_arg_lenient(&f.from), "to": crate::fmt::date_arg_lenient(&f.to)});
        if !f.accounts.is_empty() {
            widgets::set(&mut a, "accounts", json!(f.accounts));
        }
        match app.test_invoke("export.iif", a) {
            Ok(v) => {
                let warnings: Vec<String> = v
                    .list("warnings")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                app.emit(AppEvent::SaveFile {
                    file_name: v.str("file_name").to_owned(),
                    content: v.str("content").to_owned(),
                });
                if !warnings.is_empty() {
                    app.notify(warnings.join(" "));
                }
                close = true;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    if !close {
        app.iif.export = Some(f);
    }
}
