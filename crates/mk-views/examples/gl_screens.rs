//! Renders the screens of general-ledger.md: `trial-balance`, `profit-loss`, `ledger`,
//! `ledger-open`, `ledger-filtered` and `ledger-accounts`, light and dark, and
//! `ledger-narrow`. Run under a display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example gl_screens -- <dir>`.
//! Every name and number is invented.
#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    clippy::type_complexity,
    clippy::indexing_slicing,
    clippy::panic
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

const SCREENS: [&str; 7] = [
    "trial-balance",
    "profit-loss",
    "ledger",
    "ledger-open",
    "ledger-filtered",
    "ledger-accounts",
    "ledger-narrow",
];

fn session(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Sample Studio", "USD", "app").unwrap();
    let mut run = |c: &str, a: Value| s.invoke(c, a).unwrap_or_else(|e| panic!("{c}: {e}"));
    for (code, name, ty, sub) in [
        ("1000", "Checking", "asset", "bank"),
        ("2100", "Card", "liability", "credit-card"),
        ("4000", "Sales", "income", "income"),
        ("6000", "Supplies", "expense", "expense"),
        ("6100", "Rent", "expense", "expense"),
    ] {
        run(
            "account.create",
            json!({"code": code, "name": name, "type": ty, "subtype": sub}),
        );
    }
    run(
        "account.update",
        json!({"account": "Opening Balances", "code": "3900"}),
    );
    run("module.enable", json!({"module": "classes"}));
    run("class.create", json!({"name": "Shop"}));
    for (date, payee, memo, debit, credit, amount) in [
        (
            "2025-01-05",
            "Opening balance",
            "",
            "Checking",
            "Opening Balances",
            "1000.00",
        ),
        (
            "2025-06-10",
            "Lakeside Books",
            "",
            "Checking",
            "Sales",
            "700.00",
        ),
        (
            "2025-09-15",
            "Corner Landlord",
            "",
            "Rent",
            "Checking",
            "400.00",
        ),
        (
            "2026-02-03",
            "Harbor Hardware",
            "Invoice 14",
            "Checking",
            "Sales",
            "900.00",
        ),
        (
            "2026-03-10",
            "Paper Goods Depot",
            "Card stock and ink",
            "Supplies",
            "Card",
            "120.00",
        ),
        (
            "2026-03-20",
            "Corner Landlord",
            "March",
            "Rent",
            "Checking",
            "300.00",
        ),
        (
            "2026-04-02",
            "Paper Goods Depot",
            "Returned ink",
            "Card",
            "Supplies",
            "20.00",
        ),
        (
            "2026-04-15",
            "Card payment",
            "",
            "Card",
            "Checking",
            "100.00",
        ),
    ] {
        run(
            "txn.create",
            json!({"date": date, "payee": payee, "memo": memo, "splits": [
                {"account": debit, "value": amount},
                {"account": credit, "value": format!("-{amount}")}]}),
        );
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
    a.set_today("2026-12-30");
    a.open_view_spec("reports");
    let press = |a: &mut App, text: &str| {
        let page = a.vm().page.clone();
        let id = page
            .side
            .iter()
            .chain(&page.sections)
            .chain(page.dialogs.iter().flat_map(|d| &d.sections))
            .flat_map(|s| &s.rows)
            .find_map(|r| {
                if r.label.contains(text) && !r.id.is_empty() {
                    return Some(r.id.clone());
                }
                r.items
                    .iter()
                    .find(|i| i.text == text || i.label == text)
                    .map(|i| i.id.clone())
            })
            .unwrap_or_else(|| panic!("no {text}"));
        a.act(&id, Ev::Click, "");
        a.vm();
    };
    let title = match screen {
        "trial-balance" => "Trial balance",
        "profit-loss" => "Profit and loss",
        _ => "General ledger",
    };
    press(&mut a, title);
    match screen {
        "ledger-open" | "ledger-narrow" => {
            press(&mut a, "Supplies, opening balance");
            press(&mut a, "Checking, opening balance");
        }
        "ledger-filtered" | "ledger-accounts" => {
            press(&mut a, "Accounts: All");
            press(&mut a, "6000  Supplies");
            if screen == "ledger-filtered" {
                press(&mut a, "Show");
            }
        }
        _ => {}
    }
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
        views.window().window().set_size(slint::LogicalSize::new(
            if screen == "ledger-narrow" {
                820.0
            } else {
                1360.0
            },
            900.0,
        ));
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
