//! Small shared widgets and helpers.

use egui::{Align, Color32, Layout, RichText, Sense, Ui};
use serde_json::Value;

use crate::fmt;
use crate::theme;

/// Set a key on a JSON object (no-op on anything else).
pub(crate) fn set(v: &mut Value, key: &str, value: Value) {
    if let Some(o) = v.as_object_mut() {
        o.insert(key.to_owned(), value);
    }
}

/// Panic-free access into command results.
pub(crate) trait Json {
    fn at(&self, key: &str) -> &Value;
    fn str(&self, key: &str) -> &str;
    fn list(&self, key: &str) -> &[Value];
}

static NULL: Value = Value::Null;

impl Json for Value {
    fn at(&self, key: &str) -> &Value {
        self.get(key).unwrap_or(&NULL)
    }
    fn str(&self, key: &str) -> &str {
        self.get(key).and_then(Value::as_str).unwrap_or("")
    }
    fn list(&self, key: &str) -> &[Value] {
        self.get(key)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
}

/// A labelled single-line text field whose accessible name is `name`.
pub(crate) fn field(ui: &mut Ui, name: &str, text: &mut String, width: f32) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .hint_text(name),
    )
    .accessible_name(name)
}

/// A label for a form row followed by its field.
pub(crate) fn form_row(ui: &mut Ui, name: &str, text: &mut String) -> egui::Response {
    ui.horizontal(|ui| {
        let l = ui.label(name);
        ui.add(egui::TextEdit::singleline(text).desired_width(220.0))
            .labelled_by(l.id)
    })
    .inner
}

/// The rich text for an amount: monospaced, thousands separators, decreases in
/// muted red (the sign is always shown too); voided amounts struck through.
fn amount_text(ui: &Ui, text: &str, voided: bool) -> RichText {
    let mut rich = RichText::new(fmt::group(text)).monospace();
    if voided {
        rich = rich.strikethrough().color(muted(ui));
    } else if fmt::is_negative(text) {
        rich = rich.color(theme::decrease_color(ui.visuals().dark_mode));
    }
    rich
}

/// A right-aligned amount in its own right-to-left area.
pub(crate) fn amount(ui: &mut Ui, text: &str) -> egui::Response {
    let rich = amount_text(ui, text, false);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(rich))
        .inner
}

/// An amount label for a cell that already lays out right to left.
pub(crate) fn amount_label(ui: &mut Ui, text: &str, voided: bool) -> egui::Response {
    let rich = amount_text(ui, text, voided);
    ui.add(egui::Label::new(rich).truncate().selectable(false))
}

/// An unsigned amount in a direction column (Spent, Charge, …): no colour,
/// struck through and muted when voided.
pub(crate) fn plain_amount_label(ui: &mut Ui, text: &str, voided: bool) -> egui::Response {
    let mut rich = RichText::new(fmt::group(text)).monospace();
    if voided {
        rich = rich.strikethrough().color(muted(ui));
    }
    ui.add(egui::Label::new(rich).truncate().selectable(false))
}

/// The reconcile status mark: empty, half-filled or filled circle, with an
/// accessible label.
pub(crate) fn status_mark(ui: &mut Ui, state: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
    let color = ui.visuals().text_color();
    let stroke = egui::Stroke::new(1.5, color);
    let c = rect.center();
    let p = ui.painter();
    match state {
        "r" => {
            p.circle_filled(c, 5.0, color);
        }
        "c" => {
            p.circle_stroke(c, 5.0, stroke);
            let half = egui::Rect::from_min_max(rect.left_top(), egui::pos2(c.x, rect.bottom()));
            p.with_clip_rect(half).circle_filled(c, 5.0, color);
        }
        _ => {
            p.circle_stroke(c, 5.0, stroke);
        }
    }
    let label = status_word(state);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label));
    resp
}

/// A small clock marking a scheduled (not yet entered) row.
pub(crate) fn clock_mark(ui: &mut Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
    let color = muted(ui);
    let stroke = egui::Stroke::new(1.3, color);
    let c = rect.center();
    let p = ui.painter();
    p.circle_stroke(c, 6.0, stroke);
    p.line_segment([c, c + egui::vec2(0.0, -4.0)], stroke);
    p.line_segment([c, c + egui::vec2(3.0, 0.0)], stroke);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "scheduled"));
    resp
}

pub(crate) fn status_word(state: &str) -> &'static str {
    match state {
        "r" => "reconciled",
        "c" => "cleared",
        _ => "uncleared",
    }
}

/// An invisible accessibility note: a summary for screen readers (and tests) where
/// the visible layout spreads the information over several widgets.
pub(crate) fn a11y_note(ui: &mut Ui, text: &str) {
    let (_, resp) = ui.allocate_exact_size(egui::vec2(0.0, 0.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, text));
}

/// A short error line in muted red.
pub(crate) fn error_text(ui: &mut Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(text).color(theme::decrease_color(ui.visuals().dark_mode)))
}

/// A chip (rounded tag) at the normal text size with a subtle background, one
/// colour per kind.
pub(crate) fn chip(ui: &mut Ui, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (light_bg, dark_bg) = match text {
        "New" => (
            Color32::from_rgb(0xD9, 0xEE, 0xEC),
            Color32::from_rgb(0x1F, 0x3F, 0x3D),
        ),
        "Matches existing" => (
            Color32::from_rgb(0xDF, 0xE7, 0xF4),
            Color32::from_rgb(0x26, 0x33, 0x48),
        ),
        "Already imported" => (
            Color32::from_rgb(0xE6, 0xE3, 0xDE),
            Color32::from_rgb(0x3A, 0x37, 0x33),
        ),
        "Bank correction" | "Date corrected" => (
            Color32::from_rgb(0xEE, 0xE2, 0xF2),
            Color32::from_rgb(0x3D, 0x2C, 0x45),
        ),
        "Needs review" => (
            Color32::from_rgb(0xF7, 0xE6, 0xCC),
            Color32::from_rgb(0x4A, 0x37, 0x1C),
        ),
        _ => (
            Color32::from_rgb(0xEC, 0xE9, 0xE4),
            Color32::from_rgb(0x30, 0x2D, 0x2A),
        ),
    };
    egui::Frame::new()
        .fill(if dark { dark_bg } else { light_bg })
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| ui.add(egui::Label::new(text).truncate()))
        .inner
}

/// Secondary text (descriptions, sub-lines): muted colour, still at least 12 points.
pub(crate) fn secondary(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(muted(ui))
}

/// Muted text colour (for voided rows and hints).
pub(crate) fn muted(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

/// A table header row: each column's title in bold, aligned like its cells.
pub(crate) fn header_row(ui: &mut Ui, cols: &[crate::layout::Col], spans: &[(f32, f32)]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::hover());
    for (c, span) in cols.iter().zip(spans) {
        crate::layout::put(ui, crate::layout::cell(rect, *span), c.align, |ui| {
            ui.add(egui::Label::new(RichText::new(c.title).strong()).truncate())
        });
    }
}

/// Allocate one table row of height `h` across the full width.
pub(crate) fn row_rect(ui: &mut Ui, h: f32, sense: Sense) -> (egui::Rect, egui::Response) {
    ui.allocate_exact_size(egui::vec2(ui.available_width(), h), sense)
}

/// A truncating text cell; the full text is the tooltip.
pub(crate) fn text_cell(
    ui: &mut Ui,
    rect: egui::Rect,
    align: crate::layout::Align,
    text: impl Into<RichText>,
    full: &str,
) -> egui::Response {
    let text: RichText = text.into();
    // Not selectable: a click on a cell belongs to its row.
    let resp = crate::layout::put(ui, rect, align, |ui| {
        ui.add(egui::Label::new(text).truncate().selectable(false))
    });
    if full.is_empty() {
        resp
    } else {
        resp.on_hover_text(full)
    }
}

/// The cell rect of column `k` in a row.
pub(crate) fn cell_of(row: egui::Rect, spans: &[(f32, f32)], k: usize) -> egui::Rect {
    crate::layout::cell(row, spans.get(k).copied().unwrap_or((0.0, 0.0)))
}

/// The "cleaned" marker of an import row whose text was cleaned (input-safety.md R3),
/// with what was removed as its tooltip. Nothing is drawn when `notes` is empty.
pub(crate) fn cleaned_marker(ui: &mut Ui, notes: &[Value]) {
    let lines: Vec<&str> = notes.iter().filter_map(Value::as_str).collect();
    if lines.is_empty() {
        return;
    }
    ui.add(egui::Label::new(RichText::new("cleaned").small().color(muted(ui))).selectable(false))
        .on_hover_text(lines.join("\n"));
}

/// A form label drawn without its own accessibility node: the field next to it carries
/// the same name, so screen readers (and tests) find one node per field.
pub(crate) fn form_label(ui: &mut Ui, text: &str) {
    let color = ui.visuals().text_color();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// The temp-data key holding the guide painted in the focused date field.
pub(crate) const GUIDE_KEY: &str = "mk-date-guide";

/// Where the last painted date-format guide is kept (tests read it; it is never part of
/// a field's value).
pub(crate) fn guide_id(field: egui::Id) -> egui::Id {
    field.with("date-guide")
}

/// A date field (revision 20): reads and shows dates in the chosen style. Empty, it
/// shows the pattern as a greyed placeholder; while typing, the rest of the pattern is
/// painted greyed after the typed text as long as the text fits the pattern and the
/// guide fits the field. On losing focus a valid entry is rewritten in the chosen
/// style, and an invalid one shows "Enter the date as …" under the field.
pub(crate) fn date_edit(
    ui: &mut Ui,
    text: &mut String,
    width: f32,
    id: Option<egui::Id>,
) -> egui::Response {
    date_edit_with(ui, text, width, id, true, |e| e)
}

/// [`date_edit`] with extra settings on the text edit (font, colour). With
/// `own_error` false the caller shows the refusal itself (the register's entry row).
pub(crate) fn date_edit_with(
    ui: &mut Ui,
    text: &mut String,
    width: f32,
    id: Option<egui::Id>,
    own_error: bool,
    tweak: impl FnOnce(egui::TextEdit<'_>) -> egui::TextEdit<'_>,
) -> egui::Response {
    let style = fmt::date_style();
    let mut edit = egui::TextEdit::singleline(text)
        .desired_width(width)
        .hint_text(style.pattern());
    if let Some(id) = id {
        edit = edit.id(id);
    }
    let out = tweak(edit).show(ui);
    let resp = out.response.response;
    let typed = text.as_str();
    let guide = (!typed.is_empty() && resp.has_focus())
        .then(|| style.guide(typed))
        .flatten()
        .filter(|g| !g.is_empty());
    let mut shown = String::new();
    if let Some(rest) = guide {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let color = muted(ui);
        let galley = ui.painter().layout_no_wrap(rest.to_owned(), font, color);
        let pos = out.galley_pos + egui::vec2(out.galley.size().x, 0.0);
        // Inside the field's text area (the edit's default margin is 4 points).
        let area = resp.rect.shrink2(egui::vec2(4.0, 0.0));
        if egui::Rect::from_min_size(pos, galley.size()).max.x <= area.max.x {
            ui.painter().with_clip_rect(area).galley(pos, galley, color);
            rest.clone_into(&mut shown);
        }
    }
    let gid = guide_id(resp.id);
    if resp.has_focus() {
        // The focused field's guide, under a fixed key (tests read it).
        let last = egui::Id::unique(GUIDE_KEY);
        let s = shown.clone();
        ui.data_mut(|d| d.insert_temp(last, s));
    }
    ui.data_mut(|d| d.insert_temp(gid, shown));
    let description = format!("Date, format {}", style.pattern());
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_description(description);
    });
    let err_id = resp.id.with("date-error");
    if resp.lost_focus() {
        match fmt::read_date(text) {
            Ok(Some(d)) => {
                *text = style.format(d);
                ui.data_mut(|m| m.remove_temp::<bool>(err_id));
            }
            Ok(None) => {
                ui.data_mut(|m| m.remove_temp::<bool>(err_id));
            }
            Err(_) => {
                ui.data_mut(|m| m.insert_temp(err_id, true));
            }
        }
    } else if resp.changed() {
        ui.data_mut(|m| m.remove_temp::<bool>(err_id));
    }
    if own_error && ui.data(|m| m.get_temp::<bool>(err_id)).unwrap_or(false) {
        error_text(ui, &style.error());
    }
    resp
}

/// A labelled date field whose accessible name is `name` (the date counterpart of
/// [`field`]).
pub(crate) fn date_field(ui: &mut Ui, name: &str, text: &mut String, width: f32) -> egui::Response {
    date_edit(ui, text, width, None).accessible_name(name)
}

/// Width for a date column or field: the longest value the chosen style can produce
/// (e.g. "September 30, 2026"), and for a field also its pattern (the placeholder), at
/// the current text size, plus `extra` for padding (revision 20: no clipping at any
/// text size).
pub(crate) fn date_width_with(ui: &Ui, extra: f32, with_pattern: bool) -> f32 {
    let style = fmt::date_style();
    let mut texts = Vec::new();
    if with_pattern {
        texts.push(style.pattern().to_owned());
    }
    for (m, d) in [(9, 30), (12, 28), (5, 31), (8, 30)] {
        if let Ok(date) = mk_core::Date::from_ymd(2028, m, d) {
            texts.push(style.format(date));
        }
    }
    texts
        .iter()
        .map(|t| crate::layout::text_width(ui, t, extra))
        .fold(0.0, f32::max)
}

/// Width of a date entry field (text plus the field's margins).
pub(crate) fn date_width(ui: &Ui) -> f32 {
    date_width_with(ui, 16.0, true)
}

/// Widen a table's date columns ("Date", "Price date", "Due") to fit the longest date
/// in the chosen style (revision 20).
pub(crate) fn fit_date_cols(ui: &Ui, cols: &mut [crate::layout::Col]) {
    let w = date_width_with(ui, 8.0, false);
    for c in cols
        .iter_mut()
        .filter(|c| matches!(c.title, "Date" | "Price date" | "Due" | "Next due"))
    {
        c.min = c.min.max(w);
    }
}
