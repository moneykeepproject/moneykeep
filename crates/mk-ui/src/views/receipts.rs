//! Receipts in the UI (app-desktop.md revision 28): thumbnail strips, the large
//! viewer with zoom and rotate-for-viewing, adding files (dialog or drag and drop)
//! with the duplicate question, and PDFs opened in the system viewer after a
//! confirmation naming the file. Every change goes through `receipt.*` commands.
#![allow(clippy::float_arithmetic)] // screen geometry only

use std::collections::HashMap;

use base64::Engine;
use egui::{Id, Ui};
use serde_json::{Value, json};

use super::widgets::Json;
use super::{App, AppEvent};

/// Where files chosen in a dialog or dropped go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptTarget {
    /// The Expenses screen's inbox.
    Inbox,
    /// The open expense pop-up.
    ExpenseForm,
    /// The open transaction pop-up of the register.
    TransactionPopup,
}

/// A file the app read for a receipt; `bytes` is the refusal text when it could not
/// (or should not) be read.
#[derive(Debug, Clone, PartialEq)]
pub struct PickedFile {
    pub name: String,
    pub bytes: Result<Vec<u8>, String>,
}

/// Largest receipt file the app reads (larger ones are refused before reading).
pub const MAX_RECEIPT_BYTES: u64 = 10 * 1024 * 1024;
/// The refusal for a larger file (the command's own words).
pub const TOO_BIG: &str = "Receipts can be at most 10 MB.";

/// Thumbnail edge in points.
const TILE: f32 = 64.0;
/// Longer side of the picture the viewer shows.
const VIEW_SIDE: u32 = 1600;

#[derive(Debug, Clone)]
pub(crate) struct Viewer {
    pub id: String,
    pub file_name: String,
    /// Percent of the fitted size.
    pub zoom: u32,
    /// Quarter turns clockwise, for viewing only.
    pub quarter: u8,
}

#[derive(Debug, Clone)]
pub(crate) struct Pending {
    target: ReceiptTarget,
    name: String,
    bytes: Vec<u8>,
    message: String,
    rest: Vec<PickedFile>,
}

#[derive(Default)]
pub(crate) struct ReceiptsState {
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    large: Option<(String, Option<egui::TextureHandle>)>,
    pub viewer: Option<Viewer>,
    /// "Open <file> in your PDF viewer?": receipt id and file name.
    pub confirm_pdf: Option<(String, String)>,
    pub dup: Option<Pending>,
}

impl std::fmt::Debug for ReceiptsState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReceiptsState")
            .field("thumbs", &self.thumbs.len())
            .finish()
    }
}

/// A receipt's 256-pixel thumbnail as a texture (cached; `None` for PDFs).
pub(crate) fn thumbnail(
    app: &mut App,
    ctx: &egui::Context,
    id: &str,
) -> Option<egui::TextureHandle> {
    if let Some(t) = app.receipts.thumbs.get(id) {
        return t.clone();
    }
    let tex = app
        .backend
        .invoke("receipt.thumbnail", json!({"receipt": id}))
        .ok()
        .and_then(|v| {
            v.get("png_base64")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .and_then(|png| super::recent::png_texture(ctx, &format!("receipt-{id}"), &png));
    app.receipts.thumbs.insert(id.to_owned(), tex.clone());
    tex
}

/// What the user did in a strip.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StripAction {
    View(Value),
    Remove(String),
}

/// Thumbnails of `items` (receipt records with their textures) in a row; each opens
/// the viewer, and has View and (when `removable`) Remove below it.
pub(crate) fn strip(
    ui: &mut Ui,
    items: &[(Value, Option<egui::TextureHandle>)],
    removable: bool,
) -> Option<StripAction> {
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        for (n, (r, tex)) in items.iter().enumerate() {
            ui.vertical(|ui| {
                let name = r.str("file_name").to_owned();
                if tile(ui, r, tex.as_ref(), &name).clicked() {
                    act = Some(StripAction::View(r.clone()));
                }
                ui.horizontal(|ui| {
                    if ui
                        .small_button("View")
                        .accessible_name(format!("View receipt {}", n + 1))
                        .clicked()
                    {
                        act = Some(StripAction::View(r.clone()));
                    }
                    if removable
                        && ui
                            .small_button("Remove")
                            .accessible_name(format!("Remove receipt {}", n + 1))
                            .clicked()
                    {
                        act = Some(StripAction::Remove(r.str("id").to_owned()));
                    }
                });
            });
        }
    });
    act
}

/// One thumbnail tile: the picture fitted in a square, or "PDF".
pub(crate) fn tile(
    ui: &mut Ui,
    r: &Value,
    tex: Option<&egui::TextureHandle>,
    name: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(TILE, TILE), egui::Sense::click());
    let label = match tex {
        Some(_) => format!("Receipt thumbnail {name}"),
        None if r.str("kind") == "pdf" => format!("PDF receipt {name}"),
        None => format!("Receipt {name}"),
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let visuals = ui.visuals();
    ui.painter()
        .rect_filled(rect, 4.0, visuals.extreme_bg_color);
    ui.painter().rect_stroke(
        rect,
        4.0,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    match tex {
        Some(t) => {
            let size = t.size_vec2();
            let scale = ((TILE - 4.0) / size.x.max(1.0)).min((TILE - 4.0) / size.y.max(1.0));
            let draw = egui::Rect::from_center_size(rect.center(), size * scale);
            egui::Image::new(t).paint_at(ui, draw);
        }
        None => {
            let text = if r.str("kind") == "pdf" { "PDF" } else { "?" };
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::TextStyle::Button.resolve(ui.style()),
                visuals.text_color(),
            );
        }
    }
    resp.on_hover_text(name)
}

/// Open a receipt: pictures in the viewer, PDFs after a confirmation.
pub(crate) fn view(app: &mut App, r: &Value) {
    let id = r.str("id").to_owned();
    let name = r.str("file_name").to_owned();
    if r.str("kind") == "pdf" {
        app.receipts.confirm_pdf = Some((id, name));
    } else {
        app.receipts.viewer = Some(Viewer {
            id,
            file_name: name,
            zoom: 100,
            quarter: 0,
        });
    }
}

/// The arguments that attach a new receipt to `target` straight away, or `None`
/// when the target has nothing saved yet (the receipt waits in the inbox and is
/// attached when the form is saved).
fn target_args(app: &App, target: ReceiptTarget) -> Option<Value> {
    match target {
        ReceiptTarget::Inbox => Some(json!({})),
        ReceiptTarget::ExpenseForm => app
            .expenses
            .form
            .as_ref()
            .and_then(|f| f.id.clone())
            .map(|id| json!({"expense": id})),
        ReceiptTarget::TransactionPopup => app
            .register
            .popup
            .as_ref()
            .and_then(|p| p.entry.editing.clone())
            .map(|t| json!({"transaction": t})),
    }
}

/// Remember a receipt added for a form that is not saved yet.
fn keep_pending(app: &mut App, target: ReceiptTarget, id: &str) {
    match target {
        ReceiptTarget::ExpenseForm => {
            if let Some(f) = app.expenses.form.as_mut() {
                f.pending.push(id.to_owned());
            }
        }
        ReceiptTarget::TransactionPopup => {
            if let Some(p) = app.register.popup.as_mut() {
                p.receipts_pending.push(id.to_owned());
            }
        }
        ReceiptTarget::Inbox => {}
    }
}

/// Add files as receipts to `target`, one by one; a duplicate stops to ask.
pub(crate) fn add_files(app: &mut App, target: ReceiptTarget, files: Vec<PickedFile>) {
    let mut queue = files.into_iter();
    let mut added = 0usize;
    while let Some(f) = queue.next() {
        let bytes = match f.bytes {
            Ok(b) => b,
            Err(msg) => {
                app.notify_error(&crate::UiError::new(
                    "invalid_args",
                    format!("{}: {msg}", f.name),
                ));
                continue;
            }
        };
        match add_one(app, target, &f.name, &bytes, false) {
            Ok(()) => added += 1,
            Err(e) if e.code == "duplicate_receipt" => {
                app.receipts.dup = Some(Pending {
                    target,
                    name: f.name,
                    bytes,
                    message: e.message,
                    rest: queue.collect(),
                });
                return;
            }
            Err(e) => {
                app.notify_error(&crate::UiError::new(
                    &e.code,
                    format!("{}: {}", f.name, e.message),
                ));
            }
        }
    }
    if added > 0 && target == ReceiptTarget::Inbox {
        let s = if added == 1 { "" } else { "s" };
        app.notify(format!("Added {added} receipt{s} to the inbox."));
    }
}

fn add_one(
    app: &mut App,
    target: ReceiptTarget,
    name: &str,
    bytes: &[u8],
    allow_duplicate: bool,
) -> Result<(), crate::UiError> {
    let attach = target_args(app, target);
    let mut args = attach.clone().unwrap_or_else(|| json!({}));
    if let Some(o) = args.as_object_mut() {
        o.insert(
            "content_base64".into(),
            json!(base64::engine::general_purpose::STANDARD.encode(bytes)),
        );
        o.insert("file_name".into(), json!(name));
        o.insert("source".into(), json!("desktop"));
        o.insert("allow_duplicate".into(), json!(allow_duplicate));
    }
    let r = app.run("receipt.add", args)?;
    if attach.is_none() {
        keep_pending(app, target, r.str("id"));
    }
    Ok(())
}

/// The viewer, the PDF confirmation and the duplicate question.
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    duplicate_dialog(app, ui);
    pdf_dialog(app, ui);
    viewer(app, ui);
}

fn duplicate_dialog(app: &mut App, ui: &mut Ui) {
    let Some(p) = app.receipts.dup.clone() else {
        return;
    };
    let mut choice = None;
    egui::Modal::new(Id::unique("receipt-duplicate")).show(ui.ctx(), |ui| {
        ui.heading("Receipt already added");
        ui.label(&p.message);
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Attach anyway")).clicked() {
                choice = Some(true);
            }
            if ui.button("Cancel").clicked() {
                choice = Some(false);
            }
        });
    });
    let Some(attach) = choice else {
        return;
    };
    app.receipts.dup = None;
    if attach {
        if let Err(e) = add_one(app, p.target, &p.name, &p.bytes, true) {
            app.notify_error(&e);
        }
    }
    if !p.rest.is_empty() {
        add_files(app, p.target, p.rest);
    }
}

fn pdf_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, name)) = app.receipts.confirm_pdf.clone() else {
        return;
    };
    let mut choice = None;
    egui::Modal::new(Id::unique("receipt-open-pdf")).show(ui.ctx(), |ui| {
        ui.heading("Open PDF receipt");
        ui.label(format!(
            "Open {name} in your PDF viewer? MoneyKeep never shows PDF files itself."
        ));
        // expenses.md revision 2: the viewer gets a decrypted copy on disk.
        ui.label("A temporary unencrypted copy will be opened.");
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Open")).clicked() {
                choice = Some(true);
            }
            if ui.button("Cancel").clicked() {
                choice = Some(false);
            }
        });
    });
    let Some(open) = choice else {
        return;
    };
    app.receipts.confirm_pdf = None;
    if !open {
        return;
    }
    let Some(v) = app.read("receipt.get", json!({"receipt": id})) else {
        return;
    };
    match base64::engine::general_purpose::STANDARD.decode(v.str("content_base64")) {
        Ok(data) => app.emit(AppEvent::OpenReceiptPdf {
            file_name: name,
            data,
        }),
        Err(_) => app.notify("This PDF can't be read."),
    }
}

fn large(app: &mut App, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
    if let Some((cached, t)) = &app.receipts.large {
        if cached == id {
            return t.clone();
        }
    }
    let tex = app
        .backend
        .invoke(
            "receipt.thumbnail",
            json!({"receipt": id, "max_side": VIEW_SIDE}),
        )
        .ok()
        .and_then(|v| {
            v.get("png_base64")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .and_then(|png| {
            super::recent::png_texture_max(ctx, &format!("receipt-large-{id}"), &png, VIEW_SIDE)
        });
    app.receipts.large = Some((id.to_owned(), tex.clone()));
    tex
}

fn viewer(app: &mut App, ui: &mut Ui) {
    let Some(mut v) = app.receipts.viewer.clone() else {
        return;
    };
    let tex = large(app, ui.ctx(), &v.id);
    let mut close = false;
    let screen = ui.ctx().content_rect();
    let max_w = (screen.width() - 120.0).max(200.0);
    let max_h = (screen.height() - 200.0).max(200.0);
    egui::Modal::new(Id::unique("receipt-viewer")).show(ui.ctx(), |ui| {
        ui.set_max_width(max_w);
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.heading(format!("Receipt: {}", v.file_name));
            },
            |ui| {
                if super::icons::icon_button(
                    ui,
                    super::icons::Icon::Close,
                    "Close",
                    "Close",
                    true,
                    None,
                    egui::Role::Button,
                )
                .clicked()
                {
                    close = true;
                }
            },
        );
        ui.horizontal(|ui| {
            if ui.button("Zoom out").clicked() {
                v.zoom = v.zoom.saturating_sub(25).max(25);
            }
            ui.label(format!("{} %", v.zoom));
            if ui.button("Zoom in").clicked() {
                v.zoom = (v.zoom + 25).min(400);
            }
            if ui.button("Fit").clicked() {
                v.zoom = 100;
            }
            if ui
                .button("Rotate")
                .on_hover_text("Turn the picture for viewing (the stored receipt is not changed)")
                .clicked()
            {
                v.quarter = (v.quarter + 1) % 4;
            }
        });
        egui::ScrollArea::both()
            .id_salt("receipt-viewer-scroll")
            .max_width(max_w)
            .max_height(max_h)
            .show(ui, |ui| match &tex {
                Some(t) => {
                    let size = t.size_vec2();
                    let turned = v.quarter % 2 == 1;
                    let (w, h) = if turned {
                        (size.y, size.x)
                    } else {
                        (size.x, size.y)
                    };
                    let fit = (max_w / w.max(1.0)).min(max_h / h.max(1.0)).min(1.0);
                    let scale = fit * (v.zoom as f32) / 100.0;
                    let outer = egui::vec2(w * scale, h * scale);
                    let (rect, resp) = ui.allocate_exact_size(outer, egui::Sense::hover());
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Image, true, "Receipt picture")
                    });
                    let inner = egui::Rect::from_center_size(rect.center(), size * scale);
                    let angle = match v.quarter {
                        1 => std::f32::consts::FRAC_PI_2,
                        2 => std::f32::consts::PI,
                        3 => -std::f32::consts::FRAC_PI_2,
                        _ => 0.0,
                    };
                    egui::Image::new(t)
                        .rotate(angle, egui::vec2(0.5, 0.5))
                        .paint_at(ui, inner);
                }
                None => {
                    ui.label("This picture can't be shown.");
                }
            });
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.receipts.viewer = None;
    } else {
        app.receipts.viewer = Some(v);
    }
}

/// A register payee cell split for the paperclip (revision 28): the text's rect and
/// the paperclip's square at the right (the whole cell for text when there is no
/// paperclip or no room).
pub(crate) fn clip_rects(cell: egui::Rect, clip: f32, on: bool) -> (egui::Rect, egui::Rect) {
    let at = egui::Rect::from_center_size(
        egui::pos2(cell.max.x - clip / 2.0, cell.center().y),
        egui::vec2(clip, clip),
    );
    if on && cell.width() > clip * 3.0 {
        let text =
            egui::Rect::from_min_max(cell.min, egui::pos2(cell.max.x - clip - 2.0, cell.max.y));
        (text, at)
    } else {
        (cell, at)
    }
}

/// Forget cached textures (after receipts change).
pub(crate) fn forget(app: &mut App, id: &str) {
    app.receipts.thumbs.remove(id);
}
