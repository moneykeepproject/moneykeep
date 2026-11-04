//! Renders the main screens in light and dark into PNG files for review
//! (ui-slint.md revision 2, Tests). Run under a display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example screens -- <dir>`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::panic,
    clippy::type_complexity,
    clippy::indexing_slicing,
    clippy::float_arithmetic
)]

use std::cell::RefCell;
use std::rc::Rc;

use mk_commands::Session;
use mk_ui::ctl::App;
use mk_ui::{Backend, UiError, UserConfig};
use mk_views::Views;
use serde_json::{Value, json};
use slint::ComponentHandle;

struct Local {
    session: Option<Session>,
    name: Option<String>,
}

impl Backend for Local {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        match self.session.as_mut() {
            Some(s) => s
                .invoke(command, args)
                .map_err(|e| UiError::new(e.code(), e.to_string())),
            None => Err(UiError::new("no_book", "No book is open.")),
        }
    }
    fn book_name(&self) -> Option<String> {
        self.name.clone()
    }
    fn chart_presets(&mut self) -> Result<Value, UiError> {
        mk_commands::chart::presets_json().map_err(|e| UiError::new(e.code(), e.to_string()))
    }
    fn create_book(
        &mut self,
        path: &str,
        name: &str,
        currency: &str,
        preset: Option<&str>,
    ) -> Result<(), UiError> {
        self.session = Some(
            Session::create_with_preset(std::path::Path::new(path), name, currency, "app", preset)
                .map_err(|e| UiError::new(e.code(), e.to_string()))?,
        );
        self.name = Some(name.to_owned());
        Ok(())
    }
    fn open_book(&mut self, _path: &str) -> Result<(), UiError> {
        Err(UiError::new("io", "not here"))
    }
    fn close_book(&mut self) {
        self.session = None;
        self.name = None;
    }
    fn is_protected_file(&self, path: &str) -> Option<bool> {
        mk_commands::book_kind(std::path::Path::new(path))
            .ok()
            .map(|k| k == mk_commands::BookKind::Encrypted)
    }
}

/// A password-protected book to open (the password prompt's screens).
fn protected_book() -> String {
    let dir = std::env::temp_dir().join(format!("mk-screens-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Parish Funds.moneykeep");
    if !path.exists() {
        drop(
            Session::create_encrypted(
                &path,
                "Parish Funds",
                "USD",
                "screens",
                "correct horse battery",
                true,
                mk_commands::KdfParams::TEST,
            )
            .unwrap(),
        );
    }
    path.to_str().unwrap().to_owned()
}

/// A demo book with a small chart and some transactions.
fn demo_app(dir: &std::path::Path, theme: mk_ui::Theme, n: usize) -> App {
    let sub = dir.join(format!("{theme:?}-{n}"));
    std::fs::create_dir_all(&sub).unwrap();
    let path = sub.join("Household.moneykeep");
    let mut cfg = UserConfig {
        theme,
        date_format: "MM-DD-YYYY".into(),
        ..UserConfig::default()
    };
    cfg.recent = vec![
        mk_ui::RecentBook::from(path.to_str().unwrap()),
        mk_ui::RecentBook::from("/nowhere/Church Treasury.moneykeep"),
    ];
    let mut app = App::new(
        Box::new(Local {
            session: None,
            name: None,
        }),
        cfg,
    );
    app.create_book(path.to_str().unwrap(), "Household", "USD");
    app.set_today("2026-11-02");
    for a in [
        json!({"name": "Assets", "type": "asset", "placeholder": true}),
        json!({"name": "Checking", "type": "asset", "subtype": "bank", "parent": "Assets"}),
        json!({"name": "Savings", "type": "asset", "subtype": "bank", "parent": "Assets"}),
        json!({"name": "Expenses", "type": "expense", "placeholder": true}),
        json!({"name": "Groceries", "type": "expense", "parent": "Expenses"}),
        json!({"name": "Utilities", "type": "expense", "parent": "Expenses"}),
        json!({"name": "Liabilities", "type": "liability", "placeholder": true}),
        json!({"name": "Visa", "type": "liability", "subtype": "credit-card", "parent": "Liabilities"}),
        json!({"name": "Salary", "type": "income"}),
    ] {
        let _ = app.test_invoke("account.create", a);
    }
    let txns = [
        (
            "2026-06-01",
            "Opening balance",
            "Opening Balances",
            "-2450.00",
        ),
        ("2026-06-30", "Employer Inc", "Salary", "-3200.00"),
        ("2026-07-31", "Employer Inc", "Salary", "-3200.00"),
        ("2026-08-31", "Employer Inc", "Salary", "-3350.00"),
        ("2026-09-30", "Employer Inc", "Salary", "-3350.00"),
        ("2026-10-31", "Employer Inc", "Salary", "-3350.00"),
        ("2026-07-04", "Green Market", "Expenses:Groceries", "182.40"),
        ("2026-08-09", "Green Market", "Expenses:Groceries", "214.10"),
        ("2026-09-12", "Corner Grocer", "Expenses:Groceries", "96.75"),
        ("2026-10-03", "Green Market", "Expenses:Groceries", "143.20"),
        ("2026-10-18", "City Power", "Expenses:Utilities", "88.60"),
        ("2026-10-21", "Corner Grocer", "Expenses:Groceries", "61.35"),
        ("2026-10-28", "Water Works", "Expenses:Utilities", "42.00"),
        ("2026-11-01", "Green Market", "Expenses:Groceries", "57.80"),
    ];
    for (date, payee, other, value) in txns {
        let neg = value.starts_with('-');
        let money = if neg {
            value.trim_start_matches('-').to_owned()
        } else {
            format!("-{value}")
        };
        let made = app.test_invoke(
            "txn.create",
            json!({"date": date, "payee": payee, "splits": [
                {"account": other, "value": value}, {"account": "Assets:Checking", "value": money}]}),
        );
        // Older rows cleared or reconciled, so the register shows every status mark.
        let state = if date < "2026-09-01" {
            "r"
        } else if date < "2026-10-20" {
            "c"
        } else {
            "n"
        };
        if let Ok(v) = made
            && let Some(id) = v.get("id").and_then(|i| i.as_str())
            && state != "n"
        {
            let _ = app.test_invoke(
                "txn.set_reconcile",
                json!({"splits": [{"id": id, "split": 1, "state": state}]}),
            );
        }
    }
    app
}

type Shot = (&'static str, Box<dyn Fn(&mut App)>);

fn shots() -> Vec<Shot> {
    vec![
        ("start", Box::new(|a: &mut App| a.close_book())),
        ("main", Box::new(|_a: &mut App| {})),
        (
            "settings-display",
            Box::new(|a: &mut App| {
                a.config.settings_section = "Display".into();
                a.navigate(mk_ui::View::Settings);
            }),
        ),
        (
            "settings-book",
            Box::new(|a: &mut App| {
                a.config.settings_section = "Book".into();
                a.navigate(mk_ui::View::Settings);
            }),
        ),
        (
            "accounts-pane",
            Box::new(|a: &mut App| a.act("rail/All accounts", mk_ui::ctl::Ev::Click, "")),
        ),
        (
            "register",
            Box::new(|a: &mut App| {
                a.navigate(mk_ui::View::Register {
                    account: "Assets:Checking".into(),
                });
            }),
        ),
        (
            "report",
            Box::new(|a: &mut App| {
                a.navigate(mk_ui::View::Reports);
                a.act("Income & expenses", mk_ui::ctl::Ev::Click, "");
                a.act("Period", mk_ui::ctl::Ev::Select, "5");
            }),
        ),
        (
            "popup",
            Box::new(|a: &mut App| {
                a.navigate(mk_ui::View::Register {
                    account: "Assets:Checking".into(),
                });
                a.key("", "ctrl+n");
            }),
        ),
        (
            "calculator",
            Box::new(|a: &mut App| {
                a.navigate(mk_ui::View::Register {
                    account: "Assets:Checking".into(),
                });
                a.act("top/Calculator", mk_ui::ctl::Ev::Click, "");
            }),
        ),
        (
            "password",
            Box::new(|a: &mut App| {
                a.close_book();
                a.open_book(&protected_book());
            }),
        ),
        (
            "about",
            Box::new(|a: &mut App| a.act("top/About MoneyKeep", mk_ui::ctl::Ev::Click, "")),
        ),
    ]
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
    let only: Option<String> = std::env::args().nth(2);
    let dir = tempfile::tempdir().unwrap();
    let mut jobs: Vec<(String, mk_ui::Theme, usize)> = Vec::new();
    for theme in [mk_ui::Theme::Light, mk_ui::Theme::Dark] {
        for (i, (name, _)) in shots().iter().enumerate() {
            if only.as_deref().is_none_or(|o| name.contains(o)) {
                jobs.push(((*name).to_owned(), theme, i));
            }
        }
    }
    let jobs = Rc::new(RefCell::new(jobs.into_iter()));
    let current: Rc<RefCell<Option<Views>>> = Rc::new(RefCell::new(None));
    let dir_path = dir.path().to_owned();
    let next: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let next2 = next.clone();
    *next.borrow_mut() = Some(Box::new(move || {
        let Some((name, theme, i)) = jobs.borrow_mut().next() else {
            let _ = slint::quit_event_loop();
            return;
        };
        let mut app = demo_app(&dir_path, theme, i);
        (shots()[i].1)(&mut app);
        let views = Views::new(app).unwrap();
        views
            .window()
            .window()
            .set_size(slint::LogicalSize::new(1280.0, 820.0));
        views.show().unwrap();
        *current.borrow_mut() = Some(views);
        let cur = current.clone();
        let out = out.clone();
        let next3 = next2.clone();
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
                }
                if t > 1.2 {
                    tm.stop();
                    if let Some(v) = cur.borrow_mut().take() {
                        match v.window().window().take_snapshot() {
                            Ok(buf) => {
                                let p = out.join(format!(
                                    "{name}-{}.png",
                                    if theme == mk_ui::Theme::Dark {
                                        "dark"
                                    } else {
                                        "light"
                                    }
                                ));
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
    let n = next.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(10), move || {
        if let Some(f) = n.borrow().as_ref() {
            f();
        }
    });
    slint::run_event_loop_until_quit().unwrap();
}
