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
    /// A fixed share of the table width (0 for none); such a column is not squeezed.
    pub share: f32,
}

impl Col {
    pub const fn fixed(title: &'static str, width: f32, align: Align) -> Self {
        Self {
            title,
            min: width,
            flex: 0.0,
            align,
            share: 0.0,
        }
    }
    /// A column taking `share` (0..1) of the table width, at least `min`.
    pub const fn share(title: &'static str, min: f32, share: f32, align: Align) -> Self {
        Self {
            title,
            min,
            flex: 0.0,
            align,
            share,
        }
    }
    pub const fn flex(title: &'static str, min: f32, flex: f32) -> Self {
        Self {
            title,
            min,
            flex,
            align: Align::Left,
            share: 0.0,
        }
    }
}

/// Column x-offsets and widths for a total width: fixed columns keep their width,
/// flexible columns share what is left (never below their minimum), then the
/// whole row is clipped to fit the available width by shrinking flexible columns
/// first.
pub fn columns(cols: &[Col], total: f32, gap: f32) -> Vec<(f32, f32)> {
    let gaps = gap * cols.len().saturating_sub(1) as f32;
    let fixed_w = |c: &Col| {
        if c.share > 0.0 {
            (total * c.share).max(c.min)
        } else {
            c.min
        }
    };
    let fixed: f32 = cols.iter().filter(|c| c.flex == 0.0).map(fixed_w).sum();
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
                fixed_w(c)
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

/// Split a cell into a left part and a right part `right` wide, `gap` apart; the
/// left part shrinks first (to zero) so the right part always fits.
pub fn split_right(rect: egui::Rect, right: f32, gap: f32) -> (egui::Rect, egui::Rect) {
    let right = right.min(rect.width());
    let r = egui::Rect::from_min_max(egui::pos2(rect.right() - right, rect.top()), rect.max);
    let l = egui::Rect::from_min_max(
        rect.min,
        egui::pos2((r.left() - gap).max(rect.left()), rect.bottom()),
    );
    (l, r)
}

/// Width of a single line of body text plus `extra` (icon, padding).
pub fn text_width(ui: &egui::Ui, text: &str, extra: f32) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE)
        .size()
        .x;
    w.ceil() + extra
}

/// Width of a checkbox with a one-line label.
pub fn checkbox_width(ui: &egui::Ui, label: &str) -> f32 {
    let s = ui.spacing();
    text_width(ui, label, s.icon_width + s.icon_spacing + 4.0)
}

/// `part ÷ whole` as a fraction in 0..=1 for drawing (0 when `whole` is zero).
pub fn fraction(part: mc_core::Decimal, whole: mc_core::Decimal) -> f32 {
    if whole.is_zero() {
        return 0.0;
    }
    let p: f32 = part.to_string().parse().unwrap_or(0.0);
    let w: f32 = whole.to_string().parse().unwrap_or(1.0);
    (p / w).clamp(0.0, 1.0)
}

/// The left `fraction` of a bar.
pub fn bar_part(bar: egui::Rect, fraction: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        bar.min,
        egui::vec2(bar.width() * fraction.clamp(0.0, 1.0), bar.height()),
    )
}

/// Width of a period table's name column: about a quarter of the width, 140–240.
pub fn name_column(available: f32, total: f32) -> f32 {
    ((available - total) * 0.28).clamp(140.0, 240.0)
}

/// The top and bottom halves of a rect.
pub fn split_rows(rect: egui::Rect) -> (egui::Rect, egui::Rect) {
    let mid = rect.center().y;
    (
        egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), mid)),
        egui::Rect::from_min_max(egui::pos2(rect.left(), mid), rect.max),
    )
}

/// Whether content of width `content` overflows `available` (by more than a pixel).
pub fn wider(content: f32, available: f32) -> bool {
    content > available + 1.0
}

/// Soft fades at the left and right edges of a horizontally scrolled viewport when
/// content is clipped there.
pub fn edge_fades(
    painter: &egui::Painter,
    view: egui::Rect,
    offset: f32,
    content: f32,
    bg: egui::Color32,
) {
    const W: f32 = 24.0;
    const STEPS: u8 = 8;
    let left = offset > 0.5;
    let right = offset + view.width() < content - 0.5;
    for k in 0..STEPS {
        let alpha = 220 - u16::from(k) * 26;
        let c = egui::Color32::from_rgba_unmultiplied(
            bg.r(),
            bg.g(),
            bg.b(),
            u8::try_from(alpha).unwrap_or(0),
        );
        let step = W / f32::from(STEPS);
        let x = f32::from(k) * step;
        if right {
            let r = egui::Rect::from_min_max(
                egui::pos2(view.right() - x - step, view.top()),
                egui::pos2(view.right() - x, view.bottom()),
            );
            painter.rect_filled(r, 0.0, c);
        }
        if left {
            let r = egui::Rect::from_min_max(
                egui::pos2(view.left() + x, view.top()),
                egui::pos2(view.left() + x + step, view.bottom()),
            );
            painter.rect_filled(r, 0.0, c);
        }
    }
}

/// egui zoom factor for a text size in percent.
pub fn zoom(percent: u32) -> f32 {
    f32::from(u16::try_from(percent).unwrap_or(100)) / 100.0
}

/// Whether the window is too narrow (in points) to show the sidebar beside the
/// main area.
pub fn narrow(width: f32) -> bool {
    width < 860.0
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
    fn share_columns_keep_their_share() {
        let cols = [
            Col::flex("Payee", 80.0, 1.0),
            Col::share("Category", 100.0, 0.25, Align::Left),
        ];
        let s = columns(&cols, 800.0, 0.0);
        assert_eq!(s[1].1, 200.0);
        assert_eq!(s[0].1, 600.0);
        let (l, r) = split_right(
            egui::Rect::from_min_size(egui::pos2(10.0, 0.0), egui::vec2(100.0, 20.0)),
            30.0,
            4.0,
        );
        assert_eq!(
            (l.left(), l.right(), r.left(), r.right()),
            (10.0, 76.0, 80.0, 110.0)
        );
    }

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
