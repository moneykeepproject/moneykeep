//! The transaction pop-up (app-desktop revisions 9 and 24): every register edit
//! and every new transaction happens in this modal window, one field per line.
//!
//! - **Edit transaction** opens for any row: uncleared and cleared rows are fully
//!   editable, reconciled rows keep their date and amounts, voided rows are shown
//!   read-only with Unvoid.
//! - **New transaction** opens from the register's + New button, Ctrl+N or Insert.
//! - **Fast entry** (a per-user toggle in the bottom row, left of Save, revision 27)
//!   keeps the pop-up open after each save and starts the next new transaction.
//! - A drawn **×** in the title bar acts exactly like Cancel (revision 27).
//!
//! Saving goes through the registry commands: `txn.create` / `txn.update`, then
//! `txn.set_reconcile` when the Status asked for differs from the saved one.

use egui::{Id, Key, Modifiers, Ui};
use mc_core::Decimal;
use serde_json::{Value, json};

use super::{
    Entry, Field, SplitEditor, SplitLine, after_field, entry_amount, error_field, load_entry,
    scale, suggestions, titles, txn_args,
};
use crate::fmt;
use crate::views::widgets::{self, Json};
use crate::views::{App, AppEvent};

/// New transaction or Edit transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mode {
    #[default]
    New,
    Edit,
}

/// The Status control. Reconciled is shown, never chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Status {
    #[default]
    Uncleared,
    Cleared,
    Reconciled,
}

impl Status {
    fn of(state: &str) -> Self {
        match state {
            "c" => Self::Cleared,
            "r" => Self::Reconciled,
            _ => Self::Uncleared,
        }
    }
}

/// The open pop-up.
#[derive(Debug, Clone, Default)]
pub(crate) struct Popup {
    pub mode: Mode,
    pub entry: Entry,
    /// The other side's lines of a split transaction (shown as "Split (n)").
    pub lines: Option<Vec<SplitLine>>,
    pub status: Status,
    /// The row is voided: everything is read-only.
    pub voided: bool,
    /// The register row it was opened from (selected again on close).
    pub row: Option<usize>,
    pub confirm_delete: bool,
    /// "Discard this transaction?" (fast entry, a partly filled new one).
    pub confirm_discard: bool,
    /// Select this field's text when it first takes focus.
    pub select: Option<Field>,
    /// Class / Location / Fund of the category split (revision 16).
    pub tags: crate::views::tags::Tags,
    pub tags_on: crate::views::tags::TagsOn,
    /// Transactions added in this pop-up (fast entry).
    pub added: usize,
    /// The split editor, open over the pop-up.
    pub split: Option<SplitEditor>,
    /// Receipts added to a new transaction before its first save (revision 28):
    /// they wait in the inbox and are attached when it is saved.
    pub receipts_pending: Vec<String>,
}

impl Popup {
    fn reconciled(&self) -> bool {
        self.status == Status::Reconciled
    }

    /// Whether field `f` can be changed: nothing on a voided row; a reconciled
    /// row keeps its date and amounts.
    fn editable(&self, f: Field) -> bool {
        !self.voided
            && !(self.reconciled() && matches!(f, Field::Date | Field::Decrease | Field::Increase))
    }

    /// Whether the split lines can be changed.
    fn splits_editable(&self) -> bool {
        !self.voided && !self.reconciled()
    }

    /// Whether a new transaction has anything typed beyond its date.
    fn partly_filled(&self) -> bool {
        let e = &self.entry;
        [
            &e.number,
            &e.payee,
            &e.category,
            &e.memo,
            &e.decrease,
            &e.increase,
        ]
        .iter()
        .any(|t| !t.trim().is_empty())
            || self.lines.is_some()
            || self.tags != crate::views::tags::Tags::default()
    }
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

/// Open row `i` in "Edit transaction" with focus in the field of column `col`.
pub(super) fn open(app: &mut App, i: usize, r: &Value, col: usize) {
    let Some((mut e, lines)) = load_entry(app, r) else {
        return;
    };
    let first_inc = titles(&app.register.header).2;
    let tags_on = crate::views::tags::options(app);
    let tags = if tags_on.any() && lines.is_none() {
        category_tags(app, r)
    } else {
        crate::views::tags::Tags::default()
    };
    let mut p = Popup {
        mode: Mode::Edit,
        lines,
        status: Status::of(r.str("reconcile")),
        voided: r.str("status") == "voided",
        row: Some(i),
        tags,
        tags_on,
        ..Popup::default()
    };
    let mut f = field_for_column(col, first_inc);
    if (p.lines.is_some() && f == Field::Category) || !p.editable(f) {
        f = Field::Payee;
    }
    // A voided row has nothing to type in.
    let focus = (!p.voided).then_some(f);
    e.focus = focus;
    e.dirty = false;
    // Pre-filled text opens no suggestion list until the user types.
    e.payee_query = e.payee.clone();
    e.cat_query = e.category.clone();
    p.entry = e;
    p.select = focus;
    app.register.selected = Some(i);
    app.register.popup = Some(p);
}

/// Open "New transaction": Date is the last date saved in this session, else
/// today; focus in Date with its text selected.
pub(super) fn open_new(app: &mut App) {
    let date = app
        .register
        .last_date
        .clone()
        .unwrap_or_else(|| app.today());
    let tags_on = crate::views::tags::options(app);
    app.register.popup = Some(new_form(&date, tags_on, 0));
}

/// A blank New transaction form dated `iso`.
fn new_form(iso: &str, tags_on: crate::views::tags::TagsOn, added: usize) -> Popup {
    Popup {
        mode: Mode::New,
        entry: Entry {
            date: fmt::date(iso),
            focus: Some(Field::Date),
            ..Entry::default()
        },
        select: Some(Field::Date),
        tags_on,
        added,
        ..Popup::default()
    }
}

/// Open the split editor over the pop-up: the transaction's lines, or the
/// category and amount typed so far plus an empty line.
pub(super) fn open_split_editor(app: &mut App) {
    if let Some(p) = app.register.popup.as_mut() {
        start_split(p);
    }
}

fn start_split(p: &mut Popup) {
    if p.split.is_some() || !p.splits_editable() {
        return;
    }
    let lines = p.lines.clone().unwrap_or_else(|| {
        let e = &p.entry;
        let first = SplitLine {
            category: e.category.clone(),
            memo: String::new(),
            amount: if e.decrease.is_empty() {
                e.increase.clone()
            } else {
                e.decrease.clone()
            },
        };
        vec![first, SplitLine::default()]
    });
    p.split = Some(SplitEditor { lines, error: None });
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
    unvoid: bool,
    discard: bool,
    keep_editing: bool,
    open_split: bool,
    save_split: bool,
    toggle_fast: bool,
    add_receipt: bool,
    receipt: Option<crate::views::receipts::StripAction>,
}

const FAST_OFF_TIP: &str = "Fast entry is off. Turn it on to add several transactions in a \
row: Enter saves each one and a new blank one opens, without closing this window.";
const FAST_ON_TIP: &str =
    "Fast entry is on: Enter saves and starts the next transaction. Click to turn it off.";

/// The fast entry toggle: a winged foot, filled and in the selected style when on.
fn fast_entry_button(ui: &mut Ui, on: bool) -> egui::Response {
    crate::views::icons::row_toggle_button(
        ui,
        crate::views::icons::Icon::WingedFoot { filled: on },
        on,
        "Fast entry",
    )
    .on_hover_text(if on { FAST_ON_TIP } else { FAST_OFF_TIP })
}

/// The title bar: the heading on the left, a drawn × ("Close", acting like
/// Cancel) at the right. Returns whether the × was clicked.
fn title_bar(ui: &mut Ui, title: &str) -> bool {
    egui::Sides::new()
        .show(
            ui,
            |ui| {
                ui.heading(title);
            },
            |ui| {
                crate::views::icons::icon_button(
                    ui,
                    crate::views::icons::Icon::Close,
                    "Close",
                    "Close",
                    true,
                    None,
                    egui::Role::Button,
                )
                .clicked()
            },
        )
        .1
}

/// `+` / `-` move a focused, editable Date by a day (revision 20: read and
/// written in the chosen style). `-` is also a separator: it moves the date only
/// when the field holds a complete date.
fn date_keys(ui: &Ui, p: &mut Popup) {
    if !p.editable(Field::Date) || !ui.memory(|m| m.has_focus(popup_field_id(Field::Date))) {
        return;
    }
    let current = p.entry.date.trim().to_owned();
    let complete = fmt::normalise_date(&current).is_some_and(|d| d == current);
    let step = ui.ctx().input_mut(|i| {
        let mut step = 0;
        i.events.retain(|ev| match ev {
            egui::Event::Text(t) if t == "+" || t == "=" => {
                step += 1;
                false
            }
            egui::Event::Text(t) if t == "-" && complete => {
                step -= 1;
                false
            }
            _ => true,
        });
        step
    });
    if step != 0 {
        if let Some(d) = fmt::shift_date(&p.entry.date, step) {
            p.entry.date = d;
            p.entry.dirty = true;
        }
    }
}

/// Draw the pop-up (when open) and carry out its buttons.
pub(super) fn show(app: &mut App, ui: &mut Ui, header: &Value) {
    let Some(mut p) = app.register.popup.take() else {
        return;
    };
    let fast = app.config.fast_entry;
    let (first_title, second_title, first_inc) = titles(header);
    let (first, second) = if first_inc {
        (Field::Increase, Field::Decrease)
    } else {
        (Field::Decrease, Field::Increase)
    };
    let lists_open = !p.entry.payee_sugg.is_empty() || !p.entry.cat_sugg.is_empty();
    let splitting = p.split.is_some();
    let (toggle_fast, ctrl_enter, esc) = ui.ctx().input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F),
            !splitting && i.consume_key(Modifiers::COMMAND, Key::Enter),
            i.key_pressed(Key::Escape),
        )
    });
    let mut act = Actions {
        save: ctrl_enter && !p.voided,
        cancel: esc && !lists_open,
        toggle_fast,
        ..Actions::default()
    };
    date_keys(ui, &mut p);
    let focus = p.entry.focus.take();
    let mut rects: Vec<(Field, egui::Rect)> = Vec::new();
    let field_w = 320.0;
    let max_h = crate::layout::remaining(ui.ctx().content_rect().height(), 180.0, 200.0);
    let (title, prefix) = match p.mode {
        Mode::New => ("New transaction", "New"),
        Mode::Edit => ("Edit transaction", "Edit"),
    };
    // Receipts row (revision 28), while the expenses module is on.
    let receipts = receipt_items(app, ui.ctx(), &p);
    egui::Modal::new(Id::unique("edit-transaction")).show(ui.ctx(), |ui| {
        ui.set_width(480.0);
        if title_bar(ui, title) {
            act.cancel = true;
        }
        if p.reconciled() {
            ui.label("This transaction is reconciled. Its date and amounts can't be changed here.");
        }
        if p.voided {
            ui.label("This transaction is void. Unvoid it to change it.");
        }
        if p.added > 0 {
            ui.label(if p.added == 1 {
                "1 transaction added".to_owned()
            } else {
                format!("{} transactions added", p.added)
            });
        }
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
                                    let n = lines.len();
                                    ui.horizontal(|ui| {
                                        ui.label(format!("Split ({n})"));
                                        if p.splits_editable()
                                            && ui.button("Edit splits…").clicked()
                                        {
                                            act.open_split = true;
                                        }
                                    });
                                    ui.end_row();
                                    continue;
                                }
                            }
                            let editable = p.editable(f);
                            let id = popup_field_id(f);
                            let name = format!("{prefix} {}", label.to_lowercase());
                            let resp = if f == Field::Date {
                                let resp = ui
                                    .add_enabled_ui(editable, |ui| {
                                        widgets::date_edit_with(
                                            ui,
                                            &mut p.entry.date,
                                            field_w,
                                            Some(id),
                                            false,
                                            |e| e,
                                        )
                                    })
                                    .inner;
                                resp.accessible_name(name)
                            } else {
                                let text = super::entry_text(&mut p.entry, f);
                                let edit = if f == Field::Memo {
                                    egui::TextEdit::multiline(text).desired_rows(3)
                                } else {
                                    egui::TextEdit::singleline(text)
                                };
                                let mut edit = edit.id(id);
                                if matches!(f, Field::Decrease | Field::Increase) {
                                    edit = edit.font(egui::TextStyle::Monospace);
                                }
                                ui.add_enabled(editable, edit.desired_width(field_w))
                                    .accessible_name(name)
                            };
                            if focus == Some(f) && editable {
                                resp.request_focus();
                            }
                            if resp.has_focus() {
                                p.entry.last_focus = Some(f);
                                // The first focus selects the starting field's text;
                                // Date and amounts are selected whenever reached, so
                                // typing replaces them.
                                let reached = resp.gained_focus()
                                    && matches!(f, Field::Date | Field::Decrease | Field::Increase);
                                if p.select == Some(f) || reached {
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
                            if f != Field::Memo && !p.voided {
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
                        if p.lines.is_none() {
                            // The pickers add their own grid rows (no wrapping
                            // scope); a voided row keeps its tags.
                            let before = p.tags.clone();
                            if crate::views::tags::rows(ui, &p.tags_on, &mut p.tags, prefix) {
                                if p.voided {
                                    p.tags = before;
                                } else {
                                    p.entry.dirty = true;
                                }
                            }
                        }
                        ui.label("Status");
                        ui.horizontal(|ui| status_control(ui, &mut p));
                        ui.end_row();
                        if let Some(items) = &receipts {
                            ui.label("Receipts");
                            ui.vertical(|ui| {
                                act.receipt = crate::views::receipts::strip(ui, items, !p.voided);
                                if !p.voided && ui.button("Add receipt…").clicked() {
                                    act.add_receipt = true;
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
        if p.entry.error_field.is_none() {
            if let Some(err) = p.entry.error.clone() {
                widgets::error_text(ui, &err).on_hover_text("Edit error");
            }
        }
        confirmations(ui, &mut p, &mut act);
        ui.separator();
        buttons(ui, &mut p, &mut act, fast);
    });
    let mut e = std::mem::take(&mut p.entry);
    suggestions(app, &mut e, ui, &rects, egui::Order::Tooltip);
    p.entry = e;
    split_editor(ui, header, &mut p, &mut act);
    finish(app, header, p, &act);
}

/// Uncleared / Cleared, plus Reconciled shown (not selectable) for a reconciled
/// row; nothing changes on a voided one.
fn status_control(ui: &mut Ui, p: &mut Popup) {
    let fixed = p.voided || p.reconciled();
    for (status, label) in [
        (Status::Uncleared, "Uncleared"),
        (Status::Cleared, "Cleared"),
    ] {
        let radio = egui::RadioButton::new(p.status == status, label);
        if ui.add_enabled(!fixed, radio).clicked() {
            p.status = status;
        }
    }
    if p.reconciled() {
        ui.add_enabled(false, egui::RadioButton::new(true, "Reconciled"));
    }
}

/// The delete and discard questions, shown inside the pop-up.
fn confirmations(ui: &mut Ui, p: &mut Popup, act: &mut Actions) {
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
    if p.confirm_discard {
        ui.separator();
        ui.label("Discard this transaction?");
        ui.horizontal(|ui| {
            if ui.button("Discard").clicked() {
                act.discard = true;
            }
            if ui.button("Keep editing").clicked() {
                act.keep_editing = true;
            }
        });
    }
}

/// The bottom row: Save and Cancel on the right (Close for a voided row) with the
/// fast entry toggle immediately left of Save (of Close for a voided row); on the
/// left Split… for a two-split transaction (after the fields in the Tab order),
/// and Delete… and Void (or Unvoid) when editing.
fn buttons(ui: &mut Ui, p: &mut Popup, act: &mut Actions, fast: bool) {
    ui.horizontal(|ui| {
        if p.lines.is_none()
            && p.splits_editable()
            && ui
                .button("Split…")
                .on_hover_text("Split this transaction")
                .clicked()
        {
            act.open_split = true;
        }
        if p.mode == Mode::Edit {
            if p.voided {
                if ui.button("Unvoid").clicked() {
                    act.unvoid = true;
                }
            } else {
                // Asked inside the pop-up first.
                if !p.reconciled() && ui.button("Delete…").clicked() {
                    p.confirm_delete = true;
                }
                if ui.button("Void").clicked() {
                    act.void = true;
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if p.voided {
                if ui.button("Close").clicked() {
                    act.cancel = true;
                }
            } else {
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
            }
            if fast_entry_button(ui, fast).clicked() {
                act.toggle_fast = true;
            }
        });
    });
}

/// The split editor (a modal over the pop-up): lines of category, memo and
/// amount; "Save split" is enabled only when nothing is left to assign, and saves
/// the transaction with all its splits.
fn split_editor(ui: &mut Ui, header: &Value, p: &mut Popup, act: &mut Actions) {
    let Some(mut ed) = p.split.take() else {
        return;
    };
    let total = entry_amount(&p.entry).ok().flatten().map(|d| d.abs());
    let mut sum = Decimal::ZERO;
    let mut bad = false;
    for l in &ed.lines {
        match fmt::parse_entry(&l.amount) {
            Ok(Some(a)) => sum += a,
            Ok(None) => {}
            Err(_) => bad = true,
        }
    }
    let left = total.map(|t| t - sum);
    let left_text = left.map_or_else(
        || "enter the total first".into(),
        |l| mc_core::currency::format_amount(l, Some(scale(header))),
    );
    let balanced = !bad && left.is_some_and(|l| l.is_zero());
    let (first_title, second_title, first_inc) = titles(header);
    let mut keep = true;
    egui::Modal::new(Id::unique("split-editor")).show(ui.ctx(), |ui| {
        // The × is the split editor's Cancel.
        if title_bar(ui, "Split transaction") {
            keep = false;
        }
        ui.horizontal(|ui| {
            let e = &mut p.entry;
            let (a, b) = if first_inc {
                (&mut e.increase, &mut e.decrease)
            } else {
                (&mut e.decrease, &mut e.increase)
            };
            widgets::field(ui, first_title, a, 90.0);
            widgets::field(ui, second_title, b, 90.0);
        });
        for (i, l) in ed.lines.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                widgets::field(
                    ui,
                    &format!("Line {} category", i + 1),
                    &mut l.category,
                    180.0,
                );
                widgets::field(ui, &format!("Line {} memo", i + 1), &mut l.memo, 140.0);
                widgets::field(ui, &format!("Line {} amount", i + 1), &mut l.amount, 90.0);
            });
        }
        if ui.button("Add line").clicked() {
            ed.lines.push(SplitLine::default());
        }
        ui.label(format!("Left to assign {left_text}"));
        if let Some(err) = &ed.error {
            widgets::error_text(ui, err);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(balanced, crate::theme::primary("Save split"))
                .clicked()
            {
                act.save_split = true;
            }
            if ui
                .button("Cancel")
                .accessible_name("Cancel split")
                .clicked()
            {
                keep = false;
            }
        });
    });
    // Esc closes the split editor only, back to the pop-up.
    if act.cancel {
        act.cancel = false;
        keep = false;
    }
    // Keys typed in the split editor do not save the pop-up behind it.
    act.save = false;
    if keep {
        p.split = Some(ed);
    } else {
        act.save_split = false;
    }
}

/// The receipts the pop-up shows (`None` while the expenses module is off): the
/// transaction's own and those added before its first save.
fn receipt_items(
    app: &mut App,
    ctx: &egui::Context,
    p: &Popup,
) -> Option<Vec<(Value, Option<egui::TextureHandle>)>> {
    if !crate::views::sales::module_on(app, "expenses") {
        return None;
    }
    let mut list: Vec<Value> = match &p.entry.editing {
        Some(t) => app
            .backend
            .invoke("receipt.list", json!({"transaction": t}))
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default(),
        None => Vec::new(),
    };
    if !p.receipts_pending.is_empty() {
        list.extend(
            crate::views::expenses::inbox(app)
                .into_iter()
                .filter(|r| p.receipts_pending.iter().any(|x| x == r.str("id"))),
        );
    }
    Some(
        list.into_iter()
            .map(|r| {
                let tex = crate::views::receipts::thumbnail(app, ctx, r.str("id"));
                (r, tex)
            })
            .collect(),
    )
}

fn finish(app: &mut App, header: &Value, mut p: Popup, act: &Actions) {
    if act.toggle_fast {
        app.config.fast_entry = !app.config.fast_entry;
        app.emit(AppEvent::ConfigChanged);
    }
    if act.add_receipt {
        app.emit(AppEvent::ChooseReceiptFiles {
            target: crate::views::ReceiptTarget::TransactionPopup,
        });
    }
    match &act.receipt {
        Some(crate::views::receipts::StripAction::View(r)) => crate::views::receipts::view(app, r),
        Some(crate::views::receipts::StripAction::Remove(id)) => {
            let pending = p.receipts_pending.iter().any(|x| x == id);
            let cmd = if pending {
                "receipt.delete"
            } else {
                "receipt.unlink"
            };
            match app.run(cmd, json!({"receipt": id})) {
                Ok(_) => {
                    p.receipts_pending.retain(|x| x != id);
                    crate::views::receipts::forget(app, id);
                }
                Err(e) => p.entry.error = Some(e.display()),
            }
        }
        None => {}
    }
    if act.open_split {
        start_split(&mut p);
    }
    if act.keep_editing {
        p.confirm_discard = false;
    }
    let txn = p.entry.editing.clone().unwrap_or_default();
    let split_lines = if act.save_split {
        p.split.as_ref().map(|s| s.lines.clone())
    } else {
        None
    };
    let saving = !p.voided && (act.save_split || (act.save && p.split.is_none()));
    let result = if act.delete {
        Some(run(app, "txn.delete", json!({"id": txn})))
    } else if act.void {
        Some(run(app, "txn.void", json!({"id": txn})))
    } else if act.unvoid {
        Some(run(app, "txn.unvoid", json!({"id": txn})))
    } else if saving {
        let lines = split_lines.as_deref().or(p.lines.as_deref());
        Some(save(app, header, &p, lines))
    } else {
        None
    };
    let close = match result {
        Some(Ok(())) if saving => {
            let iso = fmt::date_arg(&p.entry.date).unwrap_or_else(|_| app.today());
            app.register.last_date = Some(iso.clone());
            if app.config.fast_entry {
                // Fast entry: the next new transaction, dated like this one.
                let added = p.added + usize::from(p.mode == Mode::New);
                p = new_form(&iso, p.tags_on.clone(), added);
                false
            } else {
                true
            }
        }
        Some(Ok(())) => true,
        Some(Err((msg, field))) => {
            match p.split.as_mut() {
                Some(ed) if act.save_split => ed.error = Some(msg),
                _ => {
                    p.entry.error = Some(msg);
                    p.entry.error_field = field;
                }
            }
            false
        }
        None if act.discard => true,
        None if act.cancel => cancel(app, &mut p),
        None => false,
    };
    if close {
        if let Some(row) = p.row {
            app.register.selected = (!act.delete).then_some(row);
        }
        app.blur = true;
    } else {
        app.register.popup = Some(p);
    }
}

/// Esc or Cancel: close an open question first; a partly filled new transaction
/// in fast entry asks "Discard this transaction?" (Esc again discards).
fn cancel(app: &App, p: &mut Popup) -> bool {
    if p.confirm_delete {
        p.confirm_delete = false;
        return false;
    }
    if p.confirm_discard {
        return true;
    }
    if p.mode == Mode::New && app.config.fast_entry && p.partly_filled() {
        p.confirm_discard = true;
        return false;
    }
    true
}

/// Run a command; an error comes back in words, with the field it concerns.
fn run(app: &mut App, cmd: &str, args: Value) -> Result<(), super::FieldError> {
    run_value(app, cmd, args).map(|_| ())
}

fn run_value(app: &mut App, cmd: &str, args: Value) -> Result<Value, super::FieldError> {
    app.run(cmd, args).map_err(|e| {
        let msg = e.display();
        let field = error_field(&msg);
        (msg, field)
    })
}

/// Save with `txn.create` / `txn.update` (with `lines`, the other side is those
/// lines), then bring this account's split to the Status asked for.
fn save(
    app: &mut App,
    header: &Value,
    p: &Popup,
    lines: Option<&[SplitLine]>,
) -> Result<(), super::FieldError> {
    let (cmd, mut args) = txn_args(header, &p.entry, lines)?;
    if lines.is_none() && p.tags_on.any() {
        if let Some(m) = crate::views::tags::missing(&p.tags_on, &p.tags) {
            return Err((m, None));
        }
        // The category split is the second one.
        if let Some(split) = args.get_mut("splits").and_then(|s| s.get_mut(1)) {
            p.tags.apply(split, &p.tags_on);
        }
    }
    let out = run_value(app, cmd, args)?;
    let id = p
        .entry
        .editing
        .clone()
        .unwrap_or_else(|| out.str("id").to_owned());
    // Receipts added before the first save go onto the new transaction.
    for r in &p.receipts_pending {
        run(
            app,
            "receipt.link",
            json!({"receipt": r, "transaction": id}),
        )?;
    }
    let wanted = match p.status {
        Status::Uncleared => "n",
        Status::Cleared => "c",
        Status::Reconciled => return Ok(()),
    };
    let account = header.at("account").str("id").to_owned();
    let mine = app.read("txn.get", json!({"id": id})).and_then(|t| {
        t.list("splits")
            .iter()
            .position(|s| s.str("account") == account)
            .map(|i| {
                (
                    i,
                    t.list("splits")
                        .get(i)
                        .map(|s| s.str("reconcile").to_owned()),
                )
            })
    });
    if let Some((idx, state)) = mine {
        if state.as_deref() != Some(wanted) {
            run(
                app,
                "txn.set_reconcile",
                json!({"splits": [{"id": id, "split": idx, "state": wanted}]}),
            )?;
        }
    }
    Ok(())
}
