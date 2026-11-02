//! A Slint window running an immediate-mode UI: wires the window's events into the
//! context, runs frames and hands their output to the window.

use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::context::{Context, LayerId, RawEvent};
use crate::geom::{Vec2, vec2};
use crate::input::{Id, Modifiers};
use crate::render::Renderer;
use crate::sl::GuiWindow;
use crate::style::ThemePreference;
use crate::ui::Ui;

type AppFn = Box<dyn FnMut(&mut Ui)>;

struct State {
    renderer: Renderer,
    app: Option<AppFn>,
    scheduled: bool,
}

/// A window showing an immediate-mode UI.
pub struct Host {
    window: GuiWindow,
    ctx: Context,
    state: Rc<RefCell<State>>,
    timer: Rc<slint::Timer>,
    repaint_timer: Rc<slint::Timer>,
}

impl Clone for Host {
    fn clone(&self) -> Self {
        Host {
            window: self.window.clone_strong(),
            ctx: self.ctx.clone(),
            state: self.state.clone(),
            timer: self.timer.clone(),
            repaint_timer: self.repaint_timer.clone(),
        }
    }
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Host")
    }
}

impl Host {
    /// Create the window (not shown yet).
    pub fn new() -> Result<Self, slint::PlatformError> {
        let window = GuiWindow::new()?;
        let ctx = Context::new();
        let renderer = Renderer::new(&window);
        let host = Host {
            window,
            ctx,
            state: Rc::new(RefCell::new(State {
                renderer,
                app: None,
                scheduled: false,
            })),
            timer: Rc::new(slint::Timer::default()),
            repaint_timer: Rc::new(slint::Timer::default()),
        };
        host.install_measurer();
        host.install_callbacks();
        Ok(host)
    }

    pub fn ctx(&self) -> &Context {
        &self.ctx
    }
    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }
    #[cfg(feature = "testing")]
    pub(crate) fn gui(&self) -> &GuiWindow {
        &self.window
    }

    fn install_measurer(&self) {
        let weak = self.window.as_weak();
        self.ctx
            .set_measurer(Box::new(move |text, px, mono, bold, wrap| {
                let Some(w) = weak.upgrade() else {
                    return vec2(0.0, 0.0);
                };
                w.set_m_text(text.into());
                w.set_m_size(px);
                w.set_m_mono(mono);
                w.set_m_bold(bold);
                match wrap {
                    Some(max) => {
                        w.set_m_wrap(max.max(1.0));
                        let one = w.get_m_width();
                        vec2(one.min(max), w.get_m_wrapped_height())
                    }
                    None => {
                        let width = if text.is_empty() {
                            0.0
                        } else {
                            w.get_m_width()
                        };
                        vec2(width, w.get_m_height())
                    }
                }
            }));
    }

    fn install_callbacks(&self) {
        let h = self.clone();
        self.window.on_act(move |handle, what, a, b| {
            h.ctx.push_raw(RawEvent::Act { handle, what, a, b });
            h.schedule();
        });
        let h = self.clone();
        self.window.on_edited(move |handle, text| {
            h.ctx.push_raw(RawEvent::Edited {
                handle,
                text: text.to_string(),
            });
            h.schedule();
        });
        let h = self.clone();
        self.window
            .on_key(move |text, ctrl, shift, alt, meta, pressed| {
                let modifiers = Modifiers {
                    alt,
                    ctrl,
                    shift,
                    mac_cmd: meta,
                    command: ctrl || meta,
                };
                h.ctx.push_raw(RawEvent::Key {
                    text: text.to_string(),
                    modifiers,
                    pressed,
                });
                h.schedule();
            });
    }

    /// Run a frame soon (events arrived).
    pub fn schedule(&self) {
        {
            let mut s = self.state.borrow_mut();
            if s.scheduled || s.app.is_none() {
                return;
            }
            s.scheduled = true;
        }
        let h = self.clone();
        self.timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::ZERO,
            move || {
                h.state.borrow_mut().scheduled = false;
                h.frame();
            },
        );
    }

    /// Set what the window shows; frames run on events and when asked.
    pub fn set_app(&self, f: impl FnMut(&mut Ui) + 'static) {
        self.state.borrow_mut().app = Some(Box::new(f));
        let start = std::time::Instant::now();
        self.ctx.set_clock(move || start.elapsed().as_secs_f64());
    }

    /// Run frames with the app set by [`Host::set_app`] until the output settles.
    pub fn frame(&self) {
        let app = self.state.borrow_mut().app.take();
        let Some(mut app) = app else {
            return;
        };
        self.run_frame(&mut |ui| app(ui));
        self.state.borrow_mut().app = Some(app);
        self.schedule_repaint();
    }

    fn schedule_repaint(&self) {
        let now = self.ctx.input(|i| i.time);
        let again = self.ctx.wants_another_frame();
        let at = self.ctx.repaint_at();
        let delay = if again {
            Some(0.0)
        } else {
            at.map(|t| (t - now).max(0.0))
        };
        if let Some(d) = delay {
            let h = self.clone();
            self.repaint_timer.start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_secs_f64(d.min(3600.0)),
                move || h.frame(),
            );
        }
    }

    /// Lay out frames with `f` (up to a few passes until sizes settle) and show the
    /// last one.
    pub fn run_frame(&self, f: &mut dyn FnMut(&mut Ui)) {
        let size = self.window.window().size();
        let scale = self.window.window().scale_factor().max(0.1);
        #[allow(clippy::cast_precision_loss)]
        let px = vec2(size.width as f32 / scale, size.height as f32 / scale);
        let px = if px.x < 1.0 || px.y < 1.0 {
            vec2(1280.0, 800.0)
        } else {
            px
        };
        self.ctx.set_system_dark(self.window.get_dark());
        let mut out = None;
        for _ in 0..4 {
            self.ctx.begin_frame(px);
            let screen = self.ctx.screen_rect();
            // Clicks on empty space close menus and end text editing.
            self.ctx.add_item(
                0,
                crate::context::ItemOut {
                    id: Id::new("mk-gui-background"),
                    kind: crate::context::ItemKind::Hit,
                    rect: screen,
                    clip: screen,
                    enabled: true,
                    click: true,
                    ..Default::default()
                },
            );
            let mut ui = Ui::new(
                self.ctx.clone(),
                Id::new("root"),
                LayerId::background(),
                screen,
            );
            f(&mut ui);
            out = Some(self.ctx.end_frame());
            if !self.ctx.with(|c| c.discard) {
                break;
            }
        }
        if let Some(out) = out {
            let handles = self.state.borrow_mut().renderer.apply(&self.ctx, out);
            let rebound = self.state.borrow().renderer.rebound.clone();
            self.ctx.set_handles(handles);
            self.ctx.with(|c| c.rebound = rebound);
            // Keys go to the window unless a text field has the focus.
            let text_focus = self.ctx.with(|c| {
                c.mem
                    .focus
                    .is_some_and(|f| c.mem.text_states.contains_key(&f))
            });
            if !text_focus {
                self.window.invoke_focus_root();
            }
        }
        self.sync_window();
    }

    fn sync_window(&self) {
        let ctx = &self.ctx;
        let scheme = match ctx.theme_preference() {
            ThemePreference::System => 0,
            ThemePreference::Light => 1,
            ThemePreference::Dark => 2,
        };
        self.window.set_scheme(scheme);
        let (ui_font, mono) = ctx.font_families();
        self.window
            .set_ui_family(ui_font.unwrap_or_default().into());
        self.window
            .set_mono_family(mono.unwrap_or_else(|| "monospace".to_owned()).into());
        let style = ctx.style();
        let fill = style.visuals.panel_fill;
        self.window.set_clear_color(slint::Color::from_argb_u8(
            fill.a(),
            fill.r(),
            fill.g(),
            fill.b(),
        ));
        self.window
            .set_base_size(style.body_size() * ctx.zoom_factor());
        let blur = ctx.memory(|m| m.blur_serial);
        self.window.set_blur_req(blur);
        if let Some(t) = ctx.title() {
            self.window.set_app_title(t.into());
        }
    }

    #[cfg(feature = "testing")]
    pub(crate) fn last_nodes(&self) -> Vec<(i32, crate::context::ItemOut)> {
        self.state.borrow().renderer.nodes.clone()
    }

    #[cfg(feature = "testing")]
    pub(crate) fn with_last<R>(&self, f: impl FnOnce(&crate::context::FrameOut) -> R) -> R {
        f(&self.state.borrow().renderer.last)
    }

    /// Size of the window content in points.
    pub fn size(&self) -> Vec2 {
        self.ctx.screen_rect().size()
    }

    /// Show the window and run the event loop until it closes.
    pub fn run(&self) -> Result<(), slint::PlatformError> {
        self.frame();
        self.window.run()
    }
    pub fn show(&self) -> Result<(), slint::PlatformError> {
        self.frame();
        self.window.show()
    }
    pub fn hide(&self) -> Result<(), slint::PlatformError> {
        self.window.hide()
    }
}
