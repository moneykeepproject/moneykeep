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

/// A right-aligned monospaced amount with thousands separators; negative amounts
/// (which lower a displayed balance) in muted red. The sign is always shown.
pub(crate) fn amount(ui: &mut Ui, text: &str) -> egui::Response {
    let shown = fmt::group(text);
    let mut rich = RichText::new(shown).monospace();
    if fmt::is_negative(text) {
        rich = rich.color(theme::decrease_color(ui.visuals().dark_mode));
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(rich))
        .inner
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

/// A small chip (rounded tag) with text.
pub(crate) fn chip(ui: &mut Ui, text: &str) -> egui::Response {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| ui.label(RichText::new(text).small()))
        .inner
}

/// Muted text colour (for voided rows and hints).
pub(crate) fn muted(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}
