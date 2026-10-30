//! Book tiles (app-desktop.md revision 26): the start screen's grid of recent books,
//! the Create tile, the profile preview, and MoneyKeep's own book symbols, painted
//! with simple shapes (never font glyphs). Screen geometry only.
#![allow(clippy::float_arithmetic)]

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui};

use super::recent::{TileCache, TileIcon};

/// Tile size and the gap between tiles, in logical points (egui zoom scales them
/// with the text size).
pub(crate) const TILE_W: f32 = 150.0;
pub(crate) const TILE_H: f32 = 180.0;
pub(crate) const GAP: f32 = 16.0;
/// The coloured square at the top of a tile.
const SQUARE: f32 = 92.0;
const PAD: f32 = 8.0;

/// A tile colour's background and the foreground drawn on it (white or near
/// black, at least 4.5:1 contrast, WCAG 1.4.3).
pub(crate) fn tile_colors(name: &str) -> (Color32, Color32) {
    let white = Color32::WHITE;
    let ink = Color32::from_rgb(0x1C, 0x19, 0x17);
    match name {
        "blue" => (Color32::from_rgb(0x1D, 0x4E, 0xD8), white),
        "indigo" => (Color32::from_rgb(0x43, 0x38, 0xCA), white),
        "purple" => (Color32::from_rgb(0x7E, 0x22, 0xCE), white),
        "rose" => (Color32::from_rgb(0xBE, 0x12, 0x3C), white),
        "red" => (Color32::from_rgb(0xB9, 0x1C, 0x1C), white),
        "orange" => (Color32::from_rgb(0xC2, 0x41, 0x0C), white),
        "amber" => (Color32::from_rgb(0xFB, 0xBF, 0x24), ink),
        "green" => (Color32::from_rgb(0x15, 0x80, 0x3D), white),
        "slate" => (Color32::from_rgb(0x47, 0x55, 0x69), white),
        _ => (Color32::from_rgb(0x0F, 0x76, 0x6E), white),
    }
}

/// What one tile draws.
pub(crate) struct TileLook<'a> {
    pub tile: &'a TileCache,
    pub image: Option<&'a egui::TextureHandle>,
    pub locked: bool,
    pub dimmed: bool,
}

/// Lay out `count` cells of tile width in rows that wrap to the available width,
/// centred, with even gaps. `cell` draws cell `i`.
pub(crate) fn grid(ui: &mut Ui, count: usize, mut cell: impl FnMut(&mut Ui, usize)) {
    let avail = ui.available_width();
    let cols = (((avail + GAP) / (TILE_W + GAP)).floor() as usize).max(1);
    let used = cols as f32 * TILE_W + (cols as f32 - 1.0) * GAP;
    let margin = ((avail - used) / 2.0).max(0.0);
    let spacing = ui.spacing().item_spacing.x;
    let mut i = 0;
    while i < count {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(margin);
            for col in 0..cols {
                if i >= count {
                    break;
                }
                if col > 0 {
                    ui.add_space(GAP);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = spacing;
                    ui.set_width(TILE_W);
                    cell(ui, i);
                });
                i += 1;
            }
        });
        ui.add_space(GAP);
    }
}

/// A book tile (clickable when `click`): the coloured square with the icon and the
/// lock badge, the name (up to 2 lines) and the description (up to 2 lines).
/// Accessible as a button named `name` with the description.
pub(crate) fn book_tile(
    ui: &mut Ui,
    look: &TileLook<'_>,
    name: &str,
    click: bool,
) -> egui::Response {
    let sense = if click {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(TILE_W, TILE_H), sense);
    let role = if click {
        egui::Role::Button
    } else {
        egui::Role::Image
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(role, true, name));
    let description = look.tile.description.clone();
    if !description.is_empty() {
        ui.ctx()
            .accesskit_node_builder(resp.id, |n| n.set_description(description));
    }
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    let lifted = click && (resp.hovered() || resp.has_focus());
    if lifted {
        painter.rect_filled(
            rect.translate(egui::vec2(0.0, 2.0)),
            10.0,
            Color32::from_black_alpha(30),
        );
        painter.rect_filled(rect, 10.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if resp.has_focus() {
        painter.rect_stroke(rect, 10.0, visuals.selection.stroke, StrokeKind::Inside);
    } else if lifted {
        painter.rect_stroke(
            rect,
            10.0,
            visuals.widgets.hovered.bg_stroke,
            StrokeKind::Inside,
        );
    }
    let dim = |c: Color32| {
        if look.dimmed {
            c.gamma_multiply(0.4)
        } else {
            c
        }
    };
    let sq = square_rect(rect);
    let (bg, fg) = tile_colors(&look.tile.color);
    painter.rect_filled(sq, 16.0, dim(bg));
    paint_icon(
        painter,
        sq,
        &look.tile.icon,
        look.image,
        dim(fg),
        look.dimmed,
    );
    if look.locked {
        lock_badge(painter, sq, &visuals);
    }
    let text = dim(visuals.strong_text_color());
    let weak = dim(visuals.weak_text_color());
    let mut y = sq.bottom() + 6.0;
    let width = TILE_W - 2.0 * PAD;
    let name_font = egui::TextStyle::Body.resolve(ui.style());
    let g = two_lines(ui, &look.tile.name, name_font, text, width);
    let h = g.size().y;
    painter.galley(Pos2::new(rect.center().x, y), g, text);
    y += h + 2.0;
    if !look.tile.description.is_empty() {
        let small = egui::TextStyle::Small.resolve(ui.style());
        let g = two_lines(ui, &look.tile.description, small, weak, width);
        painter.galley(Pos2::new(rect.center().x, y), g, weak);
    }
    resp
}

/// The Create tile: a neutral outlined square with a large drawn plus, labelled
/// "Create a New Book".
pub(crate) fn create_tile(ui: &mut Ui) -> egui::Response {
    let label = "Create a New Book";
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(TILE_W, TILE_H), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(rect, 10.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if resp.has_focus() {
        painter.rect_stroke(rect, 10.0, visuals.selection.stroke, StrokeKind::Inside);
    }
    let sq = square_rect(rect);
    let color = visuals.text_color();
    painter.rect_stroke(
        sq,
        16.0,
        Stroke::new(2.0, visuals.weak_text_color()),
        StrokeKind::Inside,
    );
    let c = sq.center();
    let arm = sq.width() * 0.22;
    let plus = Stroke::new(sq.width() * 0.07, color);
    painter.line_segment([Pos2::new(c.x - arm, c.y), Pos2::new(c.x + arm, c.y)], plus);
    painter.line_segment([Pos2::new(c.x, c.y - arm), Pos2::new(c.x, c.y + arm)], plus);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let g = two_lines(
        ui,
        label,
        font,
        visuals.strong_text_color(),
        TILE_W - 2.0 * PAD,
    );
    painter.galley(Pos2::new(rect.center().x, sq.bottom() + 6.0), g, color);
    resp
}

fn square_rect(tile: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(tile.center().x - SQUARE / 2.0, tile.top() + PAD),
        egui::vec2(SQUARE, SQUARE),
    )
}

/// Text centred on the tile, wrapped to at most two lines, then "…".
fn two_lines(
    ui: &Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    job.halign = egui::Align::Center;
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Paint a tile icon in the coloured square `sq`.
pub(crate) fn paint_icon(
    painter: &Painter,
    sq: Rect,
    icon: &TileIcon,
    image: Option<&egui::TextureHandle>,
    fg: Color32,
    dimmed: bool,
) {
    match icon {
        TileIcon::Letter { text } => {
            let size = sq.width() * 0.52;
            painter.text(
                sq.center(),
                egui::Align2::CENTER_CENTER,
                text.to_uppercase(),
                egui::FontId::new(size, egui::FontFamily::Proportional),
                fg,
            );
            // Bold: the same text again, nudged by a hair.
            painter.text(
                sq.center() + egui::vec2(size * 0.03, 0.0),
                egui::Align2::CENTER_CENTER,
                text.to_uppercase(),
                egui::FontId::new(size, egui::FontFamily::Proportional),
                fg,
            );
        }
        TileIcon::Symbol { symbol } => {
            let inner = Rect::from_center_size(sq.center(), sq.size() * 0.6);
            paint_symbol(painter, inner, symbol, fg);
        }
        TileIcon::Image => match image {
            Some(tex) => {
                let inner = Rect::from_center_size(sq.center(), sq.size() * 0.6);
                let tint = if dimmed {
                    Color32::WHITE.gamma_multiply(0.4)
                } else {
                    Color32::WHITE
                };
                painter.image(
                    tex.id(),
                    inner,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    tint,
                );
            }
            // The picture file is missing: a plain picture frame instead.
            None => {
                let inner = Rect::from_center_size(sq.center(), sq.size() * 0.5);
                let stroke = Stroke::new(2.0, fg);
                painter.rect_stroke(inner, 4.0, stroke, StrokeKind::Middle);
                painter.line_segment([inner.left_bottom(), inner.center()], stroke);
                painter.line_segment([inner.center(), inner.right_bottom()], stroke);
            }
        },
    }
}

/// The lock badge in the square's top-right corner.
fn lock_badge(painter: &Painter, sq: Rect, visuals: &egui::Visuals) {
    let r = sq.width() * 0.15;
    let c = Pos2::new(sq.right() - r * 0.6, sq.top() + r * 0.6);
    painter.circle_filled(c, r, visuals.text_edit_bg_color());
    painter.circle_stroke(c, r, Stroke::new(1.0, visuals.weak_text_color()));
    let color = visuals.strong_text_color();
    let body = Rect::from_center_size(Pos2::new(c.x, c.y + r * 0.2), egui::vec2(r * 0.9, r * 0.7));
    painter.rect_filled(body, 1.5, color);
    let w = r * 0.28;
    let top = body.top() - r * 0.4;
    painter.add(Shape::line(
        vec![
            Pos2::new(c.x - w, body.top()),
            Pos2::new(c.x - w, top),
            Pos2::new(c.x + w, top),
            Pos2::new(c.x + w, body.top()),
        ],
        Stroke::new((r * 0.16).max(1.2), color),
    ));
}

/// Paint a book symbol (MoneyKeep's own drawings) in `rect`'s central square.
pub(crate) fn paint_symbol(painter: &Painter, rect: Rect, symbol: &str, color: Color32) {
    let side = rect.width().min(rect.height());
    let sq = Rect::from_center_size(rect.center(), egui::vec2(side, side));
    let p = |x: f32, y: f32| Pos2::new(sq.left() + x * side, sq.top() + y * side);
    let stroke = Stroke::new((side / 14.0).max(1.2), color);
    let line = |pts: &[(f32, f32)]| {
        painter.add(Shape::line(
            pts.iter().map(|(x, y)| p(*x, *y)).collect(),
            stroke,
        ));
    };
    let closed = |pts: &[(f32, f32)]| {
        painter.add(Shape::closed_line(
            pts.iter().map(|(x, y)| p(*x, *y)).collect(),
            stroke,
        ));
    };
    let fill = |pts: &[(f32, f32)]| {
        painter.add(Shape::convex_polygon(
            pts.iter().map(|(x, y)| p(*x, *y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    let rect_line = |a: (f32, f32), b: (f32, f32)| {
        painter.rect_stroke(
            Rect::from_min_max(p(a.0, a.1), p(b.0, b.1)),
            side * 0.04,
            stroke,
            StrokeKind::Middle,
        );
    };
    let rect_fill = |a: (f32, f32), b: (f32, f32)| {
        painter.rect_filled(Rect::from_min_max(p(a.0, a.1), p(b.0, b.1)), 0.0, color);
    };
    let ellipse = |cx: f32, cy: f32, rx: f32, ry: f32| -> Vec<(f32, f32)> {
        (0..24)
            .map(|i| {
                let t = std::f32::consts::TAU * (i as f32) / 24.0;
                (cx + rx * t.cos(), cy + ry * t.sin())
            })
            .collect()
    };
    match symbol {
        "house" => {
            line(&[(0.06, 0.5), (0.5, 0.1), (0.94, 0.5)]);
            line(&[(0.18, 0.4), (0.18, 0.9), (0.82, 0.9), (0.82, 0.4)]);
            line(&[(0.42, 0.9), (0.42, 0.64), (0.58, 0.64), (0.58, 0.9)]);
        }
        "church" => {
            line(&[(0.5, 0.04), (0.5, 0.3)]);
            line(&[(0.4, 0.14), (0.6, 0.14)]);
            line(&[(0.16, 0.56), (0.5, 0.3), (0.84, 0.56)]);
            line(&[(0.24, 0.5), (0.24, 0.92), (0.76, 0.92), (0.76, 0.5)]);
            line(&[
                (0.43, 0.92),
                (0.43, 0.72),
                (0.5, 0.66),
                (0.57, 0.72),
                (0.57, 0.92),
            ]);
        }
        "briefcase" => {
            rect_line((0.08, 0.3), (0.92, 0.86));
            line(&[(0.36, 0.3), (0.36, 0.16), (0.64, 0.16), (0.64, 0.3)]);
            line(&[(0.08, 0.54), (0.92, 0.54)]);
            rect_fill((0.45, 0.5), (0.55, 0.6));
        }
        "shop" => {
            closed(&[(0.14, 0.12), (0.86, 0.12), (0.94, 0.32), (0.06, 0.32)]);
            for x in [0.3, 0.5, 0.7] {
                line(&[(x, 0.12), (x, 0.32)]);
            }
            line(&[(0.14, 0.32), (0.14, 0.9), (0.86, 0.9), (0.86, 0.32)]);
            line(&[(0.24, 0.9), (0.24, 0.56), (0.44, 0.56), (0.44, 0.9)]);
            rect_line((0.56, 0.48), (0.76, 0.68));
        }
        "building" => {
            rect_line((0.24, 0.06), (0.76, 0.94));
            for row in 0..4 {
                for col in 0..2 {
                    let x = 0.34 + 0.2 * col as f32;
                    let y = 0.16 + 0.17 * row as f32;
                    rect_fill((x, y), (x + 0.12, y + 0.09));
                }
            }
        }
        "piggy-bank" => {
            closed(&ellipse(0.48, 0.54, 0.36, 0.26));
            fill(&[(0.3, 0.32), (0.36, 0.14), (0.44, 0.3)]);
            rect_line((0.84, 0.46), (0.94, 0.62));
            line(&[(0.4, 0.3), (0.56, 0.3)]);
            for x in [0.28, 0.62] {
                line(&[(x, 0.76), (x, 0.92)]);
            }
            painter.circle_filled(p(0.66, 0.46), side * 0.03, color);
        }
        "wallet" => {
            rect_line((0.08, 0.24), (0.92, 0.82));
            rect_line((0.6, 0.42), (0.92, 0.64));
            painter.circle_filled(p(0.7, 0.53), side * 0.035, color);
            line(&[(0.14, 0.24), (0.7, 0.1), (0.76, 0.24)]);
        }
        "chart" => {
            line(&[(0.08, 0.92), (0.92, 0.92)]);
            rect_fill((0.16, 0.6), (0.32, 0.88));
            rect_fill((0.42, 0.38), (0.58, 0.88));
            rect_fill((0.68, 0.14), (0.84, 0.88));
        }
        "heart" => {
            painter.circle_filled(p(0.32, 0.36), side * 0.2, color);
            painter.circle_filled(p(0.68, 0.36), side * 0.2, color);
            fill(&[(0.13, 0.44), (0.87, 0.44), (0.5, 0.9)]);
        }
        "star" => {
            let pt = |i: usize, r: f32| {
                let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32) / 5.0;
                (0.5 + r * t.cos(), 0.54 + r * t.sin())
            };
            let inner: Vec<(f32, f32)> = (0..5).map(|k| pt(2 * k + 1, 0.19)).collect();
            fill(&inner);
            for k in 0..5 {
                let tip = pt(2 * k, 0.46);
                let a = pt((2 * k + 9) % 10, 0.19);
                let b = pt(2 * k + 1, 0.19);
                fill(&[a, tip, b]);
            }
        }
        "leaf" => {
            let mut pts = Vec::new();
            for i in 0..=12 {
                let t = i as f32 / 12.0;
                let bulge = 0.3 * (std::f32::consts::PI * t).sin();
                pts.push((0.12 + 0.76 * t - bulge, 0.88 - 0.76 * t - bulge));
            }
            for i in (0..12).rev() {
                let t = i as f32 / 12.0;
                let bulge = 0.3 * (std::f32::consts::PI * t).sin();
                pts.push((0.12 + 0.76 * t + bulge, 0.88 - 0.76 * t + bulge));
            }
            closed(&pts);
            line(&[(0.06, 0.94), (0.62, 0.38)]);
        }
        "car" => {
            closed(&[
                (0.06, 0.66),
                (0.06, 0.5),
                (0.24, 0.46),
                (0.34, 0.28),
                (0.68, 0.28),
                (0.8, 0.46),
                (0.94, 0.5),
                (0.94, 0.66),
            ]);
            line(&[(0.3, 0.46), (0.74, 0.46)]);
            line(&[(0.52, 0.28), (0.52, 0.46)]);
            painter.circle_filled(p(0.28, 0.7), side * 0.1, color);
            painter.circle_filled(p(0.72, 0.7), side * 0.1, color);
        }
        "tools" => {
            // A wrench and a screwdriver, crossed.
            line(&[(0.18, 0.84), (0.64, 0.38)]);
            painter.circle_stroke(p(0.72, 0.28), side * 0.13, stroke);
            line(&[(0.22, 0.2), (0.6, 0.58)]);
            painter.line_segment(
                [p(0.62, 0.6), p(0.84, 0.82)],
                Stroke::new(side * 0.1, color),
            );
        }
        "graduation-cap" => {
            fill(&[(0.04, 0.4), (0.5, 0.2), (0.96, 0.4), (0.5, 0.6)]);
            line(&[
                (0.24, 0.5),
                (0.24, 0.72),
                (0.5, 0.82),
                (0.76, 0.72),
                (0.76, 0.5),
            ]);
            line(&[(0.86, 0.44), (0.86, 0.74)]);
            painter.circle_filled(p(0.86, 0.76), side * 0.04, color);
        }
        "people" => {
            painter.circle_stroke(p(0.34, 0.3), side * 0.13, stroke);
            painter.circle_stroke(p(0.7, 0.36), side * 0.1, stroke);
            let body = |cx: f32, top: f32, rx: f32| {
                let pts: Vec<(f32, f32)> = (0..=12)
                    .map(|i| {
                        let t = std::f32::consts::PI * (i as f32) / 12.0;
                        (cx - rx * t.cos(), 0.9 - (0.9 - top) * t.sin())
                    })
                    .collect();
                line(&pts);
            };
            body(0.34, 0.5, 0.24);
            body(0.7, 0.54, 0.19);
        }
        "paw" => {
            painter.add(Shape::convex_polygon(
                ellipse(0.5, 0.66, 0.2, 0.17)
                    .iter()
                    .map(|(x, y)| p(*x, *y))
                    .collect(),
                color,
                Stroke::NONE,
            ));
            for (x, y) in [(0.22, 0.44), (0.38, 0.24), (0.62, 0.24), (0.78, 0.44)] {
                painter.circle_filled(p(x, y), side * 0.085, color);
            }
        }
        other => {
            if !super::icons::paint_named(painter, rect, other, color) {
                painter.circle_stroke(p(0.5, 0.5), side * 0.3, stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let lin = |v: u8| {
            let s = f32::from(v) / 255.0;
            if s <= 0.039_28 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    #[test]
    fn every_tile_colour_has_enough_contrast() {
        for name in super::super::recent::COLORS {
            let (bg, fg) = tile_colors(name);
            let (a, b) = (luminance(bg), luminance(fg));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.5, "{name}: {ratio}");
        }
    }
}
