//! MoneyKeep's own small icons, drawn as simple vector shapes with the painter
//! (never font glyphs, so they work with any font). Screen geometry only.
#![allow(clippy::float_arithmetic)]

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

/// The icons of the accounts rail and pane (app-desktop.md revision 23) and the
/// transaction pop-up (revision 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    /// All accounts: three stacked horizontal lines.
    List,
    /// Cash & bank: a building with columns.
    Bank,
    /// Credit cards: a card with a stripe.
    Card,
    /// Investments: a rising line chart.
    Chart,
    /// Other assets: a house.
    House,
    /// Loans & other debts: a document with a corner fold.
    Document,
    /// Equity: a balance scale.
    Scale,
    /// Categories: a tag.
    Tag,
    /// Keep the pane open: a pushpin (filled when pinned).
    Pin { pinned: bool },
    /// Close: an ×.
    Close,
    /// Fast entry: a foot seen from the side with small wings at the heel
    /// (filled when on, outlined when off).
    WingedFoot { filled: bool },
}

/// The icon of a rail tab: `None` for All accounts, else the sidebar group index.
pub(crate) fn for_group(group: Option<usize>) -> Icon {
    match group {
        None => Icon::List,
        Some(0) => Icon::Bank,
        Some(1) => Icon::Card,
        Some(2) => Icon::Chart,
        Some(3) => Icon::House,
        Some(4) => Icon::Document,
        Some(5) => Icon::Scale,
        Some(_) => Icon::Tag,
    }
}

/// A toggle button about one text line high showing a drawn icon: drawn in the
/// selected style when `on`. Its accessible role is a button with a toggled
/// (pressed) state, named `name`.
pub(crate) fn toggle_button(ui: &mut egui::Ui, icon: Icon, on: bool, name: &str) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let visuals = ui.visuals();
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, 4.0, visuals.selection.bg_fill);
        painter.rect_stroke(rect, 4.0, visuals.selection.stroke, StrokeKind::Inside);
    } else if resp.hovered() {
        painter.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.0),
            4.0,
            visuals.selection.stroke,
            StrokeKind::Outside,
        );
    }
    paint(painter, rect.shrink(3.0), icon, visuals.text_color());
    resp
}

/// Paint `icon` inside `rect` (drawn in its central square) in `color`.
pub(crate) fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let sq = Rect::from_center_size(rect.center(), egui::vec2(side, side));
    // A point given in 0..1 of the square.
    let p = |x: f32, y: f32| Pos2::new(sq.left() + x * side, sq.top() + y * side);
    let stroke = Stroke::new((side / 12.0).clamp(1.2, 2.5), color);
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
    match icon {
        Icon::List => {
            for y in [0.25, 0.5, 0.75] {
                line(&[(0.15, y), (0.85, y)]);
            }
        }
        Icon::Bank => {
            closed(&[(0.1, 0.35), (0.5, 0.1), (0.9, 0.35)]);
            for x in [0.22, 0.41, 0.59, 0.78] {
                line(&[(x, 0.42), (x, 0.78)]);
            }
            line(&[(0.1, 0.88), (0.9, 0.88)]);
        }
        Icon::Card => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.08, 0.22), p(0.92, 0.78)),
                side * 0.08,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_filled(Rect::from_min_max(p(0.08, 0.34), p(0.92, 0.46)), 0.0, color);
            line(&[(0.2, 0.64), (0.45, 0.64)]);
        }
        Icon::Chart => {
            line(&[(0.12, 0.1), (0.12, 0.88), (0.9, 0.88)]);
            line(&[(0.22, 0.72), (0.42, 0.52), (0.58, 0.62), (0.85, 0.25)]);
            line(&[(0.7, 0.25), (0.85, 0.25), (0.85, 0.4)]);
        }
        Icon::House => {
            line(&[(0.08, 0.5), (0.5, 0.12), (0.92, 0.5)]);
            line(&[(0.2, 0.4), (0.2, 0.88), (0.8, 0.88), (0.8, 0.4)]);
            line(&[(0.42, 0.88), (0.42, 0.64), (0.58, 0.64), (0.58, 0.88)]);
        }
        Icon::Document => {
            closed(&[
                (0.2, 0.08),
                (0.62, 0.08),
                (0.82, 0.28),
                (0.82, 0.92),
                (0.2, 0.92),
            ]);
            line(&[(0.62, 0.08), (0.62, 0.28), (0.82, 0.28)]);
            for y in [0.48, 0.62, 0.76] {
                line(&[(0.32, y), (0.7, y)]);
            }
        }
        Icon::Scale => {
            line(&[(0.5, 0.12), (0.5, 0.86)]);
            line(&[(0.32, 0.86), (0.68, 0.86)]);
            line(&[(0.14, 0.24), (0.86, 0.24)]);
            // Two pans hanging from the beam.
            for x in [0.2, 0.8] {
                line(&[(x, 0.24), (x - 0.12, 0.56), (x + 0.12, 0.56), (x, 0.24)]);
            }
        }
        Icon::Tag => {
            closed(&[
                (0.08, 0.5),
                (0.34, 0.2),
                (0.92, 0.2),
                (0.92, 0.8),
                (0.34, 0.8),
            ]);
            painter.circle_stroke(p(0.34, 0.5), side * 0.07, stroke);
        }
        Icon::Pin { pinned } => {
            // Head, body and needle of a pushpin.
            let head = Rect::from_min_max(p(0.3, 0.08), p(0.7, 0.24));
            let body = Rect::from_min_max(p(0.38, 0.24), p(0.62, 0.5));
            if pinned {
                painter.rect_filled(head, side * 0.04, color);
                painter.rect_filled(body, 0.0, color);
            } else {
                painter.rect_stroke(head, side * 0.04, stroke, StrokeKind::Middle);
                painter.rect_stroke(body, 0.0, stroke, StrokeKind::Middle);
            }
            line(&[(0.2, 0.56), (0.8, 0.56)]);
            line(&[(0.5, 0.56), (0.5, 0.94)]);
        }
        Icon::Close => {
            line(&[(0.22, 0.22), (0.78, 0.78)]);
            line(&[(0.78, 0.22), (0.22, 0.78)]);
        }
        Icon::WingedFoot { filled } => {
            // Toes to the right; the wings fan out backwards from the heel. Every
            // filled piece is convex and listed clockwise (screen coordinates).
            let leg: &[(f32, f32)] = &[(0.40, 0.08), (0.60, 0.08), (0.60, 0.62), (0.40, 0.62)];
            let foot: &[(f32, f32)] = &[
                (0.38, 0.60),
                (0.60, 0.55),
                (0.86, 0.70),
                (0.94, 0.80),
                (0.92, 0.88),
                (0.38, 0.88),
                (0.34, 0.80),
            ];
            let wings: [&[(f32, f32)]; 3] = [
                &[(0.39, 0.54), (0.38, 0.64), (0.06, 0.40)],
                &[(0.37, 0.64), (0.36, 0.72), (0.04, 0.58)],
                &[(0.35, 0.72), (0.35, 0.80), (0.10, 0.76)],
            ];
            let pts = |v: &[(f32, f32)]| v.iter().map(|(x, y)| p(*x, *y)).collect::<Vec<_>>();
            if filled {
                for piece in [leg, foot].into_iter().chain(wings) {
                    painter.add(Shape::convex_polygon(pts(piece), color, Stroke::NONE));
                }
            } else {
                closed(&[
                    (0.40, 0.08),
                    (0.60, 0.08),
                    (0.60, 0.55),
                    (0.86, 0.70),
                    (0.94, 0.80),
                    (0.92, 0.88),
                    (0.38, 0.88),
                    (0.34, 0.80),
                    (0.40, 0.60),
                ]);
                for w in wings {
                    closed(w);
                }
            }
        }
    }
}
