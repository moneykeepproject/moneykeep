//! The shared context of a UI: memory between frames, the input of the current
//! frame, and the output being built (shapes and items per layer).

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::geom::{Pos2, Rect, Vec2, pos2, vec2};
use crate::input::{Event, Id, InputState, Key, Modifiers};
use crate::style::{Color32, CursorIcon, FontId, Stroke, Style, Theme, ThemePreference, Visuals};
use crate::text::TextEditState;

/// Drawing layers, bottom to top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Order {
    #[default]
    Background,
    Middle,
    Foreground,
    Tooltip,
    Debug,
}

impl Order {
    /// The window layer index (0 main, 1 floating areas, 2 modal dialogs, 3 menus and
    /// tooltips).
    pub(crate) fn layer(self) -> usize {
        match self {
            Order::Background => 0,
            Order::Middle => 1,
            Order::Foreground => 1,
            Order::Tooltip | Order::Debug => 3,
        }
    }
}

/// A layer by order and id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerId {
    pub order: Order,
    pub id: Id,
    pub(crate) index: usize,
}

impl LayerId {
    pub fn new(order: Order, id: Id) -> Self {
        LayerId {
            order,
            id,
            index: order.layer(),
        }
    }
    pub fn background() -> Self {
        LayerId::new(Order::Background, Id::new("background"))
    }
    pub(crate) fn modal(id: Id) -> Self {
        LayerId {
            order: Order::Foreground,
            id,
            index: 2,
        }
    }
    pub(crate) fn popup(id: Id) -> Self {
        LayerId {
            order: Order::Foreground,
            id,
            index: 3,
        }
    }
}

/// Accessibility roles (named after AccessKit's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Role {
    #[default]
    Unknown,
    Button,
    Link,
    Label,
    Image,
    Tab,
    TabList,
    CheckBox,
    RadioButton,
    ComboBox,
    MenuItem,
    MenuItemCheckBox,
    MenuItemRadio,
    TitleBar,
    Row,
    Cell,
    Table,
    List,
    ListItem,
    ListBoxOption,
    ProgressIndicator,
    TextInput,
    PasswordInput,
    MultilineTextInput,
    Slider,
    ScrollBar,
    SpinButton,
    Group,
    Heading,
    Window,
    Dialog,
    Separator,
    GenericContainer,
}

impl Role {
    /// The tag in an item's accessible id (tests read it back).
    pub fn tag(self) -> &'static str {
        match self {
            Role::Unknown => "Unknown",
            Role::Button => "Button",
            Role::Link => "Link",
            Role::Label => "Label",
            Role::Image => "Image",
            Role::Tab => "Tab",
            Role::TabList => "TabList",
            Role::CheckBox => "CheckBox",
            Role::RadioButton => "RadioButton",
            Role::ComboBox => "ComboBox",
            Role::MenuItem => "MenuItem",
            Role::MenuItemCheckBox => "MenuItemCheckBox",
            Role::MenuItemRadio => "MenuItemRadio",
            Role::TitleBar => "TitleBar",
            Role::Row => "Row",
            Role::Cell => "Cell",
            Role::Table => "Table",
            Role::List => "List",
            Role::ListItem => "ListItem",
            Role::ListBoxOption => "ListBoxOption",
            Role::ProgressIndicator => "ProgressIndicator",
            Role::TextInput => "TextInput",
            Role::PasswordInput => "PasswordInput",
            Role::ScrollBar => "ScrollBar",
            Role::MultilineTextInput => "MultilineTextInput",
            Role::Slider => "Slider",
            Role::SpinButton => "SpinButton",
            Role::Group => "Group",
            Role::Heading => "Heading",
            Role::Window => "Window",
            Role::Dialog => "Dialog",
            Role::Separator => "Separator",
            Role::GenericContainer => "GenericContainer",
        }
    }
    pub fn from_tag(tag: &str) -> Role {
        const ALL: [Role; 33] = [
            Role::Unknown,
            Role::Button,
            Role::Link,
            Role::Label,
            Role::Image,
            Role::Tab,
            Role::TabList,
            Role::CheckBox,
            Role::RadioButton,
            Role::ComboBox,
            Role::MenuItem,
            Role::MenuItemCheckBox,
            Role::MenuItemRadio,
            Role::TitleBar,
            Role::Row,
            Role::Cell,
            Role::Table,
            Role::List,
            Role::ListItem,
            Role::ListBoxOption,
            Role::ProgressIndicator,
            Role::TextInput,
            Role::PasswordInput,
            Role::ScrollBar,
            Role::MultilineTextInput,
            Role::Slider,
            Role::SpinButton,
            Role::Group,
            Role::Heading,
            Role::Window,
            Role::Dialog,
            Role::Separator,
            Role::GenericContainer,
        ];
        ALL.into_iter()
            .find(|r| r.tag() == tag)
            .unwrap_or(Role::Unknown)
    }
    /// The Slint accessible role used for an area with this role (see gui.slint).
    pub(crate) fn hit_role(self) -> i32 {
        match self {
            Role::Button | Role::Link | Role::MenuItem | Role::Row | Role::Cell => 1,
            Role::Image => 2,
            Role::Label | Role::Heading => 3,
            Role::Tab => 4,
            Role::CheckBox | Role::MenuItemCheckBox => 5,
            Role::ListItem | Role::ListBoxOption => 6,
            Role::TitleBar => 7,
            Role::ProgressIndicator => 8,
            Role::ComboBox => 9,
            Role::RadioButton | Role::MenuItemRadio => 10,
            Role::List | Role::TabList | Role::Table => 11,
            Role::ScrollBar => 2,
            Role::Group | Role::Window | Role::Dialog | Role::GenericContainer => 12,
            _ => 3,
        }
    }
}

/// egui-style widget type names (map onto roles).
pub type WidgetType = Role;

/// Accessibility information of a widget.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WidgetInfo {
    pub typ: Role,
    pub enabled: bool,
    pub label: Option<String>,
    pub selected: Option<bool>,
    pub value: Option<String>,
}

impl WidgetInfo {
    pub fn new(typ: Role) -> Self {
        WidgetInfo {
            typ,
            enabled: true,
            ..Default::default()
        }
    }
    pub fn labeled(typ: Role, enabled: bool, label: impl ToString) -> Self {
        WidgetInfo {
            typ,
            enabled,
            label: Some(label.to_string()),
            ..Default::default()
        }
    }
    pub fn selected(typ: Role, enabled: bool, selected: bool, label: impl ToString) -> Self {
        WidgetInfo {
            typ,
            enabled,
            label: Some(label.to_string()),
            selected: Some(selected),
            value: None,
        }
    }
}

/// How a widget responds to the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sense {
    pub click: bool,
    pub drag: bool,
    pub focusable: bool,
}

impl Sense {
    pub fn hover() -> Self {
        Sense::default()
    }
    pub fn click() -> Self {
        Sense {
            click: true,
            ..Default::default()
        }
    }
    pub fn drag() -> Self {
        Sense {
            drag: true,
            ..Default::default()
        }
    }
    pub fn click_and_drag() -> Self {
        Sense {
            click: true,
            drag: true,
            focusable: false,
        }
    }
    pub fn focusable_noninteractive() -> Self {
        Sense {
            focusable: true,
            ..Default::default()
        }
    }
    pub fn union(self, o: Sense) -> Self {
        Sense {
            click: self.click || o.click,
            drag: self.drag || o.drag,
            focusable: self.focusable || o.focusable,
        }
    }
}

impl std::ops::BitOr for Sense {
    type Output = Sense;
    fn bitor(self, o: Sense) -> Sense {
        self.union(o)
    }
}

/// What an item is drawn as (matches the `kind` numbers in gui.slint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ItemKind {
    #[default]
    None,
    Label,
    Button,
    Filled,
    LineEdit,
    TextEdit,
    Checkbox,
    Radio,
    Link,
    Hit,
    Spinner,
    Progress,
    Slider,
    Combo,
    AboutSlint,
}

/// One widget in the frame output.
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemOut {
    pub id: Id,
    pub kind: ItemKind,
    pub role: Role,
    pub rect: Rect,
    pub clip: Rect,
    pub text: String,
    pub label: String,
    pub value: String,
    pub description: String,
    pub placeholder: String,
    pub font: FontId,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub color: Color32,
    pub fill: Color32,
    pub hover_fill: Color32,
    pub stroke: Color32,
    pub radius: f32,
    pub align: crate::geom::Align,
    pub wrap: bool,
    pub enabled: bool,
    pub checked: bool,
    pub selected: bool,
    pub password: bool,
    pub read_only: bool,
    pub click: bool,
    pub drag: bool,
    pub hover: bool,
    pub wheel: bool,
    pub minimum: f32,
    pub maximum: f32,
    pub number: f32,
    pub image: Option<u64>,
    /// Shown to assistive technology (labels used to name another widget are not).
    pub a11y: bool,
    /// Takes keyboard focus (text fields), in tab order.
    pub focusable: bool,
    pub tooltip: Option<String>,
    pub focus_req: i32,
    pub select_req: i32,
    pub sync_req: i32,
    /// Has an on/off state (toggle buttons, tabs, selectable list entries).
    pub checkable: bool,
    /// A menu or list it opens is showing.
    pub expanded: bool,
    /// Opens a menu.
    pub has_popup: bool,
}

impl ItemOut {
    pub(crate) fn is_hit(&self) -> bool {
        self.kind == ItemKind::Hit
    }
}

/// What a shape is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ShapeKind {
    #[default]
    None,
    Rect,
    Path,
    Text,
    Image,
}

/// One painted shape in the frame output.
#[derive(Debug, Clone, Default)]
pub(crate) struct ShapeOut {
    pub kind: ShapeKind,
    pub rect: Rect,
    pub clip: Rect,
    pub fill: Color32,
    pub stroke: Stroke,
    pub radius: f32,
    pub commands: String,
    pub text: String,
    pub font: FontId,
    pub bold: bool,
    pub italic: bool,
    pub image: Option<u64>,
    pub rotation: f32,
    pub wrap: bool,
    /// Cut short (the window elides it itself; tests read it).
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    pub elided: bool,
    pub align: crate::geom::Align,
}

/// The output of one layer.
#[derive(Debug, Clone, Default)]
pub(crate) struct LayerOut {
    pub shapes: Vec<ShapeOut>,
    pub items: Vec<ItemOut>,
}

/// The output of one frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct FrameOut {
    pub layers: [LayerOut; 4],
    pub cursor: CursorIcon,
}

/// A type-keyed store of values by id (egui-style "temp data").
#[derive(Default)]
pub struct IdTypeMap {
    map: HashMap<(Id, TypeId), Box<dyn Any>>,
}

impl std::fmt::Debug for IdTypeMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "IdTypeMap({} entries)", self.map.len())
    }
}

impl IdTypeMap {
    pub fn insert_temp<T: 'static + Clone>(&mut self, id: Id, value: T) {
        self.map.insert((id, TypeId::of::<T>()), Box::new(value));
    }
    pub fn insert_persisted<T: 'static + Clone>(&mut self, id: Id, value: T) {
        self.insert_temp(id, value);
    }
    pub fn get_temp<T: 'static + Clone>(&self, id: Id) -> Option<T> {
        self.map
            .get(&(id, TypeId::of::<T>()))
            .and_then(|b| b.downcast_ref::<T>())
            .cloned()
    }
    pub fn get_persisted<T: 'static + Clone>(&self, id: Id) -> Option<T> {
        self.get_temp(id)
    }
    pub fn remove_temp<T: 'static + Clone>(&mut self, id: Id) -> Option<T> {
        self.map
            .remove(&(id, TypeId::of::<T>()))
            .and_then(|b| b.downcast::<T>().ok())
            .map(|b| *b)
    }
    pub fn remove<T: 'static>(&mut self, id: Id) {
        self.map.remove(&(id, TypeId::of::<T>()));
    }
    pub fn clear(&mut self) {
        self.map.clear();
    }
}

/// State kept between frames.
#[derive(Debug, Default)]
pub struct Memory {
    pub data: IdTypeMap,
    pub(crate) focus: Option<Id>,
    pub(crate) focus_at_start: Option<Id>,
    pub(crate) focus_serial: HashMap<Id, i32>,
    pub(crate) select_serial: HashMap<Id, i32>,
    pub(crate) serial: i32,
    pub(crate) popup: Option<Id>,
    pub(crate) text_states: HashMap<Id, TextEditState>,
    pub(crate) sizes: HashMap<Id, Vec2>,
    pub(crate) rects: HashMap<Id, Rect>,
    pub(crate) floats: HashMap<Id, f32>,
    pub(crate) offsets: HashMap<Id, Vec2>,
    pub(crate) grids: HashMap<Id, Vec<f32>>,
    pub(crate) grid_rows: HashMap<Id, Vec<f32>>,
    pub(crate) open: HashMap<Id, bool>,
    pub(crate) blur_serial: i32,
    pub(crate) tab_order: Vec<Id>,
    /// Rectangles of the focusable widgets (arrow keys move between them).
    pub(crate) focus_rects: Vec<(Id, Rect, bool)>,
    /// A text field that finished editing (Enter) in this frame: it keeps the
    /// focus until it is laid out, then lets go (code before it still sees it
    /// focused, as the field itself handles Enter).
    pub(crate) blur_after: Option<Id>,
    /// The text each field showed last frame (typing at its end becomes text
    /// input the UI code sees first).
    pub(crate) texts: HashMap<Id, String>,
    /// Bumped to make the window show a field's text again.
    pub(crate) text_sync: HashMap<Id, i32>,
}

impl Memory {
    pub fn focused(&self) -> Option<Id> {
        self.focus
    }
    pub fn has_focus(&self, id: Id) -> bool {
        self.focus == Some(id)
    }
    /// Give keyboard focus to `id` (a text field takes it on the next frame).
    pub fn request_focus(&mut self, id: Id) {
        self.focus = Some(id);
        self.serial += 1;
        self.focus_serial.insert(id, self.serial);
    }
    pub fn surrender_focus(&mut self, id: Id) {
        if self.focus == Some(id) {
            self.focus = None;
            self.blur_serial += 1;
        }
    }
    /// Drop keyboard focus from whatever has it.
    pub fn stop_text_input(&mut self) {
        if self.focus.take().is_some() {
            self.blur_serial += 1;
        }
    }
    pub fn set_focus_lock_filter(&mut self, _id: Id, _f: crate::input::EventFilter) {}
    pub fn is_popup_open(&self, id: Id) -> bool {
        self.popup == Some(id)
    }
    pub fn any_popup_open(&self) -> bool {
        self.popup.is_some()
    }
    pub fn open_popup(&mut self, id: Id) {
        self.popup = Some(id);
    }
    pub fn close_popup(&mut self) {
        self.popup = None;
    }
    pub fn toggle_popup(&mut self, id: Id) {
        if self.popup == Some(id) {
            self.popup = None;
        } else {
            self.popup = Some(id);
        }
    }
    pub(crate) fn select_all(&mut self, id: Id) {
        self.serial += 1;
        self.select_serial.insert(id, self.serial);
    }
}

/// What the window knows about an item it shows: its widget, where it is, whether
/// it takes clicks, its layer and its paint order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HandleInfo {
    pub id: Id,
    pub rect: Rect,
    pub click: bool,
    pub layer: usize,
    pub order: usize,
}

/// A raw event from the window, by item handle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RawEvent {
    Act {
        handle: i32,
        what: i32,
        a: f32,
        b: f32,
    },
    Edited {
        handle: i32,
        text: String,
    },
    Key {
        text: String,
        modifiers: Modifiers,
        pressed: bool,
    },
    Dropped(crate::input::DroppedFile),
    /// Tests and the shell ask for focus on a widget.
    Focus(Id),
    /// The pointer moved to a window position (logical pixels), or left (`None`).
    Pointer(Option<Pos2>),
}

/// Events for widgets in the current frame, resolved to ids.
#[derive(Debug, Default)]
pub(crate) struct WidgetEvents {
    pub clicked: HashSet<Id>,
    pub secondary: HashSet<Id>,
    pub double: HashSet<Id>,
    pub toggled: HashMap<Id, bool>,
    pub edits: HashMap<Id, String>,
    pub accepted: HashSet<Id>,
    pub drag_start: HashMap<Id, Pos2>,
    pub drag_end: HashSet<Id>,
    pub wheel: HashMap<Id, Vec2>,
    pub slider: HashMap<Id, f32>,
    pub any_press: bool,
}

/// A texture registered with the context.
#[derive(Debug, Clone)]
pub(crate) struct TextureData {
    pub size: [usize; 2],
    pub rgba: Arc<Vec<u8>>,
}

type Measure = Box<dyn FnMut(&str, f32, bool, bool, Option<f32>) -> Vec2>;

pub(crate) struct Inner {
    pub frame: u64,
    pub light: Arc<Style>,
    pub dark: Arc<Style>,
    pub theme: ThemePreference,
    pub system_dark: bool,
    pub zoom: f32,
    pub screen: Rect,
    pub input: InputState,
    pub pending: Vec<RawEvent>,
    pub mem: Memory,
    pub out: FrameOut,
    /// Handle → widget id, from the frame last shown.
    pub handles: HashMap<i32, HandleInfo>,
    /// Handles that changed widget in the frame last shown (a focus loss reported
    /// for them belongs to the widget that left).
    pub rebound: HashSet<i32>,
    pub events: WidgetEvents,
    pub hovered: HashSet<Id>,
    /// When the pointer came to rest on a widget (no click since): tooltips show
    /// after half a second.
    pub hover_since: HashMap<Id, f64>,
    pub drag: Option<(Id, Pos2, Pos2)>,
    pub measure: Option<Measure>,
    pub measure_cache: HashMap<(String, u32, bool, bool, u32), Vec2>,
    pub textures: HashMap<u64, TextureData>,
    pub next_texture: u64,
    pub descriptions: HashMap<Id, String>,
    pub repaint_after: Option<f64>,
    pub repaint: bool,
    pub copied: Vec<String>,
    pub ui_font: Option<String>,
    pub mono_font: Option<String>,
    pub clock: Option<Box<dyn Fn() -> f64>>,
    pub discard: bool,
    pub title: Option<String>,
    pub close_requested: bool,
    pub popup_seen: bool,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner").field("frame", &self.frame).finish()
    }
}

/// The context shared by every [`crate::Ui`] of a window. Cheap to clone.
#[derive(Clone)]
pub struct Context(pub(crate) Rc<RefCell<Inner>>);

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Context")
    }
}

impl Default for Context {
    fn default() -> Self {
        Context::new()
    }
}

/// Context options (egui-style; only what MoneyKeep sets).
#[derive(Debug, Default, Clone)]
pub struct Options {
    pub zoom_with_keyboard: bool,
}

/// Accessibility details added to a widget after it was laid out.
#[derive(Debug, Default)]
pub struct A11yNode {
    description: Option<String>,
    selected: Option<bool>,
    expanded: Option<bool>,
    has_popup: bool,
}

impl A11yNode {
    pub fn set_description(&mut self, d: impl Into<String>) {
        self.description = Some(d.into());
    }
    pub fn clear_description(&mut self) {
        self.description = Some(String::new());
    }
    pub fn set_selected(&mut self, s: bool) {
        self.selected = Some(s);
    }
    pub fn set_expanded(&mut self, e: bool) {
        self.expanded = Some(e);
    }
    pub fn set_read_only(&mut self) {}
    pub fn set_live(&mut self, _live: crate::accesskit::Live) {}
    pub fn set_has_popup(&mut self, _p: crate::accesskit::HasPopup) {
        self.has_popup = true;
    }
}

impl Context {
    pub fn new() -> Self {
        let mut light = Style::with_visuals(Visuals::light());
        light.spacing = crate::style::Spacing::default();
        let dark = Style::with_visuals(Visuals::dark());
        Context(Rc::new(RefCell::new(Inner {
            frame: 0,
            light: Arc::new(light),
            dark: Arc::new(dark),
            theme: ThemePreference::System,
            system_dark: false,
            zoom: 1.0,
            screen: Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0)),
            input: InputState::default(),
            pending: Vec::new(),
            mem: Memory::default(),
            out: FrameOut::default(),
            handles: HashMap::new(),
            rebound: HashSet::new(),
            events: WidgetEvents::default(),
            hovered: HashSet::new(),
            hover_since: HashMap::new(),
            drag: None,
            measure: None,
            measure_cache: HashMap::new(),
            textures: HashMap::new(),
            next_texture: 1,
            descriptions: HashMap::new(),
            repaint_after: None,
            repaint: false,
            copied: Vec::new(),
            ui_font: None,
            mono_font: None,
            clock: None,
            discard: false,
            title: None,
            close_requested: false,
            popup_seen: false,
        })))
    }

    pub(crate) fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }

    // ----- style -------------------------------------------------------------------

    pub fn dark_mode(&self) -> bool {
        self.with(|c| match c.theme {
            ThemePreference::System => c.system_dark,
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        })
    }
    /// The style in use (light or dark).
    pub fn style(&self) -> Arc<Style> {
        let dark = self.dark_mode();
        self.with(|c| {
            if dark {
                c.dark.clone()
            } else {
                c.light.clone()
            }
        })
    }
    pub fn global_style(&self) -> Arc<Style> {
        self.style()
    }
    pub fn style_of(&self, theme: Theme) -> Arc<Style> {
        self.with(|c| match theme {
            Theme::Light => c.light.clone(),
            Theme::Dark => c.dark.clone(),
        })
    }
    pub fn style_mut_of(&self, theme: Theme, f: impl FnOnce(&mut Style)) {
        self.with(|c| {
            let s = match theme {
                Theme::Light => &mut c.light,
                Theme::Dark => &mut c.dark,
            };
            f(Arc::make_mut(s));
        });
    }
    pub fn style_mut(&self, f: impl FnOnce(&mut Style)) {
        let theme = if self.dark_mode() {
            Theme::Dark
        } else {
            Theme::Light
        };
        self.style_mut_of(theme, f);
    }
    pub fn set_style(&self, style: impl Into<Arc<Style>>) {
        let s = style.into();
        let dark = self.dark_mode();
        self.with(|c| {
            if dark {
                c.dark = s;
            } else {
                c.light = s;
            }
        });
    }
    pub fn set_visuals(&self, v: Visuals) {
        self.style_mut(|s| s.visuals = v);
    }
    pub fn set_theme(&self, t: impl Into<ThemePreference>) {
        let t = t.into();
        self.with(|c| c.theme = t);
    }
    pub fn theme_preference(&self) -> ThemePreference {
        self.with(|c| c.theme)
    }
    /// Whether the system theme is dark (the window reports it).
    pub fn set_system_dark(&self, dark: bool) {
        self.with(|c| c.system_dark = dark);
    }
    pub fn theme(&self) -> Theme {
        if self.dark_mode() {
            Theme::Dark
        } else {
            Theme::Light
        }
    }
    pub fn zoom_factor(&self) -> f32 {
        self.with(|c| c.zoom)
    }
    pub fn set_zoom_factor(&self, z: f32) {
        let z = z.clamp(0.5, 4.0);
        self.with(|c| {
            if (c.zoom - z).abs() > f32::EPSILON {
                c.zoom = z;
                c.measure_cache.clear();
                c.repaint = true;
            }
        });
    }
    pub fn pixels_per_point(&self) -> f32 {
        self.zoom_factor()
    }
    /// Interface and number font families (`None` = the defaults).
    pub fn set_font_families(&self, ui: Option<String>, mono: Option<String>) {
        self.with(|c| {
            if c.ui_font != ui || c.mono_font != mono {
                c.ui_font = ui;
                c.mono_font = mono;
                c.measure_cache.clear();
                c.repaint = true;
            }
        });
    }
    pub fn font_families(&self) -> (Option<String>, Option<String>) {
        self.with(|c| (c.ui_font.clone(), c.mono_font.clone()))
    }

    // ----- input -------------------------------------------------------------------

    pub fn input<R>(&self, f: impl FnOnce(&InputState) -> R) -> R {
        self.with(|c| f(&c.input))
    }
    pub fn input_mut<R>(&self, f: impl FnOnce(&mut InputState) -> R) -> R {
        self.with(|c| f(&mut c.input))
    }
    pub fn screen_rect(&self) -> Rect {
        self.with(|c| c.screen)
    }
    pub fn content_rect(&self) -> Rect {
        self.screen_rect()
    }
    pub fn available_rect(&self) -> Rect {
        self.screen_rect()
    }
    pub fn pointer_interact_pos(&self) -> Option<Pos2> {
        self.with(|c| c.input.pointer.pos)
    }
    pub fn pointer_hover_pos(&self) -> Option<Pos2> {
        self.pointer_interact_pos()
    }
    pub fn pointer_latest_pos(&self) -> Option<Pos2> {
        self.pointer_interact_pos()
    }

    // ----- memory ------------------------------------------------------------------

    pub fn memory<R>(&self, f: impl FnOnce(&Memory) -> R) -> R {
        self.with(|c| f(&c.mem))
    }
    pub fn memory_mut<R>(&self, f: impl FnOnce(&mut Memory) -> R) -> R {
        self.with(|c| f(&mut c.mem))
    }
    pub fn data<R>(&self, f: impl FnOnce(&IdTypeMap) -> R) -> R {
        self.with(|c| f(&c.mem.data))
    }
    pub fn data_mut<R>(&self, f: impl FnOnce(&mut IdTypeMap) -> R) -> R {
        self.with(|c| f(&mut c.mem.data))
    }
    /// Whether a text field has keyboard focus.
    pub fn text_edit_focused(&self) -> bool {
        self.with(|c| {
            c.mem
                .focus
                .is_some_and(|f| c.mem.text_states.contains_key(&f))
        })
    }
    pub(crate) fn load_text_state(&self, id: Id) -> Option<TextEditState> {
        self.with(|c| c.mem.text_states.get(&id).cloned())
    }
    pub(crate) fn store_text_state(&self, id: Id, state: TextEditState) {
        self.with(|c| {
            let all = state
                .cursor
                .range
                .is_some_and(|r| r.secondary.index == 0 && r.primary.index > 0);
            if state.cursor.changed && all {
                c.mem.select_all(id);
            }
            let mut s = state;
            s.cursor.changed = false;
            c.mem.text_states.insert(id, s);
        });
    }
    /// Whether the text of field `id` is all selected (typing replaces it).
    pub fn is_all_selected(&self, id: Id) -> bool {
        self.with(|c| {
            c.mem
                .text_states
                .get(&id)
                .and_then(|s| s.cursor.range)
                .is_some_and(|r| r.secondary.index == 0 && r.primary.index > 0)
        })
    }

    // ----- output ------------------------------------------------------------------

    pub fn request_repaint(&self) {
        self.with(|c| c.repaint = true);
    }
    pub fn request_repaint_after(&self, d: std::time::Duration) {
        self.with(|c| {
            let at = c.input.time + d.as_secs_f64();
            c.repaint_after = Some(c.repaint_after.map_or(at, |t| t.min(at)));
        });
    }
    pub fn request_repaint_after_secs(&self, s: f32) {
        self.request_repaint_after(std::time::Duration::from_secs_f32(s.max(0.0)));
    }
    /// Lay out once more before showing (sizes changed).
    pub fn request_discard(&self, _reason: impl Into<String>) {
        self.with(|c| c.discard = true);
    }
    pub fn copy_text(&self, text: String) {
        self.with(|c| c.copied.push(text));
    }
    /// Text copied since the last call (the shell puts it on the clipboard).
    pub fn take_copied(&self) -> Vec<String> {
        self.with(|c| std::mem::take(&mut c.copied))
    }
    pub fn set_cursor_icon(&self, icon: CursorIcon) {
        self.with(|c| c.out.cursor = icon);
    }
    /// Add accessibility details to widget `id`.
    pub fn accesskit_node_builder(&self, id: Id, f: impl FnOnce(&mut A11yNode)) {
        let mut node = A11yNode::default();
        f(&mut node);
        if node.selected.is_some() || node.expanded.is_some() || node.has_popup {
            self.with(|c| {
                for layer in &mut c.out.layers {
                    if let Some(it) = layer.items.iter_mut().rev().find(|i| i.id == id) {
                        if let Some(sel) = node.selected {
                            it.selected = sel;
                            it.checkable = true;
                        }
                        if let Some(e) = node.expanded {
                            it.expanded = e;
                        }
                        it.has_popup |= node.has_popup;
                    }
                }
            });
        }
        if let Some(d) = node.description {
            self.with(|c| {
                c.descriptions.insert(id, d.clone());
                for layer in &mut c.out.layers {
                    if let Some(it) = layer.items.iter_mut().rev().find(|i| i.id == id) {
                        it.description = d.clone();
                    }
                }
            });
        }
    }
    pub fn options_mut<R>(&self, f: impl FnOnce(&mut Options) -> R) -> R {
        let mut o = Options::default();
        f(&mut o)
    }
    /// 1 when `on`, 0 when off (no animation).
    pub fn animate_bool_with_time(&self, _id: Id, on: bool, _secs: f32) -> f32 {
        if on { 1.0 } else { 0.0 }
    }
    pub fn animate_bool(&self, id: Id, on: bool) -> f32 {
        self.animate_bool_with_time(id, on, 0.0)
    }
    /// The response of widget `id` in this frame, if it was laid out.
    pub fn read_response(&self, id: Id) -> Option<crate::Response> {
        let found = self.with(|c| {
            c.out.layers.iter().enumerate().find_map(|(li, l)| {
                l.items
                    .iter()
                    .find(|i| i.id == id)
                    .map(|i| (li, i.rect, i.clip, i.enabled))
            })
        });
        found.map(|(li, rect, clip, enabled)| {
            let mut layer = LayerId::background();
            layer.index = li;
            crate::Response::new(self, layer, id, rect, clip, Sense::hover(), enabled, None)
        })
    }
    /// Whether the tooltip of `id` is due: the pointer has rested on it for half a
    /// second since it came (and nothing was clicked). Asks for a frame when the
    /// time comes.
    pub(crate) fn tooltip_due(&self, id: Id) -> bool {
        self.with(|c| match c.hover_since.get(&id).copied() {
            Some(since) => {
                let wait = since + 0.5 - c.input.time;
                if wait <= 0.0 {
                    true
                } else {
                    let at = c.input.time + wait;
                    c.repaint_after = Some(c.repaint_after.map_or(at, |t| t.min(at)));
                    false
                }
            }
            None => false,
        })
    }

    /// Widgets under the pointer (debugging aid).
    pub fn with_hovered(&self) -> Vec<Id> {
        self.with(|c| c.hovered.iter().copied().collect())
    }
    pub fn frame_nr(&self) -> u64 {
        self.with(|c| c.frame)
    }
    pub fn set_title(&self, title: impl Into<String>) {
        let t = title.into();
        self.with(|c| c.title = Some(t));
    }
    /// The window title asked for, if any.
    pub fn title(&self) -> Option<String> {
        self.with(|c| c.title.clone())
    }
    pub fn request_close(&self) {
        self.with(|c| c.close_requested = true);
    }
    pub fn take_close_request(&self) -> bool {
        self.with(|c| std::mem::take(&mut c.close_requested))
    }
    /// When the next frame should run on its own, in seconds of [`InputState::time`].
    pub fn repaint_at(&self) -> Option<f64> {
        self.with(|c| c.repaint_after)
    }

    // ----- textures ----------------------------------------------------------------

    pub fn load_texture(
        &self,
        _name: impl Into<String>,
        image: impl Into<crate::image::ColorImage>,
        _options: crate::image::TextureOptions,
    ) -> crate::image::TextureHandle {
        let image = image.into();
        self.with(|c| {
            let id = c.next_texture;
            c.next_texture += 1;
            c.textures.insert(
                id,
                TextureData {
                    size: image.size,
                    rgba: Arc::new(image.rgba),
                },
            );
            crate::image::TextureHandle {
                ctx: self.clone(),
                id,
                size: image.size,
            }
        })
    }
    pub(crate) fn texture(&self, id: u64) -> Option<TextureData> {
        self.with(|c| c.textures.get(&id).cloned())
    }
    pub(crate) fn set_texture(&self, id: u64, image: crate::image::ColorImage) {
        self.with(|c| {
            c.textures.insert(
                id,
                TextureData {
                    size: image.size,
                    rgba: Arc::new(image.rgba),
                },
            );
        });
    }

    // ----- text measurement --------------------------------------------------------

    /// Install the text measurer (the window measures with its fonts).
    pub(crate) fn set_measurer(&self, m: Measure) {
        self.with(|c| {
            c.measure = Some(m);
            c.measure_cache.clear();
        });
    }

    /// Size of `text` in points, one line, or wrapped at `wrap` points.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn measure(&self, text: &str, font: &FontId, bold: bool, wrap: Option<f32>) -> Vec2 {
        let mono = font.is_mono();
        let key = (
            text.to_owned(),
            (font.size * 100.0) as u32,
            mono,
            bold,
            wrap.map_or(0, |w| (w * 10.0).max(1.0) as u32),
        );
        if let Some(v) = self.with(|c| c.measure_cache.get(&key).copied()) {
            return v;
        }
        let zoom = self.zoom_factor();
        let mut m = self.with(|c| c.measure.take());
        let size = match m.as_mut() {
            Some(f) => {
                let px = f(text, font.size * zoom, mono, bold, wrap.map(|w| w * zoom));
                px / zoom
            }
            None => estimate(text, font.size, mono, bold, wrap),
        };
        self.with(|c| {
            if c.measure.is_none() {
                c.measure = m;
            }
            c.measure_cache.insert(key, size);
        });
        size
    }

    pub fn fonts<R>(&self, f: impl FnOnce(&crate::ui::Fonts) -> R) -> R {
        f(&crate::ui::Fonts::new(self.clone()))
    }
    pub fn fonts_mut<R>(&self, f: impl FnOnce(&mut crate::ui::Fonts) -> R) -> R {
        f(&mut crate::ui::Fonts::new(self.clone()))
    }

    /// Lay out text on one line (egui-style "galley").
    pub fn layout_no_wrap(
        &self,
        text: String,
        font: FontId,
        color: Color32,
    ) -> Arc<crate::text::Galley> {
        let size = self.measure(&text, &font, false, None);
        Arc::new(crate::text::Galley::new(text, font, color, size))
    }

    // ----- frame lifecycle (used by the window host and tests) ---------------------

    pub(crate) fn push_raw(&self, e: RawEvent) {
        self.with(|c| c.pending.push(e));
    }

    /// Queue a file dropped onto the window for the next frame.
    pub fn drop_file(&self, f: crate::input::DroppedFile) {
        self.push_raw(RawEvent::Dropped(f));
    }

    /// The pointer moved to `pos` (window logical pixels) or left the window.
    pub fn pointer_moved(&self, pos: Option<Pos2>) {
        self.push_raw(RawEvent::Pointer(pos));
    }

    /// Give keyboard focus to widget `id` on the next frame.
    pub fn focus_widget(&self, id: Id) {
        self.push_raw(RawEvent::Focus(id));
    }

    /// Use `f` as the clock (seconds); tests use a fixed clock.
    pub fn set_clock(&self, f: impl Fn() -> f64 + 'static) {
        self.with(|c| c.clock = Some(Box::new(f)));
    }

    /// Start a frame: resolve the window's events into input and widget events.
    pub(crate) fn begin_frame(&self, screen_px: Vec2) {
        self.with(|c| {
            c.frame += 1;
            c.discard = false;
            c.repaint = false;
            c.repaint_after = None;
            let zoom = c.zoom;
            c.screen = Rect::from_min_size(Pos2::ZERO, screen_px / zoom);
            c.input.screen_rect = c.screen;
            let now = c.clock.as_ref().map_or(c.input.time, |f| f());
            c.input.stable_dt = (now - c.input.time).clamp(0.0, 1.0) as f32;
            c.input.time = now;
            c.input.events.clear();
            c.input.raw.dropped_files.clear();
            c.input.pointer.pressed = false;
            c.input.pointer.delta = Vec2::ZERO;
            c.events = WidgetEvents::default();
            c.descriptions.clear();
            c.mem.focus_at_start = c.mem.focus;
            let pending = std::mem::take(&mut c.pending);
            // Input changes state: show the result in another frame.
            c.repaint = !pending.is_empty();
            for e in pending {
                resolve(c, e);
            }
            c.out = FrameOut::default();
            c.popup_seen = false;
        });
    }

    /// End a frame: hand back the output.
    pub(crate) fn end_frame(&self) -> FrameOut {
        self.with(|c| {
            if !c.popup_seen && c.mem.popup.is_some() {
                // The widget that owned the open popup is gone.
                c.mem.popup = None;
            }
            if let Some(id) = c.mem.blur_after.take()
                && c.mem.focus == Some(id)
            {
                c.mem.focus = None;
                c.mem.blur_serial += 1;
            }
            c.mem.focus_rects = c
                .out
                .layers
                .iter()
                .flat_map(|l| l.items.iter())
                .filter(|i| i.focusable && i.enabled)
                .map(|i| {
                    (
                        i.id,
                        i.rect.intersect(i.clip),
                        c.mem.text_states.contains_key(&i.id),
                    )
                })
                .collect();
            // Arrow keys nobody used move the focus between buttons and tiles by
            // position.
            let arrow = c.input.events.iter().find_map(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none()
                    && matches!(
                        key,
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                    ) =>
                {
                    Some(*key)
                }
                _ => None,
            });
            if let Some(key) = arrow
                && let Some(f) = c.mem.focus
                && !c.mem.text_states.contains_key(&f)
                && let Some(from) = c.mem.focus_rects.iter().find(|r| r.0 == f).map(|r| r.1)
            {
                let fc = from.center();
                let best = c
                    .mem
                    .focus_rects
                    .iter()
                    .filter(|(id, r, text)| *id != f && !*text && r.is_positive())
                    .filter_map(|(id, r, _)| {
                        let d = r.center() - fc;
                        let (along, across) = match key {
                            Key::ArrowRight => (d.x, d.y),
                            Key::ArrowLeft => (-d.x, d.y),
                            Key::ArrowDown => (d.y, d.x),
                            _ => (-d.y, d.x),
                        };
                        (along > 1.0).then(|| (*id, along + across.abs() * 3.0))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((id, _)) = best {
                    c.mem.request_focus(id);
                    c.repaint = true;
                }
            }
            // Tab order: text fields and focusable items in output order.
            c.mem.tab_order = c
                .out
                .layers
                .iter()
                .flat_map(|l| l.items.iter())
                .filter(|i| i.focusable && i.enabled)
                .map(|i| i.id)
                .collect();
            std::mem::take(&mut c.out)
        })
    }

    pub(crate) fn wants_another_frame(&self) -> bool {
        self.with(|c| c.discard || c.repaint || !c.pending.is_empty())
    }

    pub(crate) fn set_handles(&self, h: HashMap<i32, HandleInfo>) {
        self.with(|c| c.handles = h);
    }

    // ----- widget events -----------------------------------------------------------

    pub(crate) fn clicked(&self, id: Id) -> bool {
        self.with(|c| c.events.clicked.contains(&id))
    }
    pub(crate) fn hovered(&self, id: Id) -> bool {
        self.with(|c| c.hovered.contains(&id))
    }
    pub(crate) fn take_edit(&self, id: Id) -> Option<String> {
        self.with(|c| c.events.edits.remove(&id))
    }
    pub(crate) fn take_toggle(&self, id: Id) -> Option<bool> {
        self.with(|c| c.events.toggled.remove(&id))
    }
    pub(crate) fn take_slider(&self, id: Id) -> Option<f32> {
        self.with(|c| c.events.slider.remove(&id))
    }
    pub(crate) fn take_wheel(&self, id: Id) -> Option<Vec2> {
        self.with(|c| c.events.wheel.remove(&id))
    }

    /// Add an item to a layer's output; returns its index.
    pub(crate) fn add_item(&self, layer: usize, item: ItemOut) -> usize {
        self.with(|c| {
            let l = layer_mut(&mut c.out, layer);
            l.items.push(item);
            l.items.len() - 1
        })
    }
    pub(crate) fn add_shape(&self, layer: usize, shape: ShapeOut) -> usize {
        self.with(|c| {
            let l = layer_mut(&mut c.out, layer);
            l.shapes.push(shape);
            l.shapes.len() - 1
        })
    }
    pub(crate) fn edit_item(&self, layer: usize, index: usize, f: impl FnOnce(&mut ItemOut)) {
        self.with(|c| {
            if let Some(it) = layer_mut(&mut c.out, layer).items.get_mut(index) {
                f(it);
            }
        });
    }
    pub(crate) fn edit_shape(&self, layer: usize, index: usize, f: impl FnOnce(&mut ShapeOut)) {
        self.with(|c| {
            if let Some(s) = layer_mut(&mut c.out, layer).shapes.get_mut(index) {
                f(s);
            }
        });
    }
    pub(crate) fn counts(&self, layer: usize) -> (usize, usize) {
        self.with(|c| {
            let l = layer_mut(&mut c.out, layer);
            (l.shapes.len(), l.items.len())
        })
    }
    /// Narrow the clip of everything added to `layer` since `from`.
    pub(crate) fn clip_since(&self, layer: usize, from: (usize, usize), clip: Rect) {
        self.with(|c| {
            let l = layer_mut(&mut c.out, layer);
            for s in l.shapes.iter_mut().skip(from.0) {
                s.clip = s.clip.intersect(clip);
            }
            for i in l.items.iter_mut().skip(from.1) {
                i.clip = i.clip.intersect(clip);
            }
        });
    }
    /// Move everything added to `layer` since `from` by `delta`.
    pub(crate) fn translate_since(&self, layer: usize, from: (usize, usize), delta: Vec2) {
        self.with(|c| {
            let l = layer_mut(&mut c.out, layer);
            for s in l.shapes.iter_mut().skip(from.0) {
                s.rect = s.rect.translate(delta);
                s.clip = s.clip.translate(delta);
            }
            for i in l.items.iter_mut().skip(from.1) {
                i.rect = i.rect.translate(delta);
                i.clip = i.clip.translate(delta);
            }
        });
    }
    pub(crate) fn description_of(&self, id: Id) -> Option<String> {
        self.with(|c| c.descriptions.get(&id).cloned())
    }
    pub(crate) fn mark_popup_seen(&self) {
        self.with(|c| c.popup_seen = true);
    }
}

fn layer_mut(out: &mut FrameOut, layer: usize) -> &mut LayerOut {
    let [l0, l1, l2, l3] = &mut out.layers;
    match layer {
        0 => l0,
        1 => l1,
        2 => l2,
        _ => l3,
    }
}

/// A key from Slint's key event text.
fn key_of(text: &str) -> Option<Key> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Some(match c {
        '\u{f700}' => Key::ArrowUp,
        '\u{f701}' => Key::ArrowDown,
        '\u{f702}' => Key::ArrowLeft,
        '\u{f703}' => Key::ArrowRight,
        '\u{f729}' => Key::Home,
        '\u{f72b}' => Key::End,
        '\u{f72c}' => Key::PageUp,
        '\u{f72d}' => Key::PageDown,
        '\u{f727}' => Key::Insert,
        '\u{0019}' => Key::Tab,
        '\u{f704}' => Key::F1,
        '\u{f705}' => Key::F2,
        '\u{f706}' => Key::F3,
        '\u{f707}' => Key::F4,
        '\u{f708}' => Key::F5,
        '\u{f709}' => Key::F6,
        '\u{f70a}' => Key::F7,
        '\u{f70b}' => Key::F8,
        '\u{f70c}' => Key::F9,
        '\u{f70d}' => Key::F10,
        '\u{f70e}' => Key::F11,
        '\u{f70f}' => Key::F12,
        other => Key::from_char(other)?,
    })
}

fn is_printable(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&c))
}

fn resolve(c: &mut Inner, e: RawEvent) {
    match e {
        RawEvent::Act { handle, what, a, b } => {
            let Some(info) = c.handles.get(&handle).copied() else {
                return;
            };
            let mut id = info.id;
            let zoom = c.zoom;
            let at = pos2(a / zoom, b / zoom);
            if matches!(what, 0..=2) {
                // Where the click was (the middle of the widget when the window
                // does not say).
                let pos = if a == 0.0 && b == 0.0 {
                    info.rect.center()
                } else {
                    at
                };
                c.input.pointer.pos = Some(pos);
                c.input.pointer.pressed = true;
                // A click on something that takes no clicks (a label with a
                // tooltip) belongs to the clickable area under it.
                if !info.click {
                    let c0 = info.rect.center();
                    if let Some(under) = c
                        .handles
                        .values()
                        .filter(|h| h.click && h.layer == info.layer && h.rect.contains(c0))
                        .max_by_key(|h| h.order)
                    {
                        id = under.id;
                    }
                }
                // A click outside an open menu closes it.
                if info.layer < 3 && what != 1 {
                    c.mem.popup = None;
                }
            }
            match what {
                0 => {
                    c.events.clicked.insert(id);
                    c.events.any_press = true;
                    // A click hides tooltips until the pointer moves on.
                    c.hover_since.clear();
                    // A click elsewhere takes the focus from a text field.
                    if c.mem.focus.is_some_and(|f| f != id) {
                        c.mem.focus = None;
                        c.mem.blur_serial += 1;
                    }
                }
                1 => {
                    c.events.secondary.insert(id);
                }
                2 => {
                    c.events.double.insert(id);
                }
                3 => {
                    c.hovered.insert(id);
                    c.hover_since.insert(id, c.input.time);
                }
                4 => {
                    c.hovered.remove(&id);
                    c.hover_since.remove(&id);
                }
                5 => {
                    c.events.drag_start.insert(id, at);
                    c.drag = Some((id, at, at));
                    c.input.pointer.pos = Some(at);
                    c.input.pointer.down = true;
                }
                6 => {
                    if let Some((d, _, last)) = c.drag
                        && d == id
                    {
                        c.input.pointer.delta += at - last;
                        c.drag = Some((d, at, at));
                    }
                    c.input.pointer.pos = Some(at);
                }
                7 => {
                    c.events.drag_end.insert(id);
                    c.input.pointer.down = false;
                    if let Some((d, _, last)) = c.drag.take()
                        && d == id
                    {
                        c.input.pointer.delta += at - last;
                    }
                }
                8 => {
                    let w = c.events.wheel.entry(id).or_default();
                    *w += vec2(a, b) / zoom;
                }
                9 => {
                    if c.mem.focus != Some(id) {
                        c.mem.focus = Some(id);
                    }
                }
                10 if c.rebound.contains(&handle) => {}
                10 => {
                    if c.mem.focus == Some(id) {
                        c.mem.focus = None;
                    }
                }
                11 => {
                    c.events.accepted.insert(id);
                    c.input.events.push(Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: true,
                        repeat: false,
                        modifiers: c.input.modifiers,
                    });
                    if c.mem.focus == Some(id) {
                        c.mem.blur_after = Some(id);
                    }
                }
                12 | 13 => {
                    c.events.toggled.insert(id, what == 12);
                    c.events.clicked.insert(id);
                }
                14 => {
                    c.events.slider.insert(id, a);
                }
                _ => {}
            }
        }
        RawEvent::Edited { handle, text } => {
            if let Some(id) = c.handles.get(&handle).map(|h| h.id) {
                let old = c.mem.texts.get(&id).cloned().unwrap_or_default();
                if old == text {
                    return;
                }
                if let Some(typed) = text.strip_prefix(old.as_str()).filter(|t| !t.is_empty())
                    && !c.events.edits.contains_key(&id)
                {
                    // Typed at the end: the UI sees it as text input first (a date
                    // field turns "+" into the next day); the field takes the rest.
                    if c.mem.focus != Some(id) {
                        c.mem.focus = Some(id);
                    }
                    c.input.events.push(Event::Text(typed.to_owned()));
                    c.mem.serial += 1;
                    let serial = c.mem.serial;
                    c.mem.text_sync.insert(id, serial);
                    c.mem.texts.insert(id, text);
                    return;
                }
                c.mem.texts.insert(id, text.clone());
                c.events.edits.insert(id, text);
                if let Some(s) = c.mem.text_states.get_mut(&id) {
                    s.cursor.range = None;
                }
            }
        }
        RawEvent::Key {
            text,
            modifiers,
            pressed,
        } => {
            c.input.modifiers = modifiers;
            if let Some(key) = key_of(&text) {
                if pressed {
                    c.input.keys_down.insert(key);
                } else {
                    c.input.keys_down.remove(&key);
                }
                c.input.events.push(Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers,
                });
                // Enter or Space presses the focused button (not a text field).
                if pressed
                    && matches!(key, Key::Enter | Key::Space)
                    && !modifiers.command
                    && let Some(f) = c.mem.focus
                    && !c.mem.text_states.contains_key(&f)
                {
                    c.events.clicked.insert(f);
                }
                // Escape ends editing in a text field.
                if pressed
                    && key == Key::Escape
                    && let Some(f) = c.mem.focus
                    && c.mem.text_states.contains_key(&f)
                {
                    c.mem.focus = None;
                    c.mem.blur_serial += 1;
                }
                // Tab moves the focus between text fields (in layout order).
                if pressed && key == Key::Tab && !modifiers.command {
                    let order = &c.mem.tab_order;
                    if !order.is_empty() {
                        let pos = c.mem.focus.and_then(|f| order.iter().position(|&o| o == f));
                        let n = order.len();
                        let next = match (pos, modifiers.shift) {
                            (Some(p), false) => (p + 1) % n,
                            (Some(p), true) => (p + n - 1) % n,
                            (None, false) => 0,
                            (None, true) => n - 1,
                        };
                        if let Some(id) = order.get(next).copied() {
                            c.mem.request_focus(id);
                        }
                    }
                }
            }
            if pressed && is_printable(&text) && !modifiers.command && !modifiers.ctrl {
                c.input.events.push(Event::Text(text));
            }
        }
        RawEvent::Dropped(f) => c.input.raw.dropped_files.push(f),
        RawEvent::Focus(id) => c.mem.request_focus(id),
        RawEvent::Pointer(p) => {
            let p = p.map(|p| pos2(p.x / c.zoom, p.y / c.zoom));
            // While dragging, the window reports the movement itself.
            if c.drag.is_none()
                && let (Some(old), Some(new)) = (c.input.pointer.pos, p)
            {
                c.input.pointer.delta += new - old;
            }
            c.input.pointer.pos = p;
            if let Some(p) = p {
                c.input.events.push(Event::PointerMoved(p));
            } else {
                c.input.events.push(Event::PointerGone);
            }
        }
    }
}

/// A rough text size when no window measures (character counts).
fn estimate(text: &str, size: f32, mono: bool, bold: bool, wrap: Option<f32>) -> Vec2 {
    #[allow(clippy::cast_precision_loss)]
    let n = text.chars().count() as f32;
    let per = if mono {
        0.6
    } else if bold {
        0.58
    } else {
        0.55
    };
    let w = n * size * per;
    let line = size * 1.25;
    match wrap {
        Some(max) if max > 0.0 && w > max => vec2(max, line * (w / max).ceil()),
        _ => vec2(w, line),
    }
}
