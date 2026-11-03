//! Widgets: labels, buttons, text fields, check boxes and friends.

use std::hash::Hash;

use crate::context::{ItemKind, ItemOut, Role, Sense, ShapeKind, ShapeOut};
use crate::geom::{Align, Align2, Pos2, Rect, Vec2, pos2, vec2};
use crate::input::Id;
use crate::response::Response;
use crate::style::{Color32, FontId, Stroke, TextStyle};
use crate::text::{Galley, TextEditState, WidgetText};
use crate::ui::Ui;

/// Anything that can be added to a [`Ui`].
pub trait Widget {
    fn ui(self, ui: &mut Ui) -> Response;
}

impl<F: FnOnce(&mut Ui) -> Response> Widget for F {
    fn ui(self, ui: &mut Ui) -> Response {
        self(ui)
    }
}

fn hover_of(c: Color32, dark: bool) -> Color32 {
    if c.a() == 0 {
        if dark {
            Color32::from_white_alpha(24)
        } else {
            Color32::from_black_alpha(18)
        }
    } else if dark {
        c.lerp_to_gamma(Color32::WHITE, 0.12)
    } else {
        c.lerp_to_gamma(Color32::BLACK, 0.10)
    }
}

// ----- Label --------------------------------------------------------------------------

/// Static text.
#[derive(Debug, Clone)]
pub struct Label {
    text: WidgetText,
    wrap: Option<bool>,
    truncate: bool,
    sense: Option<Sense>,
}

impl Label {
    pub fn new(text: impl Into<WidgetText>) -> Self {
        Label {
            text: text.into(),
            wrap: None,
            truncate: false,
            sense: None,
        }
    }
    pub fn wrap(mut self) -> Self {
        self.wrap = Some(true);
        self
    }
    pub fn extend(mut self) -> Self {
        self.wrap = Some(false);
        self
    }
    pub fn wrap_mode(mut self, m: TextWrapMode) -> Self {
        match m {
            TextWrapMode::Wrap => self.wrap = Some(true),
            TextWrapMode::Extend => self.wrap = Some(false),
            TextWrapMode::Truncate => self.truncate = true,
        }
        self
    }
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }
    pub fn selectable(self, _s: bool) -> Self {
        self
    }
    pub fn sense(mut self, s: Sense) -> Self {
        self.sense = Some(s);
        self
    }
    pub fn halign(self, _a: Align) -> Self {
        self
    }
}

/// How text that is too long behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWrapMode {
    Extend,
    Wrap,
    Truncate,
}

impl Widget for Label {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rich, font, color) = ui.text_parts(&self.text, TextStyle::Body);
        let bold = rich.strong;
        let text = rich.text.clone();
        let one = ui.ctx.measure(&text, &font, bold, None);
        let avail = ui.available_width();
        let horizontal = ui.layout.is_horizontal() && !ui.layout.main_wrap;
        let wrap = self.wrap.unwrap_or(!horizontal && ui.grid.is_none()) && !self.truncate;
        let (size, wrapped) = if self.truncate {
            (vec2(one.x.min(avail.max(0.0)), one.y), false)
        } else if wrap && avail.is_finite() && one.x > avail + 0.5 && avail > 10.0 {
            (ui.ctx.measure(&text, &font, bold, Some(avail)), true)
        } else {
            (one, false)
        };
        let rect = ui.place(size);
        let id = ui.next_auto_id();
        let sense = self.sense.unwrap_or_default();
        let item = ItemOut {
            id,
            kind: ItemKind::Label,
            role: Role::Label,
            rect,
            text: text.clone(),
            label: text,
            font,
            bold,
            italic: rich.italics,
            strike: rich.strikethrough,
            underline: rich.underline,
            color,
            fill: rich.background.unwrap_or(Color32::TRANSPARENT),
            // Text in a justified layout follows its alignment (centred tile names).
            align: if ui.layout.cross_justify || ui.layout.main_justify {
                ui.layout.horizontal_align()
            } else {
                Align::Min
            },
            wrap: wrapped,
            enabled: true,
            click: sense.click,
            drag: sense.drag,
            a11y: true,
            ..Default::default()
        };
        ui.emit(item, sense)
    }
}

// ----- Button -------------------------------------------------------------------------

/// A clickable button.
#[derive(Debug, Clone)]
pub struct Button {
    text: WidgetText,
    fill: Option<Color32>,
    stroke: Option<Stroke>,
    small: bool,
    frame: Option<bool>,
    selected: Option<bool>,
    min_size: Vec2,
    sense: Sense,
    radius: Option<f32>,
    truncate: bool,
    image: Option<crate::image::ImageSource>,
}

impl Button {
    pub fn new(text: impl Into<WidgetText>) -> Self {
        Button {
            text: text.into(),
            fill: None,
            stroke: None,
            small: false,
            frame: None,
            selected: None,
            min_size: Vec2::ZERO,
            sense: Sense::click(),
            radius: None,
            truncate: false,
            image: None,
        }
    }
    /// A button that shows whether it is selected (a toggle or list entry).
    pub fn selectable(selected: bool, text: impl Into<WidgetText>) -> Self {
        let mut b = Button::new(text);
        b.selected = Some(selected);
        b.frame = Some(false);
        b
    }
    pub fn image_and_text(
        image: impl Into<crate::image::ImageSource>,
        text: impl Into<WidgetText>,
    ) -> Self {
        let mut b = Button::new(text);
        b.image = Some(image.into());
        b
    }
    pub fn fill(mut self, c: impl Into<Color32>) -> Self {
        self.fill = Some(c.into());
        self
    }
    pub fn stroke(mut self, s: impl Into<Stroke>) -> Self {
        self.stroke = Some(s.into());
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn frame(mut self, f: bool) -> Self {
        self.frame = Some(f);
        self
    }
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = Some(s);
        self
    }
    pub fn min_size(mut self, s: Vec2) -> Self {
        self.min_size = s;
        self
    }
    pub fn sense(mut self, s: Sense) -> Self {
        self.sense = s;
        self
    }
    pub fn corner_radius(mut self, r: impl Into<crate::geom::CornerRadius>) -> Self {
        self.radius = Some(r.into().0);
        self
    }
    pub fn rounding(self, r: impl Into<crate::geom::CornerRadius>) -> Self {
        self.corner_radius(r)
    }
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }
    pub fn wrap(self) -> Self {
        self
    }
    pub fn shortcut_text(self, _t: impl Into<WidgetText>) -> Self {
        self
    }
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rich, font, color) = ui.text_parts(&self.text, TextStyle::Button);
        let text = rich.text.clone();
        let m = ui.ctx.measure(&text, &font, rich.strong, None);
        let dark = ui.style.visuals.dark_mode;
        let selectable = self.selected.is_some() && self.frame == Some(false);
        let pad = if self.small || selectable {
            vec2(6.0, 2.0)
        } else {
            ui.style.spacing.button_padding
        };
        let h = if self.small {
            (m.y + 6.0).max(22.0)
        } else if selectable {
            (m.y + 8.0).max(24.0)
        } else {
            ui.style.spacing.interact_size.y.max(m.y + 2.0 * pad.y)
        };
        let mut size = vec2((m.x + 2.0 * pad.x).max(h), h).max(self.min_size);
        if self.truncate {
            size.x = size.x.min(ui.available_width().max(h));
        }
        let rect = ui.place(size);
        let id = ui.next_auto_id();
        let selected = self.selected.unwrap_or(false);
        let custom = self.fill.is_some() || self.frame == Some(false) || self.selected.is_some();
        let (kind, fill, text_color) = if custom {
            let fill = if selected {
                ui.style.visuals.selection.bg_fill
            } else if self.frame == Some(false) {
                Color32::TRANSPARENT
            } else {
                self.fill
                    .unwrap_or(ui.style.visuals.widgets.inactive.weak_bg_fill)
            };
            (ItemKind::Filled, fill, color)
        } else {
            (ItemKind::Button, Color32::TRANSPARENT, color)
        };
        let item = ItemOut {
            id,
            kind,
            role: Role::Button,
            rect,
            text: text.clone(),
            label: text,
            font,
            bold: rich.strong,
            color: text_color,
            fill,
            hover_fill: hover_of(fill, dark),
            stroke: self.stroke.map_or(Color32::TRANSPARENT, |s| s.color),
            radius: self.radius.unwrap_or(4.0),
            align: Align::Center,
            selected,
            checkable: self.selected.is_some(),
            enabled: true,
            click: true,
            a11y: true,
            ..Default::default()
        };
        ui.emit(item, self.sense)
    }
}

/// A text link.
#[derive(Debug, Clone)]
pub struct Link {
    text: WidgetText,
}

impl Link {
    pub fn new(text: impl Into<WidgetText>) -> Self {
        Link { text: text.into() }
    }
}

impl Widget for Link {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rich, font, _) = ui.text_parts(&self.text, TextStyle::Body);
        let text = rich.text.clone();
        let m = ui.ctx.measure(&text, &font, rich.strong, None);
        let rect = ui.place(vec2(m.x + 2.0, m.y.max(20.0)));
        let id = ui.next_auto_id();
        let color = rich.color.unwrap_or(ui.style.visuals.hyperlink_color);
        let item = ItemOut {
            id,
            kind: ItemKind::Link,
            role: Role::Link,
            rect,
            text: text.clone(),
            label: text,
            font,
            bold: rich.strong,
            color,
            enabled: true,
            click: true,
            hover: true,
            a11y: true,
            ..Default::default()
        };
        ui.emit(item, Sense::click())
    }
}

/// egui-style hyperlink (opens nothing by itself; MoneyKeep opens links through the
/// app shell).
pub type Hyperlink = Link;

// ----- Checkbox and radio -------------------------------------------------------------

/// A check box bound to a `bool`.
#[derive(Debug)]
pub struct Checkbox<'a> {
    checked: &'a mut bool,
    text: WidgetText,
}

impl<'a> Checkbox<'a> {
    pub fn new(checked: &'a mut bool, text: impl Into<WidgetText>) -> Self {
        Checkbox {
            checked,
            text: text.into(),
        }
    }
    pub fn without_text(checked: &'a mut bool) -> Self {
        Checkbox::new(checked, "")
    }
}

impl Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rich, font, color) = ui.text_parts(&self.text, TextStyle::Body);
        let text = rich.text.clone();
        let m = if text.is_empty() {
            Vec2::ZERO
        } else {
            ui.ctx.measure(&text, &font, false, None)
        };
        let w = if text.is_empty() { 24.0 } else { 28.0 + m.x };
        let rect = ui.place(vec2(w, ui.style.spacing.interact_size.y));
        let id = ui.next_auto_id();
        let mut changed = false;
        let toggle = ui.ctx.take_toggle(id);
        if let Some(v) = toggle
            && ui.enabled
            && *self.checked != v
        {
            *self.checked = v;
            changed = true;
        } else if toggle.is_none() && ui.enabled && ui.ctx.clicked(id) {
            // Clicked without the window's toggle (an action sent directly).
            *self.checked = !*self.checked;
            changed = true;
        }
        let item = ItemOut {
            id,
            kind: ItemKind::Checkbox,
            role: Role::CheckBox,
            rect,
            text: text.clone(),
            label: text,
            font,
            color,
            checked: *self.checked,
            enabled: true,
            click: true,
            a11y: true,
            ..Default::default()
        };
        let mut r = ui.emit(item, Sense::click());
        r.set_changed(changed);
        r
    }
}

/// A radio button (the caller changes the value when clicked).
#[derive(Debug, Clone)]
pub struct RadioButton {
    selected: bool,
    text: WidgetText,
}

impl RadioButton {
    pub fn new(selected: bool, text: impl Into<WidgetText>) -> Self {
        RadioButton {
            selected,
            text: text.into(),
        }
    }
}

impl Widget for RadioButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rich, font, color) = ui.text_parts(&self.text, TextStyle::Body);
        let text = rich.text.clone();
        let m = ui.ctx.measure(&text, &font, false, None);
        let rect = ui.place(vec2(28.0 + m.x, ui.style.spacing.interact_size.y));
        let id = ui.next_auto_id();
        let accent = ui.style.visuals.selection.stroke.color;
        let item = ItemOut {
            id,
            kind: ItemKind::Radio,
            role: Role::RadioButton,
            rect,
            text: text.clone(),
            label: text,
            font,
            color,
            fill: accent,
            stroke: ui.style.visuals.widgets.inactive.bg_stroke.color,
            checked: self.selected,
            enabled: true,
            click: true,
            a11y: true,
            ..Default::default()
        };
        ui.emit(item, Sense::click())
    }
}

// ----- Text fields --------------------------------------------------------------------

/// The text a [`TextEdit`] edits.
pub trait TextBuffer {
    fn as_str(&self) -> &str;
    fn replace_with(&mut self, text: &str);
    fn is_mutable(&self) -> bool {
        true
    }
}

impl TextBuffer for String {
    fn as_str(&self) -> &str {
        self.as_str()
    }
    fn replace_with(&mut self, text: &str) {
        text.clone_into(self);
    }
}

impl TextBuffer for &str {
    fn as_str(&self) -> &str {
        self
    }
    fn replace_with(&mut self, _text: &str) {}
    fn is_mutable(&self) -> bool {
        false
    }
}

/// A text field.
pub struct TextEdit<'t> {
    text: &'t mut dyn TextBuffer,
    multiline: bool,
    hint: String,
    width: Option<f32>,
    rows: usize,
    password: bool,
    char_limit: usize,
    font: Option<FontId>,
    align: Option<Align2>,
    id: Option<Id>,
    id_salt: Option<Id>,
    interactive: bool,
    text_color: Option<Color32>,
}

impl std::fmt::Debug for TextEdit<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextEdit")
            .field("hint", &self.hint)
            .finish()
    }
}

/// The parts of a shown text field.
#[derive(Debug)]
pub struct TextEditOutput {
    pub response: TextEditInner,
    pub galley: std::sync::Arc<Galley>,
    pub galley_pos: Pos2,
    pub text_clip_rect: Rect,
    pub state: TextEditState,
}

/// The response of a text field.
#[derive(Debug)]
pub struct TextEditInner {
    pub response: Response,
}

impl std::ops::Deref for TextEditInner {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}

impl<'t> TextEdit<'t> {
    fn make(text: &'t mut dyn TextBuffer, multiline: bool) -> Self {
        TextEdit {
            text,
            multiline,
            hint: String::new(),
            width: None,
            rows: if multiline { 4 } else { 1 },
            password: false,
            char_limit: usize::MAX,
            font: None,
            align: None,
            id: None,
            id_salt: None,
            interactive: true,
            text_color: None,
        }
    }
    pub fn singleline(text: &'t mut dyn TextBuffer) -> Self {
        TextEdit::make(text, false)
    }
    pub fn multiline(text: &'t mut dyn TextBuffer) -> Self {
        TextEdit::make(text, true)
    }
    pub fn hint_text(mut self, h: impl Into<WidgetText>) -> Self {
        self.hint = h.into().text().to_owned();
        self
    }
    pub fn desired_width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn desired_rows(mut self, r: usize) -> Self {
        self.rows = r.max(1);
        self
    }
    pub fn password(mut self, p: bool) -> Self {
        self.password = p;
        self
    }
    pub fn char_limit(mut self, n: usize) -> Self {
        self.char_limit = n;
        self
    }
    pub fn font(mut self, f: impl Into<FontSelection>) -> Self {
        self.font = Some(f.into().0);
        self
    }
    pub fn code_editor(mut self) -> Self {
        self.font = Some(FontId::monospace(14.0));
        self
    }
    pub fn horizontal_align(mut self, a: Align) -> Self {
        self.align = Some(Align2([a, Align::Center]));
        self
    }
    pub fn align(mut self, a: Align2) -> Self {
        self.align = Some(a);
        self
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }
    pub fn id_salt(mut self, s: impl Hash) -> Self {
        self.id_salt = Some(Id::new(s));
        self
    }
    pub fn id_source(self, s: impl Hash) -> Self {
        self.id_salt(s)
    }
    pub fn interactive(mut self, i: bool) -> Self {
        self.interactive = i;
        self
    }
    pub fn text_color(mut self, c: Color32) -> Self {
        self.text_color = Some(c);
        self
    }
    pub fn frame(self, _f: bool) -> Self {
        self
    }
    pub fn margin(self, _m: impl Into<crate::geom::Margin>) -> Self {
        self
    }
    pub fn clip_text(self, _c: bool) -> Self {
        self
    }
    pub fn lock_focus(self, _l: bool) -> Self {
        self
    }
    pub fn return_key(self, _k: Option<crate::input::KeyboardShortcut>) -> Self {
        self
    }
    pub fn event_filter(self, _f: crate::input::EventFilter) -> Self {
        self
    }
    pub fn background_color(self, _c: Color32) -> Self {
        self
    }
    /// The remembered cursor state of field `id`.
    pub fn load_state(ctx: &crate::Context, id: Id) -> Option<TextEditState> {
        ctx.load_text_state(id)
    }
    pub fn store_state(ctx: &crate::Context, id: Id, state: TextEditState) {
        ctx.store_text_state(id, state);
    }

    pub fn show(self, ui: &mut Ui) -> TextEditOutput {
        let id = match (self.id, self.id_salt) {
            (Some(id), _) => id,
            (None, Some(s)) => ui.make_persistent_id(s),
            (None, None) => ui.next_auto_id(),
        };
        let mut changed = false;
        if let Some(new) = ui.ctx.take_edit(id)
            && self.interactive
            && ui.enabled
            && self.text.is_mutable()
        {
            let limited: String = new.chars().take(self.char_limit).collect();
            if limited != self.text.as_str() {
                self.text.replace_with(&limited);
                changed = true;
            }
        }
        // Text typed into the focused field that the UI code left alone.
        if self.interactive
            && ui.enabled
            && self.text.is_mutable()
            && ui.ctx.memory(|m| m.focused() == Some(id))
        {
            let typed = ui.ctx.input_mut(|i| {
                let mut t = String::new();
                i.events.retain(|e| match e {
                    crate::input::Event::Text(s) => {
                        t.push_str(s);
                        false
                    }
                    _ => true,
                });
                t
            });
            if !typed.is_empty() {
                let mut new = self.text.as_str().to_owned();
                new.push_str(&typed);
                let limited: String = new.chars().take(self.char_limit).collect();
                if limited != self.text.as_str() {
                    self.text.replace_with(&limited);
                    changed = true;
                }
            }
        }
        let font = self
            .font
            .clone()
            .unwrap_or_else(|| TextStyle::Body.resolve(&ui.style));
        let line = ui.ctx.measure("Ag", &font, false, None).y;
        let h = if self.multiline {
            #[allow(clippy::cast_precision_loss)]
            let rows = self.rows as f32;
            (line * rows + 12.0).max(ui.style.spacing.interact_size.y)
        } else {
            ui.style.spacing.interact_size.y.max(line + 8.0)
        };
        let avail = ui.available_width();
        let w = match self.width {
            Some(w) if w.is_finite() => w,
            Some(_) => avail,
            None => ui.style.spacing.text_edit_width.min(avail.max(40.0)),
        };
        let rect = ui.place(vec2(w.max(24.0), h));
        let text = self.text.as_str().to_owned();
        let (focus, serial, select, sync) = ui.ctx.with(|c| {
            c.mem.text_states.entry(id).or_default();
            c.mem.texts.insert(id, text.clone());
            (
                c.mem.focus,
                c.mem.focus_serial.get(&id).copied().unwrap_or(0),
                c.mem.select_serial.get(&id).copied().unwrap_or(0),
                c.mem.text_sync.get(&id).copied().unwrap_or(0),
            )
        });
        let color = self
            .text_color
            .unwrap_or_else(|| ui.style.visuals.text_color());
        let align = self.align.map_or(Align::Min, |a| a.x());
        let item = ItemOut {
            id,
            kind: if self.multiline {
                ItemKind::TextEdit
            } else {
                ItemKind::LineEdit
            },
            role: if self.multiline {
                Role::MultilineTextInput
            } else if self.password {
                Role::PasswordInput
            } else {
                Role::TextInput
            },
            rect,
            text: text.clone(),
            value: if self.password {
                "•".repeat(text.chars().count())
            } else {
                text.clone()
            },
            placeholder: self.hint.clone(),
            font: font.clone(),
            color,
            align,
            password: self.password,
            read_only: !self.interactive,
            enabled: true,
            focusable: self.interactive,
            a11y: true,
            focus_req: if focus == Some(id) { serial } else { 0 },
            select_req: select,
            sync_req: sync,
            ..Default::default()
        };
        // Enter finished editing: the field lets go of the focus now.
        ui.ctx.with(|c| {
            if c.mem.blur_after == Some(id) {
                c.mem.blur_after = None;
                if c.mem.focus == Some(id) {
                    c.mem.focus = None;
                    c.mem.blur_serial += 1;
                }
            }
        });
        let mut response = ui.emit(item, Sense::click());
        response.set_changed(changed);
        let size = ui.ctx.measure(&text, &font, false, None);
        let galley = std::sync::Arc::new(Galley::new(text, font, color, size));
        let galley_pos = pos2(rect.left() + 10.0, rect.center().y - size.y / 2.0);
        let state = ui.ctx.load_text_state(id).unwrap_or_default();
        TextEditOutput {
            response: TextEditInner { response },
            galley,
            galley_pos,
            text_clip_rect: rect.shrink2(vec2(10.0, 0.0)),
            state,
        }
    }
}

impl Widget for TextEdit<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response.response
    }
}

/// A font given by style or id.
#[derive(Debug, Clone)]
pub struct FontSelection(pub FontId);

impl From<FontId> for FontSelection {
    fn from(f: FontId) -> Self {
        FontSelection(f)
    }
}

impl From<TextStyle> for FontSelection {
    fn from(s: TextStyle) -> Self {
        FontSelection(match s {
            TextStyle::Monospace => FontId::monospace(14.0),
            TextStyle::Small => FontId::proportional(12.0),
            TextStyle::Heading => FontId::proportional(20.0),
            _ => FontId::proportional(14.0),
        })
    }
}

// ----- Others -------------------------------------------------------------------------

/// A thin line between groups of widgets.
#[derive(Debug, Clone, Copy, Default)]
pub struct Separator {
    spacing: Option<f32>,
    vertical: Option<bool>,
}

impl Separator {
    pub fn spacing(mut self, s: f32) -> Self {
        self.spacing = Some(s);
        self
    }
    pub fn horizontal(mut self) -> Self {
        self.vertical = Some(false);
        self
    }
    pub fn vertical(mut self) -> Self {
        self.vertical = Some(true);
        self
    }
}

impl Widget for Separator {
    fn ui(self, ui: &mut Ui) -> Response {
        let gap = self.spacing.unwrap_or(6.0);
        let vertical = self.vertical.unwrap_or(ui.layout.is_horizontal());
        let color = ui.style.visuals.widgets.noninteractive.bg_stroke.color;
        let (rect, resp) = if vertical {
            let h = ui.style.spacing.interact_size.y;
            ui.allocate_exact_size(vec2(gap, h), Sense::hover())
        } else {
            let w = ui.available_width();
            let w = if w.is_finite() { w } else { 0.0 };
            ui.allocate_exact_size(vec2(w, gap), Sense::hover())
        };
        let line = if vertical {
            Rect::from_min_size(pos2(rect.center().x, rect.top()), vec2(1.0, rect.height()))
        } else {
            Rect::from_min_size(pos2(rect.left(), rect.center().y), vec2(rect.width(), 1.0))
        };
        ui.painter().rect_filled(line, 0.0, color);
        resp
    }
}

/// A busy indicator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spinner {
    size: Option<f32>,
}

impl Spinner {
    pub fn new() -> Self {
        Spinner::default()
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = Some(s);
        self
    }
    pub fn color(self, _c: Color32) -> Self {
        self
    }
}

impl Widget for Spinner {
    fn ui(self, ui: &mut Ui) -> Response {
        let s = self.size.unwrap_or(20.0);
        let rect = ui.place(vec2(s, s));
        let id = ui.next_auto_id();
        ui.ctx
            .request_repaint_after(std::time::Duration::from_millis(250));
        let item = ItemOut {
            id,
            kind: ItemKind::Spinner,
            role: Role::ProgressIndicator,
            rect,
            enabled: true,
            ..Default::default()
        };
        ui.emit(item, Sense::hover())
    }
}

/// A progress bar.
#[derive(Debug, Clone)]
pub struct ProgressBar {
    progress: f32,
    width: Option<f32>,
}

impl ProgressBar {
    pub fn new(progress: f32) -> Self {
        ProgressBar {
            progress,
            width: None,
        }
    }
    pub fn desired_width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn text(self, _t: impl Into<WidgetText>) -> Self {
        self
    }
    pub fn show_percentage(self) -> Self {
        self
    }
}

impl Widget for ProgressBar {
    fn ui(self, ui: &mut Ui) -> Response {
        let w = self
            .width
            .unwrap_or_else(|| ui.available_width().min(240.0));
        let rect = ui.place(vec2(w, 8.0));
        let id = ui.next_auto_id();
        let item = ItemOut {
            id,
            kind: ItemKind::Progress,
            role: Role::ProgressIndicator,
            rect,
            number: self.progress.clamp(0.0, 1.0),
            enabled: true,
            ..Default::default()
        };
        ui.emit(item, Sense::hover())
    }
}

/// Numbers a [`Slider`] can edit.
pub trait Numeric: Copy + PartialEq {
    fn to_f32(self) -> f32;
    fn from_f32(v: f32) -> Self;
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_lossless
)]
mod numeric {
    use super::Numeric;
    impl Numeric for f32 {
        fn to_f32(self) -> f32 {
            self
        }
        fn from_f32(v: f32) -> Self {
            v
        }
    }
    impl Numeric for f64 {
        fn to_f32(self) -> f32 {
            self as f32
        }
        fn from_f32(v: f32) -> Self {
            v as f64
        }
    }
    impl Numeric for u32 {
        fn to_f32(self) -> f32 {
            self as f32
        }
        fn from_f32(v: f32) -> Self {
            v.round().max(0.0) as u32
        }
    }
    impl Numeric for i32 {
        fn to_f32(self) -> f32 {
            self as f32
        }
        fn from_f32(v: f32) -> Self {
            v.round() as i32
        }
    }
    impl Numeric for usize {
        fn to_f32(self) -> f32 {
            self as f32
        }
        fn from_f32(v: f32) -> Self {
            v.round().max(0.0) as usize
        }
    }
}

/// How a slider limits its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderClamping {
    Never,
    Edits,
    Always,
}

/// A slider for a number in a range.
#[derive(Debug)]
pub struct Slider<'a, N: Numeric> {
    value: &'a mut N,
    range: std::ops::RangeInclusive<N>,
    text: String,
}

impl<'a, N: Numeric> Slider<'a, N> {
    pub fn new(value: &'a mut N, range: std::ops::RangeInclusive<N>) -> Self {
        Slider {
            value,
            range,
            text: String::new(),
        }
    }
    pub fn suffix(self, _s: impl ToString) -> Self {
        self
    }
    pub fn clamping(self, _c: SliderClamping) -> Self {
        self
    }
    pub fn text(mut self, t: impl ToString) -> Self {
        self.text = t.to_string();
        self
    }
    pub fn step_by(self, _s: f64) -> Self {
        self
    }
}

impl<N: Numeric> Widget for Slider<'_, N> {
    fn ui(self, ui: &mut Ui) -> Response {
        let w = ui.style.spacing.slider_width;
        let rect = ui.place(vec2(w, ui.style.spacing.interact_size.y));
        let id = ui.next_auto_id();
        let (lo, hi) = (self.range.start().to_f32(), self.range.end().to_f32());
        let mut changed = false;
        if let Some(v) = ui.ctx.take_slider(id) {
            let nv = N::from_f32(v.clamp(lo, hi));
            if nv != *self.value {
                *self.value = nv;
                changed = true;
            }
        }
        // Arrow keys move a focused slider one step.
        if ui.ctx.memory(|m| m.focused() == Some(id)) {
            let (up, down) = ui.ctx.input_mut(|i| {
                (
                    i.consume_key(crate::input::Modifiers::NONE, crate::input::Key::ArrowRight)
                        || i.consume_key(crate::input::Modifiers::NONE, crate::input::Key::ArrowUp),
                    i.consume_key(crate::input::Modifiers::NONE, crate::input::Key::ArrowLeft)
                        || i.consume_key(
                            crate::input::Modifiers::NONE,
                            crate::input::Key::ArrowDown,
                        ),
                )
            });
            let step = if hi - lo > 10.0 {
                1.0
            } else {
                (hi - lo) / 100.0
            };
            let cur = self.value.to_f32();
            let nv = if up {
                cur + step
            } else if down {
                cur - step
            } else {
                cur
            };
            let nv = N::from_f32(nv.clamp(lo, hi));
            if nv != *self.value {
                *self.value = nv;
                changed = true;
            }
        }
        let item = ItemOut {
            id,
            kind: ItemKind::Slider,
            role: Role::Slider,
            rect,
            label: self.text,
            value: format!("{}", self.value.to_f32()),
            focusable: true,
            minimum: lo,
            maximum: hi,
            number: self.value.to_f32(),
            enabled: true,
            a11y: true,
            ..Default::default()
        };
        let mut r = ui.emit(item, Sense::drag());
        r.set_changed(changed);
        r
    }
}

/// A picture.
#[derive(Debug, Clone)]
pub struct Image {
    source: crate::image::ImageSource,
    max_size: Option<Vec2>,
    exact: Option<Vec2>,
    rotation: f32,
    sense: Sense,
}

impl Image {
    pub fn new(source: impl Into<crate::image::ImageSource>) -> Self {
        Image {
            source: source.into(),
            max_size: None,
            exact: None,
            rotation: 0.0,
            sense: Sense::hover(),
        }
    }
    pub fn from_texture(t: impl Into<crate::image::ImageSource>) -> Self {
        Image::new(t)
    }
    pub fn max_size(mut self, s: Vec2) -> Self {
        self.max_size = Some(s);
        self
    }
    pub fn max_width(mut self, w: f32) -> Self {
        self.max_size = Some(vec2(w, f32::INFINITY));
        self
    }
    pub fn fit_to_exact_size(mut self, s: Vec2) -> Self {
        self.exact = Some(s);
        self
    }
    /// Turn by `angle` radians (about the centre).
    pub fn rotate(mut self, angle: f32, _origin: Vec2) -> Self {
        self.rotation = angle;
        self
    }
    pub fn sense(mut self, s: Sense) -> Self {
        self.sense = s;
        self
    }
    pub fn maintain_aspect_ratio(self, _m: bool) -> Self {
        self
    }
    pub fn corner_radius(self, _r: impl Into<crate::geom::CornerRadius>) -> Self {
        self
    }
    pub fn bg_fill(self, _c: Color32) -> Self {
        self
    }
    pub fn shrink_to_fit(self) -> Self {
        self
    }
    fn size(&self) -> Vec2 {
        if let Some(e) = self.exact {
            return e;
        }
        let s = self.source.size;
        match self.max_size {
            Some(m) if s.x > 0.0 && s.y > 0.0 => {
                let f = (m.x / s.x).min(m.y / s.y).min(1.0);
                s * f
            }
            _ => s,
        }
    }
    /// Paint the picture into `rect` (no layout).
    pub fn paint_at(&self, ui: &Ui, rect: Rect) {
        if ui.invisible {
            return;
        }
        ui.ctx.add_shape(
            ui.layer.index,
            ShapeOut {
                kind: ShapeKind::Image,
                rect,
                clip: ui.clip,
                image: Some(self.source.texture),
                rotation: self.rotation.to_degrees(),
                ..Default::default()
            },
        );
    }
}

impl Widget for Image {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = self.size();
        let (rect, resp) = ui.allocate_exact_size(size, self.sense);
        self.paint_at(ui, rect);
        resp
    }
}

/// Slint's About widget (licence attribution, Royalty-free License §2).
#[derive(Debug, Clone, Copy)]
pub struct AboutSlint {
    size: Vec2,
}

impl Default for AboutSlint {
    fn default() -> Self {
        AboutSlint {
            size: vec2(320.0, 180.0),
        }
    }
}

impl AboutSlint {
    pub fn new() -> Self {
        AboutSlint::default()
    }
    pub fn size(mut self, s: Vec2) -> Self {
        self.size = s;
        self
    }
}

impl Widget for AboutSlint {
    fn ui(self, ui: &mut Ui) -> Response {
        let rect = ui.place(self.size);
        let id = ui.next_auto_id();
        let item = ItemOut {
            id,
            kind: ItemKind::AboutSlint,
            role: Role::Group,
            rect,
            label: "About Slint".to_owned(),
            enabled: true,
            a11y: true,
            ..Default::default()
        };
        ui.emit(item, Sense::hover())
    }
}
