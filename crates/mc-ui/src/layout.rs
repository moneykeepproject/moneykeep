//! Pixel arithmetic for layout. The workspace denies float arithmetic so that money
//! is never a float; screen geometry is the one place floats are the right type.
//! All of it lives here, and none of it touches amounts.
#![allow(clippy::float_arithmetic)]

/// Height left for a list after reserving `reserve` points below it, at least `min`.
pub fn remaining(available: f32, reserve: f32, min: f32) -> f32 {
    (available - reserve).max(min)
}

/// Top offset of a form anchored by its top edge (so it stays put as it grows).
pub fn form_top(screen_height: f32) -> f32 {
    (screen_height * 0.06).clamp(16.0, 72.0)
}

/// Room for a top-anchored form's scrolling body below its top offset.
pub fn form_max_height(screen_height: f32) -> f32 {
    remaining(screen_height, form_top(screen_height) + 150.0, 200.0)
}

/// Indentation for a tree depth.
pub fn indent(depth: u64, step: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let d = depth.min(64) as f32;
    d * step
}

/// A list row's step: its height plus the spacing between rows.
pub fn row_step(row_height: f32, spacing: f32) -> f32 {
    row_height + spacing
}

/// Height of `count` rows of `step` points each.
pub fn rows_height(step: f32, count: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let n = count.min(10_000_000) as f32;
    n * step
}

/// Scroll offset that puts row `index` (rows of `step` points) in the middle of a
/// view `view` points high (never negative).
pub fn centred_offset(step: f32, index: usize, view: f32) -> f32 {
    (rows_height(step, index) - (view - step) / 2.0).max(0.0)
}

/// Minimum list height of `rows` rows.
pub fn rows(row_height: f32, rows: f32) -> f32 {
    row_height * rows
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
    /// A flexible column never shrinks below this (set by [`columns_in`]: 8 average
    /// characters, and at least its header).
    pub floor: f32,
}

impl Col {
    pub const fn fixed(title: &'static str, width: f32, align: Align) -> Self {
        Self {
            title,
            min: width,
            flex: 0.0,
            align,
            share: 0.0,
            floor: 0.0,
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
            floor: 0.0,
        }
    }
    pub const fn flex(title: &'static str, min: f32, flex: f32) -> Self {
        Self {
            title,
            min,
            flex,
            align: Align::Left,
            share: 0.0,
            floor: 0.0,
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
    // A flexible column's effective minimum is never below its floor.
    let eff = |c: &Col| c.min.max(c.floor);
    let flex_min: f32 = cols.iter().filter(|c| c.flex > 0.0).map(eff).sum();
    let shares: f32 = cols.iter().map(|c| c.flex).sum();
    let spare = (total - gaps - fixed - flex_min).max(0.0);
    // When even the minimums do not fit, flexible columns shrink from their minimum
    // toward their floor, all by the same fraction of the room they can give up.
    let room = total - gaps - fixed;
    let floors: f32 = cols.iter().filter(|c| c.flex > 0.0).map(|c| c.floor).sum();
    let squeeze = if room < flex_min && flex_min > floors {
        ((room - floors).max(0.0) / (flex_min - floors)).min(1.0)
    } else {
        1.0
    };
    let mut x = 0.0;
    cols.iter()
        .map(|c| {
            let w = if c.flex > 0.0 {
                c.floor
                    + (eff(c) - c.floor) * squeeze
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

/// The narrowest a text column may get: 8 average characters, and never narrower
/// than its header.
pub fn text_floor(ui: &egui::Ui, title: &str) -> f32 {
    text_width(ui, "abcdefgh", 6.0).max(text_width(ui, title, 8.0))
}

/// [`columns`] with every flexible (text) column kept at least [`text_floor`] wide.
pub fn columns_in(ui: &egui::Ui, cols: &[Col], total: f32, gap: f32) -> Vec<(f32, f32)> {
    let cols: Vec<Col> = cols
        .iter()
        .map(|c| {
            let mut c = *c;
            if c.flex > 0.0 {
                c.floor = text_floor(ui, c.title);
            }
            c
        })
        .collect();
    columns(&cols, total, gap)
}

/// Width for a column that wants `wanted` but must leave the flexible columns their
/// floors: what is left of `total` after the fixed columns, the floors and the gaps,
/// at least `min`.
pub fn leftover(
    ui: &egui::Ui,
    cols: &[Col],
    skip: &str,
    total: f32,
    gap: f32,
    wanted: f32,
    min: f32,
) -> f32 {
    let gaps = gap * cols.len().saturating_sub(1) as f32;
    let used: f32 = cols
        .iter()
        .filter(|c| c.title != skip)
        .map(|c| {
            if c.flex > 0.0 {
                text_floor(ui, c.title).max(0.0)
            } else {
                c.min
            }
        })
        .sum();
    wanted.min(total - gaps - used).max(min)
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

/// Width of `chars` characters of monospaced text (amounts) plus `extra`.
pub fn mono_width(ui: &egui::Ui, chars: usize, extra: f32) -> f32 {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let w = ui
        .painter()
        .layout_no_wrap("0".repeat(chars.min(64)), font, egui::Color32::WHITE)
        .size()
        .x;
    w.ceil() + extra
}

/// [`columns_in`] for a table that must fit its width (the register, layout rule 1):
/// when the fixed columns and the text columns' floors do not fit, the floors give
/// way proportionally, down to `hard_min` each (text and headers then truncate with
/// an ellipsis and show the full text in a tooltip).
pub fn columns_fitting(
    ui: &egui::Ui,
    cols: &[Col],
    total: f32,
    gap: f32,
    hard_min: f32,
) -> Vec<(f32, f32)> {
    let mut cols: Vec<Col> = cols
        .iter()
        .map(|c| {
            let mut c = *c;
            if c.flex > 0.0 {
                c.floor = text_floor(ui, c.title);
            }
            c
        })
        .collect();
    let gaps = gap * cols.len().saturating_sub(1) as f32;
    let fixed: f32 = cols.iter().filter(|c| c.flex == 0.0).map(|c| c.min).sum();
    let flex: Vec<f32> = cols
        .iter()
        .filter(|c| c.flex > 0.0)
        .map(|c| c.floor)
        .collect();
    let floors: f32 = flex.iter().sum();
    let hard = hard_min * flex.len() as f32;
    let room = total - gaps - fixed;
    if room < floors && floors > hard {
        let f = ((room - hard) / (floors - hard)).clamp(0.0, 1.0);
        for c in cols.iter_mut().filter(|c| c.flex > 0.0) {
            let floor = hard_min + (c.floor - hard_min).max(0.0) * f;
            c.floor = floor;
            c.min = c.min.min(floor);
        }
    }
    columns(&cols, total, gap)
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
    fn flexible_columns_stop_at_their_floor() {
        let mut cols = COLS;
        for c in &mut cols {
            if c.flex > 0.0 {
                c.floor = 70.0;
            }
        }
        // Far too narrow: flexible columns keep their floor (the row overflows).
        let s = columns(&cols, 200.0, 0.0);
        assert_eq!((s[1].1, s[2].1), (70.0, 70.0));
        // Room for more than the floors but less than the minimums (80 + 70): the
        // Payee column (minimum 80) gives up room toward its floor; Memo stays at 70.
        let s = columns(&cols, 90.0 + 100.0 + 75.0 + 70.0, 0.0);
        assert!(
            (s[1].1 - 75.0).abs() < 0.01 && (s[2].1 - 70.0).abs() < 0.01,
            "{s:?}"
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

// ----- window and panel geometry (revision 8) ------------------------------------

/// The main window's last size and position, in logical (desktop) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    /// Outer top-left corner; `None` lets the system choose.
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub maximized: bool,
}

/// Widths of the panels the user can resize, in points (`None` = default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct PanelWidths {
    #[serde(default)]
    pub sidebar: Option<u32>,
    #[serde(default)]
    pub reports: Option<u32>,
    #[serde(default)]
    pub settings: Option<u32>,
}

/// One connected screen, in logical pixels; the first is the primary screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Where and how big to open the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub width: u32,
    pub height: u32,
    pub position: Option<(i32, i32)>,
    pub maximized: bool,
    /// The smallest inner size the window may be resized to.
    pub min_width: u32,
    pub min_height: u32,
}

/// The minimum inner window size in logical pixels (revision 8a), whatever the
/// text size.
pub const MIN_WINDOW: (u32, u32) = (1000, 700);

fn overlap(a0: i64, a_len: i64, b0: i64, b_len: i64) -> i64 {
    (a0 + a_len).min(b0 + b_len) - a0.max(b0)
}

/// Where to open the window from its saved state. When the saved position would
/// leave the window mostly (more than half) off every screen, it opens centred on
/// the primary screen at the saved size, shrunk to fit. With no screen
/// information the saved state is used as it is.
///
/// The minimum size is 1000×700, or the primary screen's size if that is smaller;
/// a saved size below it is raised to it.
pub fn place_window(saved: &WindowState, screens: &[ScreenRect]) -> Placement {
    let (min_width, min_height) = screens.first().map_or(MIN_WINDOW, |s| {
        (
            MIN_WINDOW.0.min(s.width.max(1)),
            MIN_WINDOW.1.min(s.height.max(1)),
        )
    });
    let keep = Placement {
        width: saved.width.max(min_width),
        height: saved.height.max(min_height),
        position: saved.x.zip(saved.y),
        maximized: saved.maximized,
        min_width,
        min_height,
    };
    let Some(primary) = screens.first() else {
        return keep;
    };
    let (w, h) = (i64::from(keep.width), i64::from(keep.height));
    let visible = |(x, y): (i32, i32)| {
        screens
            .iter()
            .map(|s| {
                let ow = overlap(i64::from(x), w, i64::from(s.x), i64::from(s.width));
                let oh = overlap(i64::from(y), h, i64::from(s.y), i64::from(s.height));
                ow.max(0) * oh.max(0)
            })
            .max()
            .unwrap_or(0)
    };
    match keep.position {
        None => keep,
        Some(p) if visible(p) * 2 >= w * h => keep,
        Some(_) => {
            let width = keep.width.min(primary.width.max(1));
            let height = keep.height.min(primary.height.max(1));
            let cx = i64::from(primary.x) + (i64::from(primary.width) - i64::from(width)) / 2;
            let cy = i64::from(primary.y) + (i64::from(primary.height) - i64::from(height)) / 2;
            Placement {
                width,
                height,
                position: Some((
                    i32::try_from(cx).unwrap_or(0),
                    i32::try_from(cy).unwrap_or(0),
                )),
                ..keep
            }
        }
    }
}

/// A length in points as whole logical pixels at `zoom` (points × zoom).
pub fn to_pixels(points: f32, zoom: f32) -> i32 {
    let v = (points * zoom).round();
    if v.is_finite() {
        #[allow(clippy::cast_possible_truncation)]
        let px = v.clamp(-1.0e6, 1.0e6) as i32;
        px
    } else {
        0
    }
}

/// A panel width in points, rounded to a whole number.
pub fn whole_width(points: f32) -> u32 {
    u32::try_from(to_pixels(points, 1.0).max(0)).unwrap_or(0)
}

/// A saved whole width as points.
pub fn width_points(width: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let w = width.min(100_000) as f32;
    w
}

/// Whether at least `secs` seconds passed from `since` to `now`.
pub fn elapsed_at_least(now: f64, since: f64, secs: f64) -> bool {
    now - since >= secs
}

/// Whole seconds as an egui time span.
pub(crate) fn secs_f64(secs: i64) -> f64 {
    f64::from(i32::try_from(secs).unwrap_or(i32::MAX))
}

/// `now` plus `secs` seconds (egui input times).
pub(crate) fn add_secs(now: f64, secs: i64) -> f64 {
    now + secs_f64(secs)
}

/// Whole seconds left until `until` (0 once passed; at most a day).
pub(crate) fn remaining_secs(now: f64, until: f64) -> u64 {
    let left = (until - now).ceil();
    if left.is_finite() && left > 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = left.min(86_400.0) as u64;
        n
    } else {
        0
    }
}

/// Whether at least `secs` seconds passed between `then` and `now` (egui input times).
pub(crate) fn elapsed(now: f64, then: f64, secs: f64) -> bool {
    now - then >= secs
}
