//! Renders the screens of app-desktop.md revision 44 (test 250), light and dark:
//! `import-review-next`, `reconcile-hints` and `activity-not-recorded`. Run under a
//! display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example r44_screens -- <dir>`.
//! SimpleFIN and SnapTrade are the registry's scripted fakes: no network.
#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    clippy::type_complexity,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use mk_commands::Session;
use mk_commands::connect::{Connector, FakeSimplefin, Fetcher, MemorySecrets};
use mk_commands::snap_conn::FakeSnaptrade;
use mk_ui::ctl::{App, Ev};
use mk_ui::{Backend, UiError, UserConfig};
use mk_views::Views;
use serde_json::{Value, json};
use slint::ComponentHandle;

/// 2026-10-04 00:00 UTC.
const NOW: i64 = 1_791_072_000;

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
    "import-review-next",
    "reconcile-hints",
    "activity-not-recorded",
];

fn bank(rows: &[(&str, i64, &str, &str)]) -> String {
    let txns: Vec<Value> = rows
        .iter()
        .map(|(id, ago, payee, amount)| {
            json!({"id": id, "posted": NOW - ago * 86_400, "amount": amount, "description": payee})
        })
        .collect();
    json!({"errlist": [], "connections": [{"conn_id": "c1", "name": "First Bank"}],
        "accounts": [{"id": "a1", "name": "Everyday", "conn_id": "c1", "currency": "USD",
            "balance": "1200.50", "balance-date": NOW, "transactions": txns}]})
    .to_string()
}

fn session(path: &std::path::Path, fetcher: Arc<dyn Fetcher>) -> Session {
    let mut s = Session::create(path, "Household", "USD", "app").unwrap();
    s.set_connector(Connector {
        fetcher,
        secrets: Box::new(MemorySecrets::new(true)),
        utc_offset_secs: 0,
        now: Some(NOW),
        host: None,
    });
    for (c, a) in [
        ("module.enable", json!({"module": "bank-feeds"})),
        ("module.enable", json!({"module": "investments"})),
        (
            "account.create",
            json!({"name": "Assets", "type": "asset", "placeholder": true}),
        ),
        (
            "account.create",
            json!({"name": "Checking", "type": "asset", "subtype": "bank", "parent": "Assets"}),
        ),
        (
            "account.create",
            json!({"name": "Brokerage", "type": "asset", "subtype": "brokerage", "parent": "Assets"}),
        ),
    ] {
        s.invoke(c, a).unwrap();
    }
    s
}

/// Two overlapping syncs of a bank; the first batch's id.
fn bank_session(path: &std::path::Path) -> (Session, String) {
    let first = [
        ("t1", 9, "Corner Grocery", "-45.10"),
        ("t2", 8, "Payroll", "2000.00"),
        ("t3", 6, "Bakery", "-12.00"),
    ];
    let second = [
        ("t3", 6, "Bakery", "-12.00"),
        ("t4", 4, "City Water", "-38.20"),
        ("t5", 3, "Hardware Store", "-60.00"),
    ];
    let fake = FakeSimplefin::new(&bank(&first));
    let mut s = session(path, Arc::new(fake.clone()));
    let c = s
        .invoke(
            "connect.add",
            json!({"setup_input": FakeSimplefin::token("r44"), "label": "My bank", "confirm": true}),
        )
        .unwrap();
    s.invoke(
        "connect.link_account",
        json!({"connection": c["id"], "remote_account": "a1", "account": "Assets:Checking",
               "sync_from": "2026-09-01"}),
    )
    .unwrap();
    let out = s.invoke("connect.sync", json!({"now": true})).unwrap();
    let batch = out["connections"][0]["batch"].as_str().unwrap().to_owned();
    fake.set_accounts(&bank(&second));
    s.invoke("connect.sync", json!({"now": true})).unwrap();
    (s, batch)
}

fn activity(id: &str, kind: &str, date: &str, units: &str, amount: &str) -> Value {
    json!({"id": id, "type": kind, "trade_date": format!("{date}T00:00:00.000Z"),
        "units": units, "price": "0", "amount": amount, "fee": "0",
        "currency": {"code": "USD"}, "description": kind, "option_symbol": null,
        "symbol": {"symbol": "VTI", "raw_symbol": "VTI",
            "description": "Vanguard Total Stock Market ETF"}})
}

fn broker_session(path: &std::path::Path) -> Session {
    let fake = FakeSnaptrade::standard();
    fake.with(|st| {
        st.activities.insert(
            "acct-1".into(),
            vec![
                activity("x1", "ADJUSTMENT", "2026-09-05", "0", "-12.34"),
                activity("x2", "OPTIONEXPIRATION", "2026-09-18", "1", "0"),
                activity("x3", "JOURNAL", "2026-09-21", "0", "250.00"),
            ],
        );
    });
    let mut s = session(path, Arc::new(fake));
    let c = s
        .invoke(
            "connect.add",
            json!({"provider": "snaptrade", "client_id": "TESTCLIENT",
                   "consumer_key": "test-consumer-key", "label": "Brokerages"}),
        )
        .unwrap();
    s.invoke(
        "connect.link_account",
        json!({"connection": c["id"], "remote_account": "acct-1", "account": "Assets:Brokerage"}),
    )
    .unwrap();
    s.invoke("connect.sync", json!({"now": true})).unwrap();
    s
}

/// The action id of the item showing `text` (the view model's items).
fn id_of(a: &mut App, text: &str) -> Option<String> {
    let dump = format!("{:?}", a.vm());
    let needle = format!("\", text: {text:?}");
    let at = dump.rfind(&needle)?;
    let head = &dump[..at];
    let start = head.rfind("id: \"")? + 5;
    Some(head[start..].to_owned())
}

fn press(a: &mut App, name: &str) {
    match id_of(a, name) {
        Some(id) => a.act(&id, Ev::Click, ""),
        None => println!("no {name}"),
    }
}

fn app(dir: &std::path::Path, screen: &str, dark: bool) -> App {
    let path = dir.join(format!("{screen}-{dark}.moneykeep"));
    let cfg = UserConfig {
        theme: if dark {
            mk_ui::Theme::Dark
        } else {
            mk_ui::Theme::Light
        },
        ..UserConfig::default()
    };
    let (s, batch) = if screen == "activity-not-recorded" {
        (broker_session(&path), String::new())
    } else {
        bank_session(&path)
    };
    let mut a = App::new(Box::new(Local { session: s }), cfg);
    a.set_today("2026-10-04");
    match screen {
        "import-review-next" => {
            a.open_view_spec(&format!("import:{batch}"));
            press(&mut a, "Add to books");
        }
        "reconcile-hints" => {
            a.test_invoke("import.commit", json!({"batch": batch}))
                .unwrap();
            a.test_invoke(
                "reconcile.start",
                json!({"account": "Assets:Checking", "statement_date": "2026-10-04",
                       "statement_balance": "3200.50"}),
            )
            .unwrap();
            a.open_view_spec("reconcile:Assets:Checking");
        }
        _ => {
            a.open_view_spec("register:Assets:Brokerage");
            press(&mut a, "Activity");
            press(&mut a, "Not recorded (3)");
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
