//! Renders the phone app's home screen and expense form in light and dark into PNG
//! files for review (ui-slint.md revision 2, Tests). Run under a display (or Xvfb)
//! with `SLINT_BACKEND=winit-software cargo run -p moneykeep-capture --example
//! phone_screens -- <dir>`. A paired phone with a few published lists; no network.
#![allow(clippy::unwrap_used, clippy::print_stdout, clippy::indexing_slicing)]

use std::collections::BTreeMap;

use mk_views::phone::PhoneView;
use mk_views::slint;
use moneykeep_capture::outbox::Storage;
use moneykeep_capture::ui::{CaptureApp, Install, PickedPhoto, Platform, Request, Response};
use slint::ComponentHandle;

#[derive(Default)]
struct Mem(BTreeMap<String, String>);

impl Storage for Mem {
    fn put(&mut self, key: &str, value: &str) {
        self.0.insert(key.into(), value.into());
    }
    fn delete(&mut self, key: &str) {
        self.0.remove(key);
    }
}

/// A browser stand-in: paired, offline, nothing to send.
struct Review {
    store: Mem,
    loaded: Option<Vec<(String, String)>>,
}

impl Platform for Review {
    fn now_ms(&self) -> i64 {
        1_793_000_000_000
    }
    fn today(&self) -> String {
        "2026-11-02".into()
    }
    fn online(&self) -> bool {
        false
    }
    fn default_device_name(&self) -> String {
        "Review phone".into()
    }
    fn random16(&self) -> [u8; 16] {
        [7; 16]
    }
    fn send(&mut self, _req: Request) -> u64 {
        1
    }
    fn poll(&mut self) -> Vec<(u64, Response)> {
        Vec::new()
    }
    fn pick_photos(&mut self, _camera: bool) {}
    fn poll_photos(&mut self) -> Vec<Result<PickedPhoto, String>> {
        Vec::new()
    }
    fn storage(&mut self) -> &mut dyn Storage {
        &mut self.store
    }
    fn loaded(&mut self) -> Option<Vec<(String, String)>> {
        self.loaded.take()
    }
    fn put_confirmed(&mut self, key: &str, value: &str) -> u64 {
        self.store.put(key, value);
        1
    }
    fn poll_saved(&mut self) -> Vec<(u64, Result<(), String>)> {
        Vec::new()
    }
    fn install(&self) -> Install {
        Install {
            installed: true,
            can_prompt: false,
            ios: false,
        }
    }
}

fn app() -> CaptureApp<Review> {
    let lists = r#"{"book_name": "Household", "base_currency": "USD",
        "categories": ["Expenses:Groceries", "Expenses:Office"],
        "paid_with": ["Liabilities:Visa", "Personal funds (reimbursable)"],
        "merchants": ["Corner Grocery", "Office Depot"]}"#;
    let mut a = CaptureApp::new(Review {
        store: Mem::default(),
        loaded: Some(vec![
            ("token".into(), "review-token".into()),
            ("lists".into(), lists.into()),
        ]),
    });
    a.tick();
    a
}

fn save_png(path: &std::path::Path, buf: &slint::SharedPixelBuffer<slint::Rgba8Pixel>) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), buf.width(), buf.height());
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(buf.as_bytes()).unwrap();
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "screens".into()));
    std::fs::create_dir_all(&out).unwrap();
    let mut views = Vec::new();
    for (theme, word) in [(1, "light"), (2, "dark")] {
        for shot in ["phone-home", "phone-form", "phone-about"] {
            let v = PhoneView::new(app()).unwrap();
            v.window().set_theme_choice(theme);
            v.window()
                .window()
                .set_size(slint::LogicalSize::new(390.0, 800.0));
            match shot {
                "phone-form" => v.act("tile:Enter expense", 0, ""),
                "phone-about" => v.act("Menu", 5, "1"),
                _ => {}
            }
            v.show().unwrap();
            views.push((v, out.join(format!("{shot}-{word}.png"))));
        }
    }
    slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
        for (v, path) in &views {
            match v.window().window().take_snapshot() {
                Ok(buf) => {
                    save_png(path, &buf);
                    println!("{}", path.display());
                }
                Err(e) => println!("snapshot failed: {e}"),
            }
            let _ = v.window().hide();
        }
        let _ = slint::quit_event_loop();
    });
    slint::run_event_loop_until_quit().unwrap();
}
