//! Renders the screens of recurring-invoices.md, light and dark: `ri-tab` (Sales →
//! Recurring), `ri-form`, `ri-create` (the editor filled in for a date), `ri-invoice`
//! (an invoice made from one), `ri-scheduled` and `ri-opened` (what opening a book
//! says). Run under a display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example recurring_invoices_screens -- <dir>`.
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
use mk_ui::{Backend, UiError, UserConfig, View};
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
        Some("Sample Books".into())
    }
    fn create_book(&mut self, _: &str, _: &str, _: &str, _: Option<&str>) -> Result<(), UiError> {
        Ok(())
    }
    fn open_book(&mut self, _: &str) -> Result<(), UiError> {
        Ok(())
    }
    fn close_book(&mut self) {}
}

const SCREENS: [&str; 6] = [
    "ri-tab",
    "ri-form",
    "ri-create",
    "ri-invoice",
    "ri-scheduled",
    "ri-opened",
];

/// A book with recurring invoices of each kind, and one invoice made from one.
fn session(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Sample Books", "USD", "app").unwrap();
    let mut run = |command: &str, args: Value| {
        s.invoke(command, args.clone())
            .unwrap_or_else(|e| panic!("{command} {args}: {e}"))
    };
    for m in ["invoicing", "items", "sales-tax", "recurring-invoices"] {
        run("module.enable", json!({"module": m}));
    }
    run(
        "account.create",
        json!({"name": "Consulting Income", "type": "income"}),
    );
    for (name, price) in [("Hosting", "40.00"), ("Bookkeeping", "350.00")] {
        run(
            "item.create",
            json!({"name": name, "kind": "service", "price": price, "taxable": name == "Hosting",
                   "income_account": "Consulting Income"}),
        );
    }
    run("tax_rate.create", json!({"name": "State", "rate": "6.00"}));
    for name in ["Acme LLC", "Sample Studio", "Example Dental"] {
        run("party.create", json!({"name": name, "tax_rate": "State"}));
    }
    for (name, customer, item, start, frequency, create_as) in [
        (
            "Acme hosting",
            "Acme LLC",
            "Hosting",
            "2027-01-01",
            "monthly",
            "draft",
        ),
        (
            "Studio books",
            "Sample Studio",
            "Bookkeeping",
            "2026-11-15",
            "monthly",
            "remind",
        ),
        (
            "Dental yearly hosting",
            "Example Dental",
            "Hosting",
            "2027-03-01",
            "yearly",
            "open",
        ),
    ] {
        run(
            "schedule.create",
            json!({"creates": "invoice", "name": name, "start": start,
                   "recurrence": {"frequency": frequency},
                   "invoice": {"customer": customer, "create_as": create_as, "message": "Thank you",
                       "lines": [{"item": item, "description": format!("{item} for {{month}}")},
                                 {"item": "Bookkeeping", "quantity": "2"}]}}),
        );
    }
    run(
        "schedule.enter",
        json!({"schedule": "Acme hosting", "create_as": "open"}),
    );
    s
}

fn press(a: &mut App, label: &str) {
    let p = a.vm().page;
    let id = p
        .tabs
        .iter()
        .chain(&p.toolbar)
        .chain(
            p.sections
                .iter()
                .flat_map(|s| &s.rows)
                .flat_map(|r| &r.items)
                .flat_map(|i| std::iter::once(i).chain(&i.children)),
        )
        .find(|i| i.name().starts_with(label))
        .unwrap_or_else(|| panic!("no {label}"))
        .id
        .clone();
    a.act(&id, Ev::Click, "");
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
    let path = dir.join(format!("{screen}-{dark}.moneykeep"));
    let mut a = App::new(
        Box::new(Local {
            session: session(&path),
        }),
        cfg,
    );
    a.set_local_offset(|_| Some(-5 * 3600));
    a.set_today(if screen == "ri-opened" {
        "2027-04-10"
    } else {
        "2027-01-20"
    });
    a.navigate(View::Sales);
    match screen {
        "ri-tab" => press(&mut a, "Recurring"),
        "ri-form" => {
            press(&mut a, "Recurring");
            press(&mut a, "Acme hosting");
        }
        "ri-create" => {
            press(&mut a, "Recurring");
            press(&mut a, "Create Acme hosting");
        }
        "ri-invoice" => press(&mut a, "INV-1001"),
        "ri-scheduled" => a.navigate(View::Scheduled),
        _ => a.open_book("sample"),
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
        views
            .window()
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 1300.0));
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
