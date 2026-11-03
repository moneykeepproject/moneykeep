//! Test harness on Slint's testing backend (pinned exact version, ui-slint.md):
//! runs the real `.slint` window without a screen, finds elements by accessible
//! name, clicks, types and presses keys like a user, and checks values and
//! element geometry.
//!
//! Interactive elements carry an accessibility id "<role>|<item id>" (see
//! `ui/blocks.slint`); the role tag gives [`Role`], the item id lets the harness
//! ask the controller about focus.
#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::{Cell, Ref, RefMut};

use i_slint_backend_testing::{ElementHandle, ElementQuery};
use mk_ui::ctl::App;
use slint::platform::{Key as SKey, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, SharedString};

use crate::Views;

thread_local! {
    static BACKEND: Cell<bool> = const { Cell::new(false) };
}

/// Use Slint's testing backend on this thread (once).
pub fn init() {
    BACKEND.with(|b| {
        if !b.get() {
            i_slint_backend_testing::init_no_event_loop();
            b.set(true);
        }
    });
}

/// What an element is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Button,
    TextInput,
    PasswordInput,
    MultilineTextInput,
    CheckBox,
    Switch,
    RadioButton,
    ComboBox,
    Tab,
    MenuItem,
    MenuItemCheckBox,
    ListBoxOption,
    Link,
    Label,
    Heading,
    Image,
    ListItem,
    Row,
    ColumnHeader,
    Slider,
    ProgressIndicator,
    Unknown,
}

fn role_of_tag(tag: &str) -> Role {
    match tag {
        "button" | "toggle" | "menu" | "tile" | "disclosure" | "light" => Role::Button,
        "input" => Role::TextInput,
        "password" => Role::PasswordInput,
        "multiline" => Role::MultilineTextInput,
        "check" => Role::CheckBox,
        "switch" => Role::Switch,
        "radio" => Role::RadioButton,
        "combo" => Role::ComboBox,
        "tab" => Role::Tab,
        "menuitem" => Role::MenuItem,
        "menucheck" => Role::MenuItemCheckBox,
        "option" | "suggestion" => Role::ListBoxOption,
        "link" => Role::Link,
        "label" => Role::Label,
        "heading" => Role::Heading,
        "image" | "aboutslint" => Role::Image,
        "listitem" => Role::ListItem,
        "row" => Role::Row,
        "header" => Role::ColumnHeader,
        "slider" => Role::Slider,
        "progress" => Role::ProgressIndicator,
        _ => Role::Unknown,
    }
}

fn role_of_slint(r: Option<i_slint_backend_testing::AccessibleRole>) -> Role {
    use i_slint_backend_testing::AccessibleRole as A;
    match r {
        Some(A::Button) => Role::Button,
        Some(A::TextInput) => Role::TextInput,
        Some(A::Checkbox) => Role::CheckBox,
        Some(A::Combobox) => Role::ComboBox,
        Some(A::Tab) => Role::Tab,
        Some(A::Text) => Role::Label,
        Some(A::Image) => Role::Image,
        Some(A::ListItem) => Role::ListItem,
        Some(A::Slider) => Role::Slider,
        Some(A::ProgressIndicator) => Role::ProgressIndicator,
        Some(A::Switch) => Role::Switch,
        Some(A::RadioButton) => Role::RadioButton,
        _ => Role::Unknown,
    }
}

/// Keys the tests press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    ArrowDown,
    ArrowUp,
    ArrowLeft,
    ArrowRight,
    Escape,
    Tab,
    Backspace,
    Enter,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Space,
    F1,
    F2,
    Comma,
    Minus,
    Plus,
    Equals,
    Period,
    Slash,
    Asterisk,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
}

fn key_text(key: Key) -> SharedString {
    let s: SharedString = match key {
        Key::ArrowDown => SKey::DownArrow.into(),
        Key::ArrowUp => SKey::UpArrow.into(),
        Key::ArrowLeft => SKey::LeftArrow.into(),
        Key::ArrowRight => SKey::RightArrow.into(),
        Key::Escape => SKey::Escape.into(),
        Key::Tab => SKey::Tab.into(),
        Key::Backspace => SKey::Backspace.into(),
        Key::Enter => SKey::Return.into(),
        Key::Delete => SKey::Delete.into(),
        Key::Home => SKey::Home.into(),
        Key::End => SKey::End.into(),
        Key::PageUp => SKey::PageUp.into(),
        Key::PageDown => SKey::PageDown.into(),
        Key::Insert => SKey::Insert.into(),
        Key::F1 => SKey::F1.into(),
        Key::F2 => SKey::F2.into(),
        Key::Space => " ".into(),
        Key::Comma => ",".into(),
        Key::Minus => "-".into(),
        Key::Plus => "+".into(),
        Key::Equals => "=".into(),
        Key::Period => ".".into(),
        Key::Slash => "/".into(),
        Key::Asterisk => "*".into(),
        Key::Num0 => "0".into(),
        Key::Num1 => "1".into(),
        Key::Num2 => "2".into(),
        Key::Num3 => "3".into(),
        Key::Num4 => "4".into(),
        Key::Num5 => "5".into(),
        Key::Num6 => "6".into(),
        Key::Num7 => "7".into(),
        Key::Num8 => "8".into(),
        Key::Num9 => "9".into(),
        other => format!("{other:?}").to_lowercase().as_str().into(),
    };
    s
}

/// Modifier keys held with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        ctrl: false,
        shift: false,
        alt: false,
    };
    /// Ctrl (Cmd on macOS).
    pub const COMMAND: Modifiers = Modifiers {
        ctrl: true,
        shift: false,
        alt: false,
    };
    pub const CTRL: Modifiers = Modifiers::COMMAND;
    pub const SHIFT: Modifiers = Modifiers {
        ctrl: false,
        shift: true,
        alt: false,
    };
    pub const ALT: Modifiers = Modifiers {
        ctrl: false,
        shift: false,
        alt: true,
    };
}

impl std::ops::BitOr for Modifiers {
    type Output = Modifiers;
    fn bitor(self, o: Modifiers) -> Modifiers {
        Modifiers {
            ctrl: self.ctrl || o.ctrl,
            shift: self.shift || o.shift,
            alt: self.alt || o.alt,
        }
    }
}

/// A rectangle in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub min: (f32, f32),
    pub max: (f32, f32),
}

impl Rect {
    pub fn left(&self) -> f32 {
        self.min.0
    }
    pub fn top(&self) -> f32 {
        self.min.1
    }
    pub fn right(&self) -> f32 {
        self.max.0
    }
    pub fn bottom(&self) -> f32 {
        self.max.1
    }
    pub fn width(&self) -> f32 {
        self.max.0 - self.min.0
    }
    pub fn height(&self) -> f32 {
        self.max.1 - self.min.1
    }
    pub fn center(&self) -> (f32, f32) {
        (
            (self.min.0 + self.max.0) / 2.0,
            (self.min.1 + self.max.1) / 2.0,
        )
    }
    /// Whether `o` lies inside (with half a pixel of slack).
    pub fn contains_rect(&self, o: &Rect) -> bool {
        o.min.0 >= self.min.0 - 0.5
            && o.min.1 >= self.min.1 - 0.5
            && o.max.0 <= self.max.0 + 0.5
            && o.max.1 <= self.max.1 + 0.5
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.min.0 < o.max.0 && o.min.0 < self.max.0 && self.min.1 < o.max.1 && o.min.1 < self.max.1
    }
}

/// Runs the app's window on the testing backend.
pub struct Harness {
    views: Views,
    time: f64,
    step_ms: u64,
    max_steps: usize,
    /// The field whose text Ctrl+A selected (typing replaces it).
    select_all: Cell<Option<String>>,
}

impl std::fmt::Debug for Harness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Harness")
    }
}

impl Harness {
    /// A harness showing `app` in a 1400 × 900 window.
    pub fn new(app: App) -> Self {
        Self::with_size(app, 1400.0, 900.0)
    }

    pub fn with_size(app: App, width: f32, height: f32) -> Self {
        init();
        let views = Views::new(app).expect("the testing backend creates windows");
        views
            .window()
            .window()
            .set_size(slint::LogicalSize::new(width, height));
        views.show().expect("the testing backend shows windows");
        let mut h = Harness {
            views,
            time: 0.0,
            step_ms: 50,
            max_steps: 6,
            select_all: Cell::new(None),
        };
        h.run();
        h
    }

    /// Steps per `run` (after each action the window settles in a few).
    pub fn with_max_steps(mut self, n: usize) -> Self {
        self.max_steps = n;
        self
    }

    pub fn views(&self) -> &Views {
        &self.views
    }

    pub fn state(&self) -> Ref<'_, App> {
        self.views.app()
    }

    pub fn state_mut(&mut self) -> RefMut<'_, App> {
        self.views.app_mut()
    }

    pub fn window(&self) -> &slint::Window {
        self.views.window().window()
    }

    /// Change the window size (logical pixels).
    pub fn set_size(&mut self, width: f32, height: f32) {
        self.window()
            .set_size(slint::LogicalSize::new(width, height));
        self.run();
    }

    /// One step: advance the clock, run timers, animations and change handlers,
    /// and refresh the window from the controller.
    pub fn step(&mut self) {
        #[allow(clippy::cast_precision_loss)]
        {
            self.time += self.step_ms as f64 / 1000.0;
        }
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(self.step_ms));
        self.views.tick(self.time);
        slint::platform::update_timers_and_animations();
        self.views.refresh();
        slint::platform::update_timers_and_animations();
    }

    /// Steps until the window settled.
    pub fn run(&mut self) {
        for _ in 0..self.max_steps {
            self.step();
        }
    }

    /// Advance time by `secs` seconds (timers such as the pane sliding away).
    pub fn advance(&mut self, secs: f64) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = ((secs * 1000.0) / (self.step_ms as f64)).ceil() as usize;
        for _ in 0..steps.max(1) {
            self.step();
        }
    }

    pub fn run_steps(&mut self, n: usize) {
        for _ in 0..n {
            self.step();
        }
    }

    /// Text the UI copied since the last call.
    pub fn take_copied(&mut self) -> Vec<String> {
        self.views.app_mut().take_copied()
    }

    // ----- input -------------------------------------------------------------------

    fn dispatch(&self, e: WindowEvent) {
        self.window().dispatch_event(e);
    }

    pub fn key_press(&mut self, key: Key) {
        self.key_press_modifiers(Modifiers::NONE, key);
    }

    pub fn key_press_modifiers(&mut self, m: Modifiers, key: Key) {
        if m.ctrl && key == Key::A {
            let focused = self.views.app().focused_item().map(str::to_owned);
            self.select_all.set(focused);
        }
        let mods: Vec<(SharedString, bool)> = [
            (SKey::Control, m.ctrl),
            (SKey::Shift, m.shift),
            (SKey::Alt, m.alt),
        ]
        .into_iter()
        .map(|(k, on)| (SharedString::from(k), on))
        .collect();
        for (k, on) in &mods {
            if *on {
                self.dispatch(WindowEvent::KeyPressed { text: k.clone() });
            }
        }
        let text = key_text(key);
        self.dispatch(WindowEvent::KeyPressed { text: text.clone() });
        self.dispatch(WindowEvent::KeyReleased { text });
        for (k, on) in mods.iter().rev() {
            if *on {
                self.dispatch(WindowEvent::KeyReleased { text: k.clone() });
            }
        }
    }

    /// Type text into whatever has focus, key by key.
    pub fn type_keys(&mut self, text: &str) {
        for c in text.chars() {
            let s = SharedString::from(c.to_string().as_str());
            self.dispatch(WindowEvent::KeyPressed { text: s.clone() });
            self.dispatch(WindowEvent::KeyReleased { text: s });
        }
    }

    /// Move the pointer to `(x, y)`.
    pub fn hover_at(&mut self, x: f32, y: f32) {
        self.dispatch(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
    }

    /// Click at `(x, y)`.
    pub fn click_at(&mut self, x: f32, y: f32) {
        let p = LogicalPosition::new(x, y);
        self.dispatch(WindowEvent::PointerMoved { position: p });
        self.dispatch(WindowEvent::PointerPressed {
            position: p,
            button: PointerEventButton::Left,
        });
        self.dispatch(WindowEvent::PointerReleased {
            position: p,
            button: PointerEventButton::Left,
        });
    }

    // ----- queries -----------------------------------------------------------------

    /// Every element with an accessible name or an accessibility id, once each.
    pub fn nodes(&self) -> Vec<Node<'_>> {
        let all = ElementQuery::from_root(self.views.window())
            .match_descendants()
            .match_predicate(|e| {
                e.accessible_id().is_some_and(|i| i.contains('|'))
                    || e.accessible_label().is_some_and(|l| !l.is_empty())
            })
            .find_all();
        let focused = self.views.app().focused_item().map(str::to_owned);
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for el in all {
            let aid = el
                .accessible_id()
                .map(|s| s.to_string())
                .unwrap_or_default();
            if aid.contains('|') && !aid.ends_with('|') {
                if seen.contains(&aid) {
                    continue;
                }
                seen.push(aid.clone());
            }
            let (tag, item) = aid.split_once('|').unwrap_or(("", ""));
            let role = if tag.is_empty() {
                role_of_slint(el.accessible_role())
            } else {
                role_of_tag(tag)
            };
            let label = el
                .accessible_label()
                .map(|s| s.to_string())
                .unwrap_or_default();
            if label.is_empty()
                && !matches!(
                    role,
                    Role::TextInput | Role::PasswordInput | Role::MultilineTextInput
                )
                && tag.is_empty()
            {
                continue;
            }
            let p = el.absolute_position();
            let sz = el.size();
            let rect = Rect {
                min: (p.x, p.y),
                max: (p.x + sz.width, p.y + sz.height),
            };
            if item.is_empty() {
                let key = format!("{tag}|{label}|{:?}|{:?}", rect.min, rect.max);
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
            }
            let item = item.split('@').next().unwrap_or("").to_owned();
            out.push(Node {
                harness: self,
                focused: !item.is_empty() && focused.as_deref() == Some(item.as_str()),
                item,
                role,
                label,
                rect,
                el,
            });
        }
        out
    }

    fn matching(&self, label: &str, contains: bool, role: Option<Role>) -> Vec<Node<'_>> {
        self.nodes()
            .into_iter()
            .filter(|n| {
                let ok = if contains {
                    n.label.contains(label)
                } else {
                    n.label == label
                };
                ok && role.is_none_or(|r| n.role == r)
            })
            .collect()
    }

    #[track_caller]
    fn one<'n>(&self, mut v: Vec<Node<'n>>, what: &str) -> Option<Node<'n>> {
        if v.len() > 1 {
            let found: Vec<String> = v
                .iter()
                .map(|n| format!("{:?} {:?} at {:?}", n.role, n.label, n.rect.min))
                .collect();
            panic!("Found two or more nodes matching {what:?}: {found:?}");
        }
        v.pop()
    }

    #[track_caller]
    pub fn query_by_label(&self, label: &str) -> Option<Node<'_>> {
        self.one(self.matching(label, false, None), label)
    }
    #[track_caller]
    pub fn get_by_label(&self, label: &str) -> Node<'_> {
        self.query_by_label(label).unwrap_or_else(|| {
            panic!(
                "No nodes found matching label {label:?}; labels: {:?}",
                self.all_labels()
            )
        })
    }
    pub fn query_all_by_label(&self, label: &str) -> impl Iterator<Item = Node<'_>> {
        self.matching(label, false, None).into_iter()
    }
    #[track_caller]
    pub fn get_all_by_label(&self, label: &str) -> impl Iterator<Item = Node<'_>> {
        let v = self.matching(label, false, None);
        assert!(!v.is_empty(), "No nodes found matching label {label:?}");
        v.into_iter()
    }
    #[track_caller]
    pub fn query_by_label_contains(&self, part: &str) -> Option<Node<'_>> {
        self.one(self.matching(part, true, None), part)
    }
    #[track_caller]
    pub fn get_by_label_contains(&self, part: &str) -> Node<'_> {
        self.query_by_label_contains(part)
            .unwrap_or_else(|| panic!("No nodes found with a label containing {part:?}"))
    }
    pub fn query_all_by_label_contains(&self, part: &str) -> impl Iterator<Item = Node<'_>> {
        self.matching(part, true, None).into_iter()
    }
    #[track_caller]
    pub fn query_by_role_and_label(&self, role: Role, label: &str) -> Option<Node<'_>> {
        self.one(self.matching(label, false, Some(role)), label)
    }
    #[track_caller]
    pub fn get_by_role_and_label(&self, role: Role, label: &str) -> Node<'_> {
        self.query_by_role_and_label(role, label)
            .unwrap_or_else(|| {
                panic!(
                    "No {role:?} found with label {label:?}; labels: {:?}",
                    self.all_labels()
                )
            })
    }
    pub fn query_all_by_role_and_label(
        &self,
        role: Role,
        label: &str,
    ) -> impl Iterator<Item = Node<'_>> {
        self.matching(label, false, Some(role)).into_iter()
    }
    pub fn query_all_by_role(&self, role: Role) -> impl Iterator<Item = Node<'_>> {
        self.nodes().into_iter().filter(move |n| n.role == role)
    }
    #[track_caller]
    pub fn get_by_role(&self, role: Role) -> Node<'_> {
        let v: Vec<_> = self.query_all_by_role(role).collect();
        self.one(v, "role")
            .unwrap_or_else(|| panic!("No nodes with role {role:?}"))
    }
    pub fn query_all_by(&self, f: impl Fn(&Node<'_>) -> bool) -> impl Iterator<Item = Node<'_>> {
        self.nodes().into_iter().filter(move |n| f(n))
    }
    /// Labels of every element (for failure messages).
    pub fn all_labels(&self) -> Vec<String> {
        self.nodes()
            .into_iter()
            .map(|n| n.label)
            .filter(|l| !l.is_empty())
            .collect()
    }
}

/// One element found in the window.
pub struct Node<'h> {
    harness: &'h Harness,
    el: ElementHandle,
    item: String,
    role: Role,
    label: String,
    rect: Rect,
    focused: bool,
}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("role", &self.role)
            .field("label", &self.label)
            .field("rect", &self.rect)
            .finish()
    }
}

impl Node<'_> {
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn label(&self) -> Option<String> {
        Some(self.label.clone()).filter(|l| !l.is_empty())
    }
    /// The controller's id of the item.
    pub fn item_id(&self) -> &str {
        &self.item
    }
    /// A field's text, a drop-down's choice, a text's text.
    pub fn value(&self) -> Option<String> {
        match self.role {
            Role::Label | Role::Heading => Some(self.label.clone()),
            Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => Some(
                self.el
                    .accessible_value()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
            ),
            _ => self
                .el
                .accessible_value()
                .map(|s| s.to_string())
                .filter(|v| !v.is_empty()),
        }
    }
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn is_disabled(&self) -> bool {
        self.el.accessible_enabled() == Some(false)
    }
    pub fn is_focused(&self) -> bool {
        self.focused
    }
    /// Selected (tabs, list entries) or checked.
    pub fn is_selected(&self) -> Option<bool> {
        Some(
            self.el.accessible_item_selected().unwrap_or(false)
                || self.el.accessible_checked().unwrap_or(false),
        )
    }
    /// A check box's or toggle's state (`None` for other elements).
    pub fn toggled(&self) -> Option<bool> {
        match self.role {
            Role::CheckBox | Role::Switch | Role::MenuItemCheckBox | Role::RadioButton => {
                Some(self.el.accessible_checked().unwrap_or(false))
            }
            _ if self.el.accessible_checkable() == Some(true) => {
                Some(self.el.accessible_checked().unwrap_or(false))
            }
            _ => None,
        }
    }
    pub fn description(&self) -> Option<String> {
        self.el
            .accessible_description()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
    }
    pub fn placeholder(&self) -> Option<String> {
        self.el
            .accessible_placeholder_text()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
    }
    /// Whether it opens a menu or list.
    pub fn has_popup(&self) -> bool {
        self.el.accessible_expandable() == Some(true)
    }
    pub fn is_expanded(&self) -> bool {
        self.el.accessible_expanded() == Some(true)
    }
    pub fn numeric_value(&self) -> Option<f64> {
        self.value().and_then(|v| v.parse().ok())
    }
    /// Compatibility with tests written for an AccessKit tree.
    pub fn accesskit_node(&self) -> &Self {
        self
    }

    /// Click (the element's accessible default action; text fields get focus).
    pub fn click(&self) {
        if self.is_disabled() {
            return;
        }
        match self.role {
            Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => self.focus(),
            _ => self.el.invoke_accessible_default_action(),
        }
    }
    /// Secondary click: opens the element's context menu.
    pub fn click_secondary(&self) {
        let (x, y) = self.rect.center();
        let w = self.harness.window();
        let p = LogicalPosition::new(x, y);
        w.dispatch_event(WindowEvent::PointerMoved { position: p });
        w.dispatch_event(WindowEvent::PointerPressed {
            position: p,
            button: PointerEventButton::Right,
        });
        w.dispatch_event(WindowEvent::PointerReleased {
            position: p,
            button: PointerEventButton::Right,
        });
    }
    /// Give keyboard focus.
    pub fn focus(&self) {
        self.harness.select_all.set(None);
        if !self.item.is_empty() {
            self.harness.views.with_app(|a| a.request_focus(&self.item));
        }
    }
    /// Type `text` at the end of the field (or replace it after Ctrl+A).
    pub fn type_text(&self, text: &str) {
        let selected = self.harness.select_all.take();
        let replace = selected.is_some() && selected.as_deref() == Some(self.item.as_str());
        let cur = self.value().unwrap_or_default();
        let new = if replace {
            text.to_owned()
        } else {
            format!("{cur}{text}")
        };
        self.el.set_accessible_value(new);
    }
    /// Replace the field's text.
    pub fn set_text(&self, text: &str) {
        self.el.set_accessible_value(text);
    }
    /// Move the pointer over the element.
    pub fn hover(&self) {
        let (x, y) = self.rect.center();
        self.harness
            .window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, y),
            });
    }
    /// The element handle (for anything else).
    pub fn element(&self) -> &ElementHandle {
        &self.el
    }
    /// Bring the element into view (a no-op: elements are found off screen too).
    pub fn scroll_to_me(&self) {
        let _ = ComponentHandle::window(self.harness.views.window());
    }
}
