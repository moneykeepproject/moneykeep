//! Settings → Book (app-desktop.md revision 26): the book's name, description, icon
//! and tile colour, with a live preview tile. Every change is a `book.*` command.

use egui::Ui;
use serde_json::{Value, json};

use super::recent::{COLORS, SYMBOLS, TileIcon};
use super::widgets::{self, Json};
use super::{App, AppEvent};

/// Longest description, in characters (the command refuses longer ones).
pub(crate) const MAX_DESCRIPTION: usize = 200;

#[derive(Default)]
pub(crate) struct ProfileState {
    /// Text being edited, per field ("name", "description", "letter").
    drafts: Vec<(&'static str, String)>,
    drafts_gen: u64,
    /// The icon kind chosen here before a symbol or picture is picked.
    mode: Option<&'static str>,
    /// Refusals, per field ("name", "description", "icon", "picture", "color").
    errors: Vec<(&'static str, String)>,
    /// The preview's picture for a generation.
    preview: Option<(u64, egui::TextureHandle)>,
}

impl std::fmt::Debug for ProfileState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileState")
            .field("drafts", &self.drafts)
            .field("mode", &self.mode)
            .field("errors", &self.errors)
            .finish_non_exhaustive()
    }
}

fn error_of(app: &App, field: &str) -> Option<String> {
    app.profile
        .errors
        .iter()
        .find(|(f, _)| *f == field)
        .map(|(_, e)| e.clone())
}

fn draft(app: &App, field: &str) -> Option<String> {
    app.profile
        .drafts
        .iter()
        .find(|(f, _)| *f == field)
        .map(|(_, t)| t.clone())
}

fn set_draft(app: &mut App, field: &'static str, text: String) {
    app.profile.drafts.retain(|(f, _)| *f != field);
    app.profile.drafts.push((field, text));
}

/// Run a profile command; a refusal shows under `field`.
fn save(app: &mut App, field: &'static str, command: &str, args: Value) -> bool {
    app.profile.errors.retain(|(f, _)| *f != field);
    match app.run(command, args) {
        Ok(_) => {
            app.profile.drafts.retain(|(f, _)| *f != field);
            true
        }
        Err(e) => {
            app.profile.errors.push((field, e.display()));
            false
        }
    }
}

/// Set the icon picture from a file the app read.
pub(crate) fn set_picture(app: &mut App, bytes: &[u8]) {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    if save(
        app,
        "picture",
        "book.set_icon_image",
        json!({"content_base64": b64}),
    ) {
        app.profile.mode = None;
    }
}

/// "piggy-bank" → "piggy bank".
fn plain(symbol: &str) -> String {
    symbol.replace('-', " ")
}

/// A text field that saves when it loses focus or Enter is pressed.
fn text_field(
    app: &mut App,
    ui: &mut Ui,
    field: &'static str,
    label: &str,
    current: &str,
    multiline: bool,
    limit: usize,
) -> Option<String> {
    let mut text = draft(app, field).unwrap_or_else(|| current.to_owned());
    let edit = if multiline {
        egui::TextEdit::multiline(&mut text)
            .desired_rows(3)
            .desired_width(320.0)
            // Enter saves; the description is a single paragraph.
            .return_key(None)
    } else {
        egui::TextEdit::singleline(&mut text).desired_width(if limit <= 2 { 48.0 } else { 320.0 })
    };
    let resp = ui.add(edit.char_limit(limit)).accessible_name(label);
    if resp.changed() {
        set_draft(app, field, text.clone());
    }
    let enter = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if (resp.lost_focus() || enter) && text != current {
        if enter && multiline {
            resp.surrender_focus();
        }
        return Some(text);
    }
    None
}

pub(crate) fn section(app: &mut App, ui: &mut Ui) {
    if app.profile.drafts_gen != app.generation {
        app.profile.drafts.clear();
        app.profile.drafts_gen = app.generation;
    }
    let Some(info) = app.read("book.info", json!({})) else {
        return;
    };
    let Some(tile) = super::recent::tile_from_info(&info) else {
        return;
    };
    ui.label("How this book looks on the start screen and in the top bar.");
    ui.add_space(8.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(420.0);
            fields(app, ui, &info, &tile);
        });
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("Preview").strong());
            preview(app, ui, &info, &tile);
        });
    });
}

fn fields(app: &mut App, ui: &mut Ui, info: &Value, tile: &super::recent::TileCache) {
    widgets::form_label(ui, "Name");
    if let Some(name) = text_field(app, ui, "name", "Name", &tile.name, false, 80) {
        save(app, "name", "book.update_profile", json!({ "name": name }));
    }
    if let Some(e) = error_of(app, "name") {
        widgets::error_text(ui, &e);
    }
    ui.add_space(6.0);
    widgets::form_label(ui, "Description");
    if let Some(d) = text_field(
        app,
        ui,
        "description",
        "Description",
        &tile.description,
        true,
        MAX_DESCRIPTION,
    ) {
        save(
            app,
            "description",
            "book.update_profile",
            json!({ "description": d }),
        );
    }
    let typed = draft(app, "description").unwrap_or_else(|| tile.description.clone());
    ui.label(widgets::secondary(
        ui,
        format!("{} / {MAX_DESCRIPTION}", typed.chars().count()),
    ));
    if let Some(e) = error_of(app, "description") {
        widgets::error_text(ui, &e);
    }
    ui.add_space(6.0);
    icon_fields(app, ui, info, tile);
    ui.add_space(6.0);
    widgets::form_label(ui, "Colour");
    ui.horizontal_wrapped(|ui| {
        for c in COLORS {
            if swatch(ui, c, tile.color == c).clicked() && tile.color != c {
                save(app, "color", "book.update_profile", json!({ "color": c }));
            }
        }
    });
    if let Some(e) = error_of(app, "color") {
        widgets::error_text(ui, &e);
    }
}

fn icon_fields(app: &mut App, ui: &mut Ui, info: &Value, tile: &super::recent::TileCache) {
    let current = match tile.icon {
        TileIcon::Letter { .. } => "letter",
        TileIcon::Symbol { .. } => "symbol",
        TileIcon::Image => "picture",
    };
    let mode = app.profile.mode.unwrap_or(current);
    widgets::form_label(ui, "Icon");
    let default_letter: String = tile
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let letter = match &tile.icon {
        TileIcon::Letter { text } => text.clone(),
        _ => default_letter,
    };
    ui.horizontal(|ui| {
        for (kind, label) in [
            ("letter", "Letter"),
            ("symbol", "Symbol"),
            ("picture", "Picture"),
        ] {
            if ui.radio(mode == kind, label).clicked() && mode != kind {
                app.profile.mode = Some(kind);
                app.profile.errors.retain(|(f, _)| *f != "icon");
                // A letter applies at once; a symbol or picture when picked.
                if kind == "letter" && current != "letter" {
                    save(
                        app,
                        "icon",
                        "book.update_profile",
                        json!({"icon": {"kind": "letter", "text": letter}}),
                    );
                    app.profile.mode = None;
                }
            }
        }
    });
    match mode {
        "letter" => {
            ui.horizontal(|ui| {
                ui.label("Letter");
                if let Some(text) = text_field(app, ui, "letter", "Icon letter", &letter, false, 2)
                {
                    save(
                        app,
                        "icon",
                        "book.update_profile",
                        json!({"icon": {"kind": "letter", "text": text}}),
                    );
                }
            });
        }
        "symbol" => {
            let chosen = match &tile.icon {
                TileIcon::Symbol { symbol } => symbol.as_str(),
                _ => "",
            };
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(352.0);
                for s in SYMBOLS {
                    if symbol_button(ui, s, chosen == s).clicked()
                        && chosen != s
                        && save(
                            app,
                            "icon",
                            "book.update_profile",
                            json!({"icon": {"kind": "symbol", "symbol": s}}),
                        )
                    {
                        app.profile.mode = None;
                    }
                }
            });
        }
        _ => {
            ui.horizontal(|ui| {
                if ui.button("Choose picture…").clicked() {
                    app.profile.errors.retain(|(f, _)| *f != "picture");
                    app.emit(AppEvent::ChooseBookIconFile);
                }
                let has_image = info.at("icon").str("kind") == "image";
                if ui
                    .add_enabled(has_image, egui::Button::new("Remove picture"))
                    .clicked()
                    && save(app, "picture", "book.clear_icon_image", json!({}))
                {
                    app.profile.mode = None;
                }
            });
            ui.label(widgets::secondary(ui, "PNG or JPEG, up to 2 MB."));
            if let Some(e) = error_of(app, "picture") {
                widgets::error_text(ui, &e);
            }
        }
    }
    if let Some(e) = error_of(app, "icon") {
        widgets::error_text(ui, &e);
    }
}

/// A symbol as a toggle button (accessible name: the symbol's plain name).
fn symbol_button(ui: &mut Ui, symbol: &str, on: bool) -> egui::Response {
    let side = 40.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    let name = plain(symbol);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, 6.0, visuals.selection.bg_fill);
        painter.rect_stroke(
            rect,
            6.0,
            visuals.selection.stroke,
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.0),
            6.0,
            visuals.selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    super::tiles::paint_symbol(painter, rect.shrink(8.0), symbol, visuals.text_color());
    resp.on_hover_text(name)
}

/// A colour swatch as a toggle button (accessible name: the colour name).
fn swatch(ui: &mut Ui, color: &str, on: bool) -> egui::Response {
    let side = 28.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, color));
    let (bg, fg) = super::tiles::tile_colors(color);
    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    painter.rect_filled(rect.shrink(3.0), 6.0, bg);
    if on {
        painter.rect_stroke(
            rect,
            7.0,
            egui::Stroke::new(2.0, visuals.strong_text_color()),
            egui::StrokeKind::Inside,
        );
        super::icons::paint(painter, rect.shrink(8.0), super::icons::Icon::Check, fg);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.0),
            7.0,
            visuals.selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    resp.on_hover_text(color)
}

fn preview(app: &mut App, ui: &mut Ui, info: &Value, tile: &super::recent::TileCache) {
    let generation = app.generation;
    if app
        .profile
        .preview
        .as_ref()
        .is_some_and(|(g, _)| *g != generation)
    {
        app.profile.preview = None;
    }
    if tile.icon == TileIcon::Image && app.profile.preview.is_none() {
        use base64::Engine;
        let tex = info
            .at("icon")
            .get("image_png_base64")
            .and_then(Value::as_str)
            .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
            .and_then(|png| super::recent::png_texture(ui.ctx(), "profile-preview", &png));
        if let Some(t) = tex {
            app.profile.preview = Some((generation, t));
        }
    }
    let image = app.profile.preview.as_ref().map(|(_, t)| t.clone());
    let look = super::tiles::TileLook {
        tile,
        image: image.as_ref(),
        locked: app.backend.protection().0,
        dimmed: false,
    };
    super::tiles::book_tile(ui, &look, &format!("Preview of {}", tile.name), false);
}
