//! Renders the screens of app-desktop.md revision 45 (test 264), light and dark:
//! `accounts-sorted-number`, `accounts-search` and `accounts-search-none`. Run under a
//! display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example r45_screens -- <dir>`.
//! Every name and number is invented.
#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    clippy::type_complexity,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::rc::Rc;

use mk_commands::Session;
use mk_ui::ctl::{App, Ev};
use mk_ui::{Backend, UiError, UserConfig};
use mk_views::Views;
use serde_json::{Value, json};
use slint::ComponentHandle;

struct Local {
    session: Session,
}

impl Backend for Local {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.session
            .invoke(command, args)
            .map_err(|e| UiError::new(e.code(), e.to_string()))
    }
    fn book_name(&self) -> Option<String> {
        Some("Household".into())
    }
    fn create_book(&mut self, _: &str, _: &str, _: &str, _: Option<&str>) -> Result<(), UiError> {
        Ok(())
    }
    fn open_book(&mut self, _: &str) -> Result<(), UiError> {
        Ok(())
    }
    fn close_book(&mut self) {}
}

const SCREENS: [&str; 3] = [
    "accounts-sorted-number",
    "accounts-search",
    "accounts-search-none",
];

/// (name, number, type, subtype, parent, balance)
const CHART: [(&str, &str, &str, &str, &str, &str); 14] = [
    ("Everyday checking", "1010", "asset", "bank", "", "4210.55"),
    ("Holiday savings", "1010.10", "asset", "bank", "", "1500.00"),
    (
        "Rainy day savings",
        "1010.5",
        "asset",
        "bank",
        "",
        "8200.00",
    ),
    ("Petty cash", "900", "asset", "cash", "", "60.00"),
    (
        "Store card",
        "2010",
        "liability",
        "credit-card",
        "",
        "-312.40",
    ),
    ("Consulting", "4010", "income", "income", "", "-9400.00"),
    ("Interest earned", "4900", "income", "income", "", "-18.20"),
    ("Rent", "5000", "expense", "expense", "", "3600.00"),
    ("Utilities", "6000", "expense", "", "", ""),
    ("Water", "6020", "expense", "expense", "Utilities", "118.75"),
    (
        "Electricity",
        "6010",
        "expense",
        "expense",
        "Utilities",
        "264.10",
    ),
    (
        "Internet",
        "6030",
        "expense",
        "expense",
        "Utilities",
        "180.00",
    ),
    ("Groceries", "7000", "expense", "expense", "", "742.36"),
    ("Gifts", "", "expense", "expense", "", "95.00"),
];

fn session(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Household", "USD", "app").unwrap();
    let opening = s.invoke("book.info", json!({})).unwrap()["opening_balances_account"].clone();
    for (name, code, ty, sub, parent, balance) in CHART {
        let mut a = json!({"name": name, "type": ty});
        for (k, v) in [("code", code), ("subtype", sub), ("parent", parent)] {
            if !v.is_empty() {
                a[k] = json!(v);
            }
        }
        if balance.is_empty() {
            a["placeholder"] = json!(true);
        }
        let made = s.invoke("account.create", a).unwrap();
        if !balance.is_empty() {
            let back = balance
                .strip_prefix('-')
                .map_or_else(|| format!("-{balance}"), str::to_owned);
            s.invoke(
                "txn.create",
                json!({"date": "2026-10-01", "payee": "Sample", "splits": [
                    {"account": made["id"], "value": balance},
                    {"account": opening, "value": back}]}),
            )
            .unwrap();
        }
    }
    s
}

fn app(dir: &std::path::Path, screen: &str, dark: bool) -> App {
    let cfg = UserConfig {
        theme: if dark {
            mk_ui::Theme::Dark
        } else {
            mk_ui::Theme::Light
        },
        ..UserConfig::default()
    };
    let s = session(&dir.join(format!("{screen}-{dark}.moneykeep")));
    let mut a = App::new(Box::new(Local { session: s }), cfg);
    a.set_today("2026-10-04");
    a.open_view_spec("accounts");
    let find = match screen {
        "accounts-search" => "util",
        "accounts-search-none" => "zzz",
        _ => return a,
    };
    let icon = a.vm().page.title_items[0].id.clone();
    a.act(&icon, Ev::Click, "");
    let field = a.vm().page.title_items[1].id.clone();
    a.act(&field, Ev::Edit, find);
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
    let dir = tempfile::tempdir().unwrap();
    let jobs = Rc::new(RefCell::new(
        SCREENS.into_iter().flat_map(|s| [(s, false), (s, true)]),
    ));
    let dir_path = dir.path().to_owned();
    let next: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let next2 = next.clone();
    *next.borrow_mut() = Some(Box::new(move || {
        let Some((screen, dark)) = jobs.borrow_mut().next() else {
            let _ = slint::quit_event_loop();
            return;
        };
        let views = Views::new(app(&dir_path, screen, dark)).unwrap();
        views
            .window()
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 900.0));
        views.show().unwrap();
        let out = out.clone();
        let next3 = next2.clone();
        let cur = Rc::new(RefCell::new(Some(views)));
        let mut t = 0.0;
        let timer = Rc::new(slint::Timer::default());
        let tm = timer.clone();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(100),
            move || {
                t += 0.1;
                if let Some(v) = cur.borrow().as_ref() {
                    v.tick(t);
                    v.refresh();
                }
                if t > 1.6 {
                    tm.stop();
                    if let Some(v) = cur.borrow_mut().take() {
                        let theme = if dark { "dark" } else { "light" };
                        match v.window().window().take_snapshot() {
                            Ok(buf) => {
                                let p = out.join(format!("{screen}-{theme}.png"));
                                save_png(&p, &buf);
                                println!("{}", p.display());
                            }
                            Err(e) => println!("snapshot failed: {e}"),
                        }
                        let _ = v.window().hide();
                    }
                    if let Some(f) = next3.borrow().as_ref() {
                        f();
                    }
                }
            },
        );
        std::mem::forget(timer);
    }));
    slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
        if let Some(f) = next.borrow().as_ref() {
            f();
        }
    });
    slint::run_event_loop_until_quit().unwrap();
}
