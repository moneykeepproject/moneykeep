//! MoneyKeep's own small icons, drawn as simple vector shapes with the painter
//! (never font glyphs, so they work with any font). Screen geometry only.
#![allow(clippy::float_arithmetic)]

use gui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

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
    Pin {
        pinned: bool,
    },
    /// Close: an ×.
    Close,
    /// Fast entry: a foot seen from the side with small wings at the heel
    /// (filled when on, outlined when off).
    WingedFoot {
        filled: bool,
    },
    /// Undo: a circular arrow turning counter-clockwise (revision 25).
    Undo,
    /// Redo: a circular arrow turning clockwise.
    Redo,
    /// Calculator: a body, a display strip and 3×3 keys.
    Calculator,
    /// Settings: a gear.
    Gear,
    /// Close book: a closed book with an arrow pointing out of it to the right.
    CloseBook,
    /// A small down-chevron (the Features menu).
    ChevronDown,
    /// A check mark (the checked Features menu item).
    Check,
    /// About MoneyKeep (ui-slint.md): a circle with a small "i".
    Info,
    /// Calculator keys whose signs are drawn rather than typed: ÷ × − ± ⌫.
    Divide,
    Multiply,
    Minus,
    PlusMinus,
    Backspace,
    /// Has receipts (revision 28): a paperclip, two nested rounded loops.
    Paperclip,
    /// Dashboards (revision 31): four tiles in a square.
    Tiles,
    /// A menu of more actions: three dots in a row.
    More,
    /// The startup dashboard: a five-pointed star (filled).
    Star,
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
        Some(super::rail::DASHBOARDS) => Icon::Tiles,
        Some(_) => Icon::Tag,
    }
}

/// A toggle button about one text line high showing a drawn icon: drawn in the
/// selected style when `on`. Its accessible role is a button with a toggled
/// (pressed) state, named `name`.
pub(crate) fn toggle_button(ui: &mut gui::Ui, icon: Icon, on: bool, name: &str) -> gui::Response {
    let side = ui.text_style_height(&gui::TextStyle::Body) + 6.0;
    toggle_button_sized(ui, icon, on, name, side)
}

/// [`toggle_button`] as high as a text button (a dialog's button row, revision 27).
pub(crate) fn row_toggle_button(
    ui: &mut gui::Ui,
    icon: Icon,
    on: bool,
    name: &str,
) -> gui::Response {
    let side = bar_button_side(ui);
    toggle_button_sized(ui, icon, on, name, side)
}

fn toggle_button_sized(
    ui: &mut gui::Ui,
    icon: Icon,
    on: bool,
    name: &str,
    side: f32,
) -> gui::Response {
    let (rect, resp) = ui.allocate_exact_size(gui::vec2(side, side), gui::Sense::click());
    resp.widget_info(|| gui::WidgetInfo::selected(gui::Role::Button, true, on, name));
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

/// An icon button about one text line high (the top bar's Undo, Redo, Calculator,
/// Settings and Close book, revision 25): `tip` on hover (also while disabled),
/// accessible name `name` with `role`; drawn in the selected style when
/// `selected` is `Some(true)`, and dimmed when disabled. A tab-role button also
/// carries its selected state.
pub(crate) fn icon_button(
    ui: &mut gui::Ui,
    icon: Icon,
    name: &str,
    tip: &str,
    enabled: bool,
    selected: Option<bool>,
    role: gui::Role,
) -> gui::Response {
    let side = bar_button_side(ui);
    let sense = if enabled {
        gui::Sense::click()
    } else {
        gui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(gui::vec2(side, side), sense);
    let on = selected == Some(true);
    resp.widget_info(|| match selected {
        Some(s) => gui::WidgetInfo::selected(role, enabled, s, name),
        None => gui::WidgetInfo::labeled(role, enabled, name),
    });
    if role == gui::Role::Tab {
        ui.ctx()
            .accesskit_node_builder(resp.id, |n| n.set_selected(on));
    }
    let visuals = ui.visuals();
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, 4.0, visuals.selection.bg_fill);
        painter.rect_stroke(rect, 4.0, visuals.selection.stroke, StrokeKind::Inside);
    } else if enabled && resp.hovered() {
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
    let color = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    paint(painter, rect.shrink(3.0), icon, color);
    // A disabled button senses hover only, so its tooltip still shows.
    resp.on_hover_text(tip.to_owned())
}

/// The side of a top-bar icon button: the height of a text button, so the bar
/// keeps its height.
fn bar_button_side(ui: &gui::Ui) -> f32 {
    let text = ui.text_style_height(&gui::TextStyle::Button);
    (text + 2.0 * ui.spacing().button_padding.y).max(ui.spacing().interact_size.y)
}

/// In a horizontal line, skip the space that leaves room for exactly `count` icon
/// buttons at the right edge.
pub(crate) fn push_right(ui: &mut gui::Ui, count: usize) {
    let side = bar_button_side(ui);
    let n = count as f32;
    let needed = n * side + (n - 1.0).max(0.0) * ui.spacing().item_spacing.x + 1.0;
    let room = ui.available_size_before_wrap().x - needed;
    if room > 0.0 {
        ui.add_space(room);
    }
}

/// A text button with a small down-chevron that opens a menu (the top bar's
/// Features, revision 25); drawn in the selected style when `selected`.
pub(crate) fn menu_button(ui: &mut gui::Ui, text: &str, selected: bool) -> gui::Response {
    let font = gui::TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let pad = ui.spacing().button_padding;
    let chevron = galley.size().y * 0.7;
    let size = gui::vec2(
        galley.size().x + chevron + 4.0 + 2.0 * pad.x,
        (galley.size().y + 2.0 * pad.y).max(ui.spacing().interact_size.y),
    );
    let (rect, resp) = ui.allocate_exact_size(size, gui::Sense::click());
    resp.widget_info(|| gui::WidgetInfo::labeled(gui::Role::Button, true, text));
    let visuals = ui.visuals();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 4.0, visuals.selection.bg_fill);
    } else if resp.hovered() {
        painter.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if resp.has_focus() {
        painter.rect_stroke(rect, 4.0, visuals.selection.stroke, StrokeKind::Inside);
    }
    let text_pos = Pos2::new(rect.left() + pad.x, rect.center().y - galley.size().y / 2.0);
    painter.galley(text_pos, galley.clone(), color);
    let c = Rect::from_center_size(
        Pos2::new(rect.right() - pad.x - chevron / 2.0, rect.center().y),
        gui::vec2(chevron, chevron),
    );
    paint(painter, c, Icon::ChevronDown, color);
    resp
}

/// A menu item with a check mark when `checked` (accessible as a checkable menu
/// item with its state).
pub(crate) fn menu_item(ui: &mut gui::Ui, text: &str, checked: bool) -> gui::Response {
    let font = gui::TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let pad = ui.spacing().button_padding;
    let check = galley.size().y;
    let size = gui::vec2(
        ui.available_width()
            .max(galley.size().x + check + 6.0 + 2.0 * pad.x),
        (galley.size().y + 2.0 * pad.y).max(ui.spacing().interact_size.y),
    );
    let (rect, resp) = ui.allocate_exact_size(size, gui::Sense::click());
    resp.widget_info(|| {
        gui::WidgetInfo::selected(gui::Role::MenuItemCheckBox, true, checked, text)
    });
    let visuals = ui.visuals();
    let painter = ui.painter();
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if checked {
        let c = Rect::from_min_size(
            Pos2::new(rect.left() + pad.x, rect.center().y - check / 2.0),
            gui::vec2(check, check),
        );
        paint(painter, c.shrink(1.0), Icon::Check, color);
    }
    let text_pos = Pos2::new(
        rect.left() + pad.x + check + 6.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text_pos, galley, color);
    resp
}

/// Paint `icon` inside `rect` (drawn in its central square) in `color`.
pub(crate) fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let sq = Rect::from_center_size(rect.center(), gui::vec2(side, side));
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
        Icon::Tiles => {
            for (x, y) in [(0.12, 0.12), (0.54, 0.12), (0.12, 0.54), (0.54, 0.54)] {
                painter.rect_stroke(
                    Rect::from_min_max(p(x, y), p(x + 0.34, y + 0.34)),
                    side * 0.05,
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
        Icon::More => {
            for x in [0.2, 0.5, 0.8] {
                painter.circle_filled(p(x, 0.5), (side * 0.08).max(1.2), color);
            }
        }
        Icon::Star => {
            // Ten points, alternating outer and inner radius, from the top.
            let c = p(0.5, 0.53);
            let pts: Vec<Pos2> = (0..10)
                .map(|i| {
                    let r = if i % 2 == 0 { side * 0.46 } else { side * 0.19 };
                    let a = std::f32::consts::PI * (i as f32) / 5.0 - std::f32::consts::FRAC_PI_2;
                    Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            // A filled star as triangles from the centre (each is convex).
            for i in 0..10 {
                let a = pts.get(i).copied().unwrap_or(c);
                let b = pts.get((i + 1) % 10).copied().unwrap_or(c);
                painter.add(Shape::convex_polygon(vec![c, a, b], color, Stroke::NONE));
            }
        }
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
        Icon::Info => {
            painter.circle_stroke(p(0.5, 0.5), side * 0.42, stroke);
            painter.circle_filled(p(0.5, 0.3), (side * 0.06).max(1.2), color);
            line(&[(0.5, 0.45), (0.5, 0.75)]);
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
        Icon::Undo | Icon::Redo => {
            // Three quarters of a circle with an arrow head at its open end: the
            // arc runs from the top right round the bottom to the top left, and
            // the head points the way it turns.
            let c = (0.5, 0.55);
            let r = 0.32;
            let n = 20;
            let (from, to) = (-std::f32::consts::FRAC_PI_4, 1.25 * std::f32::consts::PI);
            let arc: Vec<(f32, f32)> = (0..=n)
                .map(|i| {
                    let t = from + (to - from) * (i as f32) / (n as f32);
                    (c.0 + r * t.cos(), c.1 + r * t.sin())
                })
                .collect();
            let arc: Vec<(f32, f32)> = if icon == Icon::Redo {
                arc.into_iter().map(|(x, y)| (1.0 - x, y)).collect()
            } else {
                arc
            };
            line(&arc);
            // Head at the arc's first point (top right for Undo), pointing up.
            let (hx, hy) = arc.first().copied().unwrap_or((0.73, 0.32));
            let dir = if icon == Icon::Redo { -1.0 } else { 1.0 };
            line(&[
                (hx - dir * 0.2, hy - 0.04),
                (hx, hy),
                (hx + dir * 0.02, hy - 0.2),
            ]);
        }
        Icon::Calculator => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.2, 0.06), p(0.8, 0.94)),
                side * 0.08,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_filled(Rect::from_min_max(p(0.3, 0.16), p(0.7, 0.32)), 0.0, color);
            let key = side * 0.07;
            for row in 0..3 {
                for col in 0..3 {
                    let x = 0.33 + 0.17 * col as f32;
                    let y = 0.48 + 0.16 * row as f32;
                    painter.rect_filled(
                        Rect::from_center_size(p(x, y), gui::vec2(key * 1.4, key * 1.4)),
                        0.0,
                        color,
                    );
                }
            }
        }
        Icon::Gear => {
            let c = p(0.5, 0.5);
            let teeth = 8;
            let thick = Stroke::new(side * 0.16, color);
            for i in 0..teeth {
                let t = std::f32::consts::TAU * (i as f32) / (teeth as f32);
                let (s, co) = t.sin_cos();
                painter.line_segment(
                    [
                        Pos2::new(c.x + co * side * 0.26, c.y + s * side * 0.26),
                        Pos2::new(c.x + co * side * 0.44, c.y + s * side * 0.44),
                    ],
                    thick,
                );
            }
            painter.circle_stroke(c, side * 0.27, Stroke::new(side * 0.12, color));
            painter.circle_stroke(c, side * 0.1, stroke);
        }
        Icon::CloseBook => {
            // The book: a cover with its spine on the left.
            painter.rect_stroke(
                Rect::from_min_max(p(0.08, 0.1), p(0.56, 0.9)),
                side * 0.04,
                stroke,
                StrokeKind::Middle,
            );
            line(&[(0.2, 0.1), (0.2, 0.9)]);
            // The arrow leaving it to the right.
            line(&[(0.38, 0.5), (0.94, 0.5)]);
            line(&[(0.78, 0.34), (0.94, 0.5), (0.78, 0.66)]);
        }
        Icon::ChevronDown => {
            line(&[(0.2, 0.36), (0.5, 0.66), (0.8, 0.36)]);
        }
        Icon::Check => {
            line(&[(0.15, 0.52), (0.4, 0.76), (0.86, 0.24)]);
        }
        Icon::Divide => {
            line(&[(0.2, 0.5), (0.8, 0.5)]);
            painter.circle_filled(p(0.5, 0.26), side * 0.07, color);
            painter.circle_filled(p(0.5, 0.74), side * 0.07, color);
        }
        Icon::Multiply => {
            line(&[(0.25, 0.25), (0.75, 0.75)]);
            line(&[(0.75, 0.25), (0.25, 0.75)]);
        }
        Icon::Minus => {
            line(&[(0.2, 0.5), (0.8, 0.5)]);
        }
        Icon::PlusMinus => {
            line(&[(0.2, 0.38), (0.8, 0.38)]);
            line(&[(0.5, 0.12), (0.5, 0.64)]);
            line(&[(0.2, 0.84), (0.8, 0.84)]);
        }
        Icon::Backspace => {
            // A key shape pointing left with an × in it.
            closed(&[
                (0.06, 0.5),
                (0.3, 0.2),
                (0.94, 0.2),
                (0.94, 0.8),
                (0.3, 0.8),
            ]);
            line(&[(0.46, 0.36), (0.74, 0.64)]);
            line(&[(0.74, 0.36), (0.46, 0.64)]);
        }
        Icon::Paperclip => {
            // Outer loop down the right, round the bottom, up the left and round
            // the top; then the inner loop back down.
            line(&[
                (0.62, 0.3),
                (0.62, 0.78),
                (0.58, 0.88),
                (0.5, 0.92),
                (0.42, 0.88),
                (0.38, 0.78),
                (0.38, 0.18),
                (0.42, 0.1),
                (0.5, 0.07),
                (0.6, 0.1),
                (0.7, 0.18),
                (0.7, 0.7),
            ]);
            line(&[
                (0.46, 0.22),
                (0.46, 0.72),
                (0.5, 0.78),
                (0.54, 0.72),
                (0.54, 0.3),
            ]);
        }
    }
}

/// The symbols dashboards and shortcut buttons add to the book-profile list
/// (dashboards.md revision 3), drawn into `rect`. Returns `false` for a name it
/// does not know.
pub(crate) fn paint_named(painter: &Painter, rect: Rect, name: &str, color: Color32) -> bool {
    let side = rect.width().min(rect.height());
    let sq = Rect::from_center_size(rect.center(), gui::vec2(side, side));
    let p = |x: f32, y: f32| Pos2::new(sq.left() + x * side, sq.top() + y * side);
    let stroke = Stroke::new((side / 12.0).clamp(1.2, 3.0), color);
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
    let boxed = |a: (f32, f32), b: (f32, f32)| {
        painter.rect_stroke(
            Rect::from_min_max(p(a.0, a.1), p(b.0, b.1)),
            side * 0.05,
            stroke,
            StrokeKind::Middle,
        );
    };
    match name {
        "register" => {
            // A ledger page: a box with ruled lines and a column rule.
            boxed((0.14, 0.1), (0.86, 0.9));
            for y in [0.32, 0.5, 0.68] {
                line(&[(0.14, y), (0.86, y)]);
            }
            line(&[(0.62, 0.1), (0.62, 0.9)]);
        }
        "report" => {
            // A page with a folded corner and a small bar chart.
            closed(&[
                (0.18, 0.06),
                (0.62, 0.06),
                (0.82, 0.26),
                (0.82, 0.94),
                (0.18, 0.94),
            ]);
            line(&[(0.62, 0.06), (0.62, 0.26), (0.82, 0.26)]);
            for (x, top) in [(0.34, 0.66), (0.5, 0.5), (0.66, 0.58)] {
                line(&[(x, 0.82), (x, top)]);
            }
        }
        "calendar" => {
            boxed((0.1, 0.16), (0.9, 0.9));
            line(&[(0.1, 0.36), (0.9, 0.36)]);
            line(&[(0.3, 0.06), (0.3, 0.24)]);
            line(&[(0.7, 0.06), (0.7, 0.24)]);
            for row in 0..2 {
                for col in 0..3 {
                    let c = p(0.28 + 0.22 * col as f32, 0.54 + 0.2 * row as f32);
                    painter.circle_filled(c, (side * 0.04).max(1.0), color);
                }
            }
        }
        "receipt" => {
            // A slip with a zigzag bottom edge and text lines.
            let mut pts = vec![(0.2, 0.06), (0.8, 0.06)];
            for i in 0..=6 {
                let x = 0.8 - 0.1 * i as f32;
                pts.push((x, if i % 2 == 0 { 0.94 } else { 0.86 }));
            }
            closed(&pts);
            for y in [0.26, 0.42, 0.58] {
                line(&[(0.32, y), (0.68, y)]);
            }
        }
        "camera" => {
            closed(&[
                (0.06, 0.3),
                (0.3, 0.3),
                (0.38, 0.16),
                (0.62, 0.16),
                (0.7, 0.3),
                (0.94, 0.3),
                (0.94, 0.86),
                (0.06, 0.86),
            ]);
            painter.circle_stroke(p(0.5, 0.57), side * 0.17, stroke);
        }
        "calculator" => paint(painter, sq, Icon::Calculator, color),
        "gear" => paint(painter, sq, Icon::Gear, color),
        "dashboard" => paint(painter, sq, Icon::Tiles, color),
        "import" => {
            // A tray with an arrow coming down into it.
            line(&[(0.1, 0.6), (0.1, 0.9), (0.9, 0.9), (0.9, 0.6)]);
            line(&[(0.5, 0.08), (0.5, 0.66)]);
            line(&[(0.3, 0.46), (0.5, 0.66), (0.7, 0.46)]);
        }
        "reconcile" => {
            // A check mark inside a circle.
            painter.circle_stroke(p(0.5, 0.5), side * 0.42, stroke);
            line(&[(0.3, 0.52), (0.44, 0.66), (0.72, 0.36)]);
        }
        "invoice" => {
            boxed((0.16, 0.06), (0.84, 0.94));
            line(&[(0.3, 0.24), (0.56, 0.24)]);
            line(&[(0.3, 0.42), (0.7, 0.42)]);
            line(&[(0.3, 0.56), (0.7, 0.56)]);
            line(&[(0.5, 0.76), (0.7, 0.76)]);
        }
        "bill" => {
            // An envelope.
            boxed((0.06, 0.2), (0.94, 0.8));
            line(&[(0.06, 0.2), (0.5, 0.54), (0.94, 0.2)]);
        }
        "plus" => {
            line(&[(0.5, 0.12), (0.5, 0.88)]);
            line(&[(0.12, 0.5), (0.88, 0.5)]);
        }
        _ => return false,
    }
    true
}
