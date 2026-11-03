//! Containers: frames, grids, scroll areas, panels, dialogs, popups, combo boxes.

use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::Rc;

use crate::context::{
    Context, ItemKind, ItemOut, LayerId, Order, Role, Sense, ShapeKind, ShapeOut,
};
use crate::geom::{Align, Align2, Margin, Pos2, Rect, Vec2, pos2, vec2};
use crate::input::{Id, Key};
use crate::response::{InnerResponse, Response};
use crate::style::{Color32, Stroke, Style, TextStyle};
use crate::text::WidgetText;
use crate::ui::{GridCtx, Layout, Ui};

// ----- Frame --------------------------------------------------------------------------

/// A background, border and margin around content.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub fill: Color32,
    pub stroke: Stroke,
    pub corner_radius: f32,
    pub inner_margin: Margin,
    pub outer_margin: Margin,
}

impl Frame {
    pub const NONE: Frame = Frame {
        fill: Color32::TRANSPARENT,
        stroke: Stroke::NONE,
        corner_radius: 0.0,
        inner_margin: Margin::ZERO,
        outer_margin: Margin::ZERO,
    };
    pub fn new() -> Self {
        Frame::NONE
    }
    pub fn none() -> Self {
        Frame::NONE
    }
    pub fn window(style: &Style) -> Self {
        Frame {
            fill: style.visuals.window_fill,
            stroke: style.visuals.window_stroke,
            corner_radius: style.visuals.window_corner_radius.0,
            inner_margin: style.spacing.window_margin,
            outer_margin: Margin::ZERO,
        }
    }
    pub fn popup(style: &Style) -> Self {
        Frame {
            fill: style.visuals.window_fill,
            stroke: style.visuals.window_stroke,
            corner_radius: 6.0,
            inner_margin: style.spacing.menu_margin,
            outer_margin: Margin::ZERO,
        }
    }
    pub fn menu(style: &Style) -> Self {
        Frame::popup(style)
    }
    pub fn group(style: &Style) -> Self {
        Frame {
            fill: Color32::TRANSPARENT,
            stroke: style.visuals.widgets.noninteractive.bg_stroke,
            corner_radius: 4.0,
            inner_margin: Margin::same(6),
            outer_margin: Margin::ZERO,
        }
    }
    pub fn central_panel(style: &Style) -> Self {
        Frame {
            fill: style.visuals.panel_fill,
            inner_margin: Margin::same(8),
            ..Frame::NONE
        }
    }
    pub fn side_top_panel(style: &Style) -> Self {
        Frame {
            fill: style.visuals.panel_fill,
            inner_margin: Margin::symmetric(8, 4),
            ..Frame::NONE
        }
    }
    pub fn canvas(style: &Style) -> Self {
        Frame {
            fill: style.visuals.extreme_bg_color,
            stroke: style.visuals.widgets.noninteractive.bg_stroke,
            corner_radius: 4.0,
            inner_margin: Margin::same(2),
            outer_margin: Margin::ZERO,
        }
    }
    pub fn fill(mut self, c: Color32) -> Self {
        self.fill = c;
        self
    }
    pub fn stroke(mut self, s: impl Into<Stroke>) -> Self {
        self.stroke = s.into();
        self
    }
    pub fn corner_radius(mut self, r: impl Into<crate::geom::CornerRadius>) -> Self {
        self.corner_radius = r.into().0;
        self
    }
    pub fn inner_margin(mut self, m: impl Into<Margin>) -> Self {
        self.inner_margin = m.into();
        self
    }
    pub fn outer_margin(mut self, m: impl Into<Margin>) -> Self {
        self.outer_margin = m.into();
        self
    }
    pub fn shadow(self, _s: Shadow) -> Self {
        self
    }
    pub fn multiply_with_opacity(self, _o: f32) -> Self {
        self
    }

    /// Lay out `add` inside the frame.
    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let outer = ui.child_frame();
        let frame = Rect::from_min_max(
            outer.min + self.outer_margin.left_top(),
            outer.max - vec2(self.outer_margin.right, self.outer_margin.bottom),
        );
        let bg = self.reserve(ui);
        let inner = Rect::from_min_max(
            frame.min + self.inner_margin.left_top(),
            frame.max - vec2(self.inner_margin.right, self.inner_margin.bottom),
        );
        let layout = *ui.layout();
        let mut child = ui.child(
            inner,
            Layout::top_down(Align::Min).with_cross_justify(layout.cross_justify),
            None,
        );
        let r = add(&mut child);
        let content = child.min_rect;
        let rect = Rect::from_min_max(
            content.min - self.inner_margin.left_top(),
            content.max + vec2(self.inner_margin.right, self.inner_margin.bottom),
        );
        self.paint(ui, bg, rect);
        let alloc = Rect::from_min_max(
            rect.min - self.outer_margin.left_top(),
            rect.max + vec2(self.outer_margin.right, self.outer_margin.bottom),
        );
        ui.advance_child(alloc, outer);
        InnerResponse::new(
            r,
            Response::new(
                &ui.ctx,
                ui.layer,
                child.id,
                rect,
                ui.clip,
                Sense::hover(),
                ui.enabled,
                None,
            ),
        )
    }

    pub(crate) fn reserve(&self, ui: &Ui) -> Option<usize> {
        if ui.invisible {
            return None;
        }
        Some(ui.ctx.add_shape(ui.layer.index, ShapeOut::default()))
    }

    pub(crate) fn paint(&self, ui: &Ui, slot: Option<usize>, rect: Rect) {
        let Some(slot) = slot else {
            return;
        };
        let (fill, stroke, radius, clip) = (self.fill, self.stroke, self.corner_radius, ui.clip);
        ui.ctx.edit_shape(ui.layer.index, slot, |s| {
            *s = ShapeOut {
                kind: ShapeKind::Rect,
                rect,
                clip,
                fill,
                stroke,
                radius,
                ..Default::default()
            };
        });
    }
}

/// A drop shadow (not drawn).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shadow;

impl Shadow {
    pub const NONE: Shadow = Shadow;
    /// Shadows are not drawn.
    pub fn as_shape(
        &self,
        _rect: Rect,
        _radius: impl Into<crate::geom::CornerRadius>,
    ) -> crate::painter::Shape {
        crate::painter::Shape::Noop
    }
}

// ----- Grid ---------------------------------------------------------------------------

/// Widgets in rows and aligned columns; call [`Ui::end_row`] after each row.
#[derive(Debug, Clone)]
pub struct Grid {
    id: Id,
    num_cols: usize,
    spacing: Option<Vec2>,
    striped: bool,
    min_col: f32,
    min_row: f32,
}

impl Grid {
    pub fn new(id: impl Hash) -> Self {
        Grid {
            id: Id::new(id),
            num_cols: 0,
            spacing: None,
            striped: false,
            min_col: 0.0,
            min_row: 0.0,
        }
    }
    pub fn num_columns(mut self, n: usize) -> Self {
        self.num_cols = n;
        self
    }
    pub fn spacing(mut self, s: impl Into<Vec2>) -> Self {
        self.spacing = Some(s.into());
        self
    }
    pub fn striped(mut self, s: bool) -> Self {
        self.striped = s;
        self
    }
    pub fn min_col_width(mut self, w: f32) -> Self {
        self.min_col = w;
        self
    }
    pub fn min_row_height(mut self, h: f32) -> Self {
        self.min_row = h;
        self
    }
    pub fn max_col_width(self, _w: f32) -> Self {
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let id = ui.id.with(self.id);
        let frame = ui.child_frame();
        let spacing = self.spacing.unwrap_or(ui.style.spacing.item_spacing);
        let (prev_widths, prev_heights) = ui.ctx.with(|c| {
            (
                c.mem.grids.get(&id).cloned().unwrap_or_default(),
                c.mem.grid_rows.get(&id).cloned().unwrap_or_default(),
            )
        });
        let stripe = ui.style.visuals.faint_bg_color;
        let g = Rc::new(RefCell::new(GridCtx {
            spacing,
            min_col: self.min_col,
            min_row: self.min_row.max(ui.style.spacing.interact_size.y),
            prev_widths: prev_widths.clone(),
            widths: Vec::new(),
            prev_heights: prev_heights.clone(),
            heights: Vec::new(),
            col: 0,
            row: 0,
            left: frame.left(),
            row_top: frame.top(),
            row_bottom: frame.top(),
            striped: self.striped,
            stripe,
            num_cols: self.num_cols,
        }));
        let mut child = ui.child(frame, Layout::left_to_right(Align::Center), Some(id));
        child.grid = Some(g.clone());
        let mut s = (*child.style).clone();
        s.spacing.item_spacing = spacing;
        child.style = std::sync::Arc::new(s);
        let r = add(&mut child);
        let (widths, heights) = {
            let g = g.borrow();
            (g.widths.clone(), g.heights.clone())
        };
        let changed = widths.len() != prev_widths.len()
            || widths
                .iter()
                .zip(&prev_widths)
                .any(|(a, b)| (a - b).abs() > 0.5)
            || heights.len() != prev_heights.len()
            || heights
                .iter()
                .zip(&prev_heights)
                .any(|(a, b)| (a - b).abs() > 0.5);
        ui.ctx.with(|c| {
            c.mem.grids.insert(id, widths);
            c.mem.grid_rows.insert(id, heights);
        });
        if changed {
            ui.ctx.request_discard("grid sizes changed");
        }
        let rect = child.min_rect;
        ui.advance_child(rect, frame);
        InnerResponse::new(
            r,
            Response::new(
                &ui.ctx,
                ui.layer,
                id,
                rect,
                ui.clip,
                Sense::hover(),
                ui.enabled,
                None,
            ),
        )
    }
}

// ----- ScrollArea ---------------------------------------------------------------------

/// When scroll bars show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollBarVisibility {
    AlwaysHidden,
    #[default]
    VisibleWhenNeeded,
    AlwaysVisible,
}

/// The scroll position of a scroll area.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollState {
    pub offset: Vec2,
}

impl ScrollState {
    pub fn clamped_offset(&self) -> Vec2 {
        self.offset
    }
}

/// What a shown scroll area reports.
#[derive(Debug)]
pub struct ScrollAreaOutput<R> {
    pub inner: R,
    pub id: Id,
    pub state: ScrollState,
    pub content_size: Vec2,
    pub inner_rect: Rect,
}

/// Content that scrolls when it does not fit.
#[derive(Debug, Clone)]
pub struct ScrollArea {
    vertical: bool,
    horizontal: bool,
    id_salt: Option<Id>,
    max_height: f32,
    max_width: f32,
    min_scrolled_height: f32,
    min_scrolled_width: f32,
    auto_shrink: [bool; 2],
    visibility: ScrollBarVisibility,
    stick_to_bottom: bool,
    offset: Option<Vec2>,
    enabled: bool,
}

impl ScrollArea {
    fn new(horizontal: bool, vertical: bool) -> Self {
        ScrollArea {
            vertical,
            horizontal,
            id_salt: None,
            max_height: f32::INFINITY,
            max_width: f32::INFINITY,
            min_scrolled_height: 64.0,
            min_scrolled_width: 64.0,
            auto_shrink: [true, true],
            visibility: ScrollBarVisibility::VisibleWhenNeeded,
            stick_to_bottom: false,
            offset: None,
            enabled: true,
        }
    }
    pub fn vertical() -> Self {
        ScrollArea::new(false, true)
    }
    pub fn horizontal() -> Self {
        ScrollArea::new(true, false)
    }
    pub fn both() -> Self {
        ScrollArea::new(true, true)
    }
    pub fn neither() -> Self {
        ScrollArea::new(false, false)
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.id_salt = Some(Id::new(s));
        self
    }
    pub fn id_source(self, s: impl Hash) -> Self {
        self.id_salt(s)
    }
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = h;
        self
    }
    pub fn max_width(mut self, w: f32) -> Self {
        self.max_width = w;
        self
    }
    pub fn min_scrolled_height(mut self, h: f32) -> Self {
        self.min_scrolled_height = h;
        self
    }
    pub fn min_scrolled_width(mut self, w: f32) -> Self {
        self.min_scrolled_width = w;
        self
    }
    pub fn auto_shrink(mut self, a: impl Into<[bool; 2]>) -> Self {
        self.auto_shrink = a.into();
        self
    }
    pub fn scroll_bar_visibility(mut self, v: ScrollBarVisibility) -> Self {
        self.visibility = v;
        self
    }
    pub fn stick_to_bottom(mut self, s: bool) -> Self {
        self.stick_to_bottom = s;
        self
    }
    pub fn vertical_scroll_offset(mut self, o: f32) -> Self {
        self.offset = Some(vec2(self.offset.map_or(0.0, |v| v.x), o));
        self
    }
    pub fn horizontal_scroll_offset(mut self, o: f32) -> Self {
        self.offset = Some(vec2(o, self.offset.map_or(0.0, |v| v.y)));
        self
    }
    pub fn scroll_offset(mut self, o: Vec2) -> Self {
        self.offset = Some(o);
        self
    }
    pub fn enable_scrolling(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn drag_to_scroll(self, _d: bool) -> Self {
        self
    }
    pub fn animated(self, _a: bool) -> Self {
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
        self.show_viewport(ui, |ui, _| add(ui))
    }

    /// Fixed-height rows: only the rows in view are laid out.
    pub fn show_rows<R>(
        self,
        ui: &mut Ui,
        row_height: f32,
        total_rows: usize,
        add: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
    ) -> ScrollAreaOutput<R> {
        let step = row_height + ui.style.spacing.item_spacing.y;
        self.show_viewport(ui, |ui, viewport| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let (first, last) = {
                let first = (viewport.min.y / step).floor().max(0.0) as usize;
                let last = ((viewport.max.y / step).ceil().max(0.0) as usize + 1).min(total_rows);
                (first.min(total_rows), last)
            };
            #[allow(clippy::cast_precision_loss)]
            let total = (total_rows as f32 * step - ui.style.spacing.item_spacing.y).max(0.0);
            #[allow(clippy::cast_precision_loss)]
            let skip = first as f32 * step;
            let top = ui.max_rect.top();
            ui.cursor.y = top + skip;
            let r = add(ui, first..last.max(first));
            ui.set_min_height(total);
            r
        })
    }

    /// Content told which part of it is in view (in content coordinates).
    pub fn show_viewport<R>(
        self,
        ui: &mut Ui,
        add: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> ScrollAreaOutput<R> {
        let id = ui
            .id
            .with(self.id_salt.unwrap_or_else(|| Id::new("scroll_area")));
        let frame = ui.child_frame();
        let bar = ui.style.spacing.scroll.bar_width;
        let (prev_content, prev_view, mut offset) = ui.ctx.with(|c| {
            (
                c.mem
                    .sizes
                    .get(&id.with("content"))
                    .copied()
                    .unwrap_or_default(),
                c.mem.sizes.get(&id.with("view")).copied(),
                c.mem.offsets.get(&id).copied().unwrap_or_default(),
            )
        });
        if let Some(o) = self.offset {
            offset = o;
        }
        if !self.horizontal {
            offset.x = 0.0;
        }
        if !self.vertical {
            offset.y = 0.0;
        }
        let avail_w = frame.width().min(self.max_width).max(0.0);
        let avail_h = frame.height().min(self.max_height);
        let max_h = if avail_h.is_finite() {
            avail_h.max(0.0)
        } else {
            prev_content.y
        };
        let show_v = self.vertical
            && match self.visibility {
                ScrollBarVisibility::AlwaysHidden => false,
                ScrollBarVisibility::AlwaysVisible => true,
                ScrollBarVisibility::VisibleWhenNeeded => prev_content.y > max_h + 0.5,
            };
        let content_w = (avail_w - if show_v { bar } else { 0.0 }).max(0.0);
        let view_guess_h = prev_view.map_or(max_h, |v| v.y.min(max_h).max(0.0));
        let viewport_guess = Rect::from_min_size(frame.min, vec2(content_w, view_guess_h.max(1.0)));
        // The wheel area goes under the content.
        let wheel_item = if self.enabled && (self.vertical || self.horizontal) && !ui.invisible {
            Some(ui.ctx.add_item(
                ui.layer.index,
                ItemOut {
                    id: id.with("wheel"),
                    kind: ItemKind::Hit,
                    rect: viewport_guess,
                    clip: ui.clip,
                    enabled: true,
                    wheel: true,
                    ..Default::default()
                },
            ))
        } else {
            None
        };
        let start = ui.ctx.counts(ui.layer.index);
        let content_rect = Rect::from_min_size(frame.min - offset, vec2(content_w, max_h.max(1.0)));
        let mut child = ui.child(
            content_rect,
            Layout::top_down(Align::Min),
            Some(id.with("content")),
        );
        child.set_clip_rect(ui.clip.intersect(Rect::from_min_size(
            frame.min,
            vec2(content_w, max_h.max(1.0)),
        )));
        let viewport = Rect::from_min_size(pos2(offset.x, offset.y), vec2(content_w, view_guess_h));
        let inner = add(&mut child, viewport);
        let content_size = (child.min_rect.max - content_rect.min).max(Vec2::ZERO);
        let view_h = if self.auto_shrink[1] {
            content_size.y.min(max_h)
        } else {
            max_h
        };
        let view_h = view_h
            .max(self.min_scrolled_height.min(content_size.y))
            .min(if avail_h.is_finite() {
                avail_h.max(0.0)
            } else {
                f32::INFINITY
            });
        let view_w = if self.auto_shrink[0] && !self.horizontal {
            content_size
                .x
                .min(content_w)
                .max(content_w.min(content_size.x))
        } else {
            content_w
        };
        let view_w = if self.auto_shrink[0] {
            view_w
        } else {
            content_w
        };
        let viewport_rect = Rect::from_min_size(frame.min, vec2(content_w, view_h));
        // Scrolling.
        let mut new_offset = offset;
        if let Some(w) = ui.ctx.take_wheel(id.with("wheel")) {
            if self.vertical {
                new_offset.y -= w.y;
            }
            if self.horizontal {
                new_offset.x -= if w.x != 0.0 {
                    w.x
                } else if !self.vertical {
                    w.y
                } else {
                    0.0
                };
            }
        }
        let scroll_to = ui
            .ctx
            .with(|c| c.mem.rects.get(&Id::new("mk-gui-scroll-to")).copied());
        let content_right = content_rect.left() + content_size.x.max(content_w);
        let fits_x = r_fits(scroll_to, viewport_rect.left(), viewport_rect.right());
        if let Some(r) = scroll_to
            && r.top() >= content_rect.top() - 1.0
            && r.bottom() <= content_rect.top() + content_size.y + 1.0
            && if self.horizontal {
                r.left() >= content_rect.left() - 1.0 && r.right() <= content_right + 1.0
            } else {
                fits_x
            }
        {
            if self.vertical {
                if r.top() < viewport_rect.top() {
                    new_offset.y -= viewport_rect.top() - r.top();
                } else if r.bottom() > viewport_rect.bottom() {
                    new_offset.y += r.bottom() - viewport_rect.bottom();
                }
            }
            if self.horizontal {
                if r.left() < viewport_rect.left() {
                    new_offset.x -= viewport_rect.left() - r.left();
                } else if r.right() > viewport_rect.right() {
                    new_offset.x += r.right() - viewport_rect.right();
                }
            }
            ui.ctx
                .with(|c| c.mem.rects.remove(&Id::new("mk-gui-scroll-to")));
        }
        let max_off = vec2(
            (content_size.x - view_w).max(0.0),
            (content_size.y - view_h).max(0.0),
        );
        let bar_rect = Rect::from_min_size(
            pos2(frame.left() + content_w, frame.top()),
            vec2(bar, view_h),
        );
        let need_v = self.vertical && content_size.y > view_h + 0.5;
        let show_bar = show_v || (need_v && self.visibility != ScrollBarVisibility::AlwaysHidden);
        if show_bar && need_v && !ui.invisible {
            let len = (view_h * view_h / content_size.y.max(1.0))
                .max(ui.style.spacing.scroll.handle_min_length)
                .min(view_h);
            let travel = (view_h - len).max(0.0);
            let frac = if max_off.y > 0.0 {
                new_offset.y / max_off.y
            } else {
                0.0
            };
            let handle = Rect::from_min_size(
                pos2(
                    bar_rect.left() + 2.0,
                    bar_rect.top() + travel * frac.clamp(0.0, 1.0),
                ),
                vec2((bar - 4.0).max(2.0), len),
            );
            let track = ui.style.visuals.extreme_bg_color;
            let hid = id.with("handle");
            let hovered = ui.ctx.hovered(hid);
            let w = &ui.style.visuals.widgets;
            let color = if hovered {
                w.hovered.fg_stroke.color
            } else {
                w.inactive.fg_stroke.color
            };
            let p = ui.painter().clone();
            p.rect_filled(bar_rect, 0.0, track);
            p.rect_filled(handle, (bar / 2.0).min(6.0), color);
            ui.emit(
                ItemOut {
                    id: id.with("bar"),
                    kind: ItemKind::Hit,
                    role: Role::ScrollBar,
                    rect: bar_rect,
                    label: "Scroll bar".to_owned(),
                    a11y: true,
                    enabled: true,
                    ..Default::default()
                },
                Sense::hover(),
            );
            let resp = ui.interact(handle, hid, Sense::drag());
            ui.ctx.edit_item(
                ui.layer.index,
                resp.item.get().unwrap_or(usize::MAX),
                |it| it.hover = true,
            );
            if resp.dragged() || resp.drag_stopped() {
                let d = resp.drag_delta().y;
                if travel > 0.0 {
                    new_offset.y += d * max_off.y / travel;
                }
            }
        }
        if self.stick_to_bottom
            && (offset.y - (prev_content.y - prev_view.map_or(view_h, |v| v.y))).abs() < 2.0
        {
            new_offset.y = max_off.y;
        }
        new_offset = new_offset.max(Vec2::ZERO).min(max_off);
        if (new_offset - offset).length() > 0.01 {
            ui.ctx
                .translate_since(ui.layer.index, start, offset - new_offset);
            ui.ctx.request_repaint();
        }
        ui.ctx
            .clip_since(ui.layer.index, start, viewport_rect.intersect(ui.clip));
        if let Some(i) = wheel_item {
            ui.ctx
                .edit_item(ui.layer.index, i, |it| it.rect = viewport_rect);
        }
        let used_w = content_w
            + if (show_bar && need_v) || show_v {
                bar
            } else {
                0.0
            };
        let alloc = Rect::from_min_size(
            frame.min,
            vec2(
                if self.auto_shrink[0] {
                    used_w.min(content_size.x + bar)
                } else {
                    used_w
                },
                view_h,
            ),
        );
        let alloc = if self.auto_shrink[0] {
            Rect::from_min_size(frame.min, vec2(used_w.min(avail_w), view_h))
        } else {
            alloc
        };
        ui.ctx.with(|c| {
            c.mem.sizes.insert(id.with("content"), content_size);
            c.mem.sizes.insert(id.with("view"), vec2(content_w, view_h));
            c.mem.offsets.insert(id, new_offset);
        });
        if prev_view.is_none_or(|v| (v.y - view_h).abs() > 0.5)
            || (prev_content - content_size).length() > 0.5
        {
            ui.ctx.request_discard("scroll area size");
        }
        ui.advance_child(alloc, frame);
        ScrollAreaOutput {
            inner,
            id,
            state: ScrollState { offset: new_offset },
            content_size,
            inner_rect: viewport_rect,
        }
    }
}

/// Whether `r` lies within `left..=right` (with a point to spare).
fn r_fits(r: Option<Rect>, left: f32, right: f32) -> bool {
    r.is_some_and(|r| r.left() >= left - 1.0 && r.right() <= right + 1.0)
}

// ----- Panels -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// A panel along one edge of its parent; the parent keeps the rest.
#[derive(Debug, Clone)]
pub struct Panel {
    side: Side,
    id: Id,
    resizable: bool,
    default_size: Option<f32>,
    exact: Option<f32>,
    min: f32,
    max: f32,
    separator: bool,
    frame: Option<Frame>,
}

impl Panel {
    fn new(side: Side, id: impl Hash) -> Self {
        Panel {
            side,
            id: Id::new(id),
            resizable: false,
            default_size: None,
            exact: None,
            min: 60.0,
            max: f32::INFINITY,
            separator: true,
            frame: None,
        }
    }
    pub fn left(id: impl Hash) -> Self {
        Panel::new(Side::Left, id)
    }
    pub fn right(id: impl Hash) -> Self {
        Panel::new(Side::Right, id)
    }
    pub fn top(id: impl Hash) -> Self {
        Panel::new(Side::Top, id)
    }
    pub fn bottom(id: impl Hash) -> Self {
        Panel::new(Side::Bottom, id)
    }
    pub fn resizable(mut self, r: bool) -> Self {
        self.resizable = r;
        self
    }
    pub fn default_size(mut self, s: f32) -> Self {
        self.default_size = Some(s);
        self
    }
    pub fn default_width(self, s: f32) -> Self {
        self.default_size(s)
    }
    pub fn exact_size(mut self, s: f32) -> Self {
        self.exact = Some(s);
        self
    }
    pub fn exact_width(self, s: f32) -> Self {
        self.exact_size(s)
    }
    pub fn exact_height(self, s: f32) -> Self {
        self.exact_size(s)
    }
    pub fn min_size(mut self, s: f32) -> Self {
        self.min = s;
        self
    }
    pub fn max_size(mut self, s: f32) -> Self {
        self.max = s;
        self
    }
    pub fn size_range(mut self, r: std::ops::RangeInclusive<f32>) -> Self {
        self.min = *r.start();
        self.max = *r.end();
        self
    }
    pub fn show_separator_line(mut self, s: bool) -> Self {
        self.separator = s;
        self
    }
    pub fn frame(mut self, f: Frame) -> Self {
        self.frame = Some(f);
        self
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.id = Id::new(s);
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.show_inside(ui, add)
    }

    pub fn show_inside<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let id = ui.id.with(self.id);
        let area = ui.max_rect;
        let frame = self
            .frame
            .unwrap_or_else(|| Frame::side_top_panel(&ui.style));
        let horizontal = matches!(self.side, Side::Left | Side::Right);
        let stored = ui.ctx.with(|c| c.mem.floats.get(&id).copied());
        // An exact size is used as given; otherwise the remembered or default
        // size within the limits.
        let size = match self.exact {
            Some(e) => e,
            None => stored
                .or(self.default_size)
                .unwrap_or(if horizontal { 200.0 } else { 0.0 })
                .clamp(self.min.min(self.max), self.max),
        };
        let mut rect = match self.side {
            Side::Left => Rect::from_min_size(area.min, vec2(size, area.height())),
            Side::Right => Rect::from_min_max(pos2(area.right() - size, area.top()), area.max),
            Side::Top => Rect::from_min_size(area.min, vec2(area.width(), area.height())),
            Side::Bottom => Rect::from_min_max(pos2(area.left(), area.bottom() - size), area.max),
        };
        let bg = frame.reserve(ui);
        let mut inner = Rect::from_min_max(
            rect.min + frame.inner_margin.left_top(),
            rect.max - vec2(frame.inner_margin.right, frame.inner_margin.bottom),
        );
        // The separator line takes the panel's last point.
        if self.separator && self.side == Side::Left {
            inner.max.x -= 1.0;
        } else if self.separator && self.side == Side::Right {
            inner.min.x += 1.0;
        }
        let mut child = ui.child(inner, Layout::top_down(Align::Min), Some(id));
        child.set_clip_rect(ui.clip.intersect(rect));
        let r = add(&mut child);
        match self.side {
            Side::Top => {
                let h = self
                    .exact
                    .unwrap_or(child.min_rect.bottom() - rect.top() + frame.inner_margin.bottom);
                rect.max.y = rect.min.y + h;
            }
            Side::Bottom => {}
            _ => {}
        }
        let rect = rect;
        frame.paint(ui, bg, rect);
        if self.separator {
            let c = ui.style.visuals.widgets.noninteractive.bg_stroke.color;
            let line = match self.side {
                Side::Left => Rect::from_min_size(
                    pos2(rect.right() - 1.0, rect.top()),
                    vec2(1.0, rect.height()),
                ),
                Side::Right => Rect::from_min_size(rect.min, vec2(1.0, rect.height())),
                Side::Top => Rect::from_min_size(
                    pos2(rect.left(), rect.bottom() - 1.0),
                    vec2(rect.width(), 1.0),
                ),
                Side::Bottom => Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)),
            };
            ui.painter().rect_filled(line, 0.0, c);
        }
        if self.resizable && horizontal {
            let edge_x = if self.side == Side::Left {
                rect.right()
            } else {
                rect.left()
            };
            let grip =
                Rect::from_min_size(pos2(edge_x - 3.0, rect.top()), vec2(6.0, rect.height()));
            let resp = ui.interact(grip, id.with("resize"), Sense::drag());
            if resp.dragged() || resp.drag_stopped() {
                let d = resp.drag_delta().x;
                let nw = if self.side == Side::Left {
                    size + d
                } else {
                    size - d
                };
                let nw = nw.clamp(self.min.min(self.max), self.max);
                ui.ctx.with(|c| c.mem.floats.insert(id, nw));
                ui.ctx.request_repaint();
            } else if stored.is_none() {
                ui.ctx.with(|c| c.mem.floats.insert(id, size));
            }
        }
        // The parent keeps the rest.
        match self.side {
            Side::Left => ui.max_rect.min.x = rect.right(),
            Side::Right => ui.max_rect.max.x = rect.left(),
            Side::Top => ui.max_rect.min.y = rect.bottom(),
            Side::Bottom => ui.max_rect.max.y = rect.top(),
        }
        let keep = ui.min_rect.union(rect);
        let max = ui.max_rect;
        ui.reset_after_panel(max);
        ui.min_rect = keep;
        InnerResponse::new(
            r,
            Response::new(
                &ui.ctx,
                ui.layer,
                id,
                rect,
                ui.clip,
                Sense::hover(),
                ui.enabled,
                None,
            ),
        )
    }
}

/// egui-style names.
pub type SidePanel = Panel;
pub type TopBottomPanel = Panel;

/// The space left after the panels.
#[derive(Debug, Clone, Default)]
pub struct CentralPanel {
    frame: Option<Frame>,
}

impl CentralPanel {
    pub fn default_frame() -> Self {
        CentralPanel::default()
    }
    pub fn no_frame() -> Self {
        CentralPanel {
            frame: Some(Frame::NONE),
        }
    }
    pub fn frame(mut self, f: Frame) -> Self {
        self.frame = Some(f);
        self
    }
    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.show_inside(ui, add)
    }
    pub fn show_inside<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let rect = ui.max_rect;
        let frame = self
            .frame
            .unwrap_or_else(|| Frame::central_panel(&ui.style));
        let bg = frame.reserve(ui);
        frame.paint(ui, bg, rect);
        let inner = Rect::from_min_max(
            rect.min + frame.inner_margin.left_top(),
            rect.max - vec2(frame.inner_margin.right, frame.inner_margin.bottom),
        );
        let mut child = ui.child(
            inner,
            Layout::top_down(Align::Min),
            Some(Id::new("central")),
        );
        child.set_clip_rect(ui.clip.intersect(rect));
        let r = add(&mut child);
        ui.min_rect = ui.min_rect.union(rect);
        InnerResponse::new(
            r,
            Response::new(
                &ui.ctx,
                ui.layer,
                child.id,
                rect,
                ui.clip,
                Sense::hover(),
                ui.enabled,
                None,
            ),
        )
    }
}

impl Ui {
    pub(crate) fn reset_after_panel(&mut self, max: Rect) {
        self.max_rect = max;
        self.cursor = max.min;
        self.row_top = max.min.y;
        self.row_bottom = max.min.y;
    }
}

// ----- Areas, dialogs, popups ---------------------------------------------------------

/// A floating area at a position.
#[derive(Debug, Clone)]
pub struct Area {
    id: Id,
    order: Order,
    pos: Option<Pos2>,
    default_pos: Option<Pos2>,
    anchor: Option<(Align2, Vec2)>,
    movable: bool,
    constrain: bool,
    default_width: Option<f32>,
    layer_index: Option<usize>,
}

impl Area {
    pub fn new(id: Id) -> Self {
        Area {
            id,
            order: Order::Foreground,
            pos: None,
            default_pos: None,
            anchor: None,
            movable: false,
            constrain: true,
            default_width: None,
            layer_index: None,
        }
    }
    pub fn order(mut self, o: Order) -> Self {
        self.order = o;
        self
    }
    pub fn fixed_pos(mut self, p: impl Into<Pos2>) -> Self {
        self.pos = Some(p.into());
        self
    }
    pub fn current_pos(self, p: impl Into<Pos2>) -> Self {
        self.fixed_pos(p)
    }
    pub fn default_pos(mut self, p: impl Into<Pos2>) -> Self {
        self.default_pos = Some(p.into());
        self
    }
    pub fn anchor(mut self, a: Align2, offset: impl Into<Vec2>) -> Self {
        self.anchor = Some((a, offset.into()));
        self
    }
    pub fn movable(mut self, m: bool) -> Self {
        self.movable = m;
        self
    }
    pub fn constrain(mut self, c: bool) -> Self {
        self.constrain = c;
        self
    }
    pub fn interactable(self, _i: bool) -> Self {
        self
    }
    pub fn default_width(mut self, w: f32) -> Self {
        self.default_width = Some(w);
        self
    }
    pub fn kind(self, _k: UiKind) -> Self {
        self
    }
    pub fn sense(self, _s: Sense) -> Self {
        self
    }

    pub fn show<R>(self, ctx: &Context, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let screen = ctx.screen_rect();
        let prev = ctx.with(|c| c.mem.sizes.get(&self.id).copied());
        let size = prev.unwrap_or(vec2(self.default_width.unwrap_or(300.0), 200.0));
        let stored = ctx.with(|c| c.mem.rects.get(&self.id.with("pos")).map(|r| r.min));
        let mut pos = self
            .pos
            .or(if self.movable { stored } else { None })
            .or(self.default_pos)
            .unwrap_or_else(|| match self.anchor {
                Some((a, off)) => a.align_size_within_rect(size, screen).min + off,
                None => screen.center() - size / 2.0,
            });
        if self.constrain {
            pos = pos.clamp(screen.min, (screen.max - size).max(screen.min));
        }
        let mut layer = LayerId::new(self.order, self.id);
        if let Some(i) = self.layer_index {
            layer.index = i;
        }
        let width = self
            .default_width
            .unwrap_or(size.x)
            .max(size.x.min(screen.width()));
        let rect = Rect::from_min_size(pos, vec2(width, (screen.bottom() - pos.y).max(size.y)));
        let mut ui = Ui::new(ctx.clone(), self.id, layer, rect);
        ui.set_clip_rect(screen);
        let drag = if self.movable {
            let r = Rect::from_min_size(pos, size);
            Some(ui.interact(r, self.id.with("move"), Sense::drag()))
        } else {
            None
        };
        let inner = add(&mut ui);
        let content = ui.min_rect;
        let new_size = content.size();
        ctx.with(|c| {
            c.mem.sizes.insert(self.id, new_size);
        });
        if prev.is_none_or(|p| (p - new_size).length() > 0.5) {
            ctx.request_discard("area size");
        }
        if let Some(d) = drag
            && (d.dragged() || d.drag_stopped())
        {
            let np = pos + d.drag_delta();
            ctx.with(|c| {
                c.mem
                    .rects
                    .insert(self.id.with("pos"), Rect::from_min_size(np, new_size))
            });
            ctx.request_repaint();
        } else if self.movable && stored.is_none() {
            ctx.with(|c| {
                c.mem
                    .rects
                    .insert(self.id.with("pos"), Rect::from_min_size(pos, new_size))
            });
        }
        InnerResponse::new(
            inner,
            Response::new(
                ctx,
                layer,
                self.id,
                content,
                screen,
                Sense::hover(),
                true,
                None,
            ),
        )
    }
}

/// What kind of ui an area holds (informational).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiKind {
    Window,
    Popup,
    Menu,
    Modal,
    Tooltip,
}

/// What a modal dialog reports.
#[derive(Debug)]
pub struct ModalResponse<R> {
    pub inner: R,
    pub response: Response,
    pub backdrop_response: Response,
    close: bool,
}

impl<R> ModalResponse<R> {
    /// The user clicked outside the dialog, pressed Escape, or the content asked to
    /// close.
    pub fn should_close(&self) -> bool {
        self.close
    }
}

/// A dialog above everything else, with a dimmed backdrop.
#[derive(Debug, Clone)]
pub struct Modal {
    id: Id,
    area: Option<Area>,
    frame: Option<Frame>,
    backdrop: Color32,
}

impl Modal {
    pub fn new(id: Id) -> Self {
        Modal {
            id,
            area: None,
            frame: None,
            backdrop: Color32::from_black_alpha(100),
        }
    }
    pub fn default_area(id: Id) -> Area {
        Area::new(id)
    }
    pub fn area(mut self, a: Area) -> Self {
        self.area = Some(a);
        self
    }
    pub fn frame(mut self, f: Frame) -> Self {
        self.frame = Some(f);
        self
    }
    pub fn backdrop_color(mut self, c: Color32) -> Self {
        self.backdrop = c;
        self
    }

    pub fn show<R>(self, ctx: &Context, add: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
        let screen = ctx.screen_rect();
        let layer = 2;
        let top_before = ctx.with(|c| {
            let prev = c.mem.data.get_temp::<Id>(Id::new("mk-gui-top-modal-prev"));
            c.mem.data.insert_temp(Id::new("mk-gui-top-modal"), self.id);
            prev
        });
        ctx.add_shape(
            layer,
            ShapeOut {
                kind: ShapeKind::Rect,
                rect: screen,
                clip: screen,
                fill: self.backdrop,
                ..Default::default()
            },
        );
        let bid = self.id.with("backdrop");
        let bindex = ctx.add_item(
            layer,
            ItemOut {
                id: bid,
                kind: ItemKind::Hit,
                rect: screen,
                clip: screen,
                enabled: true,
                click: true,
                ..Default::default()
            },
        );
        let backdrop = Response::new(
            ctx,
            LayerId::modal(self.id),
            bid,
            screen,
            screen,
            Sense::click(),
            true,
            Some(bindex),
        );
        let mut area = self.area.unwrap_or_else(|| Area::new(self.id));
        area.layer_index = Some(layer);
        area.order = Order::Foreground;
        let style = ctx.style();
        let frame = self.frame.unwrap_or_else(|| Frame::window(&style));
        let close = Rc::new(Cell::new(false));
        let close2 = close.clone();
        let out = area.show(ctx, |ui| {
            ui.close = close2;
            ui.set_layer(LayerId::modal(self.id));
            frame.show(ui, add)
        });
        let escape =
            top_before.is_none_or(|t| t == self.id) && ctx.input(|i| i.key_pressed(Key::Escape));
        let should = backdrop.clicked() || escape || close.get();
        ModalResponse {
            inner: out.inner.inner,
            response: out.inner.response,
            backdrop_response: backdrop,
            close: should,
        }
    }
}

/// When a popup closes by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopupCloseBehavior {
    #[default]
    CloseOnClick,
    CloseOnClickOutside,
    IgnoreClicks,
}

/// A menu or popup opened from a widget.
#[derive(Debug, Clone)]
pub struct Popup {
    id: Id,
    anchor: Rect,
    toggle: bool,
    secondary: bool,
    ctx: Context,
    close: PopupCloseBehavior,
    width: Option<f32>,
    at: Option<Pos2>,
}

impl Popup {
    /// A menu that opens and closes when `resp` is clicked.
    pub fn menu(resp: &Response) -> Self {
        Popup {
            id: resp.id.with("popup"),
            anchor: resp.rect,
            toggle: resp.clicked(),
            secondary: false,
            ctx: resp.ctx.clone(),
            close: PopupCloseBehavior::CloseOnClick,
            width: None,
            at: None,
        }
    }
    /// A menu that opens on a secondary click on `resp`.
    pub fn context_menu(resp: &Response) -> Self {
        Popup {
            id: resp.id.with("context"),
            anchor: resp.rect,
            toggle: resp.secondary_clicked(),
            secondary: true,
            ctx: resp.ctx.clone(),
            close: PopupCloseBehavior::CloseOnClick,
            width: None,
            at: resp.interact_pointer_pos(),
        }
    }
    pub fn close_behavior(mut self, b: PopupCloseBehavior) -> Self {
        self.close = b;
        self
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn gap(self, _g: f32) -> Self {
        self
    }
    pub fn align(self, _a: impl std::fmt::Debug) -> Self {
        self
    }
    pub fn layout(self, _l: Layout) -> Self {
        self
    }
    /// Whether any popup is open.
    pub fn is_any_open(ctx: &Context) -> bool {
        ctx.memory(|m| m.popup.is_some())
    }
    pub fn is_id_open(ctx: &Context, id: Id) -> bool {
        ctx.memory(|m| m.popup == Some(id))
    }
    pub fn close_all(ctx: &Context) {
        ctx.memory_mut(|m| m.popup = None);
    }

    pub fn show<R>(self, add: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let ctx = self.ctx.clone();
        if self.toggle {
            if self.secondary {
                ctx.memory_mut(|m| m.popup = Some(self.id));
            } else {
                ctx.memory_mut(|m| m.toggle_popup(self.id));
            }
        }
        if !ctx.memory(|m| m.popup == Some(self.id)) {
            return None;
        }
        ctx.mark_popup_seen();
        let pos = self
            .at
            .unwrap_or(self.anchor.left_bottom() + vec2(0.0, 2.0));
        let width = self.width.unwrap_or(self.anchor.width()).max(160.0);
        let (r, clicked_inside, dismissed, close_flag) =
            popup_body(&ctx, self.id, pos, width, true, add);
        let close = dismissed
            || close_flag
            || ctx.input(|i| i.key_pressed(Key::Escape))
            || (clicked_inside && self.close == PopupCloseBehavior::CloseOnClick);
        if close {
            ctx.memory_mut(|m| {
                if m.popup == Some(self.id) {
                    m.popup = None;
                }
            });
            ctx.request_repaint();
        }
        Some(r)
    }
}

/// Lay out a popup body in the menu layer: a dismiss area under it, a framed list.
/// Returns the content, whether something inside was clicked, whether the user
/// clicked outside, and whether the content asked to close.
fn popup_body<R>(
    ctx: &Context,
    id: Id,
    pos: Pos2,
    width: f32,
    justified: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> (InnerResponse<R>, bool, bool, bool) {
    let screen = ctx.screen_rect();
    let layer = LayerId::popup(id);
    let dismissed = false;
    let prev = ctx
        .with(|c| c.mem.sizes.get(&id).copied())
        .unwrap_or(vec2(width, 100.0));
    let mut p = pos;
    if p.y + prev.y > screen.bottom() {
        p.y = (screen.bottom() - prev.y).max(screen.top());
    }
    if p.x + prev.x > screen.right() {
        p.x = (screen.right() - prev.x).max(screen.left());
    }
    let rect = Rect::from_min_size(p, vec2(width, (screen.bottom() - p.y).max(40.0)));
    let mut ui = Ui::new(ctx.clone(), id, layer, rect);
    ui.set_clip_rect(screen);
    let close = Rc::new(Cell::new(false));
    ui.close = close.clone();
    let start = ctx.counts(layer.index);
    let style = ctx.style();
    let frame = Frame::popup(&style);
    if justified {
        ui.layout = Layout::top_down_justified(Align::Min);
    }
    let r = frame.show(&mut ui, |ui| {
        if justified {
            ui.layout = Layout::top_down_justified(Align::Min);
            ui.set_min_width(width - 12.0);
        }
        add(ui)
    });
    let size = r.response.rect.size();
    ctx.with(|c| c.mem.sizes.insert(id, size));
    let clicked_inside = ctx.with(|c| {
        c.out
            .layers
            .get(layer.index)
            .map(|l| {
                l.items
                    .iter()
                    .skip(start.1)
                    .any(|i| c.events.clicked.contains(&i.id))
            })
            .unwrap_or(false)
    });
    (r, clicked_inside, dismissed, close.get())
}

/// Show a context menu for `resp` (secondary click).
pub(crate) fn context_menu<R>(
    resp: &Response,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    Popup::context_menu(resp).show(add)
}

/// Show a tooltip with `text` under `rect`.
pub(crate) fn show_tooltip(ctx: &Context, rect: Rect, text: &str) {
    tooltip_ui(ctx, rect, |ui| {
        let style = ctx.style();
        let font = TextStyle::Body.resolve(&style);
        let size = ctx.measure(text, &font, false, Some(360.0));
        let r = ui.place(size);
        let id = ui.next_auto_id();
        ui.emit(
            ItemOut {
                id,
                kind: ItemKind::Label,
                role: Role::Label,
                rect: r,
                text: text.to_owned(),
                label: text.to_owned(),
                font,
                color: style.visuals.text_color(),
                wrap: size.y
                    > ctx
                        .measure("Ag", &TextStyle::Body.resolve(&style), false, None)
                        .y
                        + 1.0,
                enabled: true,
                a11y: true,
                ..Default::default()
            },
            Sense::hover(),
        );
    });
}

/// Show `add` in a tooltip under `rect`.
pub(crate) fn tooltip_ui(ctx: &Context, rect: Rect, add: impl FnOnce(&mut Ui)) {
    let screen = ctx.screen_rect();
    let id = Id::new(("tooltip", rect.min.x.to_bits(), rect.min.y.to_bits()));
    let prev = ctx
        .with(|c| c.mem.sizes.get(&id).copied())
        .unwrap_or(vec2(200.0, 30.0));
    let mut pos = rect.left_bottom() + vec2(0.0, 4.0);
    if pos.y + prev.y > screen.bottom() {
        pos.y = rect.top() - prev.y - 4.0;
    }
    pos.x = pos.x.min(screen.right() - prev.x).max(screen.left());
    let area = Rect::from_min_size(pos, vec2(380.0, screen.height()));
    let mut ui = Ui::new(ctx.clone(), id, LayerId::popup(id), area);
    ui.set_clip_rect(screen);
    let style = ctx.style();
    let r = Frame::popup(&style).show(&mut ui, |ui| add(ui));
    let size = r.response.rect.size();
    ctx.with(|c| c.mem.sizes.insert(id, size));
}

// ----- ComboBox -----------------------------------------------------------------------

/// A drop-down list of choices.
#[derive(Debug, Clone)]
pub struct ComboBox {
    salt: Id,
    label: Option<WidgetText>,
    selected: WidgetText,
    width: Option<f32>,
    height: Option<f32>,
}

impl ComboBox {
    pub fn from_id_salt(s: impl Hash) -> Self {
        ComboBox {
            salt: Id::new(s),
            label: None,
            selected: WidgetText::default(),
            width: None,
            height: None,
        }
    }
    pub fn from_id_source(s: impl Hash) -> Self {
        ComboBox::from_id_salt(s)
    }
    pub fn from_label(label: impl Into<WidgetText>) -> Self {
        let label = label.into();
        let mut c = ComboBox::from_id_salt(label.text().to_owned());
        c.label = Some(label);
        c
    }
    pub fn new(salt: impl Hash, label: impl Into<WidgetText>) -> Self {
        let mut c = ComboBox::from_id_salt(salt);
        c.label = Some(label.into());
        c
    }
    pub fn selected_text(mut self, t: impl Into<WidgetText>) -> Self {
        self.selected = t.into();
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }
    pub fn truncate(self) -> Self {
        self
    }
    pub fn wrap(self) -> Self {
        self
    }
    pub fn close_behavior(self, _b: PopupCloseBehavior) -> Self {
        self
    }

    pub fn show_ui<R>(
        self,
        ui: &mut Ui,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let id = ui.make_persistent_id(self.salt);
        if let Some(label) = self.label.clone() {
            let r = ui.horizontal(|ui| {
                let mut c = self.clone();
                c.label = None;
                let out = c.show_with_id(ui, id, add);
                ui.label(label);
                out
            });
            return r.inner;
        }
        self.show_with_id(ui, id, add)
    }

    fn show_with_id<R>(
        self,
        ui: &mut Ui,
        id: Id,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let (rich, font, color) = ui.text_parts(&self.selected, TextStyle::Button);
        let text = rich.text.clone();
        let w = self.width.unwrap_or(ui.style.spacing.combo_width);
        let rect = ui.place(vec2(w, ui.style.spacing.interact_size.y));
        let open = ui.ctx.memory(|m| m.popup == Some(id));
        let v = &ui.style.visuals;
        let fill = v.text_edit_bg_color();
        let item = ItemOut {
            id,
            kind: ItemKind::Combo,
            role: Role::ComboBox,
            rect,
            text: text.clone(),
            label: self
                .label
                .as_ref()
                .map_or_else(|| text.clone(), |l| l.text().to_owned()),
            value: text,
            font,
            color,
            fill,
            hover_fill: fill.lerp_to_gamma(v.widgets.hovered.bg_fill, 0.5),
            stroke: v.widgets.inactive.bg_stroke.color,
            selected: open,
            enabled: true,
            click: true,
            a11y: true,
            ..Default::default()
        };
        let resp = ui.emit(item, Sense::click());
        if resp.clicked() {
            ui.ctx.memory_mut(|m| m.toggle_popup(id));
        }
        let open = ui.ctx.memory(|m| m.popup == Some(id));
        if !open {
            return InnerResponse::new(None, resp);
        }
        ui.ctx.mark_popup_seen();
        let ctx = ui.ctx.clone();
        let max_h = self.height.unwrap_or(300.0);
        let (r, clicked_inside, dismissed, close_flag) = popup_body(
            &ctx,
            id.with("list"),
            rect.left_bottom() + vec2(0.0, 2.0),
            w.max(120.0),
            true,
            |ui| {
                ScrollArea::vertical()
                    .max_height(max_h)
                    .id_salt("combo-list")
                    .show(ui, |ui| {
                        ui.layout = Layout::top_down_justified(Align::Min);
                        add(ui)
                    })
                    .inner
            },
        );
        if dismissed || close_flag || clicked_inside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.memory_mut(|m| {
                if m.popup == Some(id) {
                    m.popup = None;
                }
            });
            ctx.request_repaint();
        }
        InnerResponse::new(Some(r.inner), resp)
    }
}

// ----- CollapsingHeader ---------------------------------------------------------------

/// What a collapsing section reports.
#[derive(Debug)]
pub struct CollapsingResponse<R> {
    pub header_response: Response,
    pub body_response: Option<Response>,
    pub body_returned: Option<R>,
    pub openness: f32,
}

impl<R> CollapsingResponse<R> {
    pub fn fully_closed(&self) -> bool {
        self.openness <= 0.0
    }
    pub fn fully_open(&self) -> bool {
        self.openness >= 1.0
    }
}

/// A heading that shows or hides its content.
#[derive(Debug, Clone)]
pub struct CollapsingHeader {
    text: WidgetText,
    salt: Option<Id>,
    default_open: bool,
    open: Option<bool>,
}

impl CollapsingHeader {
    pub fn new(text: impl Into<WidgetText>) -> Self {
        CollapsingHeader {
            text: text.into(),
            salt: None,
            default_open: false,
            open: None,
        }
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.salt = Some(Id::new(s));
        self
    }
    pub fn id_source(self, s: impl Hash) -> Self {
        self.id_salt(s)
    }
    pub fn default_open(mut self, o: bool) -> Self {
        self.default_open = o;
        self
    }
    pub fn open(mut self, o: Option<bool>) -> Self {
        self.open = o;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> CollapsingResponse<R> {
        let id = ui.make_persistent_id(self.salt.unwrap_or_else(|| Id::new(self.text.text())));
        let mut open = ui
            .ctx
            .with(|c| c.mem.open.get(&id).copied())
            .unwrap_or(self.default_open);
        if let Some(o) = self.open {
            open = o;
        }
        let (rich, font, color) = ui.text_parts(&self.text, TextStyle::Button);
        let text = rich.text.clone();
        let m = ui.ctx.measure(&text, &font, rich.strong, None);
        let rect = ui.place(vec2(
            m.x + 30.0,
            ui.style.spacing.interact_size.y.min(m.y + 10.0),
        ));
        let dark = ui.style.visuals.dark_mode;
        let item = ItemOut {
            id,
            kind: ItemKind::Filled,
            role: Role::Button,
            rect: Rect::from_min_max(pos2(rect.left() + 18.0, rect.top()), rect.max),
            text: text.clone(),
            label: text,
            font,
            bold: rich.strong,
            color,
            fill: Color32::TRANSPARENT,
            hover_fill: if dark {
                Color32::from_white_alpha(20)
            } else {
                Color32::from_black_alpha(14)
            },
            radius: 4.0,
            align: Align::Min,
            enabled: true,
            click: true,
            a11y: true,
            ..Default::default()
        };
        let header = ui.emit(item, Sense::click());
        if header.clicked() {
            open = !open;
            ui.ctx.request_repaint();
        }
        ui.ctx.with(|c| c.mem.open.insert(id, open));
        // The disclosure triangle.
        let c = pos2(rect.left() + 8.0, rect.center().y);
        let pts = if open {
            vec![
                c + vec2(-4.0, -2.0),
                c + vec2(4.0, -2.0),
                c + vec2(0.0, 3.0),
            ]
        } else {
            vec![
                c + vec2(-2.0, -4.0),
                c + vec2(3.0, 0.0),
                c + vec2(-2.0, 4.0),
            ]
        };
        ui.painter().add(crate::painter::Shape::convex_polygon(
            pts,
            color,
            Stroke::NONE,
        ));
        let (body_response, body_returned) = if open {
            let r = ui.indent(id.with("body"), add);
            (Some(r.response), Some(r.inner))
        } else {
            (None, None)
        };
        CollapsingResponse {
            header_response: header,
            body_response,
            body_returned,
            openness: if open { 1.0 } else { 0.0 },
        }
    }
}

// ----- Sides --------------------------------------------------------------------------

/// A row with content on the left and on the right.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sides;

impl Sides {
    pub fn new() -> Self {
        Sides
    }
    pub fn height(self, _h: f32) -> Self {
        self
    }
    pub fn spacing(self, _s: f32) -> Self {
        self
    }
    pub fn show<L, R>(
        self,
        ui: &mut Ui,
        left: impl FnOnce(&mut Ui) -> L,
        right: impl FnOnce(&mut Ui) -> R,
    ) -> (L, R) {
        ui.horizontal(|ui| {
            let l = left(ui);
            let r = ui
                .with_layout(Layout::right_to_left(Align::Center), right)
                .inner;
            (l, r)
        })
        .inner
    }
}
