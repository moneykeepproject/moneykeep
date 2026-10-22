//! "Edit with Pop-Up" (app-desktop revision 9): an uncleared posted row opens in a
//! modal edit window, one field per line. Saving goes through the same commands
//! as the entry row (`txn.update`, then `txn.set_reconcile` if Status changed).

use egui::{Id, Key, Modifiers, Ui};
use serde_json::{Value, json};

use super::{
    Entry, Field, SplitEditor, SplitLine, after_field, error_field, load_entry, suggestions,
    titles, txn_args,
};
use crate::views::App;
use crate::views::widgets::{self, Json};

/// The open pop-up.
#[derive(Debug, Clone, Default)]
pub(crate) struct Popup {
    pub entry: Entry,
    /// The other side's lines of a split transaction (shown as "Split (n)").
    pub lines: Option<Vec<SplitLine>>,
    /// The Status control: Cleared (the row opened uncleared).
    pub cleared: bool,
    /// The register row it was opened from (selected again on close).
    pub row: usize,
    pub confirm_delete: bool,
    /// Select this field's text when it first takes focus.
    pub select: Option<Field>,
    /// Class / Location / Fund of the category split (revision 16).
    pub tags: crate::views::tags::Tags,
    pub tags_on: crate::views::tags::TagsOn,
}

/// Whether a click on this row opens the pop-up: the setting is on and the row is
/// posted and uncleared.
pub(super) fn eligible(app: &App, r: &Value) -> bool {
    app.config.edit_popup && r.str("reconcile") == "n" && r.str("status") == "posted"
}

/// The field for a clicked register column (Payee for Date, No., Status, Balance).
pub(super) fn field_for_column(col: usize, first_inc: bool) -> Field {
    let (first, second) = if first_inc {
        (Field::Increase, Field::Decrease)
    } else {
        (Field::Decrease, Field::Increase)
    };
    match col {
        3 => Field::Category,
        4 => Field::Memo,
        6 => first,
        7 => second,
        _ => Field::Payee,
    }
}

/// Open row `i` in the pop-up with focus in the field of column `col`.
pub(super) fn open(app: &mut App, i: usize, r: &Value, col: usize) {
    let Some((mut e, lines)) = load_entry(app, r) else {
        return;
    };
    let first_inc = titles(&app.register.header).2;
    let mut f = field_for_column(col, first_inc);
    if lines.is_some() && f == Field::Category {
        f = Field::Payee;
    }
    e.focus = Some(f);
    e.dirty = false;
    // Pre-filled text opens no suggestion list until the user types.
    e.payee_query = e.payee.clone();
    e.cat_query = e.category.clone();
    let tags_on = crate::views::tags::options(app);
    let tags = if tags_on.any() && lines.is_none() {
        category_tags(app, r)
    } else {
        crate::views::tags::Tags::default()
    };
    app.register.selected = Some(i);
    app.register.popup = Some(Popup {
        entry: e,
        lines,
        cleared: false,
        row: i,
        confirm_delete: false,
        select: Some(f),
        tags,
        tags_on,
    });
}

/// The tags of the transaction's other (category) split.
fn category_tags(app: &mut App, r: &Value) -> crate::views::tags::Tags {
    let account = app.register.header.at("account").str("id").to_owned();
    app.read("txn.get", json!({"id": r.str("txn")}))
        .and_then(|t| {
            t.list("splits")
                .iter()
                .find(|s| s.str("account") != account)
                .map(|s| crate::views::tags::Tags::from_names(s.at("tag_names")))
        })
        .unwrap_or_default()
}

fn popup_field_id(f: Field) -> Id {
    Id::unique(("edit-transaction-field", f as u8))
}

fn select_all(ui: &Ui, id: Id, text: &str) {
    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            )));
        state.store(ui.ctx(), id);
    }
}

#[derive(Default)]
struct Actions {
    save: bool,
    cancel: bool,
    delete: bool,
    void: bool,
    edit_splits: bool,
}

/// Draw the pop-up (when open) and carry out its buttons.
pub(super) fn show(app: &mut App, ui: &mut Ui, header: &Value) {
    let Some(mut p) = app.register.popup.take() else {
        return;
    };
    let (first_title, second_title, first_inc) = titles(header);
    let (first, second) = if first_inc {
        (Field::Increase, Field::Decrease)
    } else {
        (Field::Decrease, Field::Increase)
    };
    let lists_open = !p.entry.payee_sugg.is_empty() || !p.entry.cat_sugg.is_empty();
    let (ctrl_enter, esc) = ui.ctx().input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Enter),
            i.key_pressed(Key::Escape),
        )
    });
    let mut act = Actions {
        save: ctrl_enter,
        cancel: esc && !lists_open,
        ..Actions::default()
    };
    let focus = p.entry.focus.take();
    let mut rects: Vec<(Field, egui::Rect)> = Vec::new();
    let field_w = 320.0;
    let max_h = crate::layout::remaining(ui.ctx().content_rect().height(), 160.0, 200.0);
    egui::Modal::new(Id::unique("edit-transaction")).show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        ui.heading("Edit transaction");
        egui::ScrollArea::vertical()
            .id_salt("edit-transaction-scroll")
            .max_height(max_h)
            .show(ui, |ui| {
                egui::Grid::new("edit-transaction-grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        let rows: [(Field, &str); 7] = [
                            (Field::Date, "Date"),
                            (Field::Number, "No."),
                            (Field::Payee, "Payee"),
                            (Field::Category, "Category"),
                            (Field::Memo, "Memo"),
                            (first, first_title),
                            (second, second_title),
                        ];
                        for (f, label) in rows {
                            ui.label(label);
                            if f == Field::Category {
                                if let Some(lines) = &p.lines {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("Split ({})", lines.len()));
                                        if ui.button("Edit splits…").clicked() {
                                            act.edit_splits = true;
                                        }
                                    });
                                    ui.end_row();
                                    continue;
                                }
                            }
                            let id = popup_field_id(f);
                            let name = format!("Edit {}", label.to_lowercase());
                            let resp = if f == Field::Date {
                                let date_w = field_w;
                                // The pop-up shows a refused date under the field
                                // itself (entry error).
                                widgets::date_edit_with(
                                    ui,
                                    &mut p.entry.date,
                                    date_w,
                                    Some(id),
                                    false,
                                    |e| e,
                                )
                                .accessible_name(name)
                            } else {
                                let text = super::entry_text(&mut p.entry, f);
                                let edit = if f == Field::Memo {
                                    egui::TextEdit::multiline(text).desired_rows(3)
                                } else {
                                    egui::TextEdit::singleline(text)
                                };
                                let mut edit = edit.id(id).desired_width(field_w);
                                if matches!(f, Field::Decrease | Field::Increase) {
                                    edit = edit.font(egui::TextStyle::Monospace);
                                }
                                ui.add(edit).accessible_name(name)
                            };
                            if focus == Some(f) {
                                resp.request_focus();
                            }
                            if resp.has_focus() {
                                p.entry.last_focus = Some(f);
                                if p.select == Some(f) {
                                    let t = super::entry_text(&mut p.entry, f).clone();
                                    select_all(ui, id, &t);
                                    p.select = None;
                                }
                            }
                            if resp.changed() {
                                p.entry.dirty = true;
                                // Typing in one amount clears the other.
                                match f {
                                    Field::Decrease if !p.entry.decrease.is_empty() => {
                                        p.entry.increase.clear();
                                    }
                                    Field::Increase if !p.entry.increase.is_empty() => {
                                        p.entry.decrease.clear();
                                    }
                                    _ => {}
                                }
                            }
                            rects.push((f, resp.rect));
                            if f != Field::Memo {
                                after_field(
                                    &mut p.entry,
                                    ui,
                                    f,
                                    &resp,
                                    &mut act.save,
                                    &mut act.cancel,
                                );
                            }
                            ui.end_row();
                            if p.entry.error_field == Some(f) {
                                if let Some(err) = p.entry.error.clone() {
                                    ui.label("");
                                    widgets::error_text(ui, &err).on_hover_text("Edit error");
                                    ui.end_row();
                                }
                            }
                        }
                        if p.lines.is_none()
                            && crate::views::tags::rows(ui, &p.tags_on, &mut p.tags, "Edit")
                        {
                            p.entry.dirty = true;
                        }
                        ui.label("Status");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut p.cleared, false, "Uncleared");
                            ui.radio_value(&mut p.cleared, true, "Cleared");
                        });
                        ui.end_row();
                    });
            });
        if p.entry.error_field.is_none() {
            if let Some(err) = p.entry.error.clone() {
                widgets::error_text(ui, &err).on_hover_text("Edit error");
            }
        }
        if p.confirm_delete {
            ui.separator();
            ui.label("Delete this transaction? You can undo it afterwards.");
            ui.horizontal(|ui| {
                if ui.button("Delete transaction").clicked() {
                    act.delete = true;
                }
                if ui.button("Keep it").clicked() {
                    p.confirm_delete = false;
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Delete…").clicked() {
                p.confirm_delete = true;
            }
            if ui.button("Void").clicked() {
                act.void = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    act.cancel = true;
                }
                if ui
                    .add(crate::theme::primary("Save"))
                    .on_hover_text("Save (Enter, Ctrl+Enter)")
                    .clicked()
                {
                    act.save = true;
                }
            });
        });
    });
    let mut e = std::mem::take(&mut p.entry);
    suggestions(app, &mut e, ui, &rects, egui::Order::Tooltip);
    p.entry = e;
    finish(app, header, p, &act);
}

fn finish(app: &mut App, header: &Value, mut p: Popup, act: &Actions) {
    let txn = p.entry.editing.clone().unwrap_or_default();
    if act.edit_splits {
        // The split editor takes over the edit (it saves with txn.update).
        app.register.entry = p.entry;
        app.register.split = Some(SplitEditor {
            lines: p.lines.unwrap_or_default(),
            error: None,
        });
        app.register.selected = Some(p.row);
        return;
    }
    let result = if act.delete {
        Some(run(app, "txn.delete", json!({"id": txn})))
    } else if act.void {
        Some(run(app, "txn.void", json!({"id": txn})))
    } else if act.save {
        Some(save(app, header, &p))
    } else {
        None
    };
    let close = match result {
        Some(Ok(())) => true,
        Some(Err((msg, field))) => {
            p.entry.error = Some(msg);
            p.entry.error_field = field;
            false
        }
        None => act.cancel,
    };
    if close {
        app.register.selected = if act.delete { None } else { Some(p.row) };
        app.blur = true;
    } else {
        app.register.popup = Some(p);
    }
}

/// Run a command; an error comes back in words, with the field it concerns.
fn run(app: &mut App, cmd: &str, args: Value) -> Result<(), super::FieldError> {
    app.run(cmd, args).map(|_| ()).map_err(|e| {
        let msg = e.display();
        let field = error_field(&msg);
        (msg, field)
    })
}

fn save(app: &mut App, header: &Value, p: &Popup) -> Result<(), super::FieldError> {
    let (cmd, mut args) = txn_args(header, &p.entry, p.lines.as_deref())?;
    if p.lines.is_none() && p.tags_on.any() {
        if let Some(m) = crate::views::tags::missing(&p.tags_on, &p.tags) {
            return Err((m, None));
        }
        // The category split is the second one.
        if let Some(split) = args.get_mut("splits").and_then(|s| s.get_mut(1)) {
            p.tags.apply(split, &p.tags_on);
        }
    }
    run(app, cmd, args)?;
    if p.cleared {
        let id = p.entry.editing.clone().unwrap_or_default();
        let account = header.at("account").str("id").to_owned();
        let idx = app.read("txn.get", json!({"id": id})).and_then(|t| {
            t.list("splits")
                .iter()
                .position(|s| s.str("account") == account)
        });
        if let Some(idx) = idx {
            run(
                app,
                "txn.set_reconcile",
                json!({"splits": [{"id": id, "split": idx, "state": "c"}]}),
            )?;
        }
    }
    Ok(())
}
