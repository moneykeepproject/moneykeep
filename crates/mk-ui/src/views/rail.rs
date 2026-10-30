//! The accounts tab rail and the pane that slides out from it (app-desktop.md
//! revision 23). Screen geometry and timing only; amounts come from the account list
//! as text.
#![allow(clippy::float_arithmetic)]

use egui::{Color32, Rect, RichText, Sense, Ui, pos2, vec2};

use super::home::{self, GROUPS};
use super::icons::{self, Icon};
use super::{App, View};

/// Width of the rail in points at normal text sizes (scaled with the text size by
/// egui's zoom).
const RAIL_WIDTH: f32 = 40.0;
/// At large text sizes the rail stops growing at about this many logical pixels,
/// so the main area keeps its room (layout rule 1).
const RAIL_MAX_PIXELS: f32 = 48.0;
/// The narrowest the rail gets, in points.
const RAIL_MIN: f32 = 24.0;
/// The icons' size in points at most.
const ICON: f32 = 18.0;

/// The rail's width in points at the current zoom (text size).
fn rail_width(ctx: &egui::Context) -> f32 {
    (RAIL_MAX_PIXELS / ctx.zoom_factor().max(0.5)).clamp(RAIL_MIN, RAIL_WIDTH)
}
/// Height of one tab.
const TAB_HEIGHT: f32 = 36.0;
/// The pane's width when the user has not resized it.
pub(crate) const DEFAULT_WIDTH: f32 = 260.0;
/// The narrowest the pane can be dragged.
const MIN_WIDTH: f32 = 160.0;
/// Resting the pointer on a tab this long opens the pane.
const HOVER_OPEN_SECS: f64 = 3.0;
/// An unpinned pane closes after the pointer has been away this long.
const AUTO_CLOSE_SECS: f64 = 1.0;
/// The slide in or out.
const SLIDE_SECS: f32 = 0.15;
/// Width of the grab strip on the pane's right edge.
const HANDLE: f32 = 6.0;

/// A rail tab: `None` is All accounts, `Some(i)` the sidebar group `GROUPS[i]`, and
/// `Some(DASHBOARDS)` the Dashboards tab (revision 31).
pub(crate) type Tab = Option<usize>;

/// The Dashboards tab's index (above every group's).
pub(crate) const DASHBOARDS: usize = 99;

/// Per-user settings of the pane (app config).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AccountsPaneConfig {
    /// Docked beside the rail rather than floating over the main area.
    #[serde(default)]
    pub pinned: bool,
    /// The group shown last (its name; empty for All accounts).
    #[serde(default)]
    pub group: String,
    /// Whether the pinned pane was open (an unpinned pane always starts closed).
    #[serde(default)]
    pub open: bool,
}

/// The tab named in the config (unknown names read as All accounts).
fn tab_of(name: &str) -> Tab {
    if name == "Dashboards" {
        return Some(DASHBOARDS);
    }
    GROUPS.iter().position(|g| *g == name)
}

fn tab_name(tab: Tab) -> &'static str {
    if tab == Some(DASHBOARDS) {
        return "Dashboards";
    }
    tab.and_then(|i| GROUPS.get(i).copied())
        .unwrap_or("All accounts")
}

/// The pane's state for this run.
#[derive(Debug, Default)]
pub(crate) struct PaneState {
    pub open: bool,
    pub pinned: bool,
    /// The group shown (or last shown).
    pub group: Tab,
    /// The tab under the pointer, since when, and whether its 3-second hover has
    /// already acted.
    hover: Option<(Tab, f64, bool)>,
    /// When the pointer left the rail and the pane (unpinned pane).
    outside_since: Option<f64>,
    /// The pointer has been over the rail or pane, or moved, since the pane opened
    /// (so a pane opened from the keyboard does not close by itself).
    armed: bool,
    /// The pane's edge is being dragged.
    resizing: bool,
    /// The tab whose tooltip was dismissed with Esc (until the pointer leaves it).
    tip_dismissed: Option<Tab>,
}

impl PaneState {
    /// The state at start-up: a pinned pane that was open reopens; an unpinned one
    /// starts closed.
    pub(crate) fn from_config(c: &AccountsPaneConfig) -> Self {
        Self {
            open: c.pinned && c.open,
            pinned: c.pinned,
            group: tab_of(&c.group),
            ..Self::default()
        }
    }
}

impl App {
    pub(crate) fn open_pane(&mut self, tab: Tab) {
        self.pane.open = true;
        self.pane.group = tab;
        self.pane.outside_since = None;
        self.pane.armed = false;
    }

    pub(crate) fn close_pane(&mut self) {
        self.pane.open = false;
        self.pane.outside_since = None;
        self.pane.resizing = false;
    }

    /// Reset display settings: unpinned, closed, All accounts (the width is reset
    /// with the other panel widths).
    pub(crate) fn reset_pane(&mut self) {
        self.close_pane();
        self.pane.pinned = false;
        self.pane.group = None;
        self.config.accounts_pane = AccountsPaneConfig::default();
    }

    /// The pane's width in points: the remembered one, within its limits.
    fn pane_width(&self, max: f32) -> f32 {
        self.config
            .panels
            .sidebar
            .map_or(DEFAULT_WIDTH, crate::layout::width_points)
            .clamp(MIN_WIDTH, max.max(MIN_WIDTH))
    }

    /// Write the pane's settings to the config (debounced save) when they changed.
    fn persist_pane(&mut self, now: f64) {
        let want = AccountsPaneConfig {
            pinned: self.pane.pinned,
            group: self
                .pane
                .group
                .map(|g| tab_name(Some(g)))
                .unwrap_or_default()
                .to_owned(),
            open: self.pane.pinned && self.pane.open,
        };
        if want != self.config.accounts_pane {
            self.config.accounts_pane = want;
            self.config_dirty_since.get_or_insert(now);
        }
    }
}

/// The rail and the pane. Called by the main window before the main area, so the
/// tabs come first in the focus order and a docked pane takes its room.
pub(crate) fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    // Ctrl+B toggles the pane on the last group shown.
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::B)) {
        if app.pane.open {
            app.close_pane();
        } else {
            app.open_pane(app.pane.group);
        }
    }
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let data = home::sidebar_data(app);
    let rail = egui::Panel::left("accounts-rail")
        .exact_size(rail_width(&ctx))
        .resizable(false)
        .show_separator_line(true)
        .frame(egui::Frame::new().fill(ui.visuals().panel_fill))
        .show(ui, |ui| tabs(app, ui, &data, now, esc))
        .response
        .rect;

    let window = ctx.content_rect();
    let narrow = crate::layout::narrow(window.width());
    // A pinned pane is docked; in a narrow window (large text) it floats so the main
    // area keeps its room, but stays open.
    let docked = app.pane.pinned && !narrow;
    let width = app.pane_width(window.width() / 2.0);
    let shown = ctx.animate_bool_with_time(
        egui::Id::unique("accounts-pane-slide"),
        app.pane.open,
        SLIDE_SECS,
    );
    if esc && app.pane.open && !app.pane.pinned {
        app.close_pane();
    }
    let mut pane_rect = Rect::NOTHING;
    if shown > 0.0 {
        let left = rail.right() - (1.0 - shown) * width;
        let full = Rect::from_min_size(pos2(left, rail.top()), vec2(width, rail.height()));
        let clip = Rect::from_min_max(pos2(rail.right(), rail.top()), window.max);
        pane_rect = full.intersect(clip);
        if docked {
            egui::Panel::left("accounts-pane-docked")
                .exact_size((width * shown).max(1.0))
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| pane(app, ui, &data, full, clip, rail, false));
        } else {
            egui::Area::new(egui::Id::unique("accounts-pane-floating"))
                .order(egui::Order::Foreground)
                .fixed_pos(full.min)
                .constrain(false)
                .show(&ctx, |ui| pane(app, ui, &data, full, clip, rail, true));
        }
    }
    auto_close(app, &ctx, rail, pane_rect, now);
    app.persist_pane(now);
}

/// The tabs: All accounts and one per group with accounts.
fn tabs(app: &mut App, ui: &mut Ui, data: &home::SidebarData, now: f64, esc: bool) {
    // Dashboards first (revision 31): its tooltip lists the dashboards.
    let names = super::dashboard::names(app);
    let mut list: Vec<(Tab, String, String)> = vec![
        (
            Some(DASHBOARDS),
            format!("Dashboards\n{}", names.join("\n")),
            "Dashboards".to_owned(),
        ),
        (None, "All accounts".to_owned(), "All accounts".to_owned()),
    ];
    for gi in 0..GROUPS.len() {
        if let Some(title) = home::group_title(data, gi) {
            let name = match home::group_total(data, gi) {
                Some(total) => format!("{}, {total}", tab_name(Some(gi))),
                None => tab_name(Some(gi)).to_owned(),
            };
            list.push((Some(gi), title, name));
        }
    }
    let mut hovered: Option<Tab> = None;
    ui.add_space(6.0);
    for (tab, tip, name) in list {
        let size = vec2(ui.available_width(), TAB_HEIGHT);
        let (cell, resp) = ui.allocate_exact_size(size, Sense::click());
        let rect = cell.shrink2(vec2(3.0, 1.0));
        let selected = app.pane.open && app.pane.group == tab;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, &name));
        // A tab's state is "selected" (egui writes widget selection as toggled).
        ui.ctx()
            .accesskit_node_builder(resp.id, |n| n.set_selected(selected));
        let visuals = ui.visuals();
        let fill = if selected {
            visuals.selection.bg_fill
        } else if resp.hovered() {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, fill);
        if resp.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.0),
                4.0,
                visuals.selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let text = visuals.text_color();
        // The icon keeps its size in a narrowed rail, within the tab.
        let side = (rect.width() - 6.0).clamp(8.0, ICON);
        icons::paint(
            painter,
            Rect::from_center_size(rect.center(), vec2(side, side)),
            icons::for_group(tab),
            text,
        );
        let resp = if app.pane.tip_dismissed == Some(tab) {
            resp
        } else {
            resp.on_hover_ui(|ui| {
                // Selectable text keeps the tooltip open while the pointer is on it.
                ui.style_mut().interaction.selectable_labels = true;
                ui.label(tip.as_str());
            })
        };
        if resp.hovered() {
            hovered = Some(tab);
        }
        if resp.clicked() {
            if selected {
                app.close_pane();
            } else {
                app.open_pane(tab);
            }
            // A click settles it: the hover timer does not act on this tab again.
            if let Some(h) = app.pane.hover.as_mut() {
                h.2 = true;
            }
        }
    }
    match hovered {
        Some(tab) => {
            if esc {
                app.pane.tip_dismissed = Some(tab);
            }
            match app.pane.hover {
                Some((t, since, fired)) if t == tab => {
                    if !fired {
                        if crate::layout::elapsed(now, since, HOVER_OPEN_SECS) {
                            if !(app.pane.open && app.pane.group == tab) {
                                app.open_pane(tab);
                            }
                            app.pane.hover = Some((t, since, true));
                        } else {
                            ui.ctx()
                                .request_repaint_after(remaining(now, since, HOVER_OPEN_SECS));
                        }
                    }
                }
                _ => {
                    app.pane.hover = Some((tab, now, false));
                    app.pane.tip_dismissed = app.pane.tip_dismissed.filter(|d| *d == tab);
                    ui.ctx()
                        .request_repaint_after(remaining(now, now, HOVER_OPEN_SECS));
                }
            }
        }
        None => {
            app.pane.hover = None;
            app.pane.tip_dismissed = None;
        }
    }
}

/// Time left until `secs` after `since`, for a repaint request.
fn remaining(now: f64, since: f64, secs: f64) -> std::time::Duration {
    std::time::Duration::from_secs_f64((since + secs - now).clamp(0.01, secs))
}

/// The pane: header with Pin and Close, the account list, and the resize edge.
/// `full` is the pane's rect (it slides left of the rail while animating), `clip`
/// what may be drawn.
#[allow(clippy::too_many_arguments)]
fn pane(
    app: &mut App,
    ui: &mut Ui,
    data: &home::SidebarData,
    full: Rect,
    clip: Rect,
    rail: Rect,
    floating: bool,
) {
    ui.set_clip_rect(clip);
    let visuals = ui.visuals().clone();
    let painter = ui.painter().clone();
    if floating {
        painter.add(visuals.popup_shadow.as_shape(full, 0.0));
    }
    painter.rect_filled(full, 0.0, visuals.panel_fill);
    painter.line_segment(
        [full.right_top(), full.right_bottom()],
        visuals.widgets.noninteractive.bg_stroke,
    );
    // Taking the whole rect keeps clicks on the pane from reaching what is below.
    ui.allocate_rect(full, Sense::hover());
    let inner = full.shrink2(vec2(8.0, 6.0));
    let before = app.view.clone();
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(inner.expand(2.0).intersect(clip));
        header(app, ui);
        ui.separator();
        if app.pane.group == Some(DASHBOARDS) {
            super::dashboard::list_pane(app, ui);
        } else {
            home::sidebar(app, ui, data, app.pane.group);
        }
    });
    // Clicking an account opens its register (a dashboard, the dashboard); an
    // unpinned pane then slides away.
    let opened = matches!(
        app.view,
        View::Register { .. } | View::Dashboard { .. } | View::Home
    );
    if app.view != before && opened && !app.pane.pinned {
        app.close_pane();
    }
    // The right edge resizes the pane; the width is remembered per user.
    let handle = Rect::from_min_max(pos2(full.right() - HANDLE, full.top()), full.right_bottom());
    let resp = ui.interact(
        handle,
        egui::Id::unique("accounts-pane-edge"),
        Sense::drag(),
    );
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        painter.line_segment(
            [handle.center_top(), handle.center_bottom()],
            visuals.selection.stroke,
        );
    }
    app.pane.resizing = resp.dragged();
    if resp.dragged() {
        if let Some(p) = ui.ctx().pointer_interact_pos() {
            let max = (ui.ctx().content_rect().width() / 2.0).max(MIN_WIDTH);
            let w = crate::layout::whole_width((p.x - rail.right()).clamp(MIN_WIDTH, max));
            if app.config.panels.sidebar != Some(w) {
                app.config.panels.sidebar = Some(w);
                let now = ui.input(|i| i.time);
                app.config_dirty_since.get_or_insert(now);
            }
        }
    }
}

/// The group name, and the Pin and Close buttons on the right.
fn header(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tab_name(app.pane.group)).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, Icon::Close, "Close", "Close account list").clicked() {
                app.close_pane();
            }
            let pinned = app.pane.pinned;
            let tip = if pinned {
                "Let it slide away"
            } else {
                "Keep open"
            };
            if icon_button(ui, Icon::Pin { pinned }, tip, tip).clicked() {
                app.pane.pinned = !pinned;
                app.pane.outside_since = None;
            }
        });
    });
}

/// A small button showing a drawn icon.
fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, name: &str) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let visuals = ui.visuals();
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            3.0,
            visuals.selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    icons::paint(ui.painter(), rect.shrink(3.0), icon, visuals.text_color());
    resp.on_hover_text(tip)
}

/// An unpinned pane closes once the pointer has been outside the rail and the pane
/// for about a second (not while its edge is dragged or a text field or menu in it
/// is in use).
fn auto_close(app: &mut App, ctx: &egui::Context, rail: Rect, pane: Rect, now: f64) {
    if !app.pane.open || app.pane.pinned {
        app.pane.outside_since = None;
        return;
    }
    let (pos, moved) =
        ctx.input(|i| (i.pointer.hover_pos(), i.pointer.delta() != egui::Vec2::ZERO));
    let inside = pos.is_some_and(|p| rail.contains(p) || pane.contains(p));
    let busy = app.pane.resizing
        || egui::Popup::is_any_open(ctx)
        || (ctx.text_edit_focused() && focus_in(ctx, pane));
    if inside || busy {
        app.pane.armed |= inside;
        app.pane.outside_since = None;
        return;
    }
    app.pane.armed |= moved;
    if !app.pane.armed {
        return;
    }
    let since = *app.pane.outside_since.get_or_insert(now);
    if crate::layout::elapsed(now, since, AUTO_CLOSE_SECS) {
        app.close_pane();
    } else {
        ctx.request_repaint_after(remaining(now, since, AUTO_CLOSE_SECS));
    }
}

/// Whether the focused widget is inside `rect`.
fn focus_in(ctx: &egui::Context, rect: Rect) -> bool {
    ctx.memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|r| rect.intersects(r.rect))
}
