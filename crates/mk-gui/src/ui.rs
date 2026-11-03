//! [`Ui`]: a region of the window where widgets are placed one after another.

use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use crate::context::{Context, ItemKind, ItemOut, LayerId, Memory, Role, Sense};
use crate::geom::{Align, Direction, Pos2, Rect, Vec2, pos2, vec2};
use crate::input::{Id, InputState};
use crate::painter::Painter;
use crate::response::{InnerResponse, Response};
use crate::style::{Color32, FontId, Spacing, Style, TextStyle, Visuals};
use crate::text::{RichText, WidgetText};
use crate::widgets::Widget;

/// How a [`Ui`] places its widgets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub main_dir: Direction,
    pub main_wrap: bool,
    pub main_align: Align,
    pub main_justify: bool,
    pub cross_align: Align,
    pub cross_justify: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::top_down(Align::Min)
    }
}

impl Layout {
    pub fn top_down(cross: Align) -> Self {
        Layout {
            main_dir: Direction::TopDown,
            main_wrap: false,
            main_align: Align::Min,
            main_justify: false,
            cross_align: cross,
            cross_justify: false,
        }
    }
    pub fn top_down_justified(cross: Align) -> Self {
        Layout {
            cross_justify: true,
            ..Layout::top_down(cross)
        }
    }
    pub fn bottom_up(cross: Align) -> Self {
        Layout {
            main_dir: Direction::BottomUp,
            ..Layout::top_down(cross)
        }
    }
    pub fn left_to_right(cross: Align) -> Self {
        Layout {
            main_dir: Direction::LeftToRight,
            ..Layout::top_down(cross)
        }
    }
    pub fn right_to_left(cross: Align) -> Self {
        Layout {
            main_dir: Direction::RightToLeft,
            ..Layout::top_down(cross)
        }
    }
    pub fn centered_and_justified(dir: Direction) -> Self {
        Layout {
            main_dir: dir,
            main_wrap: false,
            main_align: Align::Center,
            main_justify: true,
            cross_align: Align::Center,
            cross_justify: true,
        }
    }
    pub fn from_main_dir_and_cross_align(dir: Direction, cross: Align) -> Self {
        Layout {
            main_dir: dir,
            ..Layout::top_down(cross)
        }
    }
    pub fn with_main_wrap(mut self, w: bool) -> Self {
        self.main_wrap = w;
        self
    }
    pub fn with_main_align(mut self, a: Align) -> Self {
        self.main_align = a;
        self
    }
    pub fn with_main_justify(mut self, j: bool) -> Self {
        self.main_justify = j;
        self
    }
    pub fn with_cross_align(mut self, a: Align) -> Self {
        self.cross_align = a;
        self
    }
    pub fn with_cross_justify(mut self, j: bool) -> Self {
        self.cross_justify = j;
        self
    }
    pub fn is_horizontal(&self) -> bool {
        matches!(
            self.main_dir,
            Direction::LeftToRight | Direction::RightToLeft
        )
    }
    pub fn is_vertical(&self) -> bool {
        !self.is_horizontal()
    }
    pub fn horizontal_align(&self) -> Align {
        if self.is_horizontal() {
            self.main_align
        } else {
            self.cross_align
        }
    }
}

/// Settings for a child [`Ui`].
#[derive(Debug, Clone, Default)]
pub struct UiBuilder {
    pub(crate) id_salt: Option<Id>,
    pub(crate) max_rect: Option<Rect>,
    pub(crate) layout: Option<Layout>,
    pub(crate) sense: Option<Sense>,
    pub(crate) disabled: bool,
    pub(crate) invisible: bool,
    pub(crate) layer: Option<LayerId>,
}

impl UiBuilder {
    pub fn new() -> Self {
        UiBuilder::default()
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.id_salt = Some(Id::new(s));
        self
    }
    pub fn id(self, id: Id) -> Self {
        self.id_salt(id)
    }
    pub fn max_rect(mut self, r: Rect) -> Self {
        self.max_rect = Some(r);
        self
    }
    pub fn layout(mut self, l: Layout) -> Self {
        self.layout = Some(l);
        self
    }
    pub fn sense(mut self, s: Sense) -> Self {
        self.sense = Some(s);
        self
    }
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
    pub fn invisible(mut self) -> Self {
        self.invisible = true;
        self
    }
    pub fn layer_id(mut self, l: LayerId) -> Self {
        self.layer = Some(l);
        self
    }
}

/// Grid placement state (see [`crate::Grid`]).
#[derive(Debug)]
pub(crate) struct GridCtx {
    pub spacing: Vec2,
    pub min_col: f32,
    pub min_row: f32,
    pub prev_widths: Vec<f32>,
    pub widths: Vec<f32>,
    pub prev_heights: Vec<f32>,
    pub heights: Vec<f32>,
    pub col: usize,
    pub row: usize,
    pub left: f32,
    pub row_top: f32,
    pub row_bottom: f32,
    pub striped: bool,
    pub stripe: Color32,
    pub num_cols: usize,
}

impl GridCtx {
    fn col_x(&self, col: usize) -> f32 {
        let mut x = self.left;
        for c in 0..col {
            x += self
                .prev_widths
                .get(c)
                .copied()
                .unwrap_or(self.min_col)
                .max(self.min_col)
                + self.spacing.x;
        }
        x
    }
    fn col_width(&self, col: usize) -> Option<f32> {
        self.prev_widths
            .get(col)
            .copied()
            .filter(|w| *w > 0.0)
            .map(|w| w.max(self.min_col))
    }
    fn row_height(&self) -> f32 {
        self.prev_heights
            .get(self.row)
            .copied()
            .unwrap_or(0.0)
            .max(self.min_row)
    }
}

/// A region of the window where widgets are placed one after another.
pub struct Ui {
    pub(crate) ctx: Context,
    pub(crate) id: Id,
    pub(crate) auto: u64,
    pub(crate) layer: LayerId,
    pub(crate) max_rect: Rect,
    pub(crate) min_rect: Rect,
    pub(crate) cursor: Pos2,
    pub(crate) row_top: f32,
    pub(crate) row_bottom: f32,
    pub(crate) row_height: f32,
    pub(crate) layout: Layout,
    pub(crate) clip: Rect,
    pub(crate) enabled: bool,
    pub(crate) style: Arc<Style>,
    pub(crate) close: Rc<Cell<bool>>,
    pub(crate) grid: Option<Rc<RefCell<GridCtx>>>,
    pub(crate) invisible: bool,
    pub(crate) painter: Painter,
}

impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ui")
            .field("id", &self.id)
            .field("max_rect", &self.max_rect)
            .finish()
    }
}

impl Ui {
    /// A top-level ui covering `rect` of `layer`.
    pub fn new(ctx: Context, id: Id, layer: LayerId, rect: Rect) -> Self {
        let style = ctx.style();
        let ctx_clone = ctx.clone();
        let layout = Layout::default();
        let mut ui = Ui {
            ctx,
            id,
            auto: 0,
            layer,
            max_rect: rect,
            min_rect: Rect::from_min_size(rect.min, Vec2::ZERO),
            cursor: rect.min,
            row_top: rect.min.y,
            row_bottom: rect.min.y,
            row_height: 0.0,
            layout,
            clip: rect,
            enabled: true,
            style,
            close: Rc::new(Cell::new(false)),
            grid: None,
            invisible: false,
            painter: Painter::new(ctx_clone, layer, rect, false),
        };
        ui.reset_cursor();
        ui
    }

    fn reset_cursor(&mut self) {
        let r = self.max_rect;
        match self.layout.main_dir {
            Direction::LeftToRight | Direction::TopDown => {
                self.cursor = r.min;
                self.min_rect = Rect::from_min_size(r.min, Vec2::ZERO);
            }
            Direction::RightToLeft => {
                self.cursor = pos2(r.max.x, r.min.y);
                self.min_rect = Rect::from_min_size(self.cursor, Vec2::ZERO);
            }
            Direction::BottomUp => {
                self.cursor = pos2(r.min.x, r.max.y);
                self.min_rect = Rect::from_min_size(self.cursor, Vec2::ZERO);
            }
        }
        self.row_top = r.min.y;
        self.row_bottom = r.min.y;
        let interact = self.style.spacing.interact_size.y;
        self.row_height = if r.height().is_finite() && r.height() <= interact * 3.0 {
            r.height().max(0.0)
        } else {
            interact
        };
    }

    /// A child ui inside `max_rect` with `layout`.
    pub(crate) fn child(&mut self, max_rect: Rect, layout: Layout, salt: Option<Id>) -> Ui {
        let id = match salt {
            Some(s) => self.id.with(s),
            None => self.next_auto_id(),
        };
        let mut ui = Ui {
            ctx: self.ctx.clone(),
            id,
            auto: 0,
            layer: self.layer,
            max_rect,
            min_rect: Rect::from_min_size(max_rect.min, Vec2::ZERO),
            cursor: max_rect.min,
            row_top: max_rect.min.y,
            row_bottom: max_rect.min.y,
            row_height: 0.0,
            layout,
            clip: self.clip,
            enabled: self.enabled,
            style: self.style.clone(),
            close: self.close.clone(),
            grid: None,
            invisible: self.invisible,
            painter: self.painter.clone(),
        };
        ui.reset_cursor();
        ui
    }

    /// Keep the painter in step with the clip, layer and visibility.
    pub(crate) fn sync_painter(&mut self) {
        self.painter = Painter::new(self.ctx.clone(), self.layer, self.clip, self.invisible);
    }
    pub(crate) fn set_layer(&mut self, l: LayerId) {
        self.layer = l;
        self.sync_painter();
    }
    pub(crate) fn set_invisible_flag(&mut self, v: bool) {
        self.invisible = v;
        self.sync_painter();
    }

    // ----- identity and context ----------------------------------------------------

    pub fn ctx(&self) -> &Context {
        &self.ctx
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn next_auto_id(&mut self) -> Id {
        self.auto += 1;
        self.id.with(("auto", self.auto))
    }
    pub fn make_persistent_id(&self, salt: impl Hash) -> Id {
        self.id.with(salt)
    }
    pub fn auto_id_with(&self, salt: impl Hash) -> Id {
        self.id.with(("auto", self.auto + 1, salt))
    }
    pub fn layer_id(&self) -> LayerId {
        self.layer
    }
    pub fn input<R>(&self, f: impl FnOnce(&InputState) -> R) -> R {
        self.ctx.input(f)
    }
    pub fn input_mut<R>(&self, f: impl FnOnce(&mut InputState) -> R) -> R {
        self.ctx.input_mut(f)
    }
    pub fn memory<R>(&self, f: impl FnOnce(&Memory) -> R) -> R {
        self.ctx.memory(f)
    }
    pub fn memory_mut<R>(&self, f: impl FnOnce(&mut Memory) -> R) -> R {
        self.ctx.memory_mut(f)
    }
    pub fn data<R>(&self, f: impl FnOnce(&crate::context::IdTypeMap) -> R) -> R {
        self.ctx.data(f)
    }
    pub fn data_mut<R>(&self, f: impl FnOnce(&mut crate::context::IdTypeMap) -> R) -> R {
        self.ctx.data_mut(f)
    }
    pub fn fonts<R>(&self, f: impl FnOnce(&Fonts) -> R) -> R {
        f(&Fonts {
            ctx: self.ctx.clone(),
        })
    }
    pub fn fonts_mut<R>(&self, f: impl FnOnce(&mut Fonts) -> R) -> R {
        f(&mut Fonts {
            ctx: self.ctx.clone(),
        })
    }

    // ----- style -------------------------------------------------------------------

    pub fn style(&self) -> &Arc<Style> {
        &self.style
    }
    pub fn style_mut(&mut self) -> &mut Style {
        Arc::make_mut(&mut self.style)
    }
    pub fn set_style(&mut self, s: impl Into<Arc<Style>>) {
        self.style = s.into();
    }
    pub fn visuals(&self) -> &Visuals {
        &self.style.visuals
    }
    pub fn visuals_mut(&mut self) -> &mut Visuals {
        &mut self.style_mut().visuals
    }
    pub fn spacing(&self) -> &Spacing {
        &self.style.spacing
    }
    pub fn spacing_mut(&mut self) -> &mut Spacing {
        &mut self.style_mut().spacing
    }
    /// Height of one line of `style`.
    pub fn text_style_height(&self, style: &TextStyle) -> f32 {
        let font = style.resolve(&self.style);
        self.ctx.measure("Ag", &font, false, None).y
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
    pub fn disable(&mut self) {
        self.enabled = false;
    }
    pub fn set_enabled(&mut self, e: bool) {
        self.enabled = self.enabled && e;
    }
    pub fn set_invisible(&mut self) {
        self.set_invisible_flag(true);
    }
    pub fn is_visible(&self) -> bool {
        !self.invisible
    }
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    // ----- geometry ----------------------------------------------------------------

    pub fn max_rect(&self) -> Rect {
        self.max_rect
    }
    pub fn min_rect(&self) -> Rect {
        self.min_rect
    }
    pub fn min_size(&self) -> Vec2 {
        self.min_rect.size()
    }
    pub fn clip_rect(&self) -> Rect {
        self.clip
    }
    pub fn set_clip_rect(&mut self, r: Rect) {
        self.clip = r;
        self.sync_painter();
    }
    pub fn is_rect_visible(&self, r: Rect) -> bool {
        self.clip.intersects(r)
    }
    /// The space left for the next widget.
    pub fn available_rect_before_wrap(&self) -> Rect {
        if let Some(g) = &self.grid {
            let g = g.borrow();
            let x = g.col_x(g.col);
            let w = g.col_width(g.col).unwrap_or(self.max_rect.right() - x);
            let h = g.row_height().max(self.style.spacing.interact_size.y);
            return Rect::from_min_size(pos2(x, g.row_top), vec2(w.max(0.0), h));
        }
        let r = self.max_rect;
        match self.layout.main_dir {
            Direction::TopDown => Rect::from_min_max(pos2(r.min.x, self.cursor.y), r.max),
            Direction::BottomUp => Rect::from_min_max(r.min, pos2(r.max.x, self.cursor.y)),
            Direction::LeftToRight => Rect::from_min_max(
                pos2(self.cursor.x, self.row_top),
                pos2(r.max.x, r.max.y.max(self.row_top + self.row_height)),
            ),
            Direction::RightToLeft => Rect::from_min_max(
                pos2(r.min.x, self.row_top),
                pos2(self.cursor.x, r.max.y.max(self.row_top + self.row_height)),
            ),
        }
    }
    pub fn available_size_before_wrap(&self) -> Vec2 {
        self.available_rect_before_wrap().size().max(Vec2::ZERO)
    }
    pub fn available_size(&self) -> Vec2 {
        self.available_size_before_wrap()
    }
    pub fn available_width(&self) -> f32 {
        self.available_size().x
    }
    pub fn available_height(&self) -> f32 {
        self.available_size().y
    }
    /// Where the next widget goes.
    pub fn cursor(&self) -> Rect {
        Rect::from_min_size(
            self.next_widget_position(),
            vec2(0.0, self.row_height.max(0.0)),
        )
    }
    pub fn next_widget_position(&self) -> Pos2 {
        match self.layout.main_dir {
            Direction::LeftToRight | Direction::RightToLeft => pos2(self.cursor.x, self.row_top),
            _ => self.cursor,
        }
    }
    pub fn set_width(&mut self, w: f32) {
        self.set_min_width(w);
        self.set_max_width(w);
    }
    pub fn set_height(&mut self, h: f32) {
        self.set_min_height(h);
        self.set_max_height(h);
    }
    pub fn set_min_width(&mut self, w: f32) {
        if self.layout.main_dir == Direction::RightToLeft {
            let left = self.max_rect.right() - w;
            self.min_rect.min.x = self.min_rect.min.x.min(left);
        } else {
            let right = self.max_rect.left() + w;
            self.min_rect.max.x = self.min_rect.max.x.max(right);
            self.min_rect.min.x = self.min_rect.min.x.min(self.max_rect.left());
        }
    }
    pub fn set_max_width(&mut self, w: f32) {
        if self.layout.main_dir == Direction::RightToLeft {
            self.max_rect.min.x = self.max_rect.max.x - w;
        } else {
            self.max_rect.max.x = self.max_rect.min.x + w;
        }
    }
    pub fn set_min_height(&mut self, h: f32) {
        let bottom = self.max_rect.top() + h;
        self.min_rect.max.y = self.min_rect.max.y.max(bottom);
        self.min_rect.min.y = self.min_rect.min.y.min(self.max_rect.top());
    }
    pub fn set_max_height(&mut self, h: f32) {
        self.max_rect.max.y = self.max_rect.min.y + h;
    }
    pub fn set_row_height(&mut self, h: f32) {
        self.row_height = h;
    }
    pub fn expand_to_include_rect(&mut self, r: Rect) {
        self.min_rect = self.min_rect.union(r);
    }
    pub fn expand_to_include_x(&mut self, x: f32) {
        self.min_rect.min.x = self.min_rect.min.x.min(x);
        self.min_rect.max.x = self.min_rect.max.x.max(x);
    }
    pub fn expand_to_include_y(&mut self, y: f32) {
        self.min_rect.min.y = self.min_rect.min.y.min(y);
        self.min_rect.max.y = self.min_rect.max.y.max(y);
    }
    pub fn shrink_width_to_current(&mut self) {
        self.max_rect.max.x = self.min_rect.max.x;
    }

    // ----- placement ---------------------------------------------------------------

    /// The rectangle for a widget of `desired` size (aligned per the layout), and
    /// advance past it.
    pub(crate) fn place(&mut self, desired: Vec2) -> Rect {
        let rect = self.next_rect(desired);
        self.advance(rect);
        rect
    }

    /// Where a widget of `desired` size would go (without advancing).
    pub(crate) fn next_rect(&mut self, desired: Vec2) -> Rect {
        let desired = vec2(desired.x.max(0.0), desired.y.max(0.0));
        if let Some(g) = &self.grid {
            let g = g.borrow();
            let x = g.col_x(g.col);
            let row_h = g.row_height().max(desired.y);
            let y = g.row_top + (row_h - desired.y) / 2.0;
            return Rect::from_min_size(pos2(x, y), desired);
        }
        let sp = self.style.spacing.item_spacing;
        let r = self.max_rect;
        match self.layout.main_dir {
            Direction::TopDown | Direction::BottomUp => {
                let (x, w) = if self.layout.cross_justify {
                    (r.left(), r.width().max(desired.x))
                } else {
                    (
                        self.layout
                            .cross_align
                            .place(r.left(), r.right(), desired.x),
                        desired.x,
                    )
                };
                let y = if self.layout.main_dir == Direction::TopDown {
                    self.cursor.y
                } else {
                    self.cursor.y - desired.y
                };
                let _ = sp;
                Rect::from_min_size(pos2(x, y), vec2(w, desired.y))
            }
            Direction::LeftToRight | Direction::RightToLeft => {
                if self.layout.main_wrap
                    && self.layout.main_dir == Direction::LeftToRight
                    && self.cursor.x > r.left() + 0.5
                    && self.cursor.x + desired.x > r.right() + 0.5
                {
                    self.cursor.x = r.left();
                    self.row_top = self.row_bottom + sp.y;
                    self.row_bottom = self.row_top;
                }
                let row_h = self.row_height.max(0.0);
                let h = if self.layout.cross_justify {
                    row_h.max(desired.y)
                } else {
                    desired.y
                };
                let y = if h >= row_h || self.layout.cross_justify {
                    self.row_top
                } else {
                    self.layout
                        .cross_align
                        .place(self.row_top, self.row_top + row_h, h)
                };
                let x = if self.layout.main_dir == Direction::LeftToRight {
                    self.cursor.x
                } else {
                    self.cursor.x - desired.x
                };
                Rect::from_min_size(pos2(x, y), vec2(desired.x, h))
            }
        }
    }

    /// Move the cursor past `rect` (a widget or child ui just placed).
    pub(crate) fn advance(&mut self, rect: Rect) {
        if let Some(g) = &self.grid {
            let mut g = g.borrow_mut();
            let col = g.col;
            let row = g.row;
            if g.widths.len() <= col {
                g.widths.resize(col + 1, 0.0);
            }
            if let Some(w) = g.widths.get_mut(col) {
                *w = w.max(rect.width());
            }
            if g.heights.len() <= row {
                g.heights.resize(row + 1, 0.0);
            }
            if let Some(h) = g.heights.get_mut(row) {
                *h = h.max(rect.height());
            }
            g.row_bottom = g.row_bottom.max(rect.bottom());
            g.col += 1;
            drop(g);
            self.min_rect = self.min_rect.union(rect);
            return;
        }
        let sp = self.style.spacing.item_spacing;
        match self.layout.main_dir {
            Direction::TopDown => self.cursor.y = rect.bottom() + sp.y,
            Direction::BottomUp => self.cursor.y = rect.top() - sp.y,
            Direction::LeftToRight => {
                self.cursor.x = rect.right() + sp.x;
                self.row_bottom = self.row_bottom.max(rect.bottom());
            }
            Direction::RightToLeft => {
                self.cursor.x = rect.left() - sp.x;
                self.row_bottom = self.row_bottom.max(rect.bottom());
            }
        }
        self.min_rect = self.min_rect.union(rect);
    }

    /// The frame a child ui gets (all the space left) and where it starts.
    pub(crate) fn child_frame(&mut self) -> Rect {
        let avail = self.available_rect_before_wrap();
        if self.grid.is_some() {
            return avail;
        }
        match self.layout.main_dir {
            Direction::LeftToRight | Direction::RightToLeft => avail,
            _ => avail,
        }
    }

    /// Advance past a child ui's content.
    pub(crate) fn advance_child(&mut self, child_min: Rect, frame: Rect) {
        let mut r = child_min;
        if !r.is_finite() || r.width() < 0.0 || r.height() < 0.0 {
            r = Rect::from_min_size(frame.min, Vec2::ZERO);
        }
        self.advance(r);
    }

    /// Next grid row (or the next line of a wrapping row).
    pub fn end_row(&mut self) {
        if let Some(g) = &self.grid {
            let mut g = g.borrow_mut();
            let row_h = g.row_height().max(g.row_bottom - g.row_top);
            if g.striped && g.row % 2 == 1 {
                let w: f32 = (0..g.num_cols.max(g.col))
                    .map(|c| {
                        g.prev_widths.get(c).copied().unwrap_or(0.0).max(g.min_col) + g.spacing.x
                    })
                    .sum();
                let rect = Rect::from_min_size(
                    pos2(g.left, g.row_top - g.spacing.y / 2.0),
                    vec2(w, row_h + g.spacing.y),
                );
                let stripe = g.stripe;
                drop(g);
                self.painter().rect_filled(rect, 2.0, stripe);
                g = match &self.grid {
                    Some(gg) => gg.borrow_mut(),
                    None => return,
                };
            }
            g.row_top += row_h + g.spacing.y;
            g.row_bottom = g.row_top;
            g.row += 1;
            g.col = 0;
            return;
        }
        if self.layout.is_horizontal() {
            self.cursor.x = self.max_rect.left();
            self.row_top = self.row_bottom + self.style.spacing.item_spacing.y;
            self.row_bottom = self.row_top;
        }
    }

    pub fn add_space(&mut self, amount: f32) {
        if self.grid.is_some() {
            return;
        }
        match self.layout.main_dir {
            Direction::TopDown => {
                self.cursor.y += amount;
                self.min_rect.max.y = self.min_rect.max.y.max(self.cursor.y);
            }
            Direction::BottomUp => self.cursor.y -= amount,
            Direction::LeftToRight => {
                self.cursor.x += amount;
                self.min_rect.max.x = self.min_rect.max.x.max(self.cursor.x);
            }
            Direction::RightToLeft => {
                self.cursor.x -= amount;
                self.min_rect.min.x = self.min_rect.min.x.min(self.cursor.x);
            }
        }
    }

    /// Reserve exactly `size` and respond to `sense`.
    pub fn allocate_exact_size(&mut self, size: Vec2, sense: Sense) -> (Rect, Response) {
        let rect = self.place(size);
        let id = self.next_auto_id();
        let resp = self.interact(rect, id, sense);
        (rect, resp)
    }
    pub fn allocate_response(&mut self, size: Vec2, sense: Sense) -> Response {
        self.allocate_exact_size(size, sense).1
    }
    pub fn allocate_at_least(&mut self, size: Vec2, sense: Sense) -> (Rect, Response) {
        self.allocate_exact_size(size, sense)
    }
    pub fn allocate_space(&mut self, size: Vec2) -> (Id, Rect) {
        let rect = self.place(size);
        (self.next_auto_id(), rect)
    }
    /// Reserve `rect` (placed where given) and respond to `sense`.
    pub fn allocate_rect(&mut self, rect: Rect, sense: Sense) -> Response {
        self.min_rect = self.min_rect.union(rect);
        match self.layout.main_dir {
            Direction::TopDown => {
                self.cursor.y = self
                    .cursor
                    .y
                    .max(rect.bottom() + self.style.spacing.item_spacing.y);
            }
            Direction::LeftToRight => {
                self.cursor.x = self
                    .cursor
                    .x
                    .max(rect.right() + self.style.spacing.item_spacing.x);
                self.row_bottom = self.row_bottom.max(rect.bottom());
            }
            _ => {}
        }
        let id = self.next_auto_id();
        self.interact(rect, id, sense)
    }
    /// Respond to the pointer over `rect` as widget `id` (nothing is allocated).
    pub fn interact(&mut self, rect: Rect, id: Id, sense: Sense) -> Response {
        let item = if sense.click || sense.drag {
            let it = ItemOut {
                id,
                kind: ItemKind::Hit,
                rect,
                clip: self.clip,
                enabled: self.enabled,
                click: sense.click,
                drag: sense.drag,
                a11y: false,
                ..Default::default()
            };
            Some(self.ctx.add_item(self.layer.index, it))
        } else {
            None
        };
        Response::new(
            &self.ctx,
            self.layer,
            id,
            rect,
            self.clip,
            sense,
            self.enabled,
            item,
        )
    }
    pub fn interact_bg(&mut self, sense: Sense) -> Response {
        let rect = self.min_rect;
        let id = self.id.with("bg");
        self.interact(rect, id, sense)
    }
    pub fn response(&self) -> Response {
        Response::new(
            &self.ctx,
            self.layer,
            self.id,
            self.min_rect,
            self.clip,
            Sense::hover(),
            self.enabled,
            None,
        )
    }

    /// Emit an item for a widget at `rect`; returns its response.
    pub(crate) fn emit(&mut self, mut item: ItemOut, sense: Sense) -> Response {
        let id = item.id;
        let rect = item.rect;
        if self.invisible {
            return Response::new(
                &self.ctx,
                self.layer,
                id,
                rect,
                self.clip,
                sense,
                self.enabled,
                None,
            );
        }
        item.clip = self.clip;
        item.enabled = item.enabled && self.enabled;
        if let Some(d) = self.ctx.description_of(id) {
            item.description = d;
        }
        if item.kind == ItemKind::Label && item.a11y && (item.hover || item.click) {
            // A hover-only label inside a clickable row passes clicks to the row.
        }
        // Widgets that take clicks take the keyboard focus too (Tab moves it).
        let clickable = matches!(
            item.kind,
            ItemKind::Button
                | ItemKind::Filled
                | ItemKind::Link
                | ItemKind::Checkbox
                | ItemKind::Radio
                | ItemKind::Combo
                | ItemKind::Slider
        ) || (item.kind == ItemKind::Hit && item.click && item.a11y)
            || (item.kind == ItemKind::Label && item.click);
        if clickable {
            item.focusable = true;
        }
        let focused = self.ctx.memory(|m| m.focused() == Some(id));
        // The focused widget is scrolled into view (keyboard users, fields reached
        // by Tab or focused by the program).
        if focused
            && (item.focusable || matches!(item.kind, ItemKind::LineEdit | ItemKind::TextEdit))
            && !self.clip.expand(1.0).contains_rect(rect)
            && self.clip.is_positive()
        {
            self.ctx
                .with(|c| c.mem.rects.insert(Id::new("mk-gui-scroll-to"), rect));
            self.ctx.request_repaint();
        }
        if focused && clickable && item.enabled {
            let accent = self.style.visuals.selection.stroke.color;
            self.painter.rect_stroke(
                rect.expand(1.0),
                4.0,
                crate::style::Stroke::new(2.0, accent),
                crate::style::StrokeKind::Inside,
            );
        }
        let enabled = item.enabled;
        let index = self.ctx.add_item(self.layer.index, item);
        Response::new(
            &self.ctx,
            self.layer,
            id,
            rect,
            self.clip,
            sense,
            enabled,
            Some(index),
        )
    }

    // ----- children ----------------------------------------------------------------

    fn add_child<R>(
        &mut self,
        layout: Layout,
        frame: Rect,
        salt: Option<Id>,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let mut child = self.child(frame, layout, salt);
        let inner = add(&mut child);
        let rect = child.min_rect;
        self.advance_child(rect, frame);
        let resp = Response::new(
            &self.ctx,
            self.layer,
            child.id,
            rect,
            self.clip,
            Sense::hover(),
            self.enabled,
            None,
        );
        InnerResponse::new(inner, resp)
    }

    /// A row: widgets left to right, vertically centred.
    pub fn horizontal<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.horizontal_with(Layout::left_to_right(Align::Center), add)
    }
    pub fn horizontal_centered<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.horizontal(add)
    }
    pub fn horizontal_top<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.horizontal_with(Layout::left_to_right(Align::Min), add)
    }
    /// A row that wraps onto more lines.
    pub fn horizontal_wrapped<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.horizontal_with(
            Layout::left_to_right(Align::Center).with_main_wrap(true),
            add,
        )
    }
    fn horizontal_with<R>(
        &mut self,
        layout: Layout,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let mut frame = self.child_frame();
        let h = self.style.spacing.interact_size.y;
        if self.grid.is_none() || frame.height() < h {
            frame.max.y = frame.min.y
                + h.max(if self.grid.is_some() {
                    frame.height()
                } else {
                    0.0
                });
        }
        let mut child = self.child(frame, layout, None);
        child.row_height = frame.height();
        // The row may grow downwards.
        child.max_rect.max.y = child.max_rect.min.y + frame.height().max(h);
        let inner = add(&mut child);
        let rect = child.min_rect;
        self.advance_child(rect, frame);
        InnerResponse::new(
            inner,
            Response::new(
                &self.ctx,
                self.layer,
                child.id,
                rect,
                self.clip,
                Sense::hover(),
                self.enabled,
                None,
            ),
        )
    }
    /// A column.
    pub fn vertical<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let frame = self.child_frame();
        self.add_child(Layout::top_down(Align::Min), frame, None, add)
    }
    pub fn vertical_centered<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let frame = self.child_frame();
        self.add_child(Layout::top_down(Align::Center), frame, None, add)
    }
    pub fn vertical_centered_justified<R>(
        &mut self,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let frame = self.child_frame();
        self.add_child(Layout::top_down_justified(Align::Center), frame, None, add)
    }
    /// A child with another layout taking the space left.
    pub fn with_layout<R>(
        &mut self,
        layout: Layout,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let frame = self.child_frame();
        let mut child = self.child(frame, layout, None);
        let inner = add(&mut child);
        let mut rect = child.min_rect;
        if layout.main_dir == Direction::RightToLeft && self.layout.is_vertical() {
            // A right-to-left row takes the whole width.
            rect.min.x = rect.min.x.min(frame.min.x);
        }
        self.advance_child(rect, frame);
        InnerResponse::new(
            inner,
            Response::new(
                &self.ctx,
                self.layer,
                child.id,
                rect,
                self.clip,
                Sense::hover(),
                self.enabled,
                None,
            ),
        )
    }
    /// A child ui of `size` with `layout`.
    pub fn allocate_ui_with_layout<R>(
        &mut self,
        size: Vec2,
        layout: Layout,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let avail = self.available_rect_before_wrap();
        let size = vec2(size.x.min(avail.width().max(size.x)), size.y);
        let frame = self.next_rect(size);
        let mut child = self.child(frame, layout, None);
        let inner = add(&mut child);
        let rect = child
            .min_rect
            .union(Rect::from_min_size(frame.min, Vec2::ZERO));
        self.advance_child(rect, frame);
        InnerResponse::new(
            inner,
            Response::new(
                &self.ctx,
                self.layer,
                child.id,
                rect,
                self.clip,
                Sense::hover(),
                self.enabled,
                None,
            ),
        )
    }
    pub fn allocate_ui<R>(
        &mut self,
        size: Vec2,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let layout = self.layout;
        self.allocate_ui_with_layout(size, layout, add)
    }
    /// A child ui placed exactly at `rect` (the cursor does not move for it unless
    /// it extends the content).
    pub fn allocate_new_ui<R>(
        &mut self,
        builder: UiBuilder,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.scope_builder(builder, add)
    }
    /// A child ui configured by `builder`.
    pub fn scope_builder<R>(
        &mut self,
        builder: UiBuilder,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let placed = builder.max_rect.is_some();
        let frame = builder.max_rect.unwrap_or_else(|| self.child_frame());
        let layout = builder.layout.unwrap_or(self.layout);
        let mut child = self.child(frame, layout, builder.id_salt);
        if let Some(l) = builder.layer {
            child.set_layer(l);
        }
        if builder.disabled {
            child.enabled = false;
        }
        if builder.invisible {
            child.set_invisible_flag(true);
        }
        let inner = add(&mut child);
        let rect = child.min_rect;
        if placed {
            self.min_rect = self.min_rect.union(rect);
        } else {
            self.advance_child(rect, frame);
        }
        let sense = builder.sense.unwrap_or_default();
        let resp = if sense.click || sense.drag {
            let id = child.id;
            self.interact(rect, id, sense)
        } else {
            Response::new(
                &self.ctx,
                self.layer,
                child.id,
                rect,
                self.clip,
                sense,
                self.enabled,
                None,
            )
        };
        InnerResponse::new(inner, resp)
    }
    pub fn scope<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.scope_builder(UiBuilder::new(), add)
    }
    pub fn push_id<R>(
        &mut self,
        salt: impl Hash,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.scope_builder(UiBuilder::new().id_salt(salt), add)
    }
    pub fn scope_id(&self) -> Id {
        self.id
    }
    pub fn add_enabled_ui<R>(
        &mut self,
        enabled: bool,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let b = if enabled {
            UiBuilder::new()
        } else {
            UiBuilder::new().disabled()
        };
        self.scope_builder(b, add)
    }
    pub fn add_visible_ui<R>(
        &mut self,
        visible: bool,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let b = if visible {
            UiBuilder::new()
        } else {
            UiBuilder::new().invisible()
        };
        self.scope_builder(b, add)
    }
    /// Indented content.
    pub fn indent<R>(
        &mut self,
        salt: impl Hash,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let indent = self.style.spacing.indent;
        let mut frame = self.child_frame();
        frame.min.x += indent;
        self.add_child(
            Layout::top_down(Align::Min),
            frame,
            Some(Id::new(salt)),
            add,
        )
    }
    /// A framed group.
    pub fn group<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        crate::containers::Frame::group(&self.style.clone()).show(self, add)
    }
    /// Columns of equal width.
    pub fn columns<R>(&mut self, n: usize, add: impl FnOnce(&mut [Ui]) -> R) -> R {
        let frame = self.child_frame();
        let gap = self.style.spacing.item_spacing.x;
        #[allow(clippy::cast_precision_loss)]
        let nf = n.max(1) as f32;
        let w = ((frame.width() - gap * (nf - 1.0)) / nf).max(0.0);
        let mut cols: Vec<Ui> = (0..n)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let x = frame.left() + (w + gap) * i as f32;
                let r = Rect::from_min_size(pos2(x, frame.top()), vec2(w, frame.height()));
                self.child(
                    r,
                    Layout::top_down_justified(Align::Min),
                    Some(Id::new(("col", i))),
                )
            })
            .collect();
        let out = add(&mut cols);
        let mut rect = Rect::from_min_size(frame.min, Vec2::ZERO);
        for c in &cols {
            rect = rect.union(c.min_rect);
        }
        rect.max.x = rect.max.x.max(frame.right());
        self.advance_child(rect, frame);
        out
    }
    /// Close the popup, menu or dialog this ui is in.
    pub fn close(&mut self) {
        self.close.set(true);
    }
    pub fn close_menu(&mut self) {
        self.close();
    }
    pub fn should_close(&self) -> bool {
        self.close.get()
    }

    // ----- painting ----------------------------------------------------------------

    pub fn painter(&self) -> &Painter {
        &self.painter
    }
    pub fn painter_at(&self, rect: Rect) -> Painter {
        Painter::new(
            self.ctx.clone(),
            self.layer,
            self.clip.intersect(rect),
            self.invisible,
        )
    }

    // ----- widgets -----------------------------------------------------------------

    pub fn add(&mut self, w: impl Widget) -> Response {
        w.ui(self)
    }
    pub fn add_enabled(&mut self, enabled: bool, w: impl Widget) -> Response {
        if enabled {
            w.ui(self)
        } else {
            let was = self.enabled;
            self.enabled = false;
            let r = w.ui(self);
            self.enabled = was;
            r
        }
    }
    pub fn add_visible(&mut self, visible: bool, w: impl Widget) -> Response {
        if visible {
            w.ui(self)
        } else {
            let was = self.invisible;
            self.set_invisible_flag(true);
            let r = w.ui(self);
            self.set_invisible_flag(was);
            r
        }
    }
    /// A widget filling exactly `size`.
    pub fn add_sized(&mut self, size: impl Into<Vec2>, w: impl Widget) -> Response {
        let size = size.into();
        let frame = self.next_rect(size);
        let mut child = self.child(
            frame,
            Layout::centered_and_justified(Direction::TopDown),
            None,
        );
        child.max_rect = frame;
        let r = w.ui(&mut child);
        self.advance(frame);
        r
    }
    /// Place a widget in `rect` (without moving the cursor).
    pub fn put(&mut self, rect: Rect, w: impl Widget) -> Response {
        let mut child = self.child(
            rect,
            Layout::centered_and_justified(Direction::TopDown),
            None,
        );
        let r = w.ui(&mut child);
        self.min_rect = self.min_rect.union(rect);
        r
    }
    pub fn label(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Label::new(text).ui(self)
    }
    pub fn colored_label(
        &mut self,
        color: impl Into<Color32>,
        text: impl Into<WidgetText>,
    ) -> Response {
        let rich = text.into().rich().color(color.into());
        crate::widgets::Label::new(rich).ui(self)
    }
    pub fn heading(&mut self, text: impl Into<WidgetText>) -> Response {
        let rich = text.into().rich().heading().strong();
        crate::widgets::Label::new(rich).ui(self)
    }
    pub fn monospace(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Label::new(text.into().rich().monospace()).ui(self)
    }
    pub fn small(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Label::new(text.into().rich().small()).ui(self)
    }
    pub fn strong(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Label::new(text.into().rich().strong()).ui(self)
    }
    pub fn weak(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Label::new(text.into().rich().weak()).ui(self)
    }
    pub fn code(&mut self, text: impl Into<WidgetText>) -> Response {
        self.monospace(text)
    }
    pub fn button(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Button::new(text).ui(self)
    }
    pub fn small_button(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Button::new(text).small().ui(self)
    }
    pub fn link(&mut self, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Link::new(text).ui(self)
    }
    pub fn hyperlink_to(&mut self, text: impl Into<WidgetText>, _url: impl ToString) -> Response {
        crate::widgets::Link::new(text).ui(self)
    }
    pub fn checkbox(&mut self, checked: &mut bool, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Checkbox::new(checked, text).ui(self)
    }
    pub fn radio(&mut self, selected: bool, text: impl Into<WidgetText>) -> Response {
        crate::widgets::RadioButton::new(selected, text).ui(self)
    }
    pub fn radio_value<V: PartialEq>(
        &mut self,
        current: &mut V,
        alternative: V,
        text: impl Into<WidgetText>,
    ) -> Response {
        let mut r = self.radio(*current == alternative, text);
        if r.clicked() && *current != alternative {
            *current = alternative;
            r.mark_changed();
        }
        r
    }
    pub fn selectable_label(&mut self, selected: bool, text: impl Into<WidgetText>) -> Response {
        crate::widgets::Button::selectable(selected, text).ui(self)
    }
    pub fn selectable_value<V: PartialEq>(
        &mut self,
        current: &mut V,
        value: V,
        text: impl Into<WidgetText>,
    ) -> Response {
        let mut r = self.selectable_label(*current == value, text);
        if r.clicked() && *current != value {
            *current = value;
            r.mark_changed();
        }
        r
    }
    pub fn toggle_value(&mut self, value: &mut bool, text: impl Into<WidgetText>) -> Response {
        let mut r = self.selectable_label(*value, text);
        if r.clicked() {
            *value = !*value;
            r.mark_changed();
        }
        r
    }
    pub fn text_edit_singleline(&mut self, text: &mut String) -> Response {
        crate::widgets::TextEdit::singleline(text).ui(self)
    }
    pub fn text_edit_multiline(&mut self, text: &mut String) -> Response {
        crate::widgets::TextEdit::multiline(text).ui(self)
    }
    pub fn separator(&mut self) -> Response {
        crate::widgets::Separator::default().ui(self)
    }
    pub fn spinner(&mut self) -> Response {
        crate::widgets::Spinner::new().ui(self)
    }
    pub fn image(&mut self, source: impl Into<crate::image::ImageSource>) -> Response {
        crate::widgets::Image::new(source).ui(self)
    }
    pub fn collapsing<R>(
        &mut self,
        heading: impl Into<WidgetText>,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> crate::containers::CollapsingResponse<R> {
        crate::containers::CollapsingHeader::new(heading).show(self, add)
    }
    pub fn menu_button<R>(
        &mut self,
        text: impl Into<WidgetText>,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let resp = self.button(text);
        let inner = crate::containers::Popup::menu(&resp)
            .show(add)
            .map(|r| r.inner);
        InnerResponse::new(inner, resp)
    }

    /// Resolve the font and colour for a widget's text.
    pub(crate) fn text_parts(
        &self,
        text: &WidgetText,
        default: TextStyle,
    ) -> (RichText, FontId, Color32) {
        let rich = text.rich();
        let font = rich.font_id(&self.style, default);
        let fallback = self.style.visuals.text_color();
        let color = rich.resolved_color(&self.style, fallback);
        let color = if self.enabled {
            color
        } else {
            color.gamma_multiply(0.55)
        };
        (rich, font, color)
    }

    /// An invisible accessibility-only item (role and label).
    pub fn a11y_item(&mut self, rect: Rect, role: Role, label: &str) -> Response {
        let id = self.next_auto_id();
        let item = ItemOut {
            id,
            kind: ItemKind::Hit,
            role,
            rect,
            label: label.to_owned(),
            a11y: true,
            enabled: true,
            ..Default::default()
        };
        self.emit(item, Sense::hover())
    }
}

/// Text measurement (egui-style "fonts").
#[derive(Debug, Clone)]
pub struct Fonts {
    ctx: Context,
}

impl Fonts {
    pub(crate) fn new(ctx: Context) -> Self {
        Fonts { ctx }
    }
    /// Font families known by name (the window resolves installed fonts itself).
    pub fn families(&self) -> Vec<crate::style::FontFamily> {
        vec![
            crate::style::FontFamily::Proportional,
            crate::style::FontFamily::Monospace,
        ]
    }
    /// Whether the font draws `c` (the window falls back to other fonts for
    /// characters a font lacks, so this is always true).
    pub fn has_glyph(&self, _font: &FontId, _c: char) -> bool {
        true
    }
    pub fn layout_no_wrap(
        &self,
        text: String,
        font: FontId,
        color: Color32,
    ) -> Arc<crate::text::Galley> {
        self.ctx.layout_no_wrap(text, font, color)
    }
    pub fn layout(
        &self,
        text: String,
        font: FontId,
        color: Color32,
        wrap: f32,
    ) -> Arc<crate::text::Galley> {
        let size = self.ctx.measure(&text, &font, false, Some(wrap));
        Arc::new(crate::text::Galley::new(text, font, color, size))
    }
    pub fn layout_job(&self, job: crate::text::LayoutJob) -> Arc<crate::text::Galley> {
        let (font, color) = job
            .sections
            .first()
            .map(|s| (s.format.font_id.clone(), s.format.color))
            .unwrap_or_default();
        let wrap = job.wrap.max_width.min(if job.wrap_width > 0.0 {
            job.wrap_width
        } else {
            f32::INFINITY
        });
        if !wrap.is_finite() {
            let mut g = (*self.layout_no_wrap(job.text, font, color)).clone();
            g.halign = job.halign;
            g.rect = g
                .rect
                .translate(vec2(-g.size.x * job.halign.to_factor(), 0.0));
            return Arc::new(g);
        }
        let line = self.ctx.measure("Ag", &font, false, None).y.max(1.0);
        let one = self.ctx.measure(&job.text, &font, false, None);
        let mut size = if one.x <= wrap {
            one
        } else {
            self.ctx.measure(&job.text, &font, false, Some(wrap))
        };
        size.x = size.x.min(wrap);
        let rows = (size.y / line).round().max(1.0);
        #[allow(clippy::cast_precision_loss)]
        let max_rows = job.wrap.max_rows.min(10_000) as f32;
        let elided = rows > max_rows;
        if elided {
            size.y = line * max_rows;
            size.x = wrap;
        }
        let mut g = crate::text::Galley::new(job.text, font, color, size);
        g.wrapped = rows > 1.0;
        g.elided = elided;
        g.halign = job.halign;
        g.rect = g
            .rect
            .translate(vec2(-size.x * job.halign.to_factor(), 0.0));
        Arc::new(g)
    }
    pub fn row_height(&self, font: &FontId) -> f32 {
        self.ctx.measure("Ag", font, false, None).y
    }
    pub fn glyph_width(&self, font: &FontId, c: char) -> f32 {
        self.ctx.measure(&c.to_string(), font, false, None).x
    }
}
