//! Import review: sections with account pickers, rows with "what will happen" chips,
//! category pickers, skip toggles, and Add to books / Discard.

use base64::Engine;
use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};
use crate::layout::{Align, Col};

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
    /// Row id → search text in its category picker.
    pub searches: std::collections::HashMap<String, String>,
    /// Row id → "Always use this for <payee>" ticked.
    pub always: std::collections::HashMap<String, bool>,
    pub error: Option<String>,
    pub committed: Option<Value>,
    /// CSV profile editor: file name, content, profile JSON text.
    pub csv: Option<(String, Vec<u8>, String)>,
    /// Investment profile editor (broker CSV/JSON/XML without a profile).
    pub inv_editor: Option<super::inv_import::ProfileEditor>,
    /// Investment review state.
    pub inv: super::inv_import::InvReviewState,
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
        Ok(v) if !v.at("needs_inv_profile").is_null() => {
            app.import.csv = None;
            super::inv_import::open_editor(app, name, bytes, v.at("needs_inv_profile"));
        }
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
            app.import.inv_editor = None;
            app.import.inv = super::inv_import::InvReviewState::default();
            app.import.picks.clear();
            app.import.searches.clear();
            app.import.always.clear();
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

/// The two direction words for a row's account, once its section has an account.
fn direction_titles(app: &App, b: &Value, r: &Value) -> Option<(&'static str, &'static str)> {
    let section = r
        .at("section")
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let s = b.list("sections").get(section)?;
    let id = s.at("account").as_str()?;
    let a = app.import.accounts.iter().find(|a| a.str("id") == id)?;
    let (first, second, _) = super::register::directions(a.str("type"), a.str("subtype"));
    Some((first, second))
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
        "date_correction" => "Date corrected",
        "pending" => "Choose an account",
        _ => "New",
    }
}

pub(crate) fn view(app: &mut App, ui: &mut Ui, batch: &str) {
    if app.import.inv_editor.is_some() {
        super::inv_import::profile_editor(app, ui);
        return;
    }
    if app.import.csv.is_some() {
        csv_editor(app, ui);
        return;
    }
    let Some(b) = load(app, batch) else { return };
    ui.heading(format!("Import review: {}", b.str("source")));
    for w in b.list("warnings") {
        ui.label(widgets::secondary(ui, w.as_str().unwrap_or("")));
    }
    if let Some(done) = app.import.committed.clone() {
        let corrected = done.at("date_corrected").as_u64().unwrap_or(0);
        ui.label(format!(
            "Added to books: {} new, {} matched, {} skipped{}.",
            done.at("created"),
            done.at("matched"),
            done.at("skipped"),
            if corrected > 0 {
                format!(", {corrected} dates corrected")
            } else {
                String::new()
            }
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
    let iif = b.str("format") == "iif";
    if iif {
        super::iif::mapping(app, ui, &b, &accounts);
    }
    for (si, s) in b.list("sections").iter().enumerate() {
        // IIF files name their accounts per row: the mapping table above covers them.
        if iif {
            continue;
        }
        ui.group(|ui| {
            let desc = s.str("account_name");
            let desc = if desc.is_empty() { "Bank file account" } else { desc };
            ui.label(RichText::new(desc).strong());
            ui.horizontal(|ui| {
                let (pick, remember) = app.import.picks.get(si).cloned().unwrap_or_default();
                let mut chosen = pick.clone();
                egui::ComboBox::from_id_salt(("section-account", si))
                    .selected_text(if pick.is_empty() { "Choose an account…".to_owned() } else { pick.clone() })
                    .show_ui(ui, |ui| {
                        let investment = s.str("kind") == "investment";
                        for a in accounts.iter().filter(|a| {
                            a.at("placeholder").as_bool() != Some(true)
                                && if investment {
                                    a.str("subtype") == "brokerage"
                                } else {
                                    matches!(a.str("type"), "asset" | "liability")
                                }
                        }) {
                            ui.selectable_value(&mut chosen, a.str("full_name").to_owned(), a.str("full_name"));
                        }
                    })
                    .response
                    .accessible_name(format!("Account for section {}", si + 1));
                // Only files that identify their account can be remembered.
                let rememberable = !s.at("account_key").is_null();
                let mut remember = remember && rememberable;
                if rememberable {
                    ui.checkbox(&mut remember, "Remember for future files");
                    if let Some(p) = app.import.picks.get_mut(si) {
                        p.1 = remember;
                    }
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
            if s.str("kind") == "investment" {
                super::inv_import::securities_panel(app, ui, &b, si, s);
            }
        });
    }
    if let Some(err) = app.import.error.clone() {
        widgets::error_text(ui, &err);
    }
    for (si, s) in b.list("sections").iter().enumerate() {
        if s.str("kind") == "investment" {
            ui.separator();
            let fed = feed_holdings(app, ui, &b, s);
            super::inv_import::rows_table(app, ui, &b, si);
            if !fed {
                super::inv_import::holdings_check(ui, s);
            }
        }
    }
    ui.separator();
    let rows: Vec<Value> = b.list("rows").to_vec();
    let resolved_sections: Vec<bool> = b
        .list("sections")
        .iter()
        .map(|s| s.at("resolved").as_bool() == Some(true))
        .collect();
    let mut cols = IMPORT_COLS;
    widgets::fit_date_cols(ui, &mut cols);
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), IMPORT_GAP);
    if b.str("format") == "processor" {
        // Payment-processor batches (revision 18): one row per payout with its
        // breakdown, expandable to its entries.
        egui::ScrollArea::vertical()
            .max_height(crate::layout::remaining(ui.available_height(), 80.0, 120.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for r in &rows {
                    processor_row(app, ui, &b, r, staged);
                }
            });
    } else {
        import_header(ui, &spans);
    }
    egui::ScrollArea::vertical()
        .id_salt("import-rows")
        .max_height(crate::layout::remaining(ui.available_height(), 80.0, 120.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if b.str("format") == "processor" {
                return;
            }
            for (i, r) in rows.iter().enumerate() {
                let section = r
                    .at("section")
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(0);
                let resolved = resolved_sections.get(section).copied().unwrap_or(false);
                row(app, ui, &b, i, r, staged, &spans, resolved);
            }
        });
    ui.separator();
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let inv_chips = b.list("inv_rows").iter().map(super::inv_import::chip);
    for c in rows.iter().map(chip_text).chain(inv_chips) {
        match counts.iter_mut().find(|(k, _)| *k == c) {
            Some(x) => x.1 += 1,
            None => counts.push((c, 1)),
        }
    }
    ui.horizontal(|ui| {
        for (k, n) in &counts {
            ui.label(format!("{k}: {n}"));
        }
    });
    let unresolved = b
        .list("sections")
        .iter()
        .any(|s| s.at("resolved").as_bool() != Some(true));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                staged && !unresolved && !super::inv_import::securities_blocked(&b),
                crate::theme::primary("Add to books"),
            )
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

/// Import-review columns, shared by the header and every row.
const IMPORT_COLS: [Col; 7] = [
    Col::fixed("Date", 88.0, Align::Left),
    Col::flex("Payee", 90.0, 3.0),
    Col::flex("Memo", 60.0, 2.0),
    Col::fixed("Amount", 96.0, Align::Right),
    Col::fixed("What will happen", 160.0, Align::Left),
    Col::share("Category", 160.0, 0.24, Align::Left),
    Col::fixed("Skip", 40.0, Align::Center),
];
const IMPORT_GAP: f32 = 6.0;
const IMPORT_ROW_H: f32 = 28.0;

fn import_header(ui: &mut Ui, spans: &[(f32, f32)]) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    for (c, span) in IMPORT_COLS.iter().zip(spans) {
        crate::layout::put(ui, crate::layout::cell(rect, *span), c.align, |ui| {
            ui.add(egui::Label::new(RichText::new(c.title).strong()).truncate())
        });
    }
}

/// One review row, always one line high.
#[allow(clippy::too_many_arguments)]
fn row(
    app: &mut App,
    ui: &mut Ui,
    b: &Value,
    i: usize,
    r: &Value,
    staged: bool,
    spans: &[(f32, f32)],
    resolved: bool,
) {
    let id = r.str("id").to_owned();
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), IMPORT_ROW_H),
        egui::Sense::hover(),
    );
    let cell = |k: usize| crate::layout::cell(rect, spans.get(k).copied().unwrap_or((0.0, 0.0)));
    let text = |ui: &mut Ui, k: usize, t: &str| {
        let resp = crate::layout::put(ui, cell(k), Align::Left, |ui| {
            ui.add(egui::Label::new(t).truncate())
        });
        if !t.is_empty() {
            resp.on_hover_text(t);
        }
    };
    text(ui, 0, &crate::fmt::date(r.str("date")));
    text(ui, 1, r.str("payee"));
    text(ui, 2, r.str("memo"));
    let amount = r.str("amount");
    let amount_resp = crate::layout::put(ui, cell(3), Align::Right, |ui| {
        widgets::amount_label(ui, amount, false)
    });
    // The direction in the account's own words (revision 8): money out of the
    // account (a negative bank amount) is Spent, Charge, Increase or Decrease.
    if let Some((first, second)) = direction_titles(app, b, r) {
        let word = if crate::fmt::is_negative(amount) {
            first
        } else {
            second
        };
        let plain = amount.trim().trim_start_matches('-');
        amount_resp.on_hover_text(format!("{word} {}", crate::fmt::group(plain)));
    }
    let chip = if resolved {
        chip_text(r)
    } else {
        "Choose an account first"
    };
    let warnings = r
        .list("warnings")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("; ");
    let cleaned = r.at("raw").list("cleaned").to_vec();
    let chip_resp = crate::layout::put(ui, cell(4), Align::Left, |ui| {
        let resp = widgets::chip(ui, chip);
        widgets::cleaned_marker(ui, &cleaned);
        resp
    });
    if !warnings.is_empty() {
        chip_resp.on_hover_text(warnings);
    }
    let mark = if cleaned.is_empty() { "" } else { " (cleaned)" };
    widgets::a11y_note(
        ui,
        &format!("Row {} {}: {chip}{mark}", i + 1, r.str("payee")),
    );
    let cat = cell(5);
    category_cell(app, ui, b, i, r, staged, resolved, cat);
    // Skip: unticked and disabled until the section's account is chosen.
    let mut skip = resolved && r.str("action") == "skip";
    let was = skip;
    let enabled = staged && resolved && r.str("class") != "duplicate";
    crate::layout::put(ui, cell(6), Align::Center, |ui| {
        ui.add_enabled(enabled, egui::Checkbox::without_text(&mut skip))
            .accessible_name(format!("Skip row {}", i + 1))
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

/// The Category cell: "Matches …" with "Add as new instead" for matched rows, a
/// searchable account picker (applied immediately) for new rows.
#[allow(clippy::too_many_arguments)]
fn category_cell(
    app: &mut App,
    ui: &mut Ui,
    b: &Value,
    i: usize,
    r: &Value,
    staged: bool,
    resolved: bool,
    cell: egui::Rect,
) {
    use crate::layout::{put, split_right, text_width};
    let id = r.str("id").to_owned();
    let others: Vec<String> = r
        .list("other")
        .iter()
        .map(|o| o.str("account_name").to_owned())
        .collect();
    let current = others.join(", ");
    if !resolved {
        return;
    }
    if r.str("class") == "date_correction" {
        // Revision 21: the old and the new date, in the chosen format.
        // The arrow when the font has it, else the word.
        let font = egui::TextStyle::Body.resolve(ui.style());
        let arrow = if ui.ctx().fonts_mut(|f| f.has_glyph(&font, '→')) {
            "→"
        } else {
            "to"
        };
        let what = format!(
            "{} {arrow} {}",
            crate::fmt::date(r.str("date_from")),
            crate::fmt::date(r.str("date"))
        );
        put(ui, cell, Align::Left, |ui| {
            ui.add(egui::Label::new(&what).truncate())
                .on_hover_text(&what)
        });
        return;
    }
    if r.str("class") == "match" {
        // The match text truncates so the link always fits.
        let what = match_text(app, r);
        const LINK: &str = "Add as new instead";
        let link_w = if staged {
            text_width(ui, LINK, 4.0)
        } else {
            0.0
        };
        let (text_rect, link_rect) = split_right(cell, link_w, 6.0);
        put(ui, text_rect, Align::Left, |ui| {
            ui.add(egui::Label::new(&what).truncate())
                .on_hover_text(&what)
        });
        if staged && put(ui, link_rect, Align::Right, |ui| ui.link(LINK)).clicked() {
            set_row(app, b, &id, json!({"action": "create"}));
        }
        return;
    }
    if r.str("class") != "new" || !staged {
        put(ui, cell, Align::Left, |ui| {
            ui.add(egui::Label::new(&current).truncate())
        });
        return;
    }
    let by_rule = (r.str("other_source") == "rule").then(|| rule_names(app, r));
    // The "Always" checkbox keeps its width; the picker shrinks first.
    let always_w = crate::layout::checkbox_width(ui, "Always");
    let (picker_rect, always_rect) = split_right(cell, always_w, 6.0);
    let picker_w = crate::layout::remaining(picker_rect.width(), 8.0, 0.0);
    let mut chosen: Option<String> = None;
    let selected = if current.is_empty() {
        "Choose…".to_owned()
    } else {
        current.clone()
    };
    let resp = put(ui, picker_rect, Align::Left, |ui| {
        egui::ComboBox::from_id_salt(("row-category", &id))
            .width(picker_w)
            .truncate()
            .selected_text(egui::RichText::new(&selected))
            .show_ui(ui, |ui| {
                let search = app.import.searches.entry(id.clone()).or_default();
                ui.add(egui::TextEdit::singleline(search).hint_text("Search accounts"))
                    .accessible_name(format!("Search categories for row {}", i + 1))
                    .request_focus();
                let q = search.trim().to_lowercase();
                for a in app
                    .import
                    .accounts
                    .iter()
                    .filter(|a| a.at("placeholder").as_bool() != Some(true))
                {
                    let name = a.str("full_name");
                    if !q.is_empty() && !name.to_lowercase().contains(&q) {
                        continue;
                    }
                    if ui.selectable_label(name == current, name).clicked() {
                        chosen = Some(name.to_owned());
                    }
                }
            })
            .response
            .accessible_name(format!("Category for row {}", i + 1))
    });
    let hover = match &by_rule {
        Some(name) => format!("{selected} (by rule: {name})"),
        None => selected.clone(),
    };
    resp.on_hover_text(hover);
    let payee = r.str("payee").to_owned();
    let always = app.import.always.entry(id.clone()).or_insert(false);
    let mut always_v = *always;
    let label = format!("Always use this for {payee}");
    if put(ui, always_rect, Align::Left, |ui| {
        ui.add(egui::Checkbox::new(&mut always_v, "Always"))
            .accessible_name(label.as_str())
            .on_hover_text(label.as_str())
    })
    .changed()
    {
        app.import.always.insert(id.clone(), always_v);
        // Ticking after choosing makes the rule for the current choice.
        if always_v && !current.is_empty() {
            set_row(
                app,
                b,
                &id,
                json!({"other_account": current, "make_rule": true}),
            );
        }
    }
    if let Some(name) = chosen {
        if name != current {
            let mut args = json!({"other_account": name});
            if always_v {
                widgets::set(&mut args, "make_rule", json!(true));
            }
            set_row(app, b, &id, args);
        }
        app.import.searches.remove(&id);
    }
}

/// "Matches <date> <payee> <amount>" for a matched row.
fn match_text(app: &mut App, r: &Value) -> String {
    let link = r.at("link");
    match link.str("kind") {
        "row" => "Matches a transfer in this file".to_owned(),
        _ => {
            let txn = link.str("txn");
            let t = app.read("txn.get", json!({"id": txn}));
            match t {
                Some(t) => format!(
                    "Matches {} {} {}",
                    crate::fmt::date(t.str("date")),
                    t.str("payee"),
                    crate::fmt::group(r.str("amount"))
                ),
                None => "Matches an existing transaction".to_owned(),
            }
        }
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
            app.import.searches.remove(row);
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
        ui.label(RichText::new(line).monospace());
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

/// "po_1MiN3gLkdIwHu7ix" → "po_1MiN…".
fn short_id(id: &str) -> String {
    if id.chars().count() > 10 {
        format!("{}…", id.chars().take(7).collect::<String>())
    } else {
        id.to_owned()
    }
}

/// One processor row: the payout breakdown (or one entry in detailed mode), what will
/// happen, warnings, and the invoice proposal with Accept / Use sales instead.
fn processor_row(app: &mut App, ui: &mut Ui, b: &Value, r: &Value, staged: bool) {
    let raw: Value = serde_json::from_str(r.at("raw").str("raw")).unwrap_or(Value::Null);
    let g = |k: &str| crate::fmt::group(raw.str(k));
    ui.group(|ui| {
        let chip = chip_text(r);
        if raw.at("entries").is_array() && r.str("payee").ends_with("payout") {
            let line = format!(
                "{} · payout {} · gross {} · refunds {} · fees {} · other {} · net {}",
                crate::fmt::date(r.str("date")),
                short_id(raw.str("payout")),
                g("gross"),
                g("refunds"),
                g("fees"),
                g("other"),
                g("net"),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&line).strong())
                    .on_hover_text(raw.str("payout"));
                ui.label(widgets::secondary(ui, chip));
            });
            let entries = raw.list("entries");
            egui::CollapsingHeader::new(format!("Entries ({})", entries.len()))
                .id_salt(("payout-entries", r.str("id")))
                .show(ui, |ui| {
                    egui::Grid::new(("payout-entry-grid", r.str("id")))
                        .num_columns(5)
                        .striped(true)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            for t in ["Entry", "Description", "Gross", "Fee", "Net"] {
                                widgets::form_label(ui, t);
                            }
                            ui.end_row();
                            for e in entries {
                                ui.label(e.str("kind"));
                                ui.label(e.str("description"));
                                ui.label(
                                    RichText::new(crate::fmt::group(e.str("gross"))).monospace(),
                                );
                                ui.label(
                                    RichText::new(crate::fmt::group(e.str("fee"))).monospace(),
                                );
                                ui.label(
                                    RichText::new(crate::fmt::group(e.str("net"))).monospace(),
                                )
                                .on_hover_text(format!("{} net", e.str("id")));
                                ui.end_row();
                            }
                        });
                });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} · {} · {}",
                    crate::fmt::date(r.str("date")),
                    r.str("payee"),
                    crate::fmt::group(r.str("amount"))
                ));
                ui.label(widgets::secondary(ui, chip));
            });
        }
        for w in r.list("warnings") {
            ui.label(widgets::secondary(ui, w.as_str().unwrap_or("")));
        }
        let invoices: Vec<String> = r
            .at("raw")
            .list("invoices")
            .iter()
            .map(|i| i.str("number").to_owned())
            .collect();
        if !invoices.is_empty() && staged {
            let names = invoices.join(", ");
            let decided = r.at("overrides").at("invoice").as_bool();
            ui.horizontal(|ui| {
                match decided {
                    Some(true) => ui.label(format!("Applies to {names}")),
                    Some(false) => ui.label("Posts as sales"),
                    None => ui.label(format!("Apply to {names}?")),
                };
                if decided != Some(true)
                    && ui
                        .button("Accept")
                        .accessible_name(format!("Accept {names}"))
                        .clicked()
                {
                    set_row(app, b, r.str("id"), json!({"apply_invoices": true}));
                }
                if decided != Some(false)
                    && ui
                        .button("Use sales instead")
                        .accessible_name(format!("Use sales instead of {names}"))
                        .clicked()
                {
                    set_row(app, b, r.str("id"), json!({"apply_invoices": false}));
                }
            });
        }
    });
}

/// Feed batches (revision 19): the provider's holdings and cash against MoneyKeep's
/// after this import, differences highlighted, with a row offered for each.
fn feed_holdings(app: &mut App, ui: &mut Ui, b: &Value, s: &Value) -> bool {
    let account = s.str("account").to_owned();
    if account.is_empty() || !super::connections::module_on(app) {
        return false;
    }
    let Some(h) = app.read("connect.holdings_check", json!({"account": account})) else {
        return false;
    };
    if h.str("batch") != b.str("id") {
        return false;
    }
    let staged = b.str("status") == "staged";
    let mut add: Option<String> = None;
    ui.group(|ui| {
        ui.label(RichText::new("Holdings check").strong());
        ui.label(widgets::secondary(
            ui,
            format!(
                "{} against MoneyKeep after this import, as of {}",
                h.str("provider"),
                crate::fmt::date(h.str("as_of"))
            ),
        ));
        egui::Grid::new(("feed-holdings", b.str("id").to_owned(), account.clone()))
            .num_columns(5)
            .striped(true)
            .show(ui, |ui| {
                for t in [
                    "Security",
                    "Provider",
                    "MoneyKeep after import",
                    "Difference",
                    "",
                ] {
                    ui.label(RichText::new(t).strong());
                }
                ui.end_row();
                for p in h.list("positions") {
                    let differs = p.at("differs").as_bool() == Some(true);
                    let cell = |ui: &mut Ui, t: &str| {
                        if differs {
                            widgets::error_text(ui, t);
                        } else {
                            ui.label(t);
                        }
                    };
                    cell(ui, p.str("security"));
                    cell(ui, p.str("provider"));
                    cell(ui, p.str("book_after"));
                    cell(ui, p.str("difference"));
                    if differs && staged {
                        if ui
                            .button("Add a shares-in/out row for the difference")
                            .accessible_name(format!(
                                "Add a row for the {} difference",
                                p.str("security")
                            ))
                            .clicked()
                        {
                            add = Some(p.str("security").to_owned());
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                    if differs {
                        ui.label(widgets::secondary(ui, p.str("message")))
                            .widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Label, true, p.str("message"))
                            });
                        ui.end_row();
                    }
                }
                let c = h.at("cash");
                if c.is_object() {
                    let differs = c.at("differs").as_bool() == Some(true);
                    for t in [
                        "Cash",
                        c.str("provider"),
                        c.str("book_after"),
                        c.str("difference"),
                    ] {
                        if differs {
                            widgets::error_text(ui, t);
                        } else {
                            ui.label(t);
                        }
                    }
                    ui.label("");
                    ui.end_row();
                }
            });
        if h.at("agree").as_bool() == Some(true) {
            ui.label("Holdings agree with the provider.");
        }
    });
    if let Some(sec) = add {
        match app.run(
            "import.add_holding_row",
            json!({"batch": b.str("id"), "security": sec}),
        ) {
            Ok(_) => app.import.error = None,
            Err(e) => app.import.error = Some(e.display()),
        }
    }
    true
}
