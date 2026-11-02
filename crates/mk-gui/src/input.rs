//! Widget ids, keys, modifiers and the input of one frame.

use std::hash::{Hash, Hasher};

use crate::geom::{Pos2, Vec2};

/// A widget's identity across frames.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Id(u64);

impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Id({:016x})", self.0)
    }
}

fn hash_of(v: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl Id {
    pub const NULL: Id = Id(0);
    pub fn new(source: impl Hash) -> Self {
        Id(hash_of(source))
    }
    pub fn with(self, child: impl Hash) -> Self {
        Id(hash_of((self.0, child)))
    }
    /// An id that does not depend on the place in the UI (egui-style "unique").
    pub fn unique(source: impl Hash) -> Self {
        Id::new(("unique", hash_of(source)))
    }
    pub fn value(&self) -> u64 {
        self.0
    }
    pub fn short_debug_format(&self) -> String {
        format!("{:04X}", self.0 & 0xffff)
    }
}

/// Keyboard keys MoneyKeep listens for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Escape,
    Tab,
    Backspace,
    Enter,
    Space,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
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
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

impl Key {
    /// The key a typed character stands for (letters case-insensitive).
    pub fn from_char(c: char) -> Option<Key> {
        use Key::*;
        Some(match c.to_ascii_lowercase() {
            'a' => A,
            'b' => B,
            'c' => C,
            'd' => D,
            'e' => E,
            'f' => F,
            'g' => G,
            'h' => H,
            'i' => I,
            'j' => J,
            'k' => K,
            'l' => L,
            'm' => M,
            'n' => N,
            'o' => O,
            'p' => P,
            'q' => Q,
            'r' => R,
            's' => S,
            't' => T,
            'u' => U,
            'v' => V,
            'w' => W,
            'x' => X,
            'y' => Y,
            'z' => Z,
            '0' => Num0,
            '1' => Num1,
            '2' => Num2,
            '3' => Num3,
            '4' => Num4,
            '5' => Num5,
            '6' => Num6,
            '7' => Num7,
            '8' => Num8,
            '9' => Num9,
            ',' => Comma,
            '-' => Minus,
            '+' => Plus,
            '=' => Equals,
            '.' => Period,
            '/' => Slash,
            '*' => Asterisk,
            ' ' => Space,
            '\t' => Tab,
            '\n' | '\r' => Enter,
            '\u{1b}' => Escape,
            '\u{8}' => Backspace,
            '\u{7f}' => Delete,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Key::Enter => "Enter",
            Key::Escape => "Escape",
            Key::Tab => "Tab",
            _ => "Key",
        }
    }
}

/// Modifier keys held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub mac_cmd: bool,
    /// Ctrl on Windows and Linux, Cmd on macOS.
    pub command: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        alt: false,
        ctrl: false,
        shift: false,
        mac_cmd: false,
        command: false,
    };
    pub const ALT: Modifiers = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    pub const CTRL: Modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    pub const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    pub const COMMAND: Modifiers = Modifiers {
        command: true,
        ..Modifiers::NONE
    };
    /// Only Command (Ctrl) is held.
    pub fn command_only(&self) -> bool {
        (self.command || self.ctrl || self.mac_cmd) && !self.alt && !self.shift
    }
    pub fn is_none(&self) -> bool {
        !(self.alt || self.ctrl || self.shift || self.mac_cmd || self.command)
    }
    pub fn any(&self) -> bool {
        !self.is_none()
    }
    /// The held keys match `pattern` exactly (Command and Ctrl count as one).
    pub fn matches_exact(&self, pattern: Modifiers) -> bool {
        let cmd = self.command || self.ctrl || self.mac_cmd;
        let want_cmd = pattern.command || pattern.ctrl || pattern.mac_cmd;
        self.alt == pattern.alt && self.shift == pattern.shift && cmd == want_cmd
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Modifiers;
    fn bitor(self, o: Modifiers) -> Modifiers {
        Modifiers {
            alt: self.alt || o.alt,
            ctrl: self.ctrl || o.ctrl,
            shift: self.shift || o.shift,
            mac_cmd: self.mac_cmd || o.mac_cmd,
            command: self.command || o.command,
        }
    }
}

/// Mouse buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
}

/// Units of a mouse wheel event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseWheelUnit {
    Point,
    Line,
    Page,
}

/// One input event.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Key {
        key: Key,
        physical_key: Option<Key>,
        pressed: bool,
        repeat: bool,
        modifiers: Modifiers,
    },
    /// Typed text (not while a text field has focus).
    Text(String),
    Paste(String),
    Copy,
    Cut,
    PointerMoved(Pos2),
    PointerButton {
        pos: Pos2,
        button: PointerButton,
        pressed: bool,
        modifiers: Modifiers,
    },
    MouseWheel {
        unit: MouseWheelUnit,
        delta: Vec2,
        modifiers: Modifiers,
    },
    PointerGone,
}

/// A file dropped onto the window (the app shell reads it).
#[derive(Debug, Clone, PartialEq)]
pub struct DroppedFile {
    pub path: std::path::PathBuf,
    pub bytes: Result<Vec<u8>, String>,
}

impl DroppedFile {
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        self.bytes.clone()
    }
}

/// Raw input of a frame (dropped files).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawInput {
    pub dropped_files: Vec<DroppedFile>,
    pub hovered_files: Vec<DroppedFile>,
}

/// The pointer in this frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointerState {
    pub(crate) pos: Option<Pos2>,
    pub(crate) pressed: bool,
    pub(crate) down: bool,
    pub(crate) delta: Vec2,
}

impl PointerState {
    pub fn interact_pos(&self) -> Option<Pos2> {
        self.pos
    }
    pub fn hover_pos(&self) -> Option<Pos2> {
        self.pos
    }
    pub fn latest_pos(&self) -> Option<Pos2> {
        self.pos
    }
    pub fn any_pressed(&self) -> bool {
        self.pressed
    }
    pub fn any_click(&self) -> bool {
        self.pressed
    }
    pub fn primary_down(&self) -> bool {
        self.down
    }
    pub fn primary_clicked(&self) -> bool {
        self.pressed
    }
    pub fn delta(&self) -> Vec2 {
        self.delta
    }
    pub fn is_moving(&self) -> bool {
        self.delta != Vec2::ZERO
    }
}

/// The input of one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputState {
    pub time: f64,
    pub events: Vec<Event>,
    pub modifiers: Modifiers,
    pub raw: RawInput,
    pub pointer: PointerState,
    pub screen_rect: crate::geom::Rect,
    pub(crate) keys_down: std::collections::HashSet<Key>,
    pub stable_dt: f32,
}

impl InputState {
    /// Whether `key` was pressed in this frame.
    pub fn key_pressed(&self, key: Key) -> bool {
        self.events
            .iter()
            .any(|e| matches!(e, Event::Key { key: k, pressed: true, .. } if *k == key))
    }
    pub fn key_released(&self, key: Key) -> bool {
        self.events
            .iter()
            .any(|e| matches!(e, Event::Key { key: k, pressed: false, .. } if *k == key))
    }
    pub fn key_down(&self, key: Key) -> bool {
        self.keys_down.contains(&key)
    }
    /// Remove a press of `key` with exactly `modifiers`; whether there was one.
    pub fn consume_key(&mut self, modifiers: Modifiers, key: Key) -> bool {
        let mut found = false;
        self.events.retain(|e| {
            let hit = matches!(e, Event::Key { key: k, pressed: true, modifiers: m, .. }
                if *k == key && m.matches_exact(modifiers));
            if hit && !found {
                found = true;
                false
            } else {
                true
            }
        });
        found
    }
    /// Remove a key event matching `pattern`.
    pub fn consume_shortcut(&mut self, s: &KeyboardShortcut) -> bool {
        self.consume_key(s.modifiers, s.logical_key)
    }
    /// Typed text in this frame.
    pub fn text(&self) -> String {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }
    pub fn screen_rect(&self) -> crate::geom::Rect {
        self.screen_rect
    }
    pub fn content_rect(&self) -> crate::geom::Rect {
        self.screen_rect
    }
}

/// A key with modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardShortcut {
    pub modifiers: Modifiers,
    pub logical_key: Key,
}

impl KeyboardShortcut {
    pub const fn new(modifiers: Modifiers, logical_key: Key) -> Self {
        KeyboardShortcut {
            modifiers,
            logical_key,
        }
    }
}

/// Which key events a text field keeps for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventFilter {
    pub tab: bool,
    pub horizontal_arrows: bool,
    pub vertical_arrows: bool,
    pub escape: bool,
}
