//! The floating calculator (app-desktop.md revision 25): a small window above all
//! other content, opened from the top bar. Screen geometry only; the arithmetic is
//! exact decimal in [`crate::calc`]. It never runs a command or touches the book.
#![allow(clippy::float_arithmetic)]

use egui::{Align2, Color32, Event, FontId, Id, Key, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::App;
use super::icons::{self, Icon};
use crate::calc::{Calc, Op};

/// The calculator's width in points (scaled with the text size by egui's zoom).
const WIDTH: f32 = 240.0;
/// Its height before the first frame measures it.
const HEIGHT_GUESS: f32 = 330.0;
/// Gap to the window edge for the default position (bottom right).
const MARGIN: f32 = 16.0;

/// Per-user settings of the calculator (app config).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CalculatorConfig {
    /// Top-left corner in logical points; `None` for the default (bottom right).
    #[serde(default)]
    pub pos: Option<[i32; 2]>,
    /// Pinned in place: cannot be dragged and stays open after Esc.
    #[serde(default)]
    pub pinned: bool,
    /// Whether the pinned calculator was open (it reopens at start-up).
    #[serde(default)]
    pub open: bool,
}

/// The calculator's state for this run.
#[derive(Debug, Default)]
pub(crate) struct CalcState {
    pub open: bool,
    pub pinned: bool,
    /// Top-left corner in points.
    pos: Option<Pos2>,
    calc: Calc,
    /// The window's size last frame.
    size: Option<Vec2>,
    /// Ids of the calculator's focusable widgets last frame.
    ids: Vec<Id>,
    /// Move keyboard focus to the display on the next frame.
    focus_display: bool,
    /// The calculator widget that had the keyboard focus at the end of the last
    /// frame (egui drops the focus on Esc before the frame's code runs).
    had_focus: Option<Id>,
}

impl CalcState {
    pub(crate) fn from_config(c: &CalculatorConfig) -> Self {
        Self {
            open: c.pinned && c.open,
            pinned: c.pinned,
            pos: c.pos.map(|[x, y]| pos2(x as f32, y as f32)),
            ..Self::default()
        }
    }
}

/// The display's id (it holds the keyboard focus while the calculator is used).
fn display_id() -> Id {
    Id::unique("calculator-display")
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Digit(u32),
    Point,
    Op(Op),
    Equals,
    Percent,
    Negate,
    Backspace,
    Clear,
}

/// How a key is labelled: text, or a drawn sign for those fonts may lack.
#[derive(Debug, Clone, Copy)]
enum Face {
    Text(&'static str),
    Icon(Icon),
}

/// The keys, row by row: (face, accessible name, action).
const KEYS: [[(Face, &str, Action); 4]; 5] = [
    [
        (Face::Text("C"), "clear", Action::Clear),
        (
            Face::Icon(Icon::Backspace),
            "delete last digit",
            Action::Backspace,
        ),
        (Face::Icon(Icon::PlusMinus), "change sign", Action::Negate),
        (Face::Text("%"), "percent", Action::Percent),
    ],
    [
        (Face::Text("7"), "seven", Action::Digit(7)),
        (Face::Text("8"), "eight", Action::Digit(8)),
        (Face::Text("9"), "nine", Action::Digit(9)),
        (Face::Icon(Icon::Divide), "divide", Action::Op(Op::Div)),
    ],
    [
        (Face::Text("4"), "four", Action::Digit(4)),
        (Face::Text("5"), "five", Action::Digit(5)),
        (Face::Text("6"), "six", Action::Digit(6)),
        (Face::Icon(Icon::Multiply), "multiply", Action::Op(Op::Mul)),
    ],
    [
        (Face::Text("1"), "one", Action::Digit(1)),
        (Face::Text("2"), "two", Action::Digit(2)),
        (Face::Text("3"), "three", Action::Digit(3)),
        (Face::Icon(Icon::Minus), "minus", Action::Op(Op::Sub)),
    ],
    [
        (Face::Text("0"), "zero", Action::Digit(0)),
        (Face::Text("."), "point", Action::Point),
        (Face::Text("="), "equals", Action::Equals),
        (Face::Text("+"), "plus", Action::Op(Op::Add)),
    ],
];

impl Calc {
    fn act(&mut self, a: Action) {
        match a {
            Action::Digit(d) => self.digit(d),
            Action::Point => self.point(),
            Action::Op(op) => self.operation(op),
            Action::Equals => self.equals(),
            Action::Percent => self.percent(),
            Action::Negate => self.negate(),
            Action::Backspace => self.backspace(),
            Action::Clear => self.clear_all(),
        }
    }
}

impl App {
    /// The top bar's Calculator button: open (focused) or close.
    pub(crate) fn toggle_calculator(&mut self, ctx: &egui::Context) {
        if self.calc.open {
            self.close_calculator(ctx);
        } else {
            self.calc.open = true;
            self.calc.focus_display = true;
        }
    }

    fn close_calculator(&mut self, ctx: &egui::Context) {
        self.calc.open = false;
        self.calc.had_focus = None;
        let ids = std::mem::take(&mut self.calc.ids);
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused().filter(|f| ids.contains(f)) {
                m.surrender_focus(f);
            }
        });
    }

    /// Whether the calculator is open (tests and review aids).
    pub fn calculator_open(&self) -> bool {
        self.calc.open
    }

    /// The calculator's top-left corner in points, while it has been shown.
    pub fn calculator_pos(&self) -> Option<Pos2> {
        self.calc.pos
    }

    /// Reset display settings: default position, unpinned.
    pub(crate) fn reset_calculator(&mut self) {
        self.calc.pos = None;
        self.calc.pinned = false;
        self.config.calculator = CalculatorConfig::default();
    }

    /// Write position, pinned and (pinned) open state to the config (debounced
    /// save) when they changed.
    fn persist_calculator(&mut self, now: f64) {
        let want = CalculatorConfig {
            pos: self
                .calc
                .pos
                .map(|p| [p.x.round() as i32, p.y.round() as i32]),
            pinned: self.calc.pinned,
            open: self.calc.pinned && self.calc.open,
        };
        if want != self.config.calculator {
            self.config.calculator = want;
            self.config_dirty_since.get_or_insert(now);
        }
    }

    /// Keys typed while the calculator has focus go to it (and to nothing else).
    /// Called before anything else in the main window reads input.
    pub(crate) fn calculator_keys(&mut self, ctx: &egui::Context) {
        if !self.calc.open {
            return;
        }
        let Some(focused) = self.calc.had_focus else {
            return;
        };
        let on_display = focused == display_id();
        let mut copy = false;
        let mut escape = false;
        let calc = &mut self.calc.calc;
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Text(t) => {
                    let mut used = false;
                    for c in t.chars() {
                        used |= calc.type_char(c);
                    }
                    !used
                }
                Event::Copy => {
                    copy = true;
                    false
                }
                Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    let plain = modifiers.is_none();
                    let handled = match key {
                        // On a focused key, Enter and Space press that key.
                        Key::Enter if on_display && plain => {
                            if *pressed {
                                calc.equals();
                            }
                            true
                        }
                        Key::Backspace if plain => {
                            if *pressed {
                                calc.backspace();
                            }
                            true
                        }
                        Key::Delete if plain => {
                            if *pressed {
                                calc.clear_all();
                            }
                            true
                        }
                        Key::Escape if plain => {
                            escape |= *pressed;
                            true
                        }
                        Key::C if modifiers.command_only() => {
                            copy |= *pressed;
                            true
                        }
                        _ => false,
                    };
                    !handled
                }
                _ => true,
            });
        });
        if copy {
            if let Some(text) = self.calc.calc.copy_text() {
                ctx.copy_text(text);
            }
        }
        if escape {
            // Esc clears the entry first; on an empty entry it closes (unpinned).
            if !self.calc.calc.entry_is_empty() {
                self.calc.calc.clear_entry();
                self.calc.focus_display = true;
            } else if !self.calc.pinned {
                self.close_calculator(ctx);
            } else {
                self.calc.focus_display = true;
            }
        }
    }

    /// Draw the calculator window when open.
    pub(crate) fn calculator_window(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.calc.open {
            self.calc_area(ctx);
        }
        self.persist_calculator(now);
    }

    fn calc_area(&mut self, ctx: &egui::Context) {
        let window = ctx.content_rect();
        let size = self.calc.size.unwrap_or(vec2(WIDTH, HEIGHT_GUESS));
        let default = pos2(
            window.right() - size.x - MARGIN,
            window.bottom() - size.y - MARGIN,
        );
        let pos = keep_inside(self.calc.pos.unwrap_or(default), size, window);
        if self.calc.pos.is_some() {
            self.calc.pos = Some(pos);
        }
        let mut ids = Vec::new();
        let mut drag = Vec2::ZERO;
        let mut close = false;
        let resp = egui::Area::new(Id::unique("calculator"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos)
            .movable(false)
            .constrain(false)
            .show(ctx, |ui| {
                egui::Frame::window(ui.style()).show(ui, |ui| {
                    ui.set_width(WIDTH - 2.0 * ui.style().spacing.window_margin.leftf());
                    let (d, c) = self.title_bar(ui, &mut ids);
                    drag = d;
                    close = c;
                    self.display(ui, &mut ids);
                    self.keypad(ui, &mut ids);
                });
            });
        self.calc.size = Some(resp.response.rect.size());
        self.calc.ids = ids;
        if close {
            self.close_calculator(ctx);
            return;
        }
        if drag != Vec2::ZERO && !self.calc.pinned {
            self.calc.pos = Some(keep_inside(pos + drag, resp.response.rect.size(), window));
        }
        if std::mem::take(&mut self.calc.focus_display) {
            ctx.memory_mut(|m| m.request_focus(display_id()));
        }
        let focused = ctx.memory(|m| m.focused());
        self.calc.had_focus = focused.filter(|f| self.calc.ids.contains(f));
    }

    /// The title line: "Calculator" (drag here to move), Pin and Close. Returns the
    /// drag this frame and whether Close was clicked.
    fn title_bar(&mut self, ui: &mut Ui, ids: &mut Vec<Id>) -> (Vec2, bool) {
        let side = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        let mut drag = Vec2::ZERO;
        let mut close = false;
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let w = (ui.available_width() - 2.0 * (side + spacing)).max(side);
            let (rect, resp) = ui.allocate_exact_size(vec2(w, side), Sense::drag());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TitleBar, true, "Calculator")
            });
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                "Calculator",
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().strong_text_color(),
            );
            if resp.dragged() {
                drag = resp.drag_delta();
            }
            if !self.calc.pinned && resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            let pinned = self.calc.pinned;
            let tip = if pinned { "Unpin" } else { "Pin in place" };
            let pin = icons::toggle_button(ui, Icon::Pin { pinned }, pinned, "Pin in place")
                .on_hover_text(tip);
            ids.push(pin.id);
            if pin.clicked() {
                self.calc.pinned = !pinned;
                self.calc.focus_display = true;
            }
            let x = icons::icon_button(
                ui,
                Icon::Close,
                "Close calculator",
                "Close",
                true,
                None,
                egui::Role::Button,
            );
            ids.push(x.id);
            close = x.clicked();
        });
        (drag, close)
    }

    /// The pending operation and the entry or result, large and right-aligned.
    fn display(&mut self, ui: &mut Ui, ids: &mut Vec<Id>) {
        let body = ui.text_style_height(&egui::TextStyle::Body);
        let big = (body * 1.7).max(20.0);
        let height = body + big + 14.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let resp = ui.interact(rect, display_id(), Sense::click());
        ids.push(resp.id);
        if resp.clicked() {
            resp.request_focus();
        }
        let text = self.calc.calc.display();
        let pending = self.calc.calc.pending();
        let label = format!("Result {text}");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
        ui.ctx().accesskit_node_builder(resp.id, |n| {
            n.set_live(egui::accesskit::Live::Polite);
            n.set_read_only();
            if !pending.is_empty() {
                n.set_description(format!("Pending {pending}"));
            }
        });
        let visuals = ui.visuals();
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, visuals.text_edit_bg_color());
        if resp.has_focus() {
            painter.rect_stroke(
                rect,
                4.0,
                visuals.selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let inner = rect.shrink2(vec2(8.0, 5.0));
        if !pending.is_empty() {
            painter.text(
                inner.right_top(),
                Align2::RIGHT_TOP,
                pending,
                FontId::monospace(body),
                visuals.weak_text_color(),
            );
        }
        let color = if self.calc.calc.error().is_some() {
            crate::theme::decrease_color(visuals.dark_mode)
        } else {
            visuals.strong_text_color()
        };
        // An error message uses the interface font, at a size that fits.
        let font = if self.calc.calc.error().is_some() {
            FontId::proportional(body * 1.2)
        } else {
            FontId::monospace(big)
        };
        painter.text(
            inner.right_bottom(),
            Align2::RIGHT_BOTTOM,
            text,
            font,
            color,
        );
    }

    fn keypad(&mut self, ui: &mut Ui, ids: &mut Vec<Id>) {
        let gap = 4.0;
        let body = ui.text_style_height(&egui::TextStyle::Body);
        let key_h = body + 14.0;
        ui.add_space(gap);
        let width = ui.available_width();
        let key_w = (width - 3.0 * gap) / 4.0;
        let mut pressed = None;
        for row in KEYS {
            let (line, _) = ui.allocate_exact_size(vec2(width, key_h), Sense::hover());
            for (i, (face, name, action)) in row.into_iter().enumerate() {
                let x = line.left() + i as f32 * (key_w + gap);
                let rect = Rect::from_min_size(pos2(x, line.top()), vec2(key_w, key_h));
                let resp = ui.interact(rect, Id::unique(("calculator-key", name)), Sense::click());
                ids.push(resp.id);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                paint_key(ui, rect, &resp, face, matches!(action, Action::Equals));
                if resp.clicked() {
                    pressed = Some(action);
                }
            }
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
        ui.add_space(gap);
        let copy = ui
            .add_sized(vec2(width, key_h), egui::Button::new("Copy"))
            .on_hover_text("Copy the result");
        ids.push(copy.id);
        if copy.clicked() {
            if let Some(text) = self.calc.calc.copy_text() {
                ui.ctx().copy_text(text);
            }
            self.calc.focus_display = true;
        }
        if let Some(a) = pressed {
            self.calc.calc.act(a);
            // Keep typing after a click: the display takes the focus back.
            self.calc.focus_display = true;
        }
    }
}

/// Paint one key like a button, with its text or drawn sign.
fn paint_key(ui: &Ui, rect: Rect, resp: &egui::Response, face: Face, primary: bool) {
    let style = ui.style().interact(resp);
    let visuals = ui.visuals();
    let fill = if primary {
        visuals.selection.bg_fill
    } else {
        style.weak_bg_fill
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(rect, 4.0, style.bg_stroke, egui::StrokeKind::Inside);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.0),
            4.0,
            visuals.selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    let color: Color32 = visuals.text_color();
    match face {
        Face::Text(t) => {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                t,
                FontId::monospace(ui.text_style_height(&egui::TextStyle::Body) * 1.15),
                color,
            );
        }
        Face::Icon(icon) => {
            let side = (rect.height() - 12.0).clamp(8.0, 18.0);
            icons::paint(
                painter,
                Rect::from_center_size(rect.center(), vec2(side, side)),
                icon,
                color,
            );
        }
    }
}

/// `pos` moved so a window of `size` there lies fully inside `area` (top-left
/// wins when it cannot fit), in whole points so a remembered position comes back
/// exactly.
fn keep_inside(pos: Pos2, size: Vec2, area: Rect) -> Pos2 {
    let axis = |p: f32, lo: f32, hi: f32, len: f32| {
        let lo = lo.ceil();
        p.round().clamp(lo, (hi - len).floor().max(lo))
    };
    pos2(
        axis(pos.x, area.left(), area.right(), size.x),
        axis(pos.y, area.top(), area.bottom(), size.y),
    )
}
