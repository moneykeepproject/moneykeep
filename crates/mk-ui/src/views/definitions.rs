//! Definitions screens (app-desktop.md revision 12): Settings → Definitions, the
//! install review, the uninstall confirmation and the Create definition file form.
//! Everything shown comes from the `definition.*` commands; the homepage is plain
//! selectable text, never a link.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use base64::Engine;
use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, MessageAction};

pub(crate) const BANNER: &str = "Definition files contain import layouts, rules, categories and securities. They cannot run programs or change your transactions. Review what will be added before installing.";

/// An open install review.
#[derive(Debug, Clone)]
pub(crate) struct Review {
    pub file_name: String,
    pub content_base64: String,
    pub inspect: Value,
    /// "kind:key" → (choice, new name).
    pub choices: HashMap<String, (String, String)>,
}

/// The Create definition file form.
#[derive(Debug, Clone, Default)]
pub(crate) struct CreateForm {
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub authors: String,
    pub license: String,
    pub tags: String,
    pub homepage: String,
    pub search: String,
    /// list name → chosen entries (rule ids, names, paths, symbols).
    pub chosen: BTreeMap<String, BTreeSet<String>>,
    pub candidates: Value,
    pub result: Option<Result<String, String>>,
}

#[derive(Debug, Default)]
pub(crate) struct DefState {
    pub review: Option<Review>,
    pub create: Option<CreateForm>,
    /// Package JSON awaiting uninstall confirmation.
    pub uninstall: Option<Value>,
    /// Package id whose details are shown.
    pub details: Option<String>,
}

/// A modal anchored by its top edge, so it does not move as its content settles.
fn anchored(ui: &Ui, name: &'static str) -> egui::Modal {
    let top = crate::layout::form_top(ui.ctx().content_rect().height());
    let area = egui::Modal::default_area(Id::unique(name))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top));
    egui::Modal::new(Id::unique(name)).area(area)
}

fn key_of(item: &Value) -> String {
    format!("{}:{}", item.str("kind"), item.str("key"))
}

fn kind_title(kind: &str) -> &'static str {
    match kind {
        "category" => "Categories",
        "security" => "Securities",
        "bank_profile" => "Bank profiles",
        "investment_profile" => "Broker profiles",
        "rule" => "Rules",
        _ => "Other",
    }
}

fn action_word(a: &str) -> &'static str {
    match a {
        "add" => "Add",
        "update" => "Update",
        "conflict" => "Conflict",
        _ => "Unchanged",
    }
}

/// Installed items' packages: (kind, lower-cased object) → package name, for the
/// "from <package>" notes in item lists.
pub(crate) fn provenance(app: &mut App) -> HashMap<(String, String), String> {
    let mut out = HashMap::new();
    for p in app
        .read("definition.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
    {
        for i in p.list("items") {
            out.insert(
                (i.str("kind").to_owned(), i.str("object").to_lowercase()),
                p.str("name").to_owned(),
            );
        }
    }
    out
}

/// Open the install review for a `.mkdef` file (dialog or drop).
pub(crate) fn open_file(app: &mut App, name: &str, bytes: &[u8]) {
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    match app.run(
        "definition.inspect",
        json!({"content_base64": b64, "name": name}),
    ) {
        Ok(v) => {
            let choices = v
                .list("items")
                .iter()
                .map(|i| (key_of(i), (i.str("default").to_owned(), String::new())))
                .collect();
            app.defs.review = Some(Review {
                file_name: name.to_owned(),
                content_base64: b64,
                inspect: v,
                choices,
            });
        }
        Err(e) => app.notify_error(&e),
    }
}

/// Draw any open definitions dialog.
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    review_dialog(app, ui);
    create_dialog(app, ui);
    uninstall_dialog(app, ui);
    details_dialog(app, ui);
}

fn review_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut r) = app.defs.review.take() else {
        return;
    };
    let mut install = false;
    let mut cancel = false;
    let v = r.inspect.clone();
    let valid = v.at("valid").as_bool() == Some(true);
    anchored(ui, "definition-review").show(ui.ctx(), |ui| {
        ui.set_width(620.0);
        let h = v.at("header");
        if valid {
            ui.heading(format!("Install {} {}", h.str("name"), h.str("version")));
        } else {
            ui.heading(format!("Install {}", r.file_name));
        }
        ui.label(RichText::new(BANNER).strong());
        ui.separator();
        // A fixed height from the first frame keeps the buttons below it still.
        let list_h = crate::layout::remaining(
            crate::layout::form_max_height(ui.ctx().content_rect().height()),
            180.0,
            120.0,
        );
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .min_scrolled_height(list_h)
            .max_height(list_h)
            .show(ui, |ui| {
                if valid {
                    egui::Grid::new("definition-header")
                        .num_columns(2)
                        .show(ui, |ui| {
                            let mut row = |label: &str, text: String| {
                                if !text.is_empty() {
                                    ui.label(label);
                                    ui.label(text);
                                    ui.end_row();
                                }
                            };
                            row("Id", h.str("id").to_owned());
                            let join = |k: &str| {
                                h.list(k)
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            };
                            row("Authors", join("authors"));
                            row("License", h.str("license").to_owned());
                            row("Created", h.str("created").to_owned());
                            row("Tags", join("tags"));
                            if !h.str("homepage").is_empty() {
                                ui.label("Homepage");
                                ui.horizontal(|ui| {
                                    // Plain, selectable text: never a link.
                                    ui.add(egui::Label::new(h.str("homepage")).selectable(true));
                                    if ui.small_button("Copy").clicked() {
                                        ui.ctx().copy_text(h.str("homepage").to_owned());
                                    }
                                });
                                ui.end_row();
                            }
                            let sha = v.str("sha256");
                            ui.label("SHA-256");
                            ui.label(sha.get(..16).unwrap_or(sha)).on_hover_text(sha);
                            ui.end_row();
                        });
                    if !h.str("description").is_empty() {
                        ui.label(h.str("description"));
                    }
                    ui.label(RichText::new(v.str("summary")).strong());
                }
                for e in v.list("errors") {
                    widgets::error_text(ui, e.as_str().unwrap_or(""));
                }
                for w in v.list("warnings") {
                    ui.label(widgets::secondary(
                        ui,
                        format!("Warning: {}", w.as_str().unwrap_or("")),
                    ));
                }
                let mut groups: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
                for i in v.list("items") {
                    groups.entry(i.str("kind")).or_default().push(i);
                }
                for (kind, items) in groups {
                    ui.separator();
                    ui.label(RichText::new(kind_title(kind)).strong());
                    for i in items {
                        item_row(ui, &mut r, i);
                    }
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            let errors = !valid || !v.list("errors").is_empty();
            if ui
                .add_enabled(!errors, crate::theme::primary("Install selected"))
                .clicked()
            {
                install = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if install {
        let choices: Vec<Value> = r
            .choices
            .iter()
            .filter_map(|(k, (choice, name))| {
                let (kind, key) = k.split_once(':')?;
                let mut c = json!({"kind": kind, "key": key, "choice": choice});
                if choice == "rename" {
                    widgets::set(&mut c, "name", json!(name));
                }
                Some(c)
            })
            .collect();
        let args = json!({"content_base64": r.content_base64, "name": r.file_name,
                          "sha256": v.str("sha256"), "choices": choices});
        match app.run("definition.install", args) {
            Ok(out) => {
                if out.at("installed").as_u64().unwrap_or(0) > 0 {
                    app.notify_with(out.str("message"), MessageAction::Undo);
                } else {
                    app.notify(out.str("message"));
                }
            }
            Err(e) => {
                app.notify_error(&e);
                app.defs.review = Some(r);
            }
        }
        return;
    }
    app.defs.review = Some(r);
}

fn item_row(ui: &mut Ui, r: &mut Review, i: &Value) {
    let key = key_of(i);
    let action = i.str("action");
    let (choice, rename) = r.choices.get(&key).cloned().unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        match action {
            "unchanged" => {
                let mut off = false;
                ui.add_enabled(false, egui::Checkbox::new(&mut off, i.str("name")));
            }
            "conflict" => {
                let mut on = choice != "skip";
                if ui.checkbox(&mut on, i.str("name")).changed() {
                    let c = if on { "replace" } else { "skip" };
                    r.choices.insert(key.clone(), (c.into(), rename.clone()));
                }
            }
            _ => {
                let mut on = choice == "install";
                if ui.checkbox(&mut on, i.str("name")).changed() {
                    let c = if on { "install" } else { "skip" };
                    r.choices.insert(key.clone(), (c.into(), rename.clone()));
                }
            }
        }
        ui.label(widgets::secondary(ui, action_word(action)));
        if action == "conflict" {
            let opts = [
                ("replace", "Replace"),
                ("rename", "Rename…"),
                ("skip", "Skip"),
            ];
            let mut sel = opts.iter().position(|o| o.0 == choice).unwrap_or(2);
            let before = sel;
            egui::ComboBox::from_id_salt(("def-conflict", &key))
                .selected_text(opts.get(sel).map_or("Skip", |o| o.1))
                .show_ui(ui, |ui| {
                    for (n, o) in opts.iter().enumerate() {
                        ui.selectable_value(&mut sel, n, o.1);
                    }
                })
                .response
                .accessible_name(format!("Conflict choice for {}", i.str("name")));
            if sel != before {
                let c = opts.get(sel).map_or("skip", |o| o.0);
                r.choices.insert(key.clone(), (c.into(), rename.clone()));
            }
            if choice == "rename" {
                let mut name = rename.clone();
                if widgets::field(
                    ui,
                    &format!("New name for {}", i.str("name")),
                    &mut name,
                    180.0,
                )
                .changed()
                {
                    r.choices.insert(key.clone(), ("rename".into(), name));
                }
            }
        }
        for n in i.list("notes") {
            ui.label(widgets::secondary(ui, n.as_str().unwrap_or("")));
        }
    });
    egui::CollapsingHeader::new(RichText::new("Fields").small())
        .id_salt(("def-fields", &key))
        .show(ui, |ui| {
            let text = serde_json::to_string_pretty(i.at("fields")).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(text).monospace()).selectable(true));
        });
}

// ----- Settings → Definitions ---------------------------------------------------------

pub(crate) fn settings_section(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if ui.button("Install from file…").clicked() {
            app.emit(AppEvent::ChooseDefinitionFile);
        }
        if ui.button("Create definition file…").clicked() {
            open_create(app);
        }
    });
    ui.label(widgets::secondary(
        ui,
        "Definition files (.mkdef) share import layouts, rules, categories and securities. You can also drop one on the window.",
    ));
    ui.separator();
    let list = app
        .read("definition.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if list.is_empty() {
        ui.label("No definition packages are installed.");
    }
    for p in list {
        ui.group(|ui| {
            ui.label(RichText::new(format!("{} {}", p.str("name"), p.str("version"))).strong());
            let counts: Vec<String> = p
                .at("counts")
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, n)| format!("{n} {}", kind_title(k).to_lowercase()))
                        .collect()
                })
                .unwrap_or_default();
            ui.label(widgets::secondary(
                ui,
                format!(
                    "{} · installed {} · {}",
                    p.str("id"),
                    crate::fmt::date(p.str("installed_at").get(..10).unwrap_or("")),
                    counts.join(", ")
                ),
            ));
            let edited = p.list("edited").len();
            if edited > 0 {
                ui.label(format!(
                    "{edited} item{} edited since install",
                    if edited == 1 { "" } else { "s" }
                ));
            }
            ui.horizontal(|ui| {
                if ui.button("Details").clicked() {
                    app.defs.details = Some(p.str("id").to_owned());
                }
                if ui.button("Export again…").clicked() {
                    export_again(app, &p);
                }
                if ui.button("Uninstall…").clicked() {
                    app.defs.uninstall = Some(p.clone());
                }
            });
        });
    }
}

/// Names of a package's items of one kind, as `definition.export` takes them.
fn names_of(p: &Value, kind: &str) -> Vec<String> {
    p.list("items")
        .iter()
        .filter(|i| {
            i.str("kind") == kind && i.at("keep_reason").as_str() != Some("no longer in the book")
        })
        .map(|i| {
            if kind == "rule" || kind == "dashboard" {
                i.str("object").to_owned()
            } else {
                i.str("name").to_owned()
            }
        })
        .collect()
}

fn export_again(app: &mut App, p: &Value) {
    let h = p.at("header");
    let mut args = json!({
        "id": p.str("id"), "version": p.str("version"), "name": p.str("name"),
        "bank_profiles": names_of(p, "bank_profile"),
        "investment_profiles": names_of(p, "investment_profile"),
        "rules": names_of(p, "rule"),
        "categories": names_of(p, "category"),
        "securities": names_of(p, "security"),
        "dashboards": names_of(p, "dashboard"),
        "authors": h.at("authors"), "tags": h.at("tags"),
    });
    for k in ["description", "license", "homepage"] {
        if let Some(s) = h.at(k).as_str() {
            widgets::set(&mut args, k, json!(s));
        }
    }
    match app.run("definition.export", args) {
        Ok(v) => app.emit(AppEvent::SaveFile {
            file_name: v.str("file_name").to_owned(),
            content: v.str("content").to_owned(),
        }),
        Err(e) => app.notify_error(&e),
    }
}

fn uninstall_dialog(app: &mut App, ui: &mut Ui) {
    let Some(p) = app.defs.uninstall.take() else {
        return;
    };
    let mut confirm = false;
    let mut cancel = false;
    anchored(ui, "definition-uninstall").show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        ui.heading(format!("Uninstall {}", p.str("name")));
        let (gone, kept): (Vec<&Value>, Vec<&Value>) = p
            .list("items")
            .iter()
            .partition(|i| i.at("keep_reason").is_null());
        ui.label(RichText::new("Will be removed").strong());
        for i in &gone {
            ui.label(format!("{}: {}", kind_title(i.str("kind")), i.str("name")));
        }
        if !kept.is_empty() {
            ui.label(RichText::new("Kept").strong());
            for i in &kept {
                ui.label(format!(
                    "{}: {} ({})",
                    kind_title(i.str("kind")),
                    i.str("name"),
                    i.str("keep_reason")
                ));
            }
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Uninstall")).clicked() {
                confirm = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if confirm {
        match app.run("definition.uninstall", json!({"id": p.str("id")})) {
            Ok(v) => app.notify_with(
                format!(
                    "Uninstalled {}: {} removed, {} kept",
                    p.str("name"),
                    v.list("removed").len(),
                    v.list("kept").len()
                ),
                MessageAction::Undo,
            ),
            Err(e) => app.notify_error(&e),
        }
    } else if !cancel {
        app.defs.uninstall = Some(p);
    }
}

fn details_dialog(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.defs.details.take() else {
        return;
    };
    let p = app
        .read("definition.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.str("id") == id);
    let Some(p) = p else { return };
    let mut close = false;
    anchored(ui, "definition-details").show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading(format!("{} {}", p.str("name"), p.str("version")));
        ui.label(format!("Id: {}", p.str("id")));
        if !p.str("file_name").is_empty() {
            ui.label(format!("File: {}", p.str("file_name")));
        }
        ui.horizontal(|ui| {
            ui.label("SHA-256:");
            ui.add(egui::Label::new(RichText::new(p.str("sha256")).monospace()).selectable(true));
        });
        ui.separator();
        for i in p.list("items") {
            let mut line = format!("{}: {}", kind_title(i.str("kind")), i.str("name"));
            if i.at("edited").as_bool() == Some(true) {
                line.push_str(" (edited since install)");
            }
            ui.label(line);
        }
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if !close {
        app.defs.details = Some(id);
    }
}

// ----- Create definition file ---------------------------------------------------------

fn open_create(app: &mut App) {
    let candidates = app
        .read("definition.candidates", json!({}))
        .unwrap_or(Value::Null);
    app.defs.create = Some(CreateForm {
        version: "1.0.0".into(),
        candidates,
        ..CreateForm::default()
    });
}

fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect()
}

fn export_args(f: &CreateForm) -> Value {
    let chosen = |k: &str| {
        f.chosen
            .get(k)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect::<Vec<_>>()
    };
    let mut args = json!({
        "id": f.id.trim(), "version": f.version.trim(), "name": f.name.trim(),
        "authors": split_list(&f.authors), "tags": split_list(&f.tags),
        "bank_profiles": chosen("bank_profiles"),
        "investment_profiles": chosen("investment_profiles"),
        "rules": chosen("rules"),
        "categories": chosen("categories"),
        "securities": chosen("securities"),
        "dashboards": chosen("dashboards"),
    });
    for (k, v) in [
        ("description", &f.description),
        ("license", &f.license),
        ("homepage", &f.homepage),
    ] {
        if !v.trim().is_empty() {
            widgets::set(&mut args, k, json!(v.trim()));
        }
    }
    args
}

fn checklist(ui: &mut Ui, f: &mut CreateForm, list: &str, title: &str) {
    let entries = f.candidates.list(list).to_vec();
    let search = f.search.to_lowercase();
    ui.label(RichText::new(title).strong());
    let mut any = false;
    for e in &entries {
        let (id, label, ok, reason) = match e {
            Value::String(s) => (s.clone(), s.clone(), true, String::new()),
            other => (
                other.str("id").to_owned(),
                other.str("name").to_owned(),
                other.at("ok").as_bool() != Some(false),
                other.str("reason").to_owned(),
            ),
        };
        if !search.is_empty() && !label.to_lowercase().contains(&search) {
            continue;
        }
        any = true;
        let set = f.chosen.entry(list.to_owned()).or_default();
        let mut on = set.contains(&id);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ok, egui::Checkbox::new(&mut on, &label))
                .changed()
            {
                if on {
                    set.insert(id.clone());
                } else {
                    set.remove(&id);
                }
            }
            if !ok {
                ui.label(widgets::secondary(
                    ui,
                    format!("Cannot be shared: {reason}"),
                ));
            }
        });
    }
    if !any {
        ui.label(widgets::secondary(ui, "None"));
    }
}

fn create_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.defs.create.take() else {
        return;
    };
    let mut validate = false;
    let mut save = false;
    let mut cancel = false;
    anchored(ui, "definition-create").show(ui.ctx(), |ui| {
        ui.set_width(600.0);
        ui.heading("Create definition file");
        // A fixed height from the first frame keeps the buttons below it still.
        let list_h = crate::layout::remaining(
            crate::layout::form_max_height(ui.ctx().content_rect().height()),
            180.0,
            120.0,
        );
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .min_scrolled_height(list_h)
            .max_height(list_h)
            .show(ui, |ui| {
                egui::Grid::new("def-create-header")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (label, field, hint) in [
                            ("Id", &mut f.id, "org.example.my-layouts"),
                            ("Version", &mut f.version, "1.0.0"),
                            ("Name", &mut f.name, ""),
                            ("Description", &mut f.description, ""),
                            ("Authors", &mut f.authors, "comma-separated"),
                            ("License", &mut f.license, "e.g. CC0-1.0"),
                            ("Tags", &mut f.tags, "comma-separated"),
                            ("Homepage", &mut f.homepage, "https://"),
                        ] {
                            ui.label(label);
                            ui.add(
                                egui::TextEdit::singleline(field)
                                    .desired_width(320.0)
                                    .hint_text(hint),
                            )
                            .accessible_name(label);
                            ui.end_row();
                        }
                    });
                ui.separator();
                widgets::field(ui, "Search items", &mut f.search, 240.0);
                checklist(ui, &mut f, "bank_profiles", "Bank profiles");
                checklist(ui, &mut f, "investment_profiles", "Broker profiles");
                checklist(ui, &mut f, "rules", "Rules");
                checklist(ui, &mut f, "categories", "Category subtrees");
                checklist(ui, &mut f, "securities", "Securities");
                checklist(ui, &mut f, "dashboards", "Dashboards");
                match &f.result {
                    Some(Ok(msg)) => {
                        ui.label(msg.as_str());
                    }
                    Some(Err(e)) => {
                        widgets::error_text(ui, e);
                    }
                    None => {}
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Validate").clicked() {
                validate = true;
            }
            if ui.add(crate::theme::primary("Save as…")).clicked() {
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
    if validate || save {
        match app.test_invoke("definition.export", export_args(&f)) {
            Ok(v) => {
                let warnings: Vec<&str> = v
                    .list("warnings")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                f.result = Some(Ok(if warnings.is_empty() {
                    format!("Valid: {} items", v.at("items"))
                } else {
                    format!("Valid with warnings: {}", warnings.join("; "))
                }));
                if save {
                    app.emit(AppEvent::SaveFile {
                        file_name: v.str("file_name").to_owned(),
                        content: v.str("content").to_owned(),
                    });
                    return;
                }
            }
            Err(e) => f.result = Some(Err(e.display())),
        }
    }
    app.defs.create = Some(f);
}
