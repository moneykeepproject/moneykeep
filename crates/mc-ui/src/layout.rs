//! Pixel arithmetic for layout. The workspace denies float arithmetic so that money
//! is never a float; screen geometry is the one place floats are the right type.
//! All of it lives here, and none of it touches amounts.
#![allow(clippy::float_arithmetic)]

/// Height left for a list after reserving `reserve` points below it, at least `min`.
pub fn remaining(available: f32, reserve: f32, min: f32) -> f32 {
    (available - reserve).max(min)
}

/// Indentation for a tree depth.
pub fn indent(depth: u64, step: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let d = depth.min(64) as f32;
    d * step
}

/// Minimum list height of `rows` rows.
pub fn rows(row_height: f32, rows: f32) -> f32 {
    row_height * rows
}

/// Half of a length (centring margins).
pub fn half(x: f32) -> f32 {
    x / 2.0
}

/// How a column's cells are aligned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
}

/// One column: a fixed width (never shrinks) or a flexible one with a minimum and a
/// share of the remaining width.
#[derive(Debug, Clone, Copy)]
pub struct Col {
    pub title: &'static str,
    pub min: f32,
    pub flex: f32,
    pub align: Align,
}

impl Col {
    pub const fn fixed(title: &'static str, width: f32, align: Align) -> Self {
        Self {
            title,
            min: width,
            flex: 0.0,
            align,
        }
    }
    pub const fn flex(title: &'static str, min: f32, flex: f32) -> Self {
        Self {
            title,
            min,
            flex,
            align: Align::Left,
        }
    }
}

/// Column x-offsets and widths for a total width: fixed columns keep their width,
/// flexible columns share what is left (never below their minimum), then the
/// whole row is clipped to fit the available width by shrinking flexible columns
/// first.
pub fn columns(cols: &[Col], total: f32, gap: f32) -> Vec<(f32, f32)> {
    let gaps = gap * cols.len().saturating_sub(1) as f32;
    let fixed: f32 = cols.iter().filter(|c| c.flex == 0.0).map(|c| c.min).sum();
    let flex_min: f32 = cols.iter().filter(|c| c.flex > 0.0).map(|c| c.min).sum();
    let shares: f32 = cols.iter().map(|c| c.flex).sum();
    let spare = (total - gaps - fixed - flex_min).max(0.0);
    // When even the minimums do not fit, shrink flexible columns proportionally.
    let squeeze = if total - gaps - fixed < flex_min && flex_min > 0.0 {
        ((total - gaps - fixed).max(0.0) / flex_min).min(1.0)
    } else {
        1.0
    };
    let mut x = 0.0;
    cols.iter()
        .map(|c| {
            let w = if c.flex > 0.0 {
                c.min * squeeze
                    + if shares > 0.0 {
                        spare * c.flex / shares
                    } else {
                        0.0
                    }
            } else {
                c.min
            };
            let out = (x, w);
            x += w + gap;
            out
        })
        .collect()
}

/// A cell rect from a row rect and a column span.
pub fn cell(row: egui::Rect, span: (f32, f32)) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(row.left() + span.0, row.top()),
        egui::vec2(span.1, row.height()),
    )
}

/// Place a widget into a cell with the column's alignment.
pub fn put(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    align: Align,
    add: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    let layout = match align {
        Align::Left => egui::Layout::left_to_right(egui::Align::Center),
        Align::Right => egui::Layout::right_to_left(egui::Align::Center),
        Align::Center => egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(ui)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLS: [Col; 4] = [
        Col::fixed("Date", 90.0, Align::Left),
        Col::flex("Payee", 80.0, 2.0),
        Col::flex("Memo", 60.0, 1.0),
        Col::fixed("Balance", 100.0, Align::Right),
    ];

    #[test]
    fn fills_and_fits() {
        let c = columns(&COLS, 1000.0, 4.0);
        let end = c.last().map(|(x, w)| x + w).unwrap_or(0.0);
        assert!((end - 1000.0).abs() < 0.01, "{end}");
        assert_eq!(c[0].1, 90.0);
        assert_eq!(c[3].1, 100.0);
        assert!(c[1].1 > c[2].1);
    }

    #[test]
    fn shrinks_flexible_columns_first() {
        let c = columns(&COLS, 300.0, 4.0);
        let end = c.last().map(|(x, w)| x + w).unwrap_or(0.0);
        assert!(end <= 300.01, "{end}");
        assert_eq!(c[0].1, 90.0);
        assert_eq!(c[3].1, 100.0);
    }
}
