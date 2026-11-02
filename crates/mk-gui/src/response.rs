//! What a widget reports back for the frame: clicks, hover, focus, changes.

use crate::context::{Context, ItemKind, ItemOut, LayerId, Role, Sense, WidgetInfo};
use crate::geom::{Pos2, Rect, Vec2};
use crate::input::Id;

/// The result of adding a widget.
#[derive(Clone, Debug)]
pub struct Response {
    pub ctx: Context,
    pub layer_id: LayerId,
    pub id: Id,
    pub rect: Rect,
    pub interact_rect: Rect,
    pub sense: Sense,
    pub enabled: bool,
    pub(crate) item: std::cell::Cell<Option<usize>>,
    pub(crate) clip: Rect,
    pub(crate) flags: Flags,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Flags {
    pub clicked: bool,
    pub secondary: bool,
    pub double: bool,
    pub hovered: bool,
    pub changed: bool,
    pub has_focus: bool,
    pub gained_focus: bool,
    pub lost_focus: bool,
    pub dragged: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
    pub drag_delta: Vec2,
    pub pointer: Option<Pos2>,
}

/// A response plus the value a closure returned.
#[derive(Debug)]
pub struct InnerResponse<R> {
    pub inner: R,
    pub response: Response,
}

impl<R> InnerResponse<R> {
    pub fn new(inner: R, response: Response) -> Self {
        InnerResponse { inner, response }
    }
}

impl Response {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        ctx: &Context,
        layer: LayerId,
        id: Id,
        rect: Rect,
        clip: Rect,
        sense: Sense,
        enabled: bool,
        item: Option<usize>,
    ) -> Self {
        let mut flags = Flags::default();
        let (focus, at_start, clicked, secondary, double, drag_start, drag_end, hovered, drag) =
            ctx.with(|c| {
                (
                    c.mem.focus,
                    c.mem.focus_at_start,
                    c.events.clicked.contains(&id),
                    c.events.secondary.contains(&id),
                    c.events.double.contains(&id),
                    c.events.drag_start.contains_key(&id),
                    c.events.drag_end.contains(&id),
                    c.hovered.contains(&id),
                    c.drag,
                )
            });
        if enabled {
            flags.clicked = clicked;
            flags.secondary = secondary;
            flags.double = double;
            flags.drag_started = drag_start;
            flags.drag_stopped = drag_end;
            if let Some((d, _, _)) = drag
                && d == id
            {
                flags.dragged = true;
                flags.drag_delta = ctx.input(|i| i.pointer.delta);
            }
            if drag_end {
                flags.drag_delta = ctx.input(|i| i.pointer.delta);
            }
        }
        flags.hovered = hovered;
        flags.has_focus = focus == Some(id);
        flags.gained_focus = focus == Some(id) && at_start != Some(id);
        flags.lost_focus = at_start == Some(id) && focus != Some(id);
        flags.pointer = ctx.pointer_interact_pos();
        Response {
            ctx: ctx.clone(),
            layer_id: layer,
            id,
            rect,
            interact_rect: rect,
            sense,
            enabled,
            item: std::cell::Cell::new(item),
            clip,
            flags,
        }
    }

    pub fn clicked(&self) -> bool {
        self.flags.clicked
    }
    pub fn clicked_by(&self, b: crate::input::PointerButton) -> bool {
        match b {
            crate::input::PointerButton::Primary => self.flags.clicked,
            crate::input::PointerButton::Secondary => self.flags.secondary,
            crate::input::PointerButton::Middle => false,
        }
    }
    pub fn secondary_clicked(&self) -> bool {
        self.flags.secondary
    }
    pub fn double_clicked(&self) -> bool {
        self.flags.double
    }
    pub fn hovered(&self) -> bool {
        self.flags.hovered
    }
    pub fn contains_pointer(&self) -> bool {
        self.flags.hovered
    }
    pub fn changed(&self) -> bool {
        self.flags.changed
    }
    pub fn mark_changed(&mut self) {
        self.flags.changed = true;
    }
    pub(crate) fn set_changed(&mut self, c: bool) {
        self.flags.changed = c;
    }
    pub fn has_focus(&self) -> bool {
        self.flags.has_focus
    }
    pub fn gained_focus(&self) -> bool {
        self.flags.gained_focus
    }
    pub fn lost_focus(&self) -> bool {
        self.flags.lost_focus
    }
    pub fn dragged(&self) -> bool {
        self.flags.dragged
    }
    pub fn drag_started(&self) -> bool {
        self.flags.drag_started
    }
    pub fn drag_stopped(&self) -> bool {
        self.flags.drag_stopped
    }
    pub fn drag_delta(&self) -> Vec2 {
        self.flags.drag_delta
    }
    pub fn is_pointer_button_down_on(&self) -> bool {
        self.flags.dragged
    }
    pub fn interact_pointer_pos(&self) -> Option<Pos2> {
        self.flags.pointer
    }
    pub fn hover_pos(&self) -> Option<Pos2> {
        self.flags.pointer
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn request_focus(&self) {
        self.ctx.memory_mut(|m| m.request_focus(self.id));
    }
    pub fn surrender_focus(&self) {
        self.ctx.memory_mut(|m| m.surrender_focus(self.id));
    }

    /// Edit this response's item, creating an invisible one when the widget had none.
    pub(crate) fn with_item(&self, f: impl FnOnce(&mut ItemOut)) {
        let layer = self.layer_id.index;
        let index = match self.item.get() {
            Some(i) => i,
            None => {
                let item = ItemOut {
                    id: self.id,
                    kind: ItemKind::Hit,
                    rect: self.rect,
                    clip: self.clip,
                    enabled: self.enabled,
                    a11y: false,
                    ..Default::default()
                };
                let i = self.ctx.add_item(layer, item);
                self.item.set(Some(i));
                i
            }
        };
        self.ctx.edit_item(layer, index, f);
    }

    /// Accessibility information for this widget.
    pub fn widget_info(&self, make: impl FnOnce() -> WidgetInfo) {
        let info = make();
        self.with_item(|it| {
            if !matches!(it.kind, ItemKind::LineEdit | ItemKind::TextEdit) {
                it.role = info.typ;
                it.a11y = true;
                if it.click {
                    it.focusable = true;
                }
            }
            if let Some(l) = info.label {
                it.label = l;
            }
            if let Some(s) = info.selected {
                it.selected = s;
                it.checkable = true;
                if matches!(info.typ, Role::CheckBox | Role::MenuItemCheckBox) {
                    it.checked = s;
                }
            }
            if let Some(v) = info.value {
                it.value = v;
            }
            it.enabled = it.enabled && info.enabled;
        });
    }

    /// The accessible name of this widget.
    pub fn accessible_name(&self, name: impl Into<String>) -> Self {
        let name = name.into();
        self.with_item(|it| {
            it.label = name;
            if it.kind == ItemKind::Hit && it.role == Role::Unknown {
                it.role = Role::Label;
            }
            it.a11y = true;
        });
        self.clone()
    }

    /// Name this widget after the label `label`; the label itself is then not
    /// reported separately.
    pub fn labelled_by(self, label: Id) -> Self {
        let layer = self.layer_id.index;
        let text = self.ctx.with(|c| {
            let l = match layer {
                0 => &mut c.out.layers[0],
                1 => &mut c.out.layers[1],
                2 => &mut c.out.layers[2],
                _ => &mut c.out.layers[3],
            };
            l.items.iter_mut().rev().find(|i| i.id == label).map(|i| {
                i.a11y = false;
                i.text.clone()
            })
        });
        if let Some(t) = text {
            self.with_item(|it| it.label = t);
        }
        self
    }

    pub fn on_hover_text(self, text: impl Into<crate::text::WidgetText>) -> Self {
        let t = text.into().text().to_owned();
        self.with_item(|it| {
            it.hover = true;
            it.tooltip = Some(t.clone());
        });
        if self.flags.hovered && self.ctx.tooltip_due(self.id) {
            crate::containers::show_tooltip(&self.ctx, self.rect, &t);
        }
        self
    }
    pub fn on_hover_text_at_pointer(self, text: impl Into<crate::text::WidgetText>) -> Self {
        self.on_hover_text(text)
    }
    pub fn on_disabled_hover_text(self, text: impl Into<crate::text::WidgetText>) -> Self {
        if self.enabled {
            self
        } else {
            self.on_hover_text(text)
        }
    }
    pub fn on_hover_ui(self, add: impl FnOnce(&mut crate::Ui)) -> Self {
        if self.flags.hovered && self.ctx.tooltip_due(self.id) {
            crate::containers::tooltip_ui(&self.ctx, self.rect, add);
        }
        self
    }
    pub fn on_hover_cursor(self, _c: crate::style::CursorIcon) -> Self {
        self
    }
    pub fn highlight(self) -> Self {
        self
    }
    /// Respond to `sense` as well.
    pub fn interact(mut self, sense: Sense) -> Self {
        let id = self.id;
        let _ = &mut self;
        self.with_item(|it| {
            it.click |= sense.click;
            it.drag |= sense.drag;
        });
        self.sense = self.sense.union(sense);
        let fresh = Response::new(
            &self.ctx,
            self.layer_id,
            id,
            self.rect,
            self.clip,
            self.sense,
            self.enabled,
            self.item.get(),
        );
        let changed = self.flags.changed;
        self.flags = fresh.flags;
        self.flags.changed = changed;
        self
    }
    /// Both widgets' events.
    pub fn union(&self, o: Response) -> Response {
        let mut r = self.clone();
        r.rect = self.rect.union(o.rect);
        let (a, b) = (&mut r.flags, o.flags);
        a.clicked |= b.clicked;
        a.secondary |= b.secondary;
        a.double |= b.double;
        a.hovered |= b.hovered;
        a.changed |= b.changed;
        a.has_focus |= b.has_focus;
        a.gained_focus |= b.gained_focus;
        a.lost_focus |= b.lost_focus;
        a.dragged |= b.dragged;
        a.drag_started |= b.drag_started;
        a.drag_stopped |= b.drag_stopped;
        r
    }
    /// Show a menu on a secondary click.
    pub fn context_menu<R>(
        &self,
        add: impl FnOnce(&mut crate::Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        crate::containers::context_menu(self, add)
    }
    /// Ask the surrounding scroll area to bring this widget into view.
    pub fn scroll_to_me(&self, _align: Option<crate::geom::Align>) {
        let rect = self.rect;
        self.ctx
            .with(|c| c.mem.rects.insert(Id::new("mk-gui-scroll-to"), rect));
    }
}

impl std::ops::BitOr for Response {
    type Output = Response;
    fn bitor(self, o: Response) -> Response {
        self.union(o)
    }
}

impl std::ops::BitOrAssign for Response {
    fn bitor_assign(&mut self, o: Response) {
        *self = self.union(o);
    }
}
