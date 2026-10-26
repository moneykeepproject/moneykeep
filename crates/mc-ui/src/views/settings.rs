//! Settings: feature modules, import options, display preferences.

use egui::Ui;
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, PanelKind};

#[derive(Debug, Default)]
pub(crate) struct SettingsState {
    /// Module name → refusal message.
    pub refusals: Vec<(String, String)>,
    pub window: String,
    pub loaded: u64,
    /// Module setting key → text being edited (revision 14).
    pub drafts: Vec<(String, String)>,
    pub drafts_gen: u64,
    /// Module setting key → refusal message.
    pub field_errors: Vec<(String, String)>,
}

fn setting(app: &mut App, key: &str) -> Value {
    app.read("setting.get", json!({"module": "core", "key": key}))
        .map(|v| v.at("value").clone())
        .unwrap_or(Value::Null)
}

fn set(app: &mut App, key: &str, value: Value) {
    if let Err(e) = app.run(
        "setting.set",
        json!({"module": "core", "key": key, "value": value}),
    ) {
        app.notify_error(&e);
    }
}

pub(crate) fn set_watch_folder(app: &mut App, path: &str) {
    set(app, "import.watch_folder", json!(path));
}

/// Settings sections, in order (Book first, revision 26; Display is shown when
/// none was chosen yet).
const SECTIONS: [&str; 10] = [
    "Book",
    "Display",
    "Operation",
    "Security",
    "Import",
    "Connections",
    "Phone capture",
    "Definitions",
    "Templates",
    "Features",
];

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("Settings");
    // Templates (revision 16) belong to invoicing.
    let invoicing = super::sales::module_on(app, "invoicing");
    let feeds = super::connections::module_on(app);
    // Phone capture (revision 28) belongs to expenses.
    let expenses = super::sales::module_on(app, super::expenses::MODULE);
    let sections: Vec<&str> = SECTIONS
        .iter()
        .copied()
        .filter(|s| {
            (*s != "Templates" || invoicing)
                && (*s != "Connections" || feeds)
                && (*s != "Phone capture" || expenses)
        })
        .collect();
    let current = if sections.contains(&app.config.settings_section.as_str()) {
        app.config.settings_section.clone()
    } else {
        "Display".to_owned()
    };
    app.remembered_panel(ui, PanelKind::Settings, 120.0, |app, ui| {
        for s in sections.iter().copied() {
            let selected = current == s;
            let resp = ui.selectable_label(selected, s);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, s));
            if resp.clicked() && !selected {
                app.config.settings_section = s.to_owned();
                app.emit(AppEvent::ConfigChanged);
            }
        }
    });
    egui::CentralPanel::no_frame().show(ui, |ui| {
        ui.vertical(|ui| {
            egui::ScrollArea::vertical()
                .id_salt(("settings", current.as_str()))
                .auto_shrink([false, true])
                .show(ui, |ui| match current.as_str() {
                    "Book" => super::profile::section(app, ui),
                    "Security" => super::security::settings_section(app, ui),
                    "Import" => import(app, ui),
                    "Definitions" => super::definitions::settings_section(app, ui),
                    "Operation" => operation(app, ui),
                    "Features" => features(app, ui),
                    "Templates" => super::templates::settings_section(app, ui),
                    "Connections" => super::connections::settings_section(app, ui),
                    "Phone capture" => super::capture::settings_section(app, ui),
                    _ => display(app, ui),
                });
        });
    });
    super::connections::dialogs(app, ui);
}

/// Settings → Operation (revisions 9, 20 and 24: transactions are always edited
/// in the pop-up, so there is no Edit with Pop-Up choice).
fn operation(app: &mut App, ui: &mut Ui) {
    date_format(app, ui);
    ui.separator();
    date_order(app, ui);
    ui.separator();
    module_settings(app, ui, "book");
}

/// Settings → Operation → Sort transactions by date (revision 27): per user, for
/// every account register and the investment register.
fn date_order(app: &mut App, ui: &mut Ui) {
    use super::DateOrder;
    let mut order = app.config.date_order;
    ui.horizontal(|ui| {
        ui.label("Sort transactions by date");
        ui.radio_value(
            &mut order,
            DateOrder::Descending,
            "Descending (newest first)",
        );
        ui.radio_value(&mut order, DateOrder::Ascending, "Ascending (oldest first)");
    });
    if order != app.config.date_order {
        app.config.date_order = order;
        app.emit(AppEvent::ConfigChanged);
    }
}

/// Settings → Operation → Date format (revision 20): per user, saved in the app
/// config; never a book write.
fn date_format(app: &mut App, ui: &mut Ui) {
    use mc_core::datefmt::{DateStyle, group_of};
    let current = app.date_style();
    let today = app.today().parse::<mc_core::Date>().ok();
    let example = |s: DateStyle| today.map(|d| s.format(d)).unwrap_or_default();
    let mut picked = None;
    ui.horizontal(|ui| {
        widgets::form_label(ui, "Date format");
        // Tall enough to list every choice without scrolling.
        let tall = ui.ctx().content_rect().height();
        egui::ComboBox::from_id_salt("date-format")
            .selected_text(current.pattern())
            .height(tall)
            .show_ui(ui, |ui| {
                let mut group = "";
                for s in DateStyle::all() {
                    if group_of(s.pattern()) != group {
                        group = group_of(s.pattern());
                        ui.label(widgets::secondary(ui, group));
                    }
                    let mut text = egui::text::LayoutJob::default();
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    text.append(
                        s.pattern(),
                        0.0,
                        egui::TextFormat::simple(body.clone(), ui.visuals().text_color()),
                    );
                    text.append(
                        &example(s),
                        12.0,
                        egui::TextFormat::simple(body, widgets::muted(ui)),
                    );
                    let resp = ui
                        .selectable_label(s == current, text)
                        .accessible_name(format!("{}  {}", s.pattern(), example(s)));
                    if resp.clicked() {
                        picked = Some(s);
                    }
                }
            })
            .response
            .accessible_name("Date format");
    });
    if let Some(s) = picked.filter(|s| *s != current) {
        app.config.date_format = s.pattern().to_owned();
        app.sync_dates();
        app.emit(AppEvent::ConfigChanged);
    }
    ui.label(widgets::secondary(
        ui,
        "How dates are shown and typed. Dates are always stored the same way, so changing this never changes your data.",
    ));
}

fn features(app: &mut App, ui: &mut Ui) {
    ui.label("Turning a feature off hides it. It never deletes data.");
    let modules = app
        .read("module.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    for m in modules {
        let name = m.str("name").to_owned();
        let mut on = m.at("enabled").as_bool() == Some(true);
        ui.horizontal(|ui| {
            let title = display_name(&name);
            if ui.checkbox(&mut on, &title).changed() {
                let cmd = if on {
                    "module.enable"
                } else {
                    "module.disable"
                };
                match app.run(cmd, json!({"module": name})) {
                    Ok(_) => app.settings.refusals.retain(|(n, _)| *n != name),
                    Err(e) => {
                        app.settings.refusals.retain(|(n, _)| *n != name);
                        app.settings.refusals.push((name.clone(), e.display()));
                    }
                }
            }
            ui.label(widgets::secondary(ui, m.str("description")));
            if let Some((_, msg)) = app.settings.refusals.iter().find(|(n, _)| *n == name) {
                widgets::error_text(ui, msg).on_hover_text("Refused");
            }
        });
        if on && m.at("has_settings").as_bool() == Some(true) {
            ui.indent(("module-settings", name.as_str()), |ui| {
                module_settings(app, ui, &name);
            });
        }
    }
}

fn draft(app: &App, key: &str) -> Option<String> {
    app.settings
        .drafts
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

fn set_draft(app: &mut App, key: &str, text: String) {
    app.settings.drafts.retain(|(k, _)| k != key);
    app.settings.drafts.push((key.to_owned(), text));
}

fn save_setting(app: &mut App, key: &str, value: Value) {
    app.settings.field_errors.retain(|(k, _)| k != key);
    if let Err(e) = app.run("module.set_setting", json!({"key": key, "value": value})) {
        app.settings
            .field_errors
            .push((key.to_owned(), e.display()));
    }
}

/// A module's settings as labelled fields that save immediately (revision 14).
pub(crate) fn module_settings(app: &mut App, ui: &mut Ui, module: &str) {
    if app.settings.drafts_gen != app.generation {
        app.settings.drafts.clear();
        app.settings.drafts_gen = app.generation;
    }
    let Some(s) = app.read("module.settings", json!({"module": module})) else {
        return;
    };
    let accounts = app
        .read("account.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let rates = if module == "sales-tax" || module == "invoicing" {
        app.read("tax_rate.list", json!({}))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    egui::Grid::new(("module-settings-grid", module))
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            for d in s.list("settings") {
                let key = d.str("key").to_owned();
                let label = d.str("label").to_owned();
                widgets::form_label(ui, &label);
                ui.vertical(|ui| {
                    setting_field(app, ui, d, &key, &label, &accounts, &rates);
                    ui.label(widgets::secondary(ui, d.str("description")));
                    if let Some((_, e)) = app.settings.field_errors.iter().find(|(k, _)| *k == key)
                    {
                        widgets::error_text(ui, e);
                    }
                });
                ui.end_row();
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn setting_field(
    app: &mut App,
    ui: &mut Ui,
    d: &Value,
    key: &str,
    label: &str,
    accounts: &[Value],
    rates: &[Value],
) {
    let value = d.at("value");
    match d.str("type") {
        "bool" => {
            let mut on = value.as_bool() == Some(true);
            if ui.checkbox(&mut on, "").accessible_name(label).changed() {
                save_setting(app, key, json!(on));
            }
        }
        "choice" => {
            let choices = d.list("choices").to_vec();
            let current = choices
                .iter()
                .find(|c| c.at("value") == value)
                .map(|c| c.str("label").to_owned())
                .unwrap_or_default();
            let mut picked = None;
            egui::ComboBox::from_id_salt(("setting", key))
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for c in &choices {
                        if ui
                            .selectable_label(c.at("value") == value, c.str("label"))
                            .clicked()
                        {
                            picked = Some(c.at("value").clone());
                        }
                    }
                })
                .response
                .accessible_name(label);
            if let Some(v) = picked {
                save_setting(app, key, v);
            }
        }
        "template" => {
            // Chosen in Settings → Templates.
            let shown = d.at("shown").as_str().map_or_else(
                || "Built-in (choose in Settings, Templates)".to_owned(),
                str::to_owned,
            );
            ui.add(egui::Label::new(shown)).accessible_name(label);
        }
        "check_numbers" | "account_list" | "thresholds" => {
            // Edited where they are used: Pay… asks for check numbers, the 1099 tab edits
            // thresholds; shown here for reference.
            let shown = match (d.str("type"), value) {
                ("account_list", Value::Null) => d.str("default_label").to_owned(),
                ("account_list", Value::Array(ids)) => ids
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|id| accounts.iter().find(|a| a.str("id") == id))
                    .map(|a| a.str("full_name").to_owned())
                    .collect::<Vec<_>>()
                    .join(", "),
                ("check_numbers", Value::Object(m)) if !m.is_empty() => m
                    .iter()
                    .map(|(id, n)| {
                        let name = accounts
                            .iter()
                            .find(|a| a.str("id") == id)
                            .map_or(id.as_str(), |a| a.str("full_name"));
                        format!("{name}: {n}")
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                ("thresholds", Value::Object(m)) if !m.is_empty() => {
                    format!(
                        "Edited for {}",
                        m.keys().cloned().collect::<Vec<_>>().join(", ")
                    )
                }
                ("thresholds", _) => "Built-in (edit in Purchases → 1099)".to_owned(),
                _ => "Not set yet".to_owned(),
            };
            ui.add(egui::Label::new(shown)).accessible_name(label);
        }
        "account" | "tax_rate" | "terms" | "paid_with" => {
            let options: Vec<(Value, String)> = match d.str("type") {
                // Expenses' default paid with (revision 28): a bank, cash or credit
                // card account, or personal funds.
                "paid_with" => accounts
                    .iter()
                    .filter(|a| {
                        matches!(a.str("subtype"), "bank" | "cash" | "credit-card")
                            && a.at("placeholder").as_bool() != Some(true)
                    })
                    .map(|a| (json!(a.str("id")), a.str("full_name").to_owned()))
                    .chain(std::iter::once((
                        json!("personal"),
                        "Personal funds (reimbursable)".to_owned(),
                    )))
                    .collect(),
                "account" => {
                    let subtypes: Vec<&str> = d
                        .list("subtypes")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    accounts
                        .iter()
                        .filter(|a| subtypes.contains(&a.str("subtype")))
                        .map(|a| (json!(a.str("id")), a.str("full_name").to_owned()))
                        .collect()
                }
                "tax_rate" => rates
                    .iter()
                    .map(|r| (json!(r.str("id")), r.str("name").to_owned()))
                    .collect(),
                _ => {
                    let mut v = vec![(
                        json!({"type": "due_on_receipt"}),
                        "Due on receipt".to_owned(),
                    )];
                    for days in [15, 30, 45, 60] {
                        v.push((json!({"type": "net", "days": days}), format!("Net {days}")));
                    }
                    v
                }
            };
            let shown = if value.is_null() {
                d.str("default_label").to_owned()
            } else {
                d.at("shown").as_str().unwrap_or_default().to_owned()
            };
            let mut picked = None;
            egui::ComboBox::from_id_salt(("setting", key))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if d.str("type") != "terms"
                        && ui
                            .selectable_label(value.is_null(), d.str("default_label"))
                            .clicked()
                    {
                        picked = Some(Value::Null);
                    }
                    for (v, l) in &options {
                        if ui.selectable_label(v == value, l).clicked() {
                            picked = Some(v.clone());
                        }
                    }
                })
                .response
                .accessible_name(label);
            if let Some(v) = picked {
                save_setting(app, key, v);
            }
        }
        kind => {
            let current = match value {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            let mut text = draft(app, key).unwrap_or(current.clone());
            let multiline = key.ends_with("_address") || key.ends_with("_message");
            let edit = if multiline {
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(2)
                    .desired_width(300.0)
            } else {
                egui::TextEdit::singleline(&mut text).desired_width(220.0)
            };
            let resp = ui.add(edit).accessible_name(label);
            if resp.changed() {
                set_draft(app, key, text.clone());
            }
            let enter = resp.lost_focus()
                || (resp.has_focus()
                    && !multiline
                    && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if enter && text != current {
                let v = if kind == "int" {
                    text.trim()
                        .parse::<i64>()
                        .map_or_else(|_| json!(text.trim()), |n| json!(n))
                } else {
                    json!(text)
                };
                save_setting(app, key, v);
                if app.settings.field_errors.iter().all(|(k, _)| k != key) {
                    app.settings.drafts.retain(|(k, _)| k != key);
                }
            }
        }
    }
}

/// "progress-invoicing" → "Progress invoicing".
fn display_name(module: &str) -> String {
    let s = module.replace('-', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}

fn import(app: &mut App, ui: &mut Ui) {
    if app.settings.loaded != app.generation {
        app.settings.window = setting(app, "import.match_window_days")
            .as_i64()
            .unwrap_or(3)
            .to_string();
        app.settings.loaded = app.generation;
    }
    ui.horizontal(|ui| {
        let resp = widgets::form_row(ui, "Match window (days)", &mut app.settings.window);
        if resp.lost_focus() {
            match app.settings.window.trim().parse::<i64>() {
                Ok(n) if (0..=30).contains(&n) => set(app, "import.match_window_days", json!(n)),
                _ => app.notify("The match window is a whole number of days from 0 to 30."),
            }
        }
    });
    // Revision 21: which date imports take.
    let posted = setting(app, "import.date_source").as_str() == Some("posted");
    let (transaction_label, posted_label) = ("Transaction date when given", "Posting date");
    let mut choice = None;
    ui.horizontal(|ui| {
        widgets::form_label(ui, "Date to use");
        egui::ComboBox::from_id_salt("import-date-source")
            .selected_text(if posted {
                posted_label
            } else {
                transaction_label
            })
            .show_ui(ui, |ui| {
                if ui.selectable_label(!posted, transaction_label).clicked() {
                    choice = Some("transaction");
                }
                if ui.selectable_label(posted, posted_label).clicked() {
                    choice = Some("posted");
                }
            })
            .response
            .accessible_name("Date to use");
    });
    if let Some(c) = choice.filter(|c| (*c == "posted") != posted) {
        set(app, "import.date_source", json!(c));
    }
    ui.label(widgets::secondary(
        ui,
        "For OFX and QFX files and suggested CSV layouts.",
    ));
    let mut auto = setting(app, "import.auto_commit").as_bool() == Some(true);
    if ui
        .checkbox(
            &mut auto,
            "Add watched-folder files automatically when nothing needs review",
        )
        .changed()
    {
        set(app, "import.auto_commit", json!(auto));
    }
    let folder = setting(app, "import.watch_folder");
    ui.horizontal(|ui| {
        ui.label(format!(
            "Watched folder: {}",
            folder.as_str().unwrap_or("not set")
        ));
        if ui.button("Choose folder…").clicked() {
            app.emit(AppEvent::ChooseWatchFolder);
        }
    });
    let mut watching = app.watching;
    if ui
        .add_enabled(
            folder.is_string(),
            egui::Checkbox::new(&mut watching, "Watch while MoneyKeep is open"),
        )
        .changed()
    {
        app.watching = watching;
        app.emit(AppEvent::Watch(watching));
    }
    ui.separator();
    super::inv_import::profiles_settings(app, ui);
}

fn display(app: &mut App, ui: &mut Ui) {
    super::display::section(app, ui);
}
