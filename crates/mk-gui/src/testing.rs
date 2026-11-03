//! Test harness on Slint's testing backend: runs a UI in a window without a screen,
//! finds widgets by their accessible names and drives them like a user.
//!
//! Widgets are found through Slint's element tree (accessible label, value, role
//! and geometry); clicks invoke the element's accessible default action, typing
//! sets the field's accessible value, keys and pointer moves are sent to the
//! window as events.
#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use i_slint_backend_testing::ElementHandle;
use slint::platform::{PointerEventButton, WindowEvent};

use crate::context::{RawEvent, Role};
use crate::geom::{Pos2, Rect, Vec2, pos2, vec2};
use crate::host::Host;
use crate::input::{Event, Id, Key, Modifiers};
use crate::ui::Ui;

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

/// Settings for a [`Harness`].
#[derive(Debug, Clone)]
pub struct HarnessBuilder {
    size: Vec2,
    max_steps: u64,
    step_dt: f64,
}

impl Default for HarnessBuilder {
    fn default() -> Self {
        HarnessBuilder {
            size: vec2(800.0, 600.0),
            max_steps: 4,
            step_dt: 0.25,
        }
    }
}

impl HarnessBuilder {
    pub fn with_size(mut self, s: impl Into<Vec2>) -> Self {
        self.size = s.into();
        self
    }
    pub fn with_max_steps(mut self, n: u64) -> Self {
        self.max_steps = n;
        self
    }
    pub fn with_step_dt(mut self, dt: f32) -> Self {
        self.step_dt = f64::from(dt);
        self
    }
    /// A harness showing `app` over `state`.
    pub fn build_ui_state<'a, S>(
        self,
        app: impl FnMut(&mut Ui, &mut S) + 'a,
        state: S,
    ) -> Harness<'a, S> {
        Harness::new(self, Box::new(app), state)
    }
    /// A harness showing `app` (no state).
    pub fn build_ui<'a>(self, mut app: impl FnMut(&mut Ui) + 'a) -> Harness<'a, ()> {
        Harness::new(self, Box::new(move |ui, _: &mut ()| app(ui)), ())
    }
}

/// What the last frame painted and copied (for tests that check shapes).
#[derive(Debug, Clone, Default)]
pub struct Output {
    pub shapes: Vec<PaintedShape>,
    pub copied: Vec<String>,
}

/// A painted shape or a widget's text: its kind ("rect", "path", "text",
/// "image"), rectangle, colours, and for text the string, size and whether it is
/// cut short.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintedShape {
    pub kind: &'static str,
    pub rect: Rect,
    pub fill: crate::style::Color32,
    pub stroke: crate::style::Stroke,
    pub text: String,
    pub size: f32,
    pub layer: usize,
    /// Text that does not fit its rectangle (shown elided).
    pub elided: bool,
    /// The colour text is drawn in.
    pub color: crate::style::Color32,
}

type AppFn<'a, S> = Box<dyn FnMut(&mut Ui, &mut S) + 'a>;

/// Runs a UI on the testing backend.
pub struct Harness<'a, S> {
    /// The UI's context.
    pub ctx: crate::Context,
    host: Host,
    state: S,
    app: AppFn<'a, S>,
    max_steps: u64,
    step_dt: f64,
    time: Rc<Cell<f64>>,
    size: Vec2,
    select_all: Rc<RefCell<Option<Id>>>,
    copied: RefCell<Vec<String>>,
}

impl<S> std::fmt::Debug for Harness<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Harness")
    }
}

impl Harness<'static, ()> {
    pub fn builder() -> HarnessBuilder {
        HarnessBuilder::default()
    }
}

impl<'a, S> Harness<'a, S> {
    fn new(b: HarnessBuilder, app: AppFn<'a, S>, state: S) -> Self {
        init();
        let host = Host::new().expect("the testing backend creates windows");
        let time = Rc::new(Cell::new(0.0));
        let t = time.clone();
        host.ctx().set_clock(move || t.get());
        let mut h = Harness {
            ctx: host.ctx().clone(),
            host,
            state,
            app,
            max_steps: b.max_steps,
            step_dt: b.step_dt,
            time,
            size: b.size,
            select_all: Rc::new(RefCell::new(None)),
            copied: RefCell::new(Vec::new()),
        };
        h.apply_size();
        h.run();
        h
    }

    fn apply_size(&self) {
        self.host
            .window()
            .set_size(slint::LogicalSize::new(self.size.x, self.size.y));
    }

    pub fn ctx(&self) -> &crate::Context {
        self.host.ctx()
    }
    pub fn state(&self) -> &S {
        &self.state
    }
    pub fn state_mut(&mut self) -> &mut S {
        &mut self.state
    }
    pub fn window(&self) -> &slint::Window {
        self.host.window()
    }

    /// Change the window size (points).
    pub fn set_size(&mut self, s: impl Into<Vec2>) {
        self.size = s.into();
        self.apply_size();
    }

    /// One frame.
    pub fn step(&mut self) {
        self.time.set(self.time.get() + self.step_dt);
        let state = &mut self.state;
        let app = &mut self.app;
        self.host.run_frame(&mut |ui| app(ui, state));
        slint::platform::update_timers_and_animations();
        self.copied
            .borrow_mut()
            .extend(self.host.ctx().take_copied());
    }

    /// Frames until nothing changes (at most the configured number of steps, plus a
    /// few for layout passes).
    pub fn run(&mut self) -> u64 {
        let mut n = 0;
        let limit = self.max_steps.max(4) + 4;
        loop {
            self.step();
            n += 1;
            // Frames continue while the UI asks for one now or within the next step;
            // longer timers (a pane sliding away after a second) need explicit
            // steps, as with egui's test harness.
            let again = self.host.ctx().wants_another_frame()
                || self.host.ctx().with(|c| !c.pending.is_empty())
                || self
                    .host
                    .ctx()
                    .repaint_at()
                    .is_some_and(|t| t <= self.time.get() + self.step_dt);
            if !again || n >= limit {
                break;
            }
        }
        n
    }
    pub fn run_steps(&mut self, n: usize) {
        for _ in 0..n {
            self.step();
        }
    }
    pub fn run_ok(&mut self) -> Option<u64> {
        Some(self.run())
    }
    pub fn try_run(&mut self) -> Result<u64, String> {
        Ok(self.run())
    }

    /// What the last frame painted: shapes, then the texts of widgets.
    pub fn output(&self) -> Output {
        let ctx = self.host.ctx().clone();
        let shapes = self.host.with_last(|out| {
            let mut v = Vec::new();
            for (li, l) in out.layers.iter().enumerate() {
                for s in &l.shapes {
                    let kind = match s.kind {
                        crate::context::ShapeKind::Rect => "rect",
                        crate::context::ShapeKind::Path => "path",
                        crate::context::ShapeKind::Text => "text",
                        crate::context::ShapeKind::Image => "image",
                        crate::context::ShapeKind::None => continue,
                    };
                    v.push(PaintedShape {
                        kind,
                        rect: s.rect,
                        fill: s.fill,
                        stroke: s.stroke,
                        text: s.text.clone(),
                        size: s.font.size,
                        layer: li,
                        elided: s.elided,
                        color: s.fill,
                    });
                }
                for it in &l.items {
                    if it.text.is_empty()
                        || !matches!(
                            it.kind,
                            crate::context::ItemKind::Label
                                | crate::context::ItemKind::Button
                                | crate::context::ItemKind::Filled
                                | crate::context::ItemKind::Link
                                | crate::context::ItemKind::Checkbox
                                | crate::context::ItemKind::Radio
                                | crate::context::ItemKind::Combo
                                | crate::context::ItemKind::LineEdit
                                | crate::context::ItemKind::TextEdit
                        )
                    {
                        continue;
                    }
                    let w = ctx.measure(&it.text, &it.font, it.bold, None).x;
                    let room = match it.kind {
                        crate::context::ItemKind::Label | crate::context::ItemKind::Link => {
                            it.rect.width()
                        }
                        crate::context::ItemKind::Checkbox | crate::context::ItemKind::Radio => {
                            it.rect.width() - 24.0
                        }
                        crate::context::ItemKind::Combo => it.rect.width() - 28.0,
                        _ => it.rect.width() - 8.0,
                    };
                    v.push(PaintedShape {
                        kind: "text",
                        rect: it.rect,
                        fill: it.fill,
                        stroke: crate::style::Stroke::NONE,
                        text: it.text.clone(),
                        size: it.font.size,
                        layer: li,
                        elided: !it.wrap && w > room + 0.5,
                        color: it.color,
                    });
                }
            }
            v
        });
        Output {
            shapes,
            copied: self.copied.borrow().clone(),
        }
    }

    /// Text put on the clipboard since the last call.
    pub fn take_copied(&mut self) -> Vec<String> {
        std::mem::take(&mut *self.copied.borrow_mut())
    }

    /// Nothing to do: the pointer is not drawn.
    pub fn remove_cursor(&mut self) {}

    // ----- input -------------------------------------------------------------------

    fn dispatch(&self, e: WindowEvent) {
        self.host.window().dispatch_event(e);
    }

    /// Press and release `key`.
    pub fn key_press(&mut self, key: Key) {
        self.key_press_modifiers(Modifiers::NONE, key);
    }
    /// Press and release `key` with `modifiers` held.
    pub fn key_press_modifiers(&mut self, modifiers: Modifiers, key: Key) {
        let text = key_text(key);
        let ctrl = modifiers.command || modifiers.ctrl;
        if ctrl && key == Key::A {
            *self.select_all.borrow_mut() = self.ctx().memory(|m| m.focused());
        }
        let mods: Vec<(slint::SharedString, bool)> = [
            (slint::platform::Key::Control, ctrl),
            (slint::platform::Key::Shift, modifiers.shift),
            (slint::platform::Key::Alt, modifiers.alt),
        ]
        .into_iter()
        .map(|(k, on)| (slint::SharedString::from(k), on))
        .collect();
        for (k, on) in &mods {
            if *on {
                self.dispatch(WindowEvent::KeyPressed { text: k.clone() });
            }
        }
        self.dispatch(WindowEvent::KeyPressed { text: text.clone() });
        self.dispatch(WindowEvent::KeyReleased { text });
        for (k, on) in mods.iter().rev() {
            if *on {
                self.dispatch(WindowEvent::KeyReleased { text: k.clone() });
            }
        }
    }

    /// Queue an input event for the next frame.
    pub fn event(&mut self, e: Event) {
        match e {
            Event::Text(t) => {
                for c in t.chars() {
                    let s = slint::SharedString::from(c.to_string().as_str());
                    self.dispatch(WindowEvent::KeyPressed { text: s.clone() });
                    self.dispatch(WindowEvent::KeyReleased { text: s });
                }
            }
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                if pressed {
                    self.key_press_modifiers(modifiers, key);
                }
            }
            Event::Paste(t) => {
                if let Some(id) = self.ctx().memory(|m| m.focused())
                    && let Some(el) = self.element_of(id)
                {
                    let cur = el.accessible_value().unwrap_or_default().to_string();
                    el.set_accessible_value(format!("{cur}{t}"));
                } else {
                    self.ctx().input_mut(|i| i.events.push(Event::Paste(t)));
                }
            }
            other => self.ctx().input_mut(|i| i.events.push(other)),
        }
    }

    /// Queue a dropped file.
    pub fn drop_file(&mut self, f: crate::input::DroppedFile) {
        self.ctx().drop_file(f);
    }

    fn pointer(&self, p: Pos2) -> slint::LogicalPosition {
        let z = self.ctx().zoom_factor();
        slint::LogicalPosition::new(p.x * z, p.y * z)
    }
    /// Move the pointer to `p` (points).
    pub fn hover_at(&mut self, p: Pos2) {
        let lp = self.pointer(p);
        self.ctx()
            .pointer_moved(Some(crate::geom::pos2(lp.x, lp.y)));
        self.dispatch(WindowEvent::PointerMoved { position: lp });
    }
    /// Press the primary button at `p`.
    pub fn drag_at(&mut self, p: Pos2) {
        let lp = self.pointer(p);
        self.ctx()
            .pointer_moved(Some(crate::geom::pos2(lp.x, lp.y)));
        self.dispatch(WindowEvent::PointerPressed {
            position: self.pointer(p),
            button: PointerEventButton::Left,
        });
    }
    /// Release the primary button at `p`.
    pub fn drop_at(&mut self, p: Pos2) {
        let lp = self.pointer(p);
        self.ctx()
            .pointer_moved(Some(crate::geom::pos2(lp.x, lp.y)));
        self.dispatch(WindowEvent::PointerMoved {
            position: self.pointer(p),
        });
        self.dispatch(WindowEvent::PointerReleased {
            position: self.pointer(p),
            button: PointerEventButton::Left,
        });
    }
    /// Click at `p`.
    pub fn click_at(&mut self, p: Pos2) {
        self.drag_at(p);
        self.drop_at(p);
    }

    // ----- queries -----------------------------------------------------------------

    fn element_of(&self, id: Id) -> Option<ElementHandle> {
        self.nodes()
            .into_iter()
            .find(|n| n.id == id)
            .and_then(|n| n.els.into_iter().next())
    }

    /// The window's elements by accessible id (only those on screen).
    fn elements(&self) -> std::collections::HashMap<String, Vec<ElementHandle>> {
        let mut map: std::collections::HashMap<String, Vec<ElementHandle>> = Default::default();
        let all = i_slint_backend_testing::ElementQuery::from_root(self.host.gui())
            .match_descendants()
            .match_predicate(|e| e.accessible_id().is_some_and(|i| i.starts_with('w')))
            .find_all();
        for el in all {
            if let Some(wid) = el.accessible_id() {
                map.entry(wid.to_string()).or_default().push(el);
            }
        }
        map
    }

    /// Every widget the window shows to assistive technology (including those
    /// scrolled out of view), in paint order.
    pub fn nodes(&self) -> Vec<Node<'_>> {
        let zoom = self.ctx().zoom_factor();
        let focus = self.ctx().memory(|m| m.focused());
        let mut els = self.elements();
        self.host
            .last_nodes()
            .into_iter()
            .map(|(handle, it)| {
                let wid = format!("w{handle}:{}", it.role.tag());
                let found = els.remove(&wid).unwrap_or_default();
                let rect = found
                    .first()
                    .map(|el| {
                        let p = el.absolute_position();
                        let s = el.size();
                        Rect::from_min_size(
                            pos2(p.x / zoom, p.y / zoom),
                            vec2(s.width / zoom, s.height / zoom),
                        )
                    })
                    .unwrap_or(it.rect);
                Node {
                    host: self.host.clone(),
                    select_all: self.select_all.clone(),
                    _life: std::marker::PhantomData,
                    els: found,
                    handle,
                    id: it.id,
                    role: it.role,
                    label: Some(it.label.clone()),
                    value: Some(it.value.clone()),
                    rect,
                    focused: focus == Some(it.id),
                    enabled: it.enabled,
                    checked: it.checked,
                    selected: it.selected,
                    checkable: it.checkable,
                    has_popup: it.has_popup,
                    description: it.description.clone(),
                    placeholder: it.placeholder.clone(),
                }
            })
            .collect()
    }

    fn matching(&self, label: &str, contains: bool, role: Option<Role>) -> Vec<Node<'_>> {
        self.nodes()
            .into_iter()
            .filter(|n| {
                let l = n.label.as_deref().unwrap_or("");
                let ok = if contains {
                    l.contains(label)
                } else {
                    l == label
                };
                ok && role.is_none_or(|r| n.role == r)
            })
            .collect()
    }

    #[track_caller]
    fn one<'n>(&self, mut v: Vec<Node<'n>>, what: &str) -> Option<Node<'n>> {
        if v.len() > 1 {
            let labels: Vec<String> = v
                .iter()
                .map(|n| format!("{:?} {:?}", n.role, n.rect))
                .collect();
            panic!("Found two or more nodes matching {what}: {labels:?}");
        }
        v.pop()
    }

    #[track_caller]
    pub fn query_by_label(&self, label: &str) -> Option<Node<'_>> {
        self.one(self.matching(label, false, None), label)
    }
    #[track_caller]
    pub fn get_by_label(&self, label: &str) -> Node<'_> {
        self.query_by_label(label)
            .unwrap_or_else(|| panic!("No nodes found matching label {label:?}"))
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
            .unwrap_or_else(|| panic!("No {role:?} found with label {label:?}"))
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
    /// Labels of every widget (for failure messages).
    pub fn all_labels(&self) -> Vec<String> {
        self.nodes().into_iter().filter_map(|n| n.label).collect()
    }
}

/// One widget found in the window.
pub struct Node<'h> {
    host: Host,
    select_all: Rc<RefCell<Option<Id>>>,
    _life: std::marker::PhantomData<&'h ()>,
    els: Vec<ElementHandle>,
    handle: i32,
    pub id: Id,
    role: Role,
    label: Option<String>,
    value: Option<String>,
    rect: Rect,
    focused: bool,
    enabled: bool,
    checked: bool,
    selected: bool,
    checkable: bool,
    has_popup: bool,
    description: String,
    placeholder: String,
}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("role", &self.role)
            .field("label", &self.label)
            .field("value", &self.value)
            .field("rect", &self.rect)
            .finish()
    }
}

impl Node<'_> {
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn label(&self) -> Option<String> {
        self.label.clone().filter(|l| !l.is_empty())
    }
    /// The value: a field's text, or a label's text.
    pub fn value(&self) -> Option<String> {
        match self.role {
            Role::Label | Role::Heading => self.label.clone(),
            Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => {
                Some(self.value.clone().unwrap_or_default())
            }
            _ => self.value.clone().filter(|v| !v.is_empty()),
        }
    }
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn is_disabled(&self) -> bool {
        !self.enabled
    }
    pub fn is_selected(&self) -> Option<bool> {
        Some(self.selected || self.checked)
    }
    pub fn is_focused(&self) -> bool {
        self.focused
    }
    /// Checked state of a check box (`None` for other widgets).
    pub fn toggled(&self) -> Option<crate::accesskit::Toggled> {
        use crate::accesskit::Toggled;
        let on = match self.role {
            Role::CheckBox | Role::MenuItemCheckBox | Role::RadioButton => {
                Some(self.checked || self.selected)
            }
            _ if self.checkable => Some(self.selected),
            _ => None,
        };
        on.map(|b| if b { Toggled::True } else { Toggled::False })
    }
    pub fn description(&self) -> Option<String> {
        Some(self.description.clone()).filter(|s| !s.is_empty())
    }
    pub fn placeholder(&self) -> Option<&str> {
        Some(self.placeholder.as_str()).filter(|s| !s.is_empty())
    }
    pub fn has_popup(&self) -> Option<crate::accesskit::HasPopup> {
        (self.has_popup || matches!(self.role, Role::ComboBox))
            .then_some(crate::accesskit::HasPopup::Menu)
    }
    /// A slider's value.
    pub fn numeric_value(&self) -> Option<f64> {
        self.value.as_deref().and_then(|v| v.parse().ok())
    }
    /// Secondary click (opens a context menu).
    pub fn click_secondary(&self) {
        self.host.ctx().push_raw(RawEvent::Act {
            handle: self.handle,
            what: 1,
            a: 0.0,
            b: 0.0,
        });
    }
    /// Whether the widget is on screen (found among the window's elements).
    pub fn on_screen(&self) -> bool {
        !self.els.is_empty()
    }
    /// Compatibility with tests written for an AccessKit tree.
    pub fn accesskit_node(&self) -> &Self {
        self
    }

    /// Click: the element's accessible default action (or, for a widget scrolled
    /// out of view, the same action sent to the UI directly).
    pub fn click(&self) {
        if !self.enabled {
            return;
        }
        match self.role {
            Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => self.focus(),
            // Text and pictures: a pointer click at the centre, which lands on
            // whatever takes clicks there (a table row under its cells).
            Role::Label | Role::Image | Role::Heading | Role::Row | Role::Cell | Role::Unknown
                if !self.els.is_empty() =>
            {
                let c = self.rect.center();
                let z = self.host.ctx().zoom_factor();
                let p = slint::LogicalPosition::new(c.x * z, c.y * z);
                self.host
                    .ctx()
                    .pointer_moved(Some(crate::geom::pos2(p.x, p.y)));
                let w = self.host.window();
                w.dispatch_event(WindowEvent::PointerMoved { position: p });
                w.dispatch_event(WindowEvent::PointerPressed {
                    position: p,
                    button: PointerEventButton::Left,
                });
                w.dispatch_event(WindowEvent::PointerReleased {
                    position: p,
                    button: PointerEventButton::Left,
                });
            }
            _ if self.els.is_empty() => {
                self.host.ctx().push_raw(RawEvent::Act {
                    handle: self.handle,
                    what: 0,
                    a: 0.0,
                    b: 0.0,
                });
            }
            _ => {
                // The pointer goes where a user would click.
                let c = self.rect.center();
                let z = self.host.ctx().zoom_factor();
                self.host
                    .ctx()
                    .pointer_moved(Some(crate::geom::pos2(c.x * z, c.y * z)));
                for el in &self.els {
                    el.invoke_accessible_default_action();
                }
            }
        }
    }
    /// Give keyboard focus.
    pub fn focus(&self) {
        self.host.ctx().push_raw(RawEvent::Focus(self.id));
        *self.select_all.borrow_mut() = None;
    }
    /// Type `text` at the end of the field (or replace a selected text).
    pub fn type_text(&self, text: &str) {
        let replace = self.select_all.borrow_mut().take() == Some(self.id)
            || self.host.ctx().is_all_selected(self.id);
        let cur = self.value.clone().unwrap_or_default();
        let new = if replace {
            text.to_owned()
        } else {
            format!("{cur}{text}")
        };
        if self.els.is_empty() {
            self.host.ctx().push_raw(RawEvent::Edited {
                handle: self.handle,
                text: new,
            });
        } else if let Some(el) = self.els.first() {
            el.set_accessible_value(new);
        }
    }
    /// Move the pointer over the widget (and rest it there: its tooltip shows
    /// after the usual wait, even right after a click).
    pub fn hover(&self) {
        self.host.ctx().push_raw(RawEvent::Act {
            handle: self.handle,
            what: 3,
            a: 0.0,
            b: 0.0,
        });
        let c = self.rect.center();
        let z = self.host.ctx().zoom_factor();
        self.host
            .window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(c.x * z, c.y * z),
            });
    }
    /// Bring the widget into view in its scroll area.
    pub fn scroll_to_me(&self) {
        let rect = self.rect;
        self.host
            .ctx()
            .with(|c| c.mem.rects.insert(Id::new("mk-gui-scroll-to"), rect));
        self.host.ctx().request_repaint();
    }
}

fn key_text(key: Key) -> slint::SharedString {
    use slint::platform::Key as K;
    let s: slint::SharedString = match key {
        Key::ArrowDown => K::DownArrow.into(),
        Key::ArrowUp => K::UpArrow.into(),
        Key::ArrowLeft => K::LeftArrow.into(),
        Key::ArrowRight => K::RightArrow.into(),
        Key::Escape => K::Escape.into(),
        Key::Tab => K::Tab.into(),
        Key::Backspace => K::Backspace.into(),
        Key::Enter => K::Return.into(),
        Key::Delete => K::Delete.into(),
        Key::Home => K::Home.into(),
        Key::End => K::End.into(),
        Key::PageUp => K::PageUp.into(),
        Key::PageDown => K::PageDown.into(),
        Key::Insert => K::Insert.into(),
        Key::F1 => K::F1.into(),
        Key::F2 => K::F2.into(),
        Key::F3 => K::F3.into(),
        Key::F4 => K::F4.into(),
        Key::F5 => K::F5.into(),
        Key::F6 => K::F6.into(),
        Key::F7 => K::F7.into(),
        Key::F8 => K::F8.into(),
        Key::F9 => K::F9.into(),
        Key::F10 => K::F10.into(),
        Key::F11 => K::F11.into(),
        Key::F12 => K::F12.into(),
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
        other => {
            let name = format!("{other:?}").to_lowercase();
            name.as_str().into()
        }
    };
    s
}
