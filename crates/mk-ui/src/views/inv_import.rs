//! Investment import screens (app-desktop.md revision 11): the Securities panel,
//! the investment rows table, Enter basis… / Move shares in first…, the Holdings
//! check, and the profile editor for broker CSV, JSON and XML files. Every value
//! shown comes from the import commands; the UI only collects choices.

use std::collections::HashMap;

use base64::Engine;
use egui::{Id, RichText, Sense, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, View};
use crate::fmt;
use crate::layout::{Align, Col};

const ROW_H: f32 = 26.0;
const GAP: f32 = 6.0;

const SEC_KINDS: [(&str, &str); 7] = [
    ("stock", "Stock"),
    ("etf", "ETF"),
    ("mutual_fund", "Mutual fund"),
    ("bond", "Bond"),
    ("cd", "CD"),
    ("money_market", "Money market"),
    ("other", "Other"),
];

const METHODS: [(&str, &str); 3] = [
    ("fifo", "First in, first out"),
    ("average", "Average cost"),
    ("specific", "Specific lots"),
];

/// Editor action choices: (action, kind, label).
const CHOICES: [(&str, &str, &str); 22] = [
    ("buy", "", "Buy"),
    ("sell", "", "Sell"),
    ("dividend", "ordinary", "Dividend — ordinary"),
    ("dividend", "qualified", "Dividend — qualified"),
    (
        "dividend",
        "capital_gain_long",
        "Dividend — capital gain long",
    ),
    (
        "dividend",
        "capital_gain_short",
        "Dividend — capital gain short",
    ),
    ("dividend", "tax_exempt", "Dividend — tax exempt"),
    ("reinvest", "", "Reinvest"),
    ("interest", "", "Interest"),
    ("fee", "", "Fee"),
    ("shares_in", "", "Shares in"),
    ("shares_out", "", "Shares out"),
    ("split", "", "Split"),
    ("return_of_capital", "", "Return of capital"),
    ("cash", "", "Cash"),
    ("ignore", "", "Ignore"),
    ("sell_quantity", "", "Maturity: position change"),
    ("sell_proceeds", "", "Maturity: cash"),
    ("merger", "", "Merger"),
    ("spinoff", "", "Spin-off"),
    ("symbol_change", "", "Symbol change"),
    ("cash_in_lieu", "", "Cash in lieu"),
];

const MATCH_TYPES: [(&str, &str); 3] = [
    ("equals", "equals"),
    ("starts_with", "starts with"),
    ("contains", "contains"),
];

const DATE_FORMATS: [&str; 7] = [
    "YYYY-MM-DD",
    "MM/DD/YYYY",
    "DD/MM/YYYY",
    "M/D/YYYY",
    "D/M/YYYY",
    "DD.MM.YYYY",
    "YYYYMMDD",
];

/// Neutral fields with their editor labels.
const FIELDS: [(&str, &str); 13] = [
    ("date", "Date"),
    ("action", "Action"),
    ("symbol", "Symbol"),
    ("cusip", "CUSIP"),
    ("security_name", "Security name"),
    ("quantity", "Shares"),
    ("price", "Price"),
    ("commission", "Commission"),
    ("fees", "Fees"),
    ("amount", "Amount"),
    ("description", "Description"),
    ("external_id", "Transaction id"),
    ("account", "Account"),
];

/// The profile editor's state.
#[derive(Debug, Clone, Default)]
pub(crate) struct ProfileEditor {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub format: String,
    pub records: String,
    pub sample: Vec<(String, String)>,
    pub keys: Vec<String>,
    /// Neutral field → chosen key ("" = not used).
    pub fields: HashMap<String, String>,
    pub date_format: usize,
    pub decimal_comma: bool,
    /// (action text, choice index or None = not mapped, match type index).
    pub actions: Vec<(String, Option<usize>, usize)>,
    pub signature: Value,
    pub name: String,
    pub preview_key: String,
    pub preview: Value,
    pub error: Option<String>,
}

/// Review-only state for investment sections.
#[derive(Debug, Default)]
pub(crate) struct InvReviewState {
    /// Security key → (symbol, name) being edited.
    pub edits: HashMap<String, (String, String)>,
    /// Row id → (basis, acquired, move in?) form.
    pub basis_form: Option<(String, String, String, bool)>,
    /// Matched securities whose "Change…" was clicked (show the picker).
    pub changing: std::collections::HashSet<String>,
}

/// Open the profile editor from `import.stage`'s `needs_inv_profile` answer.
pub(crate) fn open_editor(app: &mut App, name: &str, bytes: &[u8], s: &Value) {
    let mut fields = HashMap::new();
    if let Some(o) = s.at("fields").as_object() {
        for (k, v) in o {
            fields.insert(k.clone(), v.as_str().unwrap_or("").to_owned());
        }
    }
    let df = s.str("date_format");
    let ed = ProfileEditor {
        file_name: name.to_owned(),
        bytes: bytes.to_vec(),
        format: s.str("format").to_owned(),
        records: s.str("records").to_owned(),
        sample: s
            .list("sample")
            .iter()
            .filter_map(|p| {
                let a = p.as_array()?;
                Some((
                    a.first()?.as_str()?.to_owned(),
                    a.get(1)?.as_str()?.to_owned(),
                ))
            })
            .collect(),
        keys: s
            .list("keys")
            .iter()
            .filter_map(|k| k.as_str().map(str::to_owned))
            .collect(),
        fields,
        date_format: DATE_FORMATS.iter().position(|f| *f == df).unwrap_or(1),
        decimal_comma: false,
        actions: s
            .list("action_texts")
            .iter()
            .filter_map(|t| t.as_str().map(|t| (t.to_owned(), None, 0)))
            .collect(),
        signature: s.at("profile").at("signature").clone(),
        name: String::new(),
        ..ProfileEditor::default()
    };
    app.import.inv_editor = Some(ed);
    app.import.committed = None;
    app.navigate(View::Import {
        batch: String::new(),
    });
}

fn profile_json(ed: &ProfileEditor) -> Value {
    let fields: serde_json::Map<String, Value> = ed
        .fields
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let actions: Vec<Value> = ed
        .actions
        .iter()
        .filter_map(|(text, choice, mt)| {
            let (action, kind, _) = CHOICES.get((*choice)?)?;
            let mut r = json!({
                "match_type": MATCH_TYPES.get(*mt).map_or("equals", |m| m.0),
                "text": text,
                "action": action,
            });
            if !kind.is_empty() {
                widgets::set(&mut r, "kind", json!(kind));
            }
            Some(r)
        })
        .collect();
    json!({
        "name": if ed.name.trim().is_empty() { "New profile" } else { ed.name.trim() },
        "format": ed.format,
        "signature": ed.signature,
        "records": ed.records,
        "fields": fields,
        "date_format": DATE_FORMATS.get(ed.date_format).copied().unwrap_or("MM/DD/YYYY"),
        "number_format": if ed.decimal_comma {
            json!({"decimal": ",", "thousands": "."})
        } else {
            json!({"decimal": ".", "thousands": ","})
        },
        "actions": actions,
    })
}

fn combo(ui: &mut Ui, label: &str, selected: &mut usize, items: &[&str]) {
    egui::ComboBox::from_id_salt(("inv-import", label))
        .selected_text(items.get(*selected).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                ui.selectable_value(selected, i, *t);
            }
        })
        .response
        .accessible_name(label);
}

/// The profile editor (a broker file that matches no profile).
pub(crate) fn profile_editor(app: &mut App, ui: &mut Ui) {
    let Some(mut ed) = app.import.inv_editor.take() else {
        return;
    };
    ui.heading(format!("Read {}", ed.file_name));
    ui.label(widgets::secondary(
        ui,
        "Tell MoneyKeep where each value is in this broker file. The preview shows the rows as they will be read.",
    ));
    let mut save = false;
    let mut cancel = false;
    egui::ScrollArea::vertical()
        .id_salt("inv-profile-editor")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("inv-profile-head")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Format");
                    ui.label(ed.format.to_uppercase());
                    ui.end_row();
                    if ed.format != "csv" {
                        ui.label("Record path");
                        widgets::field(ui, "Record path", &mut ed.records, 320.0);
                        ui.end_row();
                    }
                    ui.label("Date format");
                    combo(ui, "Date format", &mut ed.date_format, &DATE_FORMATS);
                    ui.end_row();
                    ui.label("Numbers");
                    ui.checkbox(&mut ed.decimal_comma, "Comma is the decimal point");
                    ui.end_row();
                });
            ui.separator();
            ui.label(RichText::new("First record").strong());
            for (k, v) in ed.sample.iter().take(16) {
                ui.label(widgets::secondary(ui, format!("{k}: {v}")));
            }
            ui.separator();
            ui.label(RichText::new("Fields").strong());
            let mut keys: Vec<String> = vec!["(not used)".to_owned()];
            keys.extend(ed.keys.iter().cloned());
            egui::Grid::new("inv-profile-fields")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for (field, label) in FIELDS {
                        ui.label(label);
                        let current = ed.fields.get(field).cloned().unwrap_or_default();
                        let mut idx = keys.iter().position(|k| *k == current).unwrap_or(0);
                        let items: Vec<&str> = keys.iter().map(String::as_str).collect();
                        combo(ui, &format!("Field {label}"), &mut idx, &items);
                        let chosen = if idx == 0 {
                            String::new()
                        } else {
                            keys.get(idx).cloned().unwrap_or_default()
                        };
                        ed.fields.insert(field.to_owned(), chosen);
                        ui.end_row();
                    }
                });
            ui.separator();
            ui.label(RichText::new("Actions").strong());
            if ed.actions.is_empty() {
                ui.label(widgets::secondary(ui, "Choose the Action field to list the file's action texts."));
            }
            let mut labels: Vec<&str> = vec!["(not mapped)"];
            labels.extend(CHOICES.iter().map(|c| c.2));
            let mts: Vec<&str> = MATCH_TYPES.iter().map(|m| m.1).collect();
            egui::Grid::new("inv-profile-actions")
                .num_columns(3)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for (text, choice, mt) in ed.actions.iter_mut() {
                        ui.label(text.as_str());
                        let mut idx = choice.map_or(0, |c| c + 1);
                        combo(ui, &format!("Action for {text}"), &mut idx, &labels);
                        *choice = idx.checked_sub(1);
                        combo(ui, &format!("Match for {text}"), mt, &mts);
                        ui.end_row();
                    }
                });
            ui.separator();
            ui.label(RichText::new("Preview").strong());
            let profile = profile_json(&ed);
            let key = format!("{profile}");
            if key != ed.preview_key {
                ed.preview_key = key;
                ed.preview = app
                    .read(
                        "inv_profile.preview",
                        json!({"profile": profile, "name": ed.file_name,
                               "content_base64": base64::engine::general_purpose::STANDARD.encode(&ed.bytes)}),
                    )
                    .unwrap_or(Value::Null);
            }
            if !ed.preview.at("error").is_null() {
                widgets::error_text(ui, ed.preview.str("error"));
            }
            egui::Grid::new("inv-profile-preview")
                .num_columns(6)
                .striped(true)
                .show(ui, |ui| {
                    for t in ["Date", "Action", "Security", "Shares", "Price", "Amount"] {
                        ui.label(RichText::new(t).strong());
                    }
                    ui.end_row();
                    for r in ed.preview.list("rows") {
                        ui.label(crate::fmt::date(r.str("date")));
                        let action = if r.str("action") == "unsupported" {
                            r.str("unsupported").to_owned()
                        } else {
                            r.str("action").to_owned()
                        };
                        ui.label(action);
                        ui.label(r.str("security"));
                        ui.label(RichText::new(r.str("quantity")).monospace());
                        ui.label(RichText::new(r.str("price")).monospace());
                        ui.label(RichText::new(fmt::group(r.str("amount"))).monospace());
                        ui.end_row();
                    }
                });
            for w in ed.preview.list("warnings") {
                ui.label(widgets::secondary(ui, w.as_str().unwrap_or("")));
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Save as");
                widgets::field(ui, "Profile name", &mut ed.name, 240.0);
            });
            if let Some(e) = &ed.error {
                widgets::error_text(ui, e);
            }
            ui.horizontal(|ui| {
                if ui
                    .add(crate::theme::primary("Save profile and continue"))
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
        app.navigate(View::Home);
        return;
    }
    if save {
        if ed.name.trim().is_empty() {
            ed.error = Some("Enter a name for the profile.".into());
        } else {
            match app.run("inv_profile.save", json!({"profile": profile_json(&ed)})) {
                Ok(_) => {
                    let name = ed.name.trim().to_owned();
                    let (file, bytes) = (ed.file_name.clone(), ed.bytes.clone());
                    super::import::stage(app, &file, &bytes, Some(&name));
                    return;
                }
                Err(e) => ed.error = Some(e.display()),
            }
        }
    }
    app.import.inv_editor = Some(ed);
}

// ----- review --------------------------------------------------------------------

/// The Securities panel of an investment section (shown when any is new or unmatched).
pub(crate) fn securities_panel(app: &mut App, ui: &mut Ui, b: &Value, si: usize, s: &Value) {
    let secs = s.list("securities").to_vec();
    let shown: Vec<&Value> = secs
        .iter()
        .filter(|x| x.str("how") != "unsupported")
        .collect();
    if !shown.iter().any(|x| x.str("how") == "new") && app.import.inv.changing.is_empty() {
        return;
    }
    let existing: Vec<Value> = app
        .read("security.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let staged = b.str("status") == "staged";
    ui.group(|ui| {
        ui.label(RichText::new("Securities in this file").strong());
        for x in shown {
            let key = x.str("key").to_owned();
            let file_label = [x.str("ticker"), x.str("name"), x.str("cusip")]
                .iter()
                .filter(|t| !t.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(" · ");
            ui.horizontal_wrapped(|ui| {
                ui.label(file_label);
                if x.str("how") == "new" {
                    ui.label(RichText::new("New security").strong());
                    let p = x.at("proposed");
                    let entry =
                        app.import.inv.edits.entry(key.clone()).or_insert_with(|| {
                            (p.str("symbol").to_owned(), p.str("name").to_owned())
                        });
                    let mut sym = entry.0.clone();
                    let mut name = entry.1.clone();
                    let r1 = ui
                        .add(egui::TextEdit::singleline(&mut sym).desired_width(110.0))
                        .accessible_name(format!("Symbol for {key}"));
                    let r2 = ui
                        .add(egui::TextEdit::singleline(&mut name).desired_width(220.0))
                        .accessible_name(format!("Name for {key}"));
                    let mut kind = SEC_KINDS
                        .iter()
                        .position(|k| k.0 == p.str("kind"))
                        .unwrap_or(0);
                    let was_kind = kind;
                    let kinds: Vec<&str> = SEC_KINDS.iter().map(|k| k.1).collect();
                    combo(ui, &format!("Kind for {key}"), &mut kind, &kinds);
                    let mut method = METHODS
                        .iter()
                        .position(|m| m.0 == p.str("basis_method"))
                        .unwrap_or(0);
                    let was_method = method;
                    let methods: Vec<&str> = METHODS.iter().map(|m| m.1).collect();
                    combo(
                        ui,
                        &format!("Basis method for {key}"),
                        &mut method,
                        &methods,
                    );
                    if let Some(e) = app.import.inv.edits.get_mut(&key) {
                        *e = (sym.clone(), name.clone());
                    }
                    let commit_text = (r1.lost_focus() || r2.lost_focus())
                        && (sym != p.str("symbol") || name != p.str("name"));
                    if staged && (commit_text || kind != was_kind || method != was_method) {
                        let args = json!({
                            "batch": b.str("id"), "section": si, "key": key,
                            "symbol": sym, "name": name,
                            "kind": SEC_KINDS.get(kind).map_or("stock", |k| k.0),
                            "basis_method": METHODS.get(method).map_or("fifo", |m| m.0),
                        });
                        if let Err(e) = app.run("import.set_security", args) {
                            app.import.error = Some(e.display());
                        }
                    }
                    if staged {
                        use_existing(app, ui, b, si, &key, &existing);
                    }
                    if !x.at("problem").is_null() {
                        widgets::error_text(ui, x.str("problem"));
                    } else if x.at("flagged").as_bool() == Some(true) {
                        ui.label(widgets::secondary(
                            ui,
                            "Symbol made from the name: check it",
                        ));
                    }
                } else {
                    ui.label(format!("Matches {}", x.str("symbol")));
                    if staged {
                        if app.import.inv.changing.contains(&key) {
                            use_existing(app, ui, b, si, &key, &existing);
                            if ui.small_button("New security").clicked() {
                                app.import.inv.changing.remove(&key);
                                let symbol = if x.str("ticker").is_empty() {
                                    x.str("symbol")
                                } else {
                                    x.str("ticker")
                                };
                                let args = json!({"batch": b.str("id"), "section": si, "key": key,
                                                  "symbol": symbol, "name": x.str("name")});
                                if let Err(e) = app.run("import.set_security", args) {
                                    app.import.error = Some(e.display());
                                }
                            }
                        } else if ui.small_button("Change…").clicked() {
                            app.import.inv.changing.insert(key.clone());
                        }
                    }
                }
            });
        }
    });
}

/// "Use existing…": map a source security to a security already in the book.
fn use_existing(app: &mut App, ui: &mut Ui, b: &Value, si: usize, key: &str, existing: &[Value]) {
    if existing.is_empty() {
        return;
    }
    let mut pick = 0usize;
    let mut items: Vec<String> = vec!["Use existing…".into()];
    items.extend(existing.iter().map(|e| e.str("symbol").to_owned()));
    let refs: Vec<&str> = items.iter().map(String::as_str).collect();
    combo(ui, &format!("Use existing for {key}"), &mut pick, &refs);
    if let Some(e) = pick.checked_sub(1).and_then(|i| existing.get(i)) {
        app.import.inv.changing.remove(key);
        let args =
            json!({"batch": b.str("id"), "section": si, "key": key, "security": e.str("id")});
        if let Err(e) = app.run("import.set_security", args) {
            app.import.error = Some(e.display());
        }
    }
}

fn rows_cols() -> [Col; 8] {
    [
        Col::fixed("Date", 88.0, Align::Left),
        Col::fixed("Action", 100.0, Align::Left),
        Col::flex("Security", 80.0, 2.0),
        Col::fixed("Shares", 80.0, Align::Right),
        Col::fixed("Price", 80.0, Align::Right),
        Col::fixed("Amount", 96.0, Align::Right),
        Col::fixed("What will happen", 150.0, Align::Left),
        Col::fixed("Skip", 40.0, Align::Center),
    ]
}

fn action_label(a: &str) -> &'static str {
    match a {
        "buy" => "Buy",
        "sell" => "Sell",
        "dividend" => "Dividend",
        "reinvest" => "Reinvest",
        "interest" => "Interest",
        "fee" => "Fee",
        "shares_in" => "Shares in",
        "shares_out" => "Shares out",
        "split" => "Split",
        "return_of_capital" => "Return of capital",
        _ => "Other",
    }
}

/// The chip of an investment row.
pub(crate) fn chip(r: &Value) -> &'static str {
    match r.str("class") {
        "duplicate" => "Already imported",
        "match" => "Matches existing",
        "unsupported" => "Not supported",
        "reverse" if r.str("action") == "void" => "Will void",
        "pending" => "Choose an account first",
        _ if r.at("needs_review").as_bool() == Some(true) => "Needs review",
        _ => "New",
    }
}

/// The investment rows of a section.
pub(crate) fn rows_table(app: &mut App, ui: &mut Ui, b: &Value, si: usize) {
    let rows: Vec<Value> = b
        .list("inv_rows")
        .iter()
        .filter(|r| r.at("section").as_u64() == u64::try_from(si).ok())
        .cloned()
        .collect();
    if rows.is_empty() {
        return;
    }
    let staged = b.str("status") == "staged";
    let mut cols = rows_cols();
    widgets::fit_date_cols(ui, &mut cols);
    let spans = crate::layout::columns_in(ui, &cols, ui.available_width(), GAP);
    widgets::header_row(ui, &cols, &spans);
    for (i, r) in rows.iter().enumerate() {
        let (rect, resp) = widgets::row_rect(ui, ROW_H, Sense::hover());
        let cell = |k| widgets::cell_of(rect, &spans, k);
        widgets::text_cell(
            ui,
            cell(0),
            Align::Left,
            crate::fmt::date(r.str("date")),
            "",
        );
        widgets::text_cell(
            ui,
            cell(1),
            Align::Left,
            action_label(r.str("inv_action")),
            "",
        );
        widgets::text_cell(ui, cell(2), Align::Left, r.str("symbol"), r.str("symbol"));
        widgets::text_cell(
            ui,
            cell(3),
            Align::Right,
            RichText::new(r.str("quantity")).monospace(),
            "",
        );
        widgets::text_cell(
            ui,
            cell(4),
            Align::Right,
            RichText::new(r.str("price")).monospace(),
            "",
        );
        widgets::text_cell(
            ui,
            cell(5),
            Align::Right,
            RichText::new(fmt::group(r.str("amount"))).monospace(),
            "",
        );
        let c = chip(r);
        let cleaned = r.at("row").list("cleaned").to_vec();
        crate::layout::put(ui, cell(6), Align::Left, |ui| {
            let resp = widgets::chip(ui, c);
            widgets::cleaned_marker(ui, &cleaned);
            resp
        });
        let notes: Vec<String> = r
            .list("notes")
            .iter()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect();
        let tip = format!(
            "{}\n{}",
            notes.join("\n"),
            mk_core::text::escape_raw(r.at("row").str("raw"))
        );
        resp.on_hover_text(tip.trim().to_owned());
        widgets::a11y_note(
            ui,
            &format!(
                "Investment row {}: {} {} {}: {c}",
                i + 1,
                action_label(r.str("inv_action")),
                r.str("symbol"),
                fmt::group(r.str("amount"))
            ),
        );
        let mut skip = r.str("action") == "skip";
        let was = skip;
        let enabled = staged && matches!(r.str("class"), "new");
        crate::layout::put(ui, cell(7), Align::Center, |ui| {
            ui.add_enabled(enabled, egui::Checkbox::without_text(&mut skip))
                .accessible_name(format!("Skip investment row {}", i + 1))
        });
        if skip != was {
            set_inv_row(app, b, r.str("id"), json!({"skip": skip}));
        }
        // Inline actions for rows needing input.
        let needs_basis = r.str("inv_action") == "shares_in"
            && r.at("row").at("basis").is_null()
            && r.at("overrides").at("basis").is_null()
            && r.str("class") == "new";
        let proposal = !r.at("proposal").is_null() && r.str("class") == "new";
        if staged && (needs_basis || proposal) {
            ui.horizontal(|ui| {
                ui.add_space(96.0);
                if needs_basis && ui.link("Enter basis…").clicked() {
                    app.import.inv.basis_form = Some((
                        r.str("id").to_owned(),
                        String::new(),
                        crate::fmt::date(r.at("row").str("acquired")),
                        false,
                    ));
                }
                if proposal {
                    let p = r.at("proposal");
                    let accepted = r.at("overrides").at("move_in").as_bool() == Some(true);
                    let label = if accepted {
                        "Move shares in first: accepted (change…)".to_owned()
                    } else {
                        format!("Move shares in first… ({} shares)", p.str("quantity"))
                    };
                    if ui.link(label).clicked() {
                        app.import.inv.basis_form = Some((
                            r.str("id").to_owned(),
                            p.str("basis").to_owned(),
                            String::new(),
                            true,
                        ));
                    }
                }
            });
        }
    }
    basis_dialog(app, ui, b);
}

fn set_inv_row(app: &mut App, b: &Value, row: &str, mut args: Value) {
    widgets::set(&mut args, "batch", json!(b.str("id")));
    widgets::set(&mut args, "row", json!(row));
    if let Err(e) = app.run("import.set_inv_row", args) {
        app.import.error = Some(e.display());
    }
}

fn basis_dialog(app: &mut App, ui: &mut Ui, b: &Value) {
    let Some((row, mut basis, mut acquired, move_in)) = app.import.inv.basis_form.take() else {
        return;
    };
    let mut save = false;
    let mut cancel = false;
    egui::Modal::new(Id::unique("inv-basis")).show(ui.ctx(), |ui| {
        ui.heading(if move_in { "Move shares in first" } else { "Enter basis" });
        if move_in {
            ui.label(widgets::secondary(
                ui,
                "The sale needs shares bought before this file. Enter their cost basis; the acquired date may be left blank.",
            ));
        }
        egui::Grid::new("inv-basis-grid").num_columns(2).show(ui, |ui| {
            ui.label("Cost basis");
            widgets::field(ui, "Cost basis", &mut basis, 140.0);
            ui.end_row();
            ui.label("Acquired");
            let w = widgets::date_width(ui).max(140.0);
            widgets::date_field(ui, "Acquired date", &mut acquired, w);
            ui.end_row();
        });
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
        let mut args = if move_in {
            json!({"move_in": true})
        } else {
            json!({})
        };
        let (bk, ak) = if move_in {
            ("move_in_basis", "move_in_acquired")
        } else {
            ("basis", "acquired")
        };
        if !basis.trim().is_empty() {
            widgets::set(&mut args, bk, json!(basis.trim().replace(',', "")));
        }
        if !acquired.trim().is_empty() {
            widgets::set(
                &mut args,
                ak,
                json!(crate::fmt::date_arg_lenient(&acquired)),
            );
        }
        set_inv_row(app, b, &row, args);
        return;
    }
    if !cancel {
        app.import.inv.basis_form = Some((row, basis, acquired, move_in));
    }
}

/// The Holdings check panel of a section.
pub(crate) fn holdings_check(ui: &mut Ui, s: &Value) {
    let pc = s.at("positions_check");
    if pc.is_null() {
        return;
    }
    ui.group(|ui| {
        ui.label(RichText::new("Holdings check").strong());
        ui.label(pc.str("message"));
        let diffs = pc.list("differences");
        if !diffs.is_empty() {
            egui::Grid::new(("holdings-check", s.str("index")))
                .num_columns(3)
                .show(ui, |ui| {
                    for t in ["Security", "In your book", "On the statement"] {
                        ui.label(RichText::new(t).strong());
                    }
                    ui.end_row();
                    for d in diffs {
                        ui.label(d.str("security"));
                        ui.label(RichText::new(d.str("book")).monospace());
                        ui.label(RichText::new(d.str("statement")).monospace());
                        ui.end_row();
                    }
                });
        }
        let cash = pc.at("cash");
        if !cash.is_null() {
            ui.label(format!(
                "Cash: {} in your book, {} on the statement",
                fmt::group(cash.str("book")),
                fmt::group(cash.str("statement"))
            ));
        }
    });
}

/// Whether any proposed security still has a problem (Add to books stays disabled).
pub(crate) fn securities_blocked(b: &Value) -> bool {
    b.list("sections").iter().any(|s| {
        s.list("securities")
            .iter()
            .any(|x| x.str("how") == "new" && !x.at("problem").is_null())
    })
}

/// Settings → Import → Investment profiles.
pub(crate) fn profiles_settings(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new("Investment profiles").strong());
    let list = app
        .read("inv_profile.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let from = super::definitions::provenance(app);
    for p in list {
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} ({})",
                p.str("name"),
                p.str("format").to_uppercase()
            ));
            if let Some(pkg) = from.get(&(
                "investment_profile".to_owned(),
                p.str("name").to_lowercase(),
            )) {
                ui.label(widgets::secondary(ui, format!("from {pkg}")));
            }
            if p.at("builtin").as_bool() == Some(true) {
                ui.label(widgets::secondary(ui, "built in"));
            } else if ui
                .small_button("Delete")
                .on_hover_text("Delete this profile")
                .clicked()
            {
                if let Err(e) = app.run("inv_profile.delete", json!({"name": p.str("name")})) {
                    app.notify_error(&e);
                }
            }
        });
    }
    ui.label(widgets::secondary(
        ui,
        "Profiles are created when you import a broker file that no profile reads.",
    ));
}
