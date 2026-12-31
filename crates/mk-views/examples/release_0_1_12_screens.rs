//! Renders the screens of release-0.1.12.md, light and dark: `tf-1099` (the page with
//! its warning), `tf-rates` (Settings → Mileage), `tf-mileage` (the trips saved at an
//! old rate) and `tf-features`. Run under a display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example release_0_1_12_screens -- <dir>`.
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

const SCREENS: [&str; 4] = ["tf-1099", "tf-rates", "tf-mileage", "tf-features"];

fn session(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Sample Books", "USD", "app").unwrap();
    let mut run = |command: &str, args: Value| {
        s.invoke(command, args.clone())
            .unwrap_or_else(|e| panic!("{command} {args}: {e}"))
    };
    for m in ["1099", "mileage"] {
        run("module.enable", json!({"module": m}));
    }
    run(
        "account.create",
        json!({"name": "Checking", "type": "asset", "subtype": "bank"}),
    );
    run(
        "account.create",
        json!({"name": "Services", "type": "expense"}),
    );
    for (check, (name, form, misc, amount)) in (101..).zip([
        (
            "Example Law LLP",
            "misc",
            Some("attorney_gross_proceeds"),
            "2650.00",
        ),
        ("Sample Design", "nec", None, "2450.00"),
        ("Sample Realty", "misc", Some("rents"), "9600.00"),
    ]) {
        run(
            "party.create",
            json!({"name": name, "roles": ["vendor"], "tracks_1099": true, "form_1099": form,
                   "misc_box": misc, "tin_on_file": name != "Sample Design",
                   "billing_address": ["1 Sample St", "Sampletown"]}),
        );
        run(
            "bill.create",
            json!({"vendor": name, "date": "2026-04-01",
                   "lines": [{"account": "Services", "amount": amount}]}),
        );
        run(
            "bill.pay",
            json!({"vendor": name, "date": "2026-04-01", "amount": amount,
                   "from_account": "Checking", "check_number": check}),
        );
    }
    run(
        "module.set_setting",
        json!({"key": "1099.thresholds", "value": {"2026": {
            "rents": "1500", "attorney_gross_proceeds": "2000"}}}),
    );
    run("vehicle.create", json!({"name": "Van"}));
    for (kind, old) in [("business", "76"), ("medical", "23.5")] {
        let r = run(
            "mileage_rate.set",
            json!({"kind": kind, "from": "2027-01-01", "cents": old}),
        );
        run(
            "trip.create",
            json!({"date": "2027-01-02", "miles": "100", "purpose_kind": kind,
                   "purpose": "Sample visit", "from_place": "Office", "to_place": "Sample place",
                   "allow_duplicate": true}),
        );
        run("mileage_rate.delete", json!({"rate": r["id"]}));
    }
    s
}

/// A new book with one planned feature on, as an older version left it.
fn features(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Sample Books", "USD", "app").unwrap();
    s.with_store(|_, st| {
        st.write(|tx| tx.set_setting("inventory", "enabled", &json!(true), "app"))?;
        st.write(|tx| tx.set_setting("items", "enabled", &json!(true), "app"))
    })
    .unwrap();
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
                .flat_map(|r| &r.items),
        )
        .find(|i| i.name() == label)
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
        settings_section: if screen == "tf-rates" {
            "Mileage".into()
        } else {
            "Features".into()
        },
        ..UserConfig::default()
    };
    let path = dir.join(format!("{screen}-{dark}.moneykeep"));
    let s = if screen == "tf-features" {
        features(&path)
    } else {
        session(&path)
    };
    let mut a = App::new(Box::new(Local { session: s }), cfg);
    a.set_local_offset(|_| Some(-5 * 3600));
    match screen {
        "tf-1099" => {
            a.set_today("2026-12-31");
            a.navigate(View::Purchases);
            press(&mut a, "1099");
        }
        "tf-mileage" => {
            a.set_today("2027-01-05");
            a.navigate(View::Mileage);
        }
        _ => {
            a.set_today("2027-01-05");
            a.navigate(View::Settings);
        }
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
