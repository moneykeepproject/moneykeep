//! Import review: sections with account pickers, rows with "what will happen" chips,
//! category pickers, skip toggles, and Add to books / Discard.

use base64::Engine;
use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};

/// A file the app should stage (kept for API symmetry with dialogs).
#[derive(Debug, Clone, PartialEq)]
pub struct FileRequest {
    pub name: String,
}

#[derive(Debug, Default)]
pub(crate) struct ImportState {
    cache: Option<(u64, String, Value)>,
    accounts: Vec<Value>,
    /// Per section: chosen account and "remember" flag.
    pub picks: Vec<(String, bool)>,
    /// Row id → pending category text and "always use this" flag.
    pub categories: std::collections::HashMap<String, (String, bool)>,
    pub error: Option<String>,
    pub committed: Option<Value>,
    /// CSV profile editor: file name, content, profile JSON text.
    pub csv: Option<(String, Vec<u8>, String)>,
}

/// Stage file bytes and open the review (or the CSV profile editor).
pub(crate) fn stage(app: &mut App, name: &str, bytes: &[u8], profile: Option<&str>) {
    let mut args = json!({
        "name": name,
        "content_base64": base64::engine::general_purpose::STANDARD.encode(bytes),
    });
    if let Some(p) = profile {
        widgets::set(&mut args, "profile", json!(p));
    }
    match app.run("import.stage", args) {
        Ok(v) if !v.at("needs_profile").is_null() => {
            let suggested = serde_json::to_string_pretty(v.at("needs_profile").at("suggested"))
                .unwrap_or_default();
            app.import.csv = Some((name.to_owned(), bytes.to_vec(), suggested));
            app.import.committed = None;
            app.navigate(View::Import {
                batch: String::new(),
            });
        }
        Ok(v) => {
            app.import.picks.clear();
            app.import.categories.clear();
            app.import.committed = None;
            app.import.error = None;
            app.navigate(View::Import {
                batch: v.str("id").to_owned(),
            });
        }
        Err(e) => app.notify_error(&e),
    }
}

fn load(app: &mut App, batch: &str) -> Option<Value> {
    if let Some((g, b, v)) = &app.import.cache {
        if *g == app.generation && b == batch {
            return Some(v.clone());
        }
    }
    let v = app.read("import.get", json!({"batch": batch}))?;
    app.import.accounts = app
        .read("account.list", json!({}))
        .and_then(|a| a.as_array().cloned())
        .unwrap_or_default();
    app.import.cache = Some((app.generation, batch.to_owned(), v.clone()));
    let sections = v.list("sections");
    if app.import.picks.len() != sections.len() {
        app.import.picks = sections
            .iter()
            .map(|s| (s.str("account_name_resolved").to_owned(), true))
            .collect();
    }
    Some(v)
}

/// The chip for a row.
fn chip_text(r: &Value) -> &'static str {
    if r.at("needs_review").as_bool() == Some(true) {
        return "Needs review";
    }
    match r.str("class") {
        "duplicate" => "Already imported",
        "match" => "Matches existing",
        "correction" | "correction_delete" => "Bank correction",
        "pending" => "Choose an account",
        _ => "New",
    }
}

pub(crate) fn view(app: &mut App, ui: &mut Ui, batch: &str) {
    if app.import.csv.is_some() {
        csv_editor(app, ui);
        return;
    }
    let Some(b) = load(app, batch) else { return };
    ui.heading(format!("Import review: {}", b.str("source")));
    for w in b.list("warnings") {
        ui.label(RichText::new(w.as_str().unwrap_or("")).small());
    }
    if let Some(done) = app.import.committed.clone() {
        ui.label(format!(
            "Added to books: {} new, {} matched, {} skipped.",
            done.at("created"),
            done.at("matched"),
            done.at("skipped")
        ));
        let sections: Vec<Value> = b.list("sections").to_vec();
        for s in sections {
            if !s.at("statement").is_null() {
                if let Some(acc) = s.at("account").as_str() {
                    if ui.button("Reconcile now").clicked() {
                        app.reconcile_start_statement(acc, s.str("statement"));
                    }
                }
            }
        }
        return;
    }
    let staged = b.str("status") == "staged";
    if !staged {
        ui.label(format!("This batch is {}.", b.str("status")));
    }
    let accounts = app.import.accounts.clone();
    for (si, s) in b.list("sections").iter().enumerate() {
        ui.group(|ui| {
            let desc = s.str("account_name");
            let desc = if desc.is_empty() { "Bank file account" } else { desc };
            ui.label(RichText::new(desc).strong()).accessible_name(format!("Bank account {desc}"));
            ui.horizontal(|ui| {
                let (pick, remember) = app.import.picks.get(si).cloned().unwrap_or_default();
                let mut chosen = pick.clone();
                egui::ComboBox::from_id_salt(("section-account", si))
                    .selected_text(if pick.is_empty() { "Choose an account…".to_owned() } else { pick.clone() })
                    .show_ui(ui, |ui| {
                        for a in accounts.iter().filter(|a| matches!(a.str("type"), "asset" | "liability") && a.at("placeholder").as_bool() != Some(true)) {
                            ui.selectable_value(&mut chosen, a.str("full_name").to_owned(), a.str("full_name"));
                        }
                    })
                    .response
                    .accessible_name(format!("Account for section {}", si + 1));
                let mut remember = remember;
                ui.checkbox(&mut remember, "Remember for future files");
                if let Some(p) = app.import.picks.get_mut(si) {
                    p.1 = remember;
                }
                if chosen != pick && !chosen.is_empty() {
                    match app.run("import.map_account", json!({"batch": b.str("id"), "section": si, "account": chosen, "remember": remember})) {
                        Ok(_) => {
                            if let Some(p) = app.import.picks.get_mut(si) {
                                p.0 = chosen;
                            }
                            app.import.error = None;
                        }
                        Err(e) => app.import.error = Some(e.display()),
                    }
                }
            });
        });
    }
    if let Some(err) = app.import.error.clone() {
        widgets::error_text(ui, &err);
    }
    ui.separator();
    let rows: Vec<Value> = b.list("rows").to_vec();
    egui::ScrollArea::vertical()
        .max_height(crate::layout::remaining(ui.available_height(), 80.0, 120.0))
        .show(ui, |ui| {
            egui::Grid::new("import-rows").striped(true).show(ui, |ui| {
                for t in [
                    "Date",
                    "Payee",
                    "Memo",
                    "Amount",
                    "What will happen",
                    "Category",
                    "Skip",
                ] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for (i, r) in rows.iter().enumerate() {
                    row(app, ui, &b, i, r, staged);
                    ui.end_row();
                }
            });
        });
    ui.separator();
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for r in &rows {
        let c = chip_text(r);
        match counts.iter_mut().find(|(k, _)| *k == c) {
            Some(x) => x.1 += 1,
            None => counts.push((c, 1)),
        }
    }
    ui.horizontal(|ui| {
        for (k, n) in &counts {
            ui.label(format!("{k}: {n}"))
                .accessible_name(format!("Count {k} {n}"));
        }
    });
    let unresolved = b
        .list("sections")
        .iter()
        .any(|s| s.at("resolved").as_bool() != Some(true));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(staged && !unresolved, crate::theme::primary("Add to books"))
            .clicked()
        {
            match app.run("import.commit", json!({"batch": b.str("id")})) {
                Ok(v) => app.import.committed = Some(v),
                Err(e) => app.import.error = Some(e.display()),
            }
        }
        if ui
            .add_enabled(staged, egui::Button::new("Discard"))
            .clicked()
        {
            match app.run("import.discard", json!({"batch": b.str("id")})) {
                Ok(_) => app.navigate(View::Home),
                Err(e) => app.import.error = Some(e.display()),
            }
        }
    });
}

fn row(app: &mut App, ui: &mut Ui, b: &Value, i: usize, r: &Value, staged: bool) {
    let id = r.str("id").to_owned();
    ui.label(r.str("date"));
    ui.label(r.str("payee"));
    ui.label(r.str("memo"));
    widgets::amount(ui, r.str("amount"));
    let chip = chip_text(r);
    widgets::chip(ui, chip).on_hover_text(
        r.list("warnings")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
    );
    // Accessible summary of the row's outcome, for screen readers and tests.
    ui.label(RichText::new("").small()).accessible_name(format!(
        "Row {} {}: {chip}",
        i + 1,
        r.str("payee")
    ));
    ui.vertical(|ui| {
        let others: Vec<String> = r
            .list("other")
            .iter()
            .map(|o| o.str("account_name").to_owned())
            .collect();
        let current = others.join(", ");
        if r.str("class") == "match" {
            ui.label(match r.at("link").str("kind") {
                "row" => "Transfer with another row".to_owned(),
                _ => "Existing transaction".to_owned(),
            });
            if staged && ui.small_button("Add as new").clicked() {
                set_row(app, b, &id, json!({"action": "create"}));
            }
            return;
        }
        if r.str("class") != "new" || !staged {
            ui.label(current);
            return;
        }
        let (mut text, mut always) = app
            .import
            .categories
            .get(&id)
            .cloned()
            .unwrap_or((current.clone(), false));
        ui.horizontal(|ui| {
            let resp = widgets::field(ui, &format!("Category for row {}", i + 1), &mut text, 170.0);
            let mut apply = resp.lost_focus() && ui.input(|inp| inp.key_pressed(egui::Key::Enter));
            if ui
                .small_button("Use")
                .on_hover_text("Apply this category")
                .accessible_name(format!("Apply category for row {}", i + 1))
                .clicked()
            {
                apply = true;
            }
            if apply && text != current {
                let mut args = json!({"other_account": text.trim()});
                if always {
                    widgets::set(&mut args, "make_rule", json!(true));
                }
                set_row(app, b, &id, args);
            }
        });
        if text != current || always {
            ui.checkbox(
                &mut always,
                format!("Always use this for {}", r.str("payee")),
            );
        }
        if r.str("other_source") == "rule" {
            let names = rule_names(app, r);
            ui.label(RichText::new(format!("by rule: {names}")).small());
        }
        app.import.categories.insert(id.clone(), (text, always));
    });
    let mut skip = r.str("action") == "skip";
    let was = skip;
    ui.add_enabled_ui(staged && r.str("class") != "duplicate", |ui| {
        ui.checkbox(&mut skip, "")
            .accessible_name(format!("Skip row {}", i + 1));
    });
    if skip != was {
        set_row(
            app,
            b,
            &id,
            json!({"action": if skip { "skip" } else { "create" }}),
        );
    }
}

fn rule_names(app: &mut App, r: &Value) -> String {
    let ids: Vec<&str> = r
        .list("rule_ids")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let rules = app
        .read("rule.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    rules
        .iter()
        .filter(|x| ids.contains(&x.str("id")))
        .map(|x| x.str("name").to_owned())
        .collect::<Vec<_>>()
        .join(", ")
}

fn set_row(app: &mut App, b: &Value, row: &str, mut args: Value) {
    widgets::set(&mut args, "batch", json!(b.str("id")));
    widgets::set(&mut args, "row", json!(row));
    match app.run("import.set_row", args) {
        Ok(_) => {
            app.import.categories.remove(row);
            app.import.error = None;
        }
        Err(e) => app.import.error = Some(e.display()),
    }
}

/// CSV without a profile: edit the suggested profile, preview, save and re-stage.
fn csv_editor(app: &mut App, ui: &mut Ui) {
    let Some((name, bytes, mut text)) = app.import.csv.clone() else {
        return;
    };
    ui.heading(format!("CSV layout for {name}"));
    ui.label(
        "This file's layout is new. Check the suggested profile, give it a name, and save it.",
    );
    let resp = ui
        .add(
            egui::TextEdit::multiline(&mut text)
                .code_editor()
                .desired_rows(14)
                .desired_width(f32::INFINITY),
        )
        .accessible_name("CSV profile");
    let preview = preview_rows(&bytes);
    ui.label(RichText::new("First rows of the file").strong());
    for line in preview {
        ui.label(RichText::new(line).monospace().small());
    }
    if let Some(err) = app.import.error.clone() {
        widgets::error_text(ui, &err);
    }
    let mut done = false;
    ui.horizontal(|ui| {
        if ui
            .add(crate::theme::primary("Save profile and import"))
            .clicked()
        {
            match serde_json::from_str::<Value>(&text) {
                Ok(profile) => {
                    let pname = profile.str("name").to_owned();
                    match app.run("csv.profile_save", json!({"profile": profile})) {
                        Ok(_) => {
                            app.import.csv = None;
                            app.import.error = None;
                            stage(app, &name, &bytes, Some(&pname));
                            done = true;
                        }
                        Err(e) => app.import.error = Some(e.display()),
                    }
                }
                Err(e) => app.import.error = Some(format!("The profile is not valid JSON: {e}")),
            }
        }
        if ui.button("Cancel").clicked() {
            app.import.csv = None;
            app.navigate(View::Home);
            done = true;
        }
    });
    if !done && resp.changed() {
        if let Some(c) = app.import.csv.as_mut() {
            c.2 = text;
        }
    }
}

fn preview_rows(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .take(6)
        .map(str::to_owned)
        .collect()
}
