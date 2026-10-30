//! Tables with one column per period (Income & expenses, Net worth). Category on the
//! left and Total on the right stay fixed; when the periods do not fit, only the
//! period columns scroll sideways. Amount cells are sized to their content, never
//! truncated; zero amounts show as a dimmed "–".

use egui::{RichText, Sense, Ui};

use super::widgets;
use crate::fmt;

const ROW_H: f32 = 26.0;
const HEAD2_H: f32 = 40.0;
const PAD: f32 = 14.0;

/// What a row is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    /// A section heading ("Income"): name only.
    Heading,
    /// An account row; clickable to show its transactions.
    Account,
    /// An account row that opens nothing.
    Plain,
    /// A totals row (bold).
    Total,
}

#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub name: String,
    pub indent: u64,
    pub cells: Vec<String>,
    pub total: Option<String>,
    pub kind: Kind,
}

/// Short header for a period label: months "Oct" (with the year above the first
/// month of each year), quarters "Q4 2026", years "2026", a single date as its day
/// and month in the chosen date format ("10-19" with the year above).
pub(crate) fn short_label(label: &str) -> (Option<String>, String) {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if let Some((y, q)) = label.split_once("-Q") {
        return (None, format!("Q{q} {y}"));
    }
    // A single date (net worth's "today" point): its day and month in the chosen
    // date format, the year above (revision 22).
    if let Ok(d) = label.parse::<mk_core::Date>() {
        return (Some(d.year().to_string()), fmt::date_style().day_month(d));
    }
    match label.split_once('-') {
        Some((y, m)) if m.len() == 2 => {
            let idx = m.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let name = idx.and_then(|i| MONTHS.get(i)).copied().unwrap_or(m);
            (Some(y.to_owned()), name.to_owned())
        }
        _ => (None, label.to_owned()),
    }
}

/// Headers for a list of period labels: the year is shown above the first period
/// and above every January.
pub(crate) fn headers(labels: &[String]) -> Vec<(Option<String>, String)> {
    let mut last_year: Option<String> = None;
    labels
        .iter()
        .map(|l| {
            let (year, short) = short_label(l);
            let shown = match &year {
                Some(y) if last_year.as_ref() != Some(y) => Some(y.clone()),
                _ => None,
            };
            if year.is_some() {
                last_year = year;
            }
            (shown, short)
        })
        .collect()
}

fn is_zero(s: &str) -> bool {
    s.parse::<mk_core::Decimal>().is_ok_and(|d| d.is_zero())
}

fn cell_text(ui: &Ui, amount: &str, strong: bool) -> RichText {
    if is_zero(amount) {
        return RichText::new("–").monospace().color(widgets::muted(ui));
    }
    let t = RichText::new(fmt::group(amount)).monospace();
    if strong { t.strong() } else { t }
}

fn text_w(ui: &Ui, s: &str) -> f32 {
    crate::layout::text_width(ui, s, PAD)
}

/// Draw the table; returns the index of a clicked account row.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    first_title: &str,
    labels: &[String],
    rows: &[Row],
    total_title: Option<&str>,
) -> Option<usize> {
    show_with_year(ui, id, first_title, labels, rows, total_title, None)
}

/// [`show`] with a year shown above the fixed right column's title (net worth's
/// single-date column, revision 22).
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_with_year(
    ui: &mut Ui,
    id: &str,
    first_title: &str,
    labels: &[String],
    rows: &[Row],
    total_title: Option<&str>,
    total_year: Option<&str>,
) -> Option<usize> {
    let heads = headers(labels);
    // Column widths from content (amounts never shrink below their text).
    let widths: Vec<f32> = (0..labels.len())
        .map(|k| {
            let head = heads.get(k).map_or(0.0, |h| text_w(ui, &h.1));
            rows.iter()
                .filter_map(|r| r.cells.get(k))
                .map(|c| text_w(ui, &fmt::group(c)))
                .fold(head.max(56.0), f32::max)
        })
        .collect();
    let total_w = total_title.map(|t| {
        rows.iter()
            .filter_map(|r| r.total.as_deref())
            .map(|c| text_w(ui, &fmt::group(c)))
            .fold(text_w(ui, t).max(72.0), f32::max)
    });
    let name_w = crate::layout::name_column(ui.available_width(), total_w.unwrap_or(0.0));
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // Left: names.
        ui.vertical(|ui| {
            ui.set_width(name_w);
            ui.spacing_mut().item_spacing.y = 0.0;
            let (r, _) = widgets::row_rect(ui, HEAD2_H, Sense::hover());
            crate::layout::put(ui, r, crate::layout::Align::Left, |ui| {
                ui.add(egui::Label::new(RichText::new(first_title).strong()).truncate())
            });
            for (i, row) in rows.iter().enumerate() {
                let sense = if row.kind == Kind::Account {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let (rect, resp) = widgets::row_rect(ui, ROW_H, sense);
                crate::layout::put(ui, rect, crate::layout::Align::Left, |ui| {
                    ui.add_space(crate::layout::indent(row.indent, 14.0));
                    let mut t = RichText::new(&row.name);
                    if matches!(row.kind, Kind::Heading | Kind::Total) {
                        t = t.strong();
                    }
                    ui.add(egui::Label::new(t).truncate())
                        .on_hover_text(&row.name)
                });
                if row.kind == Kind::Account {
                    let name = row.name.clone();
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Show transactions for {name}"),
                        )
                    });
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            }
        });
        // Middle: periods, scrolling sideways when they do not fit.
        let middle_w = crate::layout::remaining(ui.available_width(), total_w.unwrap_or(0.0), 60.0);
        let content_w: f32 = widths.iter().sum();
        let overflow = crate::layout::wider(content_w, middle_w);
        ui.vertical(|ui| {
            ui.set_width(middle_w);
            let visibility = if overflow {
                egui::scroll_area::ScrollBarVisibility::AlwaysVisible
            } else {
                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
            };
            let out = egui::ScrollArea::horizontal()
                .id_salt((id, "periods"))
                .auto_shrink([false, true])
                .scroll_bar_visibility(visibility)
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                        ui.horizontal(|ui| {
                            for (k, (year, short)) in heads.iter().enumerate() {
                                let w = widths.get(k).copied().unwrap_or(60.0);
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(w, HEAD2_H), Sense::hover());
                                let (top, bottom) = crate::layout::split_rows(rect);
                                if let Some(y) = year {
                                    crate::layout::put(
                                        ui,
                                        top,
                                        crate::layout::Align::Right,
                                        |ui| ui.label(widgets::secondary(ui, y.as_str())),
                                    );
                                }
                                crate::layout::put(ui, bottom, crate::layout::Align::Right, |ui| {
                                    ui.label(RichText::new(short.as_str()).strong())
                                })
                                .on_hover_text(labels.get(k).cloned().unwrap_or_default());
                            }
                        });
                        for row in rows {
                            ui.horizontal(|ui| {
                                for (k, w) in widths.iter().enumerate() {
                                    let (rect, _) = ui
                                        .allocate_exact_size(egui::vec2(*w, ROW_H), Sense::hover());
                                    if let Some(c) = row.cells.get(k) {
                                        let t = cell_text(ui, c, row.kind == Kind::Total);
                                        crate::layout::put(
                                            ui,
                                            rect,
                                            crate::layout::Align::Right,
                                            |ui| ui.label(t),
                                        )
                                        .on_hover_text(fmt::group(c));
                                    }
                                }
                            });
                        }
                    });
                });
            if overflow {
                // A fade at a clipped edge shows there is more to scroll to.
                let bg = ui.visuals().panel_fill;
                crate::layout::edge_fades(
                    ui.painter(),
                    out.inner_rect,
                    out.state.clamped_offset().x,
                    out.content_size.x,
                    bg,
                );
                widgets::a11y_note(ui, "Periods scroll sideways");
            }
        });
        // Right: totals.
        if let (Some(title), Some(w)) = (total_title, total_w) {
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (r, _) = widgets::row_rect(ui, HEAD2_H, Sense::hover());
                let (top, bottom) = crate::layout::split_rows(r);
                if let Some(y) = total_year {
                    crate::layout::put(ui, top, crate::layout::Align::Right, |ui| {
                        ui.label(widgets::secondary(ui, y))
                    });
                }
                crate::layout::put(ui, bottom, crate::layout::Align::Right, |ui| {
                    ui.label(RichText::new(title).strong())
                });
                for row in rows {
                    let (rect, _) = widgets::row_rect(ui, ROW_H, Sense::hover());
                    if let Some(t) = &row.total {
                        let text = cell_text(ui, t, row.kind == Kind::Total);
                        crate::layout::put(ui, rect, crate::layout::Align::Right, |ui| {
                            ui.label(text)
                        })
                        .on_hover_text(fmt::group(t));
                    }
                }
            });
        }
    });
    clicked
}
