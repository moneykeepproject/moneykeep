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

/// Settings sections, in order.
const SECTIONS: [&str; 6] = [
    "Display",
    "Operation",
    "Security",
    "Import",
    "Definitions",
    "Features",
];

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("Settings");
    let current = if SECTIONS.contains(&app.config.settings_section.as_str()) {
        app.config.settings_section.clone()
    } else {
        "Display".to_owned()
    };
    app.remembered_panel(ui, PanelKind::Settings, 120.0, |app, ui| {
        for s in SECTIONS {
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
                    "Security" => super::security::settings_section(app, ui),
                    "Import" => import(app, ui),
                    "Definitions" => super::definitions::settings_section(app, ui),
                    "Operation" => operation(app, ui),
                    "Features" => features(app, ui),
                    _ => display(app, ui),
                });
        });
    });
}

/// Settings → Operation (revision 9).
fn operation(app: &mut App, ui: &mut Ui) {
    if ui
        .checkbox(&mut app.config.edit_popup, "Edit with Pop-Up")
        .changed()
    {
        app.emit(AppEvent::ConfigChanged);
    }
    ui.label(widgets::secondary(
        ui,
        "Click an uncleared transaction to edit it in a pop-up window.",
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
