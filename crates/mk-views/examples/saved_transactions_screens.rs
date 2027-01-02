//! Renders the screens of saved-transactions.md, light and dark: `st-tab` (Scheduled →
//! Saved), `st-form`, `st-list` (the register's Saved… list), `st-suggest` (the payee
//! list), `st-popup` (one picked) and `st-split` (its lines with tags). Run under a
//! display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example saved_transactions_screens -- <dir>`.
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
    "st-tab",
    "st-form",
    "st-list",
    "st-suggest",
    "st-popup",
    "st-split",
];

/// A book with saved transactions of each kind, one of which needs attention.
fn session(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Sample Books", "USD", "app").unwrap();
    let mut run = |command: &str, args: Value| {
        s.invoke(command, args.clone())
            .unwrap_or_else(|e| panic!("{command} {args}: {e}"))
    };
    run("module.enable", json!({"module": "classes"}));
    run("class.create", json!({"name": "Office"}));
    run("class.create", json!({"name": "Home"}));
    for (name, kind, subtype) in [
        ("Checking", "asset", "bank"),
        ("Visa", "liability", "credit-card"),
        ("Mortgage Loan", "liability", "loan"),
        ("Escrow", "asset", "other-asset"),
        ("Retirement Plan", "asset", "other-asset"),
        ("Mortgage Interest", "expense", ""),
        ("Phone", "expense", ""),
        ("Office Phone", "expense", ""),
        ("Federal Tax", "expense", ""),
        ("Old Gym", "expense", ""),
        ("Salary", "income", ""),
    ] {
        let mut a = json!({"name": name, "type": kind});
        if !subtype.is_empty() {
            a["subtype"] = json!(subtype);
        }
        run("account.create", a);
    }
    for a in [
        json!({"name": "Mortgage", "payee": "Hometown Mortgage", "account": "Checking",
               "amounts": "fixed", "lines": [
            {"account": "Mortgage Interest", "amount": "900.00"},
            {"account": "Mortgage Loan", "amount": "350.00"},
            {"account": "Escrow", "amount": "200.00"}]}),
        json!({"name": "Paycheck", "payee": "Sample Employer", "account": "Checking",
               "direction": "in", "amounts": "fixed", "lines": [
            {"account": "Salary", "amount": "3200.00"},
            {"account": "Federal Tax", "amount": "-480.00"},
            {"account": "Retirement Plan", "amount": "-200.00"}]}),
        json!({"name": "Phone bill", "payee": "Example Telecom", "amounts": "percent", "lines": [
            {"account": "Office Phone", "percent": "60", "class": "Office"},
            {"account": "Phone", "percent": "40", "class": "Home"}]}),
        json!({"name": "Gym", "payee": "Sample Gym", "account": "Visa", "amounts": "fixed",
               "lines": [{"account": "Old Gym", "amount": "35.00"}]}),
    ] {
        run("saved_txn.create", a);
    }
    for (name, date) in [("Mortgage", "2026-12-04"), ("Paycheck", "2026-12-15")] {
        run("saved_txn.enter", json!({"saved_txn": name, "date": date}));
    }
    run("account.archive", json!({"account": "Old Gym"}));
    s
}

/// The id of the item whose name starts with `label`, in the top dialog or the page.
fn find(a: &mut App, label: &str) -> String {
    let p = a.vm().page;
    let rows = |s: &[mk_ui::ctl::Section]| -> Vec<(String, String)> {
        s.iter()
            .flat_map(|s| &s.rows)
            .flat_map(|r| {
                std::iter::once((r.label.clone(), r.id.clone())).chain(
                    r.items
                        .iter()
                        .flat_map(|i| std::iter::once(i).chain(&i.children))
                        .map(|i| (i.name().to_owned(), i.id.clone())),
                )
            })
            .collect()
    };
    let mut all: Vec<(String, String)> = Vec::new();
    for d in p.dialogs.iter().rev() {
        all.extend(rows(&d.sections));
    }
    for i in p.tabs.iter().chain(&p.toolbar) {
        all.push((i.name().to_owned(), i.id.clone()));
    }
    all.extend(rows(&p.sections));
    all.into_iter()
        .find(|(n, id)| n.starts_with(label) && !id.is_empty())
        .unwrap_or_else(|| panic!("no {label}"))
        .1
}

fn press(a: &mut App, label: &str) {
    let id = find(a, label);
    a.act(&id, Ev::Click, "");
}

fn type_in(a: &mut App, label: &str, text: &str) {
    let id = find(a, label);
    a.act(&id, Ev::Focus, "");
    a.act(&id, Ev::Edit, text);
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
    a.set_today("2027-01-05");
    let pick = |a: &mut App, text: &str| {
        press(a, "+ New");
        type_in(a, "New payee", text);
    };
    match screen {
        "st-tab" | "st-form" => {
            a.navigate(View::Scheduled);
            press(&mut a, "Saved");
            if screen == "st-form" {
                press(&mut a, "Edit Phone bill");
            }
        }
        _ => a.open_view_spec("register:Checking"),
    }
    match screen {
        "st-list" => press(&mut a, "Saved…"),
        "st-suggest" => {
            pick(&mut a, "home");
            a.request_focus("dialog:txn/popup:payee");
        }
        "st-popup" | "st-split" => {
            pick(&mut a, "exam");
            let id = find(&mut a, "New payee");
            a.act(&id, Ev::Select, "0");
            type_in(&mut a, "New spent", "85.25");
            if screen == "st-split" {
                press(&mut a, "Edit splits…");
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
