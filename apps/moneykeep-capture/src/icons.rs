//! The phone app's tile icons (mobile-capture.md revision 5), painted as simple
//! shapes (never font glyphs). Screen geometry only.
#![allow(clippy::float_arithmetic)]

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

/// The home screen's tile icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileIcon {
    /// Take photo: a camera.
    Camera,
    /// Choose photos: a picture with a mountain and a sun.
    Gallery,
    /// Enter expense: a receipt with a pencil across it.
    ReceiptPencil,
    /// Outbox: a tray with an arrow going up out of it.
    Outbox,
    /// Sent: a check mark in a circle.
    Sent,
}

/// Paint `icon` into the square centred in `rect`.
pub fn paint(painter: &Painter, rect: Rect, icon: TileIcon, color: Color32) {
    let side = rect.width().min(rect.height());
    let sq = Rect::from_center_size(rect.center(), egui::vec2(side, side));
    let p = |x: f32, y: f32| Pos2::new(sq.left() + x * side, sq.top() + y * side);
    let stroke = Stroke::new((side / 14.0).max(1.5), color);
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
        TileIcon::Camera => {
            closed(&[
                (0.06, 0.3),
                (0.3, 0.3),
                (0.38, 0.16),
                (0.62, 0.16),
                (0.7, 0.3),
                (0.94, 0.3),
                (0.94, 0.84),
                (0.06, 0.84),
            ]);
            painter.circle_stroke(p(0.5, 0.56), side * 0.17, stroke);
            painter.circle_filled(p(0.82, 0.42), side * 0.035, color);
        }
        TileIcon::Gallery => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.08, 0.16), p(0.92, 0.84)),
                side * 0.05,
                stroke,
                StrokeKind::Middle,
            );
            line(&[
                (0.14, 0.76),
                (0.38, 0.46),
                (0.56, 0.66),
                (0.68, 0.54),
                (0.86, 0.76),
            ]);
            painter.circle_filled(p(0.7, 0.33), side * 0.07, color);
        }
        TileIcon::ReceiptPencil => {
            let mut pts = vec![(0.14, 0.06), (0.66, 0.06)];
            for i in 0..=6 {
                let x = 0.66 - 0.52 * (i as f32) / 6.0;
                pts.push((x, if i % 2 == 0 { 0.94 } else { 0.86 }));
            }
            closed(&pts);
            for y in [0.26, 0.42, 0.58] {
                line(&[(0.26, y), (0.54, y)]);
            }
            // The pencil, diagonally over the right edge.
            closed(&[(0.6, 0.78), (0.86, 0.36), (0.96, 0.42), (0.7, 0.84)]);
            painter.add(Shape::convex_polygon(
                vec![p(0.6, 0.78), p(0.7, 0.84), p(0.58, 0.92)],
                color,
                Stroke::NONE,
            ));
        }
        TileIcon::Outbox => {
            line(&[(0.08, 0.56), (0.08, 0.9), (0.92, 0.9), (0.92, 0.56)]);
            line(&[
                (0.08, 0.56),
                (0.3, 0.56),
                (0.36, 0.68),
                (0.64, 0.68),
                (0.7, 0.56),
                (0.92, 0.56),
            ]);
            line(&[(0.5, 0.56), (0.5, 0.08)]);
            line(&[(0.32, 0.26), (0.5, 0.08), (0.68, 0.26)]);
        }
        TileIcon::Sent => {
            painter.circle_stroke(p(0.5, 0.5), side * 0.42, stroke);
            line(&[(0.3, 0.52), (0.44, 0.66), (0.72, 0.36)]);
        }
    }
}
