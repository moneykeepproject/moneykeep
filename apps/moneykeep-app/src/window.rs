//! The main window's size and position (app-desktop revision 8): restored at
//! start-up with the off-screen fallback, saved when it changes (at most once a
//! second) and on exit. Per user, in the app config; never in a book.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::UserEvent;
use mc_ui::{ScreenRect, WindowState};
use winit::application::ApplicationHandler;
use winit::event_loop::ActiveEventLoop;

/// The window size used when nothing was saved.
pub const DEFAULT: WindowState = WindowState {
    width: 1200,
    height: 800,
    x: None,
    y: None,
    maximized: false,
};

/// The connected screens in logical pixels, primary first.
pub fn screens(event_loop: &ActiveEventLoop) -> Vec<ScreenRect> {
    let mut monitors: Vec<winit::monitor::MonitorHandle> =
        event_loop.available_monitors().collect();
    if let Some(p) = event_loop.primary_monitor() {
        if let Some(i) = monitors.iter().position(|m| *m == p) {
            let m = monitors.remove(i);
            monitors.insert(0, m);
        }
    }
    monitors
        .iter()
        .map(|m| {
            let scale = m.scale_factor();
            let pos = m.position().to_logical::<i32>(scale);
            let size = m.size().to_logical::<u32>(scale);
            ScreenRect {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

/// Apply the saved state to the window about to open.
pub fn restore(
    builder: egui::ViewportBuilder,
    saved: &WindowState,
    screens: &[ScreenRect],
) -> egui::ViewportBuilder {
    let p = mc_ui::place_window(saved, screens);
    #[allow(clippy::cast_precision_loss)]
    let mut b = builder
        .with_inner_size([p.width as f32, p.height as f32])
        .with_min_inner_size([p.min_width as f32, p.min_height as f32])
        .with_maximized(p.maximized);
    if let Some((x, y)) = p.position {
        #[allow(clippy::cast_precision_loss)]
        {
            b = b.with_position([x as f32, y as f32]);
        }
    }
    b
}

/// The window's current state, from the viewport (in logical pixels). While
/// maximised the last normal size and position are kept; while minimised nothing
/// changes.
pub fn current(ctx: &egui::Context, last: WindowState) -> WindowState {
    let info = ctx.input(|i| i.viewport().clone());
    let zoom = ctx.zoom_factor();
    if info.minimized == Some(true) {
        return last;
    }
    let mut s = last;
    if info.maximized == Some(true) {
        s.maximized = true;
        return s;
    }
    s.maximized = false;
    if let Some(r) = info.inner_rect {
        let w = mc_ui::to_pixels(r.width(), zoom);
        let h = mc_ui::to_pixels(r.height(), zoom);
        if w > 0 && h > 0 {
            s.width = u32::try_from(w).unwrap_or(s.width);
            s.height = u32::try_from(h).unwrap_or(s.height);
        }
    }
    if let Some(r) = info.outer_rect {
        s.x = Some(mc_ui::to_pixels(r.min.x, zoom));
        s.y = Some(mc_ui::to_pixels(r.min.y, zoom));
    }
    s
}

/// Debounce: a change is saved once it is at least a second old.
#[derive(Debug, Default)]
pub struct Debounce {
    since: Option<Instant>,
}

impl Debounce {
    pub fn touch(&mut self) {
        self.since.get_or_insert_with(Instant::now);
    }

    /// Whether to save now; asks for a repaint while waiting.
    pub fn due(&mut self, ctx: &egui::Context) -> bool {
        match self.since {
            Some(t) if t.elapsed() >= Duration::from_secs(1) => {
                self.since = None;
                true
            }
            Some(_) => {
                ctx.request_repaint_after(Duration::from_millis(250));
                false
            }
            None => false,
        }
    }
}

/// Runs eframe on our own event loop so the screens can be listed before the
/// window is created (winit lists them only while the loop runs).
pub struct WithScreens<'a> {
    pub inner: eframe::EframeWinitApplication<'a>,
    pub screens: Arc<Mutex<Option<Vec<ScreenRect>>>>,
}

impl WithScreens<'_> {
    fn capture(&self, event_loop: &ActiveEventLoop) {
        if let Ok(mut s) = self.screens.lock() {
            if s.is_none() {
                *s = Some(screens(event_loop));
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for WithScreens<'_> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: winit::event::StartCause) {
        self.capture(event_loop);
        self.inner.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.capture(event_loop);
        self.inner.resumed(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.inner.user_event(event_loop, event);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        self.inner.window_event(event_loop, window_id, event);
    }

    fn device_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        self.inner.device_event(event_loop, device_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.about_to_wait(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.suspended(event_loop);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.memory_warning(event_loop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AT62 (revision 8a): a saved 900×600 window restores as 1000×700 and cannot
    /// be resized below 1000×700.
    #[test]
    fn app_desktop_at62_minimum_window_size() {
        let saved = WindowState {
            width: 900,
            height: 600,
            x: Some(100),
            y: Some(80),
            maximized: false,
        };
        let screen = [ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        let b = restore(egui::ViewportBuilder::default(), &saved, &screen);
        assert_eq!(b.inner_size, Some(egui::vec2(1000.0, 700.0)));
        assert_eq!(b.min_inner_size, Some(egui::vec2(1000.0, 700.0)));
        assert_eq!(b.position, Some(egui::pos2(100.0, 80.0)));
        // Without screen information the minimum still applies.
        let b = restore(egui::ViewportBuilder::default(), &saved, &[]);
        assert_eq!(b.inner_size, Some(egui::vec2(1000.0, 700.0)));
        assert_eq!(b.min_inner_size, Some(egui::vec2(1000.0, 700.0)));
        // A screen smaller than the minimum caps it.
        let small = [ScreenRect {
            x: 0,
            y: 0,
            width: 960,
            height: 640,
        }];
        let b = restore(egui::ViewportBuilder::default(), &saved, &small);
        assert_eq!(b.min_inner_size, Some(egui::vec2(960.0, 640.0)));
        assert_eq!(b.inner_size, Some(egui::vec2(960.0, 640.0)));
        // A larger saved size is kept.
        let big = WindowState {
            width: 1400,
            height: 900,
            ..saved
        };
        let b = restore(egui::ViewportBuilder::default(), &big, &screen);
        assert_eq!(b.inner_size, Some(egui::vec2(1400.0, 900.0)));
    }
}
