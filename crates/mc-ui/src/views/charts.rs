//! Report charts drawn with egui painting: accent colour and neutral greys, axes
//! labelled in whole currency units, the exact value in a tooltip, and an accessible
//! description of the series. The tables under them always hold the exact numbers.
#![allow(clippy::float_arithmetic)]

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use mc_core::Decimal;

use crate::fmt;
use crate::theme;

const HEIGHT: f32 = 190.0;
const LEFT: f32 = 76.0;
const BOTTOM: f32 = 36.0;

fn to_f(d: Decimal) -> f32 {
    d.to_string().parse().unwrap_or(0.0)
}

/// Whole currency units with thousands separators.
fn whole(v: f32) -> String {
    let d = Decimal::from_f32_retain(v.round())
        .unwrap_or_default()
        .round();
    fmt::group(&d.to_string())
}

fn grey(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

fn light(c: Color32) -> Color32 {
    c.gamma_multiply(0.45)
}

/// Allocate the chart area and describe it for assistive technology.
fn area(ui: &mut Ui, height: f32, desc: &str) -> (Rect, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let label = desc.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label.clone()));
    (rect, resp)
}

/// A round tick step (1, 2 or 5 × a power of ten) giving about four intervals.
pub(crate) fn nice_step(span: f64) -> f64 {
    if span <= 0.0 || !span.is_finite() {
        return 1.0;
    }
    let raw = span / 4.0;
    let pow = 10f64.powf(raw.log10().floor());
    let unit = raw / pow;
    let m = if unit <= 1.0 {
        1.0
    } else if unit <= 2.0 {
        2.0
    } else if unit <= 5.0 {
        5.0
    } else {
        10.0
    };
    (m * pow).max(1.0)
}

/// Round ticks covering `lo..=hi` (which include zero), zero among them.
pub(crate) fn ticks(lo: f64, hi: f64) -> Vec<f64> {
    let step = nice_step(hi - lo);
    let first = (lo / step).floor() as i64;
    let last = (hi / step).ceil() as i64;
    let last = if last == first { first + 1 } else { last };
    (first..=last).map(|k| k as f64 * step).collect()
}

/// Value axis on round ticks, mapped onto `plot` vertically.
struct Axis {
    lo: f32,
    hi: f32,
    ticks: Vec<f64>,
    plot: Rect,
}

impl Axis {
    fn new(values: impl Iterator<Item = f32>, plot: Rect) -> Self {
        let (mut lo, mut hi) = (0.0f64, 0.0f64);
        for v in values {
            lo = lo.min(f64::from(v));
            hi = hi.max(f64::from(v));
        }
        let ticks = ticks(lo, hi);
        let lo = ticks.first().copied().unwrap_or(0.0) as f32;
        let hi = ticks.last().copied().unwrap_or(1.0) as f32;
        Self {
            lo,
            hi,
            ticks,
            plot,
        }
    }

    fn y(&self, v: f32) -> f32 {
        self.plot.bottom() - (v - self.lo) / (self.hi - self.lo) * self.plot.height()
    }

    /// The tick labels, for the accessible description.
    fn labels(&self) -> Vec<String> {
        self.ticks.iter().map(|t| whole(*t as f32)).collect()
    }

    fn draw(&self, ui: &Ui, painter: &egui::Painter) {
        let font = egui::TextStyle::Small.resolve(ui.style());
        for t in &self.ticks {
            let v = *t as f32;
            let y = self.y(v);
            painter.line_segment(
                [pos2(self.plot.left(), y), pos2(self.plot.right(), y)],
                Stroke::new(0.5, light(grey(ui))),
            );
            painter.text(
                pos2(self.plot.left() - 6.0, y),
                egui::Align2::RIGHT_CENTER,
                whole(v),
                font.clone(),
                grey(ui),
            );
        }
        let zero = self.y(0.0);
        painter.line_segment(
            [pos2(self.plot.left(), zero), pos2(self.plot.right(), zero)],
            Stroke::new(1.0, grey(ui)),
        );
    }
}

/// Note the axis ticks for assistive technology (and tests).
fn note_ticks(ui: &mut Ui, axis: &Axis) {
    super::widgets::a11y_note(ui, &format!("Axis ticks: {}", axis.labels().join("; ")));
}

/// Horizontal bars, largest first (the caller passes them in order).
pub(crate) fn hbars(ui: &mut Ui, items: &[(String, Decimal)], desc: &str) {
    if items.is_empty() {
        return;
    }
    let bar_h = 18.0;
    let height = (bar_h + 6.0) * items.len() as f32 + 8.0;
    let (rect, resp) = area(ui, height, desc);
    let painter = ui.painter_at(rect);
    let label_w = (rect.width() * 0.3).clamp(90.0, 200.0);
    let max = items
        .iter()
        .map(|(_, v)| to_f(*v))
        .fold(0.0f32, f32::max)
        .max(1.0);
    let font = egui::TextStyle::Small.resolve(ui.style());
    let accent = theme::accent(ui.visuals().dark_mode);
    let mut hovered = None;
    for (i, (label, v)) in items.iter().enumerate() {
        let top = rect.top() + 4.0 + i as f32 * (bar_h + 6.0);
        let x0 = rect.left() + label_w;
        let w = ((rect.width() - label_w - 80.0).max(10.0)) * (to_f(*v).max(0.0) / max);
        let bar = Rect::from_min_size(pos2(x0, top), vec2(w.max(1.0), bar_h));
        painter.rect_filled(bar, 2.0, if label == "Other" { grey(ui) } else { accent });
        painter.text(
            pos2(x0 - 6.0, bar.center().y),
            egui::Align2::RIGHT_CENTER,
            label,
            font.clone(),
            ui.visuals().text_color(),
        );
        painter.text(
            pos2(bar.right() + 6.0, bar.center().y),
            egui::Align2::LEFT_CENTER,
            whole(to_f(*v)),
            font.clone(),
            grey(ui),
        );
        let row = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), bar_h));
        if resp.hover_pos().is_some_and(|p| row.contains(p)) {
            hovered = Some(format!("{label}: {}", fmt::group(&v.to_string())));
        }
    }
    if let Some(t) = hovered {
        resp.on_hover_text_at_pointer(t);
    }
}

fn plot_rect(rect: Rect) -> Rect {
    Rect::from_min_max(
        pos2(rect.left() + LEFT, rect.top() + 6.0),
        pos2(rect.right() - 8.0, rect.bottom() - BOTTOM),
    )
}

fn x_labels(ui: &Ui, painter: &egui::Painter, plot: Rect, labels: &[String], centers: &[f32]) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    // The table's short labels: "Oct" with the year under the first month of a year.
    let heads = super::period_table::headers(labels);
    // Thin out labels that would overlap.
    let step = (labels.len() as f32 * 64.0 / plot.width().max(1.0))
        .ceil()
        .max(1.0) as usize;
    for (i, ((year, short), x)) in heads.iter().zip(centers).enumerate() {
        if i % step == 0 || year.is_some() {
            painter.text(
                pos2(*x, plot.bottom() + 3.0),
                egui::Align2::CENTER_TOP,
                short,
                font.clone(),
                grey(ui),
            );
        }
        if let Some(y) = year {
            painter.text(
                pos2(*x, plot.bottom() + 18.0),
                egui::Align2::CENTER_TOP,
                y,
                font.clone(),
                grey(ui),
            );
        }
    }
}

/// Paired bars per period (first series in the accent colour, second in grey) and
/// a line for the third series.
pub(crate) fn paired(ui: &mut Ui, labels: &[String], series: [(&str, &[Decimal]); 3], desc: &str) {
    if labels.is_empty() {
        return;
    }
    let (rect, resp) = area(ui, HEIGHT, desc);
    let painter = ui.painter_at(rect);
    let plot = plot_rect(rect);
    let all = series.iter().flat_map(|(_, v)| v.iter().map(|d| to_f(*d)));
    let axis = Axis::new(all.collect::<Vec<_>>().into_iter(), plot);
    axis.draw(ui, &painter);
    note_ticks(ui, &axis);
    let n = labels.len() as f32;
    let slot = plot.width() / n;
    let bar_w = (slot * 0.32).min(28.0);
    let accent = theme::accent(ui.visuals().dark_mode);
    let colors = [accent, grey(ui)];
    let mut centers = Vec::new();
    let mut line = Vec::new();
    let mut hovered = None;
    for (i, label) in labels.iter().enumerate() {
        let cx = plot.left() + slot * (i as f32 + 0.5);
        centers.push(cx);
        for (k, (name, values)) in series.iter().take(2).enumerate() {
            let v = values.get(i).map_or(0.0, |d| to_f(*d));
            let x = cx + if k == 0 { -bar_w - 1.0 } else { 1.0 };
            let (y0, y1) = (axis.y(0.0), axis.y(v));
            let bar = Rect::from_min_max(pos2(x, y0.min(y1)), pos2(x + bar_w, y0.max(y1)));
            painter.rect_filled(bar, 1.0, colors.get(k).copied().unwrap_or(accent));
            if resp
                .hover_pos()
                .is_some_and(|p| bar.expand(2.0).contains(p))
            {
                let exact = values
                    .get(i)
                    .map(|d| fmt::group(&d.to_string()))
                    .unwrap_or_default();
                hovered = Some(format!("{label} {name}: {exact}"));
            }
        }
        let (name, values) = series[2];
        let v = values.get(i).map_or(0.0, |d| to_f(*d));
        let p = pos2(cx, axis.y(v));
        line.push(p);
        if resp.hover_pos().is_some_and(|h| h.distance(p) < 8.0) {
            let exact = values
                .get(i)
                .map(|d| fmt::group(&d.to_string()))
                .unwrap_or_default();
            hovered = Some(format!("{label} {name}: {exact}"));
        }
    }
    let text = ui.visuals().text_color();
    painter.add(egui::Shape::line(line.clone(), Stroke::new(2.0, text)));
    for p in line {
        painter.circle_filled(p, 3.0, text);
    }
    x_labels(ui, &painter, plot, labels, &centers);
    if let Some(t) = hovered {
        resp.on_hover_text_at_pointer(t);
    }
}

/// Lines per period end; the first series strong in the accent colour, the others
/// lighter.
pub(crate) fn lines(ui: &mut Ui, labels: &[String], series: &[(&str, Vec<Decimal>)], desc: &str) {
    if labels.is_empty() {
        return;
    }
    let (rect, resp) = area(ui, HEIGHT, desc);
    let painter = ui.painter_at(rect);
    let plot = plot_rect(rect);
    let all: Vec<f32> = series
        .iter()
        .flat_map(|(_, v)| v.iter().map(|d| to_f(*d)))
        .collect();
    let axis = Axis::new(all.into_iter(), plot);
    axis.draw(ui, &painter);
    note_ticks(ui, &axis);
    let n = labels.len().max(1) as f32;
    let x = |i: usize| {
        if labels.len() <= 1 {
            plot.center().x
        } else {
            plot.left() + plot.width() * i as f32 / (n - 1.0)
        }
    };
    let accent = theme::accent(ui.visuals().dark_mode);
    let mut hovered = None;
    for (k, (name, values)) in series.iter().enumerate().rev() {
        let (color, width) = if k == 0 {
            (accent, 2.5)
        } else {
            (light(grey(ui)), 1.5)
        };
        let points: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, d)| pos2(x(i), axis.y(to_f(*d))))
            .collect();
        painter.add(egui::Shape::line(points.clone(), Stroke::new(width, color)));
        for (i, p) in points.iter().enumerate() {
            painter.circle_filled(*p, if k == 0 { 3.0 } else { 2.0 }, color);
            if resp.hover_pos().is_some_and(|h| h.distance(*p) < 8.0) {
                let label = labels.get(i).cloned().unwrap_or_default();
                let exact = values
                    .get(i)
                    .map(|d| fmt::group(&d.to_string()))
                    .unwrap_or_default();
                hovered = Some(format!("{label} {name}: {exact}"));
            }
        }
    }
    let centers: Vec<f32> = (0..labels.len()).map(x).collect();
    x_labels(ui, &painter, plot, labels, &centers);
    if let Some(t) = hovered {
        resp.on_hover_text_at_pointer(t);
    }
}
