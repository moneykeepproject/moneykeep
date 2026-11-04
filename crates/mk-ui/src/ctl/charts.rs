//! Report charts as view-model drawings: accent colour and neutral greys, axes
//! labelled in whole currency units, and an accessible description of the series
//! with the axis ticks. The tables under them always hold the exact numbers.
//!
//! Geometry is worked out in pixels for the width the chart will get and handed
//! over in the drawing's 0–1000 box, so labels keep their size and spacing.
#![allow(clippy::float_arithmetic)]

use std::fmt::Write as _;

use mk_core::Decimal;

pub(crate) use crate::base::period::ticks;

use super::ui::{Align, Chart, ChartLabel, ChartPath, LegendEntry, Ui};
use crate::fmt;

pub(crate) const HEIGHT: i32 = 190;
const LEFT: f64 = 76.0;
const BOTTOM: f64 = 36.0;
/// Series indices the views map to theme colours.
const ACCENT: i32 = 0;
const GRID: i32 = -2;
const MUTED: i32 = -3;
const TEXT: i32 = -4;
/// Approximate width of one caption character in pixels.
const CHAR_W: f64 = 7.0;

fn to_f(d: Decimal) -> f64 {
    d.to_string().parse().unwrap_or(0.0)
}

/// Whole currency units with thousands separators.
fn whole(v: f64) -> String {
    let d = Decimal::from_f64_retain(v.round())
        .unwrap_or_default()
        .round();
    fmt::group(&d.to_string())
}

/// Pixel space of one chart, mapped to the 0–1000 drawing box.
struct Geo {
    w: f64,
    h: f64,
}

impl Geo {
    fn x(&self, px: f64) -> i32 {
        (px * 1000.0 / self.w).round() as i32
    }
    fn y(&self, px: f64) -> i32 {
        (px * 1000.0 / self.h).round() as i32
    }
    fn pt(&self, x: f64, y: f64) -> String {
        format!("{} {}", self.x(x), self.y(y))
    }
    fn rect(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
        format!(
            "M {} L {} L {} L {} Z ",
            self.pt(x0, y0),
            self.pt(x1, y0),
            self.pt(x1, y1),
            self.pt(x0, y1)
        )
    }
    /// A small square marker standing for a dot.
    fn dot(&self, x: f64, y: f64, r: f64) -> String {
        self.rect(x - r, y - r, x + r, y + r)
    }
}

/// The plot area in pixels.
#[derive(Clone, Copy)]
struct Plot {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Plot {
    fn new(w: f64, h: f64) -> Self {
        Self {
            left: LEFT,
            top: 10.0,
            right: w - 8.0,
            bottom: h - BOTTOM,
        }
    }
    fn width(&self) -> f64 {
        self.right - self.left
    }
}

/// Value axis on round ticks.
struct Axis {
    lo: f64,
    hi: f64,
    ticks: Vec<f64>,
    plot: Plot,
}

impl Axis {
    fn new(values: impl Iterator<Item = f64>, plot: Plot) -> Self {
        let (mut lo, mut hi) = (0.0f64, 0.0f64);
        for v in values {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        let ticks = ticks(lo, hi);
        let lo = ticks.first().copied().unwrap_or(0.0);
        let hi = ticks.last().copied().unwrap_or(1.0);
        Self {
            lo,
            hi,
            ticks,
            plot,
        }
    }
    fn y(&self, v: f64) -> f64 {
        let span = if self.hi > self.lo {
            self.hi - self.lo
        } else {
            1.0
        };
        self.plot.bottom - (v - self.lo) / span * (self.plot.bottom - self.plot.top)
    }
    fn note(&self) -> String {
        let labels: Vec<String> = self.ticks.iter().map(|t| whole(*t)).collect();
        format!("Axis ticks: {}", labels.join("; "))
    }
    fn draw(&self, g: &Geo, c: &mut Chart) {
        let mut grid = String::new();
        for t in &self.ticks {
            let y = self.y(*t);
            let _ = write!(
                grid,
                "M {} L {} ",
                g.pt(self.plot.left, y),
                g.pt(self.plot.right, y)
            );
            c.labels.push(ChartLabel {
                text: whole(*t),
                x: g.x(self.plot.left - 6.0),
                y: g.y(y),
                align: Align::Right,
            });
        }
        c.paths.push(ChartPath {
            commands: grid,
            stroke: Some(0),
            stroke_width: 1,
            series: GRID,
            ..ChartPath::default()
        });
        let zero = self.y(0.0);
        c.paths.push(ChartPath {
            commands: format!(
                "M {} L {}",
                g.pt(self.plot.left, zero),
                g.pt(self.plot.right, zero)
            ),
            stroke: Some(0),
            stroke_width: 1,
            series: MUTED,
            ..ChartPath::default()
        });
        c.note = self.note();
    }
}

fn text_w(t: &str) -> f64 {
    t.chars().count() as f64 * CHAR_W
}

/// Period labels under the plot: the table's short labels, the year under the first
/// labelled point and each new year's first month, never overlapping, the last
/// point always labelled.
fn x_labels(g: &Geo, plot: Plot, labels: &[String], centers: &[f64], c: &mut Chart) {
    let heads = crate::base::period::headers(labels);
    let (lo, hi) = (plot.left - 4.0, plot.right + 6.0);
    let place = |text: &str, x: f64| {
        let w = text_w(text);
        let left = (x - w / 2.0).clamp(lo, (hi - w).max(lo));
        (left, left + w)
    };
    let gap = 8.0;
    let mut chosen: Vec<usize> = Vec::new();
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for (i, ((_, short), x)) in heads.iter().zip(centers).enumerate() {
        let r = place(short, *x);
        if spans.last().is_none_or(|p| r.0 >= p.1 + gap) {
            chosen.push(i);
            spans.push(r);
        }
    }
    let last = heads.len().saturating_sub(1);
    if !heads.is_empty()
        && chosen.last() != Some(&last)
        && let (Some((_, short)), Some(x)) = (heads.get(last), centers.get(last))
    {
        let r = place(short, *x);
        while spans.last().is_some_and(|p| p.1 + gap > r.0) {
            spans.pop();
            chosen.pop();
        }
        chosen.push(last);
        spans.push(r);
    }
    let mut year_spans: Vec<(f64, f64)> = Vec::new();
    for (n, i) in chosen.iter().enumerate() {
        let (Some((year, short)), Some(x)) = (heads.get(*i), centers.get(*i)) else {
            continue;
        };
        let r = place(short, *x);
        c.labels.push(ChartLabel {
            text: short.clone(),
            x: g.x(r.0),
            y: g.y(plot.bottom + 11.0),
            align: Align::Left,
        });
        let year = year.clone().or_else(|| {
            (n == 0)
                .then(|| labels.get(*i).and_then(|l| l.get(..4)).map(str::to_owned))
                .flatten()
                .filter(|y| !short.contains(y.as_str()))
        });
        if let Some(y) = year {
            let yr = place(&y, *x);
            if year_spans.last().is_none_or(|p| yr.0 >= p.1 + gap) {
                c.labels.push(ChartLabel {
                    text: y,
                    x: g.x(yr.0),
                    y: g.y(plot.bottom + 27.0),
                    align: Align::Left,
                });
                year_spans.push(yr);
            }
        }
    }
}

/// Horizontal bars, largest first (the caller passes them in order).
pub(crate) fn hbars(ui: &mut Ui, width: i32, items: &[(String, Decimal)], desc: &str) {
    if items.is_empty() {
        return;
    }
    let bar_h = 18.0;
    let h = (bar_h + 6.0) * items.len() as f64 + 8.0;
    let w = f64::from(width.max(240));
    let g = Geo { w, h };
    let label_w = (w * 0.3).clamp(90.0, 200.0);
    let max = items
        .iter()
        .map(|(_, v)| to_f(*v))
        .fold(0.0f64, f64::max)
        .max(1.0);
    let mut c = Chart {
        height: h as i32,
        ..Chart::default()
    };
    let (mut main, mut other) = (String::new(), String::new());
    for (i, (label, v)) in items.iter().enumerate() {
        let top = 4.0 + i as f64 * (bar_h + 6.0);
        let x0 = label_w;
        let bw = ((w - label_w - 80.0).max(10.0) * (to_f(*v).max(0.0) / max)).max(1.0);
        let path = g.rect(x0, top, x0 + bw, top + bar_h);
        if label == "Other" {
            other.push_str(&path);
        } else {
            main.push_str(&path);
        }
        let shown = if text_w(label) > label_w - 10.0 {
            let keep = ((label_w - 10.0) / CHAR_W).max(4.0) as usize;
            format!(
                "{}…",
                label
                    .chars()
                    .take(keep.saturating_sub(1))
                    .collect::<String>()
            )
        } else {
            label.clone()
        };
        c.labels.push(ChartLabel {
            text: shown,
            x: g.x(x0 - 6.0),
            y: g.y(top + bar_h / 2.0),
            align: Align::Right,
        });
        c.labels.push(ChartLabel {
            text: whole(to_f(*v)),
            x: g.x(x0 + bw + 6.0),
            y: g.y(top + bar_h / 2.0),
            align: Align::Left,
        });
    }
    for (cmd, series) in [(main, ACCENT), (other, MUTED)] {
        if !cmd.is_empty() {
            c.paths.push(ChartPath {
                commands: cmd,
                fill: Some(0),
                series,
                ..ChartPath::default()
            });
        }
    }
    ui.chart(desc, c);
}

/// Paired bars per period (first series in the accent colour, second in grey) and
/// a line for the third series.
pub(crate) fn paired(
    ui: &mut Ui,
    width: i32,
    labels: &[String],
    series: [(&str, &[Decimal]); 3],
    desc: &str,
) {
    paired_sized(ui, width, HEIGHT, labels, series, desc);
}

/// [`paired`] at a given height (a dashboard block sizes it to itself).
pub(crate) fn paired_sized(
    ui: &mut Ui,
    width: i32,
    height: i32,
    labels: &[String],
    series: [(&str, &[Decimal]); 3],
    desc: &str,
) {
    if labels.is_empty() {
        return;
    }
    let (w, h) = (
        f64::from(width.max(240)),
        f64::from(height).max(BOTTOM + 40.0),
    );
    let g = Geo { w, h };
    let plot = Plot::new(w, h);
    let all: Vec<f64> = series
        .iter()
        .flat_map(|(_, v)| v.iter().map(|d| to_f(*d)))
        .collect();
    let axis = Axis::new(all.into_iter(), plot);
    let mut c = Chart {
        height: h as i32,
        ..Chart::default()
    };
    axis.draw(&g, &mut c);
    let n = labels.len() as f64;
    let slot = plot.width() / n;
    let bar_w = (slot * 0.32).min(28.0);
    let mut centers = Vec::new();
    let mut bars = [String::new(), String::new()];
    let mut line = String::new();
    let mut dots = String::new();
    for i in 0..labels.len() {
        let cx = plot.left + slot * (i as f64 + 0.5);
        centers.push(cx);
        for (k, (_, values)) in series.iter().take(2).enumerate() {
            let v = values.get(i).map_or(0.0, |d| to_f(*d));
            let x = cx + if k == 0 { -bar_w - 1.0 } else { 1.0 };
            let (y0, y1) = (axis.y(0.0), axis.y(v));
            if let Some(b) = bars.get_mut(k) {
                b.push_str(&g.rect(x, y0.min(y1), x + bar_w, y0.max(y1)));
            }
        }
        let v = series[2].1.get(i).map_or(0.0, |d| to_f(*d));
        let y = axis.y(v);
        let _ = write!(line, "{} {} ", if i == 0 { "M" } else { "L" }, g.pt(cx, y));
        dots.push_str(&g.dot(cx, y, 3.0));
    }
    for (k, cmd) in bars.into_iter().enumerate() {
        c.paths.push(ChartPath {
            commands: cmd,
            fill: Some(0),
            series: if k == 0 { ACCENT } else { MUTED },
            label: series.get(k).map(|x| x.0.to_owned()).unwrap_or_default(),
            ..ChartPath::default()
        });
    }
    c.paths.push(ChartPath {
        commands: line,
        stroke: Some(0),
        stroke_width: 2,
        series: TEXT,
        label: series[2].0.to_owned(),
        ..ChartPath::default()
    });
    c.paths.push(ChartPath {
        commands: dots,
        fill: Some(0),
        series: TEXT,
        ..ChartPath::default()
    });
    x_labels(&g, plot, labels, &centers, &mut c);
    c.legend = vec![
        LegendEntry {
            series: ACCENT,
            text: series[0].0.to_owned(),
            ..LegendEntry::default()
        },
        LegendEntry {
            series: MUTED,
            text: series[1].0.to_owned(),
            ..LegendEntry::default()
        },
        LegendEntry {
            series: TEXT,
            text: series[2].0.to_owned(),
            ..LegendEntry::default()
        },
    ];
    ui.chart(desc, c);
}

/// Lines per period end; the first series strong in the accent colour, the others
/// lighter.
pub(crate) fn lines(
    ui: &mut Ui,
    width: i32,
    labels: &[String],
    series: &[(&str, Vec<Decimal>)],
    desc: &str,
) {
    lines_sized(ui, width, HEIGHT, labels, series, desc);
}

/// [`lines`] at a given height (a dashboard block sizes it to itself).
pub(crate) fn lines_sized(
    ui: &mut Ui,
    width: i32,
    height: i32,
    labels: &[String],
    series: &[(&str, Vec<Decimal>)],
    desc: &str,
) {
    if labels.is_empty() {
        return;
    }
    let (w, h) = (
        f64::from(width.max(240)),
        f64::from(height).max(BOTTOM + 40.0),
    );
    let g = Geo { w, h };
    let plot = Plot::new(w, h);
    let all: Vec<f64> = series
        .iter()
        .flat_map(|(_, v)| v.iter().map(|d| to_f(*d)))
        .collect();
    let axis = Axis::new(all.into_iter(), plot);
    let mut c = Chart {
        height: h as i32,
        ..Chart::default()
    };
    axis.draw(&g, &mut c);
    let n = labels.len().max(1) as f64;
    let x = |i: usize| {
        if labels.len() <= 1 {
            (plot.left + plot.right) / 2.0
        } else {
            plot.left + plot.width() * i as f64 / (n - 1.0)
        }
    };
    for (k, (name, values)) in series.iter().enumerate().rev() {
        let mut line = String::new();
        let mut dots = String::new();
        for (i, d) in values.iter().enumerate() {
            let (px, py) = (x(i), axis.y(to_f(*d)));
            let _ = write!(line, "{} {} ", if i == 0 { "M" } else { "L" }, g.pt(px, py));
            dots.push_str(&g.dot(px, py, if k == 0 { 3.0 } else { 2.0 }));
        }
        let s = if k == 0 { ACCENT } else { MUTED };
        if values.len() > 1 {
            c.paths.push(ChartPath {
                commands: line,
                stroke: Some(0),
                stroke_width: if k == 0 { 3 } else { 2 },
                series: s,
                label: (*name).to_owned(),
                ..ChartPath::default()
            });
        }
        c.paths.push(ChartPath {
            commands: dots,
            fill: Some(0),
            series: s,
            ..ChartPath::default()
        });
    }
    let centers: Vec<f64> = (0..labels.len()).map(x).collect();
    x_labels(&g, plot, labels, &centers, &mut c);
    if series.len() > 1 {
        c.legend = series
            .iter()
            .enumerate()
            .map(|(k, (name, _))| LegendEntry {
                series: if k == 0 { ACCENT } else { MUTED },
                text: (*name).to_owned(),
                ..LegendEntry::default()
            })
            .collect();
    }
    ui.chart(desc, c);
}

/// A small line without axes (a block's twelve-month trend).
pub(crate) fn sparkline(ui: &mut Ui, width: i32, height: i32, values: &[Decimal], desc: &str) {
    if values.len() < 2 {
        return;
    }
    let (w, h) = (f64::from(width.max(60)), f64::from(height.max(16)));
    let g = Geo { w, h };
    let lo = values.iter().map(|v| to_f(*v)).fold(f64::MAX, f64::min);
    let hi = values.iter().map(|v| to_f(*v)).fold(f64::MIN, f64::max);
    let span = (hi - lo).max(1.0);
    let n = (values.len() - 1) as f64;
    let mut line = String::new();
    for (i, v) in values.iter().enumerate() {
        let x = 2.0 + (w - 4.0) * i as f64 / n;
        let y = h - 2.0 - (to_f(*v) - lo) / span * (h - 4.0);
        let _ = write!(line, "{} {} ", if i == 0 { "M" } else { "L" }, g.pt(x, y));
    }
    let c = Chart {
        height: h as i32,
        paths: vec![ChartPath {
            commands: line,
            stroke: Some(0),
            stroke_width: 2,
            series: ACCENT,
            ..ChartPath::default()
        }],
        ..Chart::default()
    };
    ui.next().width(width);
    ui.chart(desc, c);
}
