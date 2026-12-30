//! Renders the screens of history-page.md (test 20), light and dark: `history`,
//! `history-detail-changed` and `history-detail-import`. Run under a
//! display (or Xvfb) with
//! `SLINT_BACKEND=winit-software cargo run -p mk-views --example history_screens -- <dir>`.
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

const SCREENS: [&str; 3] = ["history", "history-detail-changed", "history-detail-import"];

/// (kind, date, amount, bank id, payee)
const FILE: [(&str, &str, &str, &str, &str); 3] = [
    ("DEBIT", "20260928", "-18.40", "S1", "Riverside Pharmacy"),
    ("DEBIT", "20260929", "-64.12", "S2", "Corner Market"),
    ("CREDIT", "20260930", "2400.00", "S3", "Sample Payroll"),
];

fn ofx() -> String {
    let rows: String = FILE
        .iter()
        .map(|(t, d, a, id, name)| {
            format!(
                "<STMTTRN><TRNTYPE>{t}<DTPOSTED>{d}<TRNAMT>{a}<FITID>{id}<NAME>{name}</STMTTRN>"
            )
        })
        .collect();
    format!(
        "OFXHEADER:100\nDATA:OFXSGML\nVERSION:102\n\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS>\
         <CURDEF>USD<BANKACCTFROM><BANKID>1<ACCTID>5550001234<ACCTTYPE>CHECKING</BANKACCTFROM>\
         <BANKTRANLIST><DTSTART>20260901<DTEND>20260930{rows}</BANKTRANLIST>\
         </STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>"
    )
}

fn session(path: &std::path::Path) -> Session {
    let mut s = Session::create(path, "Household", "USD", "app").unwrap();
    let mut run = |c: &str, a: Value| s.invoke(c, a).unwrap_or_else(|e| panic!("{c}: {e}"));
    for (name, code, ty, sub) in [
        ("Everyday Checking", "1010", "asset", "bank"),
        ("Sample Brokerage", "1500", "asset", "brokerage"),
        ("Salary", "4000", "income", "income"),
        ("Groceries", "5010", "expense", "expense"),
        ("Dining", "5020", "expense", "expense"),
        ("Household", "5030", "expense", "expense"),
    ] {
        run(
            "account.create",
            json!({"name": name, "code": code, "type": ty, "subtype": sub}),
        );
    }
    let txn = |date: &str, payee: &str, amount: &str, to: &str, memo: &str| {
        json!({"date": date, "payee": payee, "memo": memo, "splits": [
            {"account": to, "value": amount},
            {"account": "Everyday Checking", "value": format!("-{amount}")}]})
    };
    run("module.enable", json!({"module": "investments"}));
    run(
        "security.create",
        json!({"symbol": "XMPL", "name": "Sample Index Fund", "kind": "etf"}),
    );
    run(
        "inv.buy",
        json!({"account": "Sample Brokerage", "security": "XMPL", "date": "2026-09-14",
               "quantity": "25", "price": "41.20"}),
    );
    let staged = run(
        "import.stage",
        json!({"account": "Everyday Checking", "name": "sample-september.ofx",
               "content": ofx()}),
    );
    run("import.commit", json!({"batch": staged["id"]}));
    run(
        "account.update",
        json!({"account": "Dining", "name": "Restaurants"}),
    );
    let extra = run(
        "txn.create",
        txn("2026-10-01", "Harbor Hardware", "31.75", "Household", ""),
    );
    run("txn.delete", json!({"id": extra["id"]}));
    let market = run(
        "txn.create",
        txn("2026-10-02", "Corner Market", "45.20", "Groceries", ""),
    );
    let mut edit = txn(
        "2026-10-02",
        "Corner Market",
        "52.40",
        "Household",
        "Paper goods",
    );
    edit["id"] = market["id"].clone();
    run("txn.update", edit);
    let long = run(
        "txn.create",
        txn(
            "2026-10-03",
            "Lakeside Community Garden Supply",
            "118.60",
            "Household",
            "",
        ),
    );
    run(
        "txn.void",
        json!({"id": long["id"], "reason": "Ordered twice"}),
    );
    run("history.undo", json!({}));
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
    a.set_local_offset(|_| Some(-4 * 3600));
    a.open_view_spec("history");
    let title = match screen {
        "history-detail-changed" => "Changed transaction",
        "history-detail-import" => "Added import to books",
        _ => return a,
    };
    let row = (a.vm().page.sections.iter().flat_map(|s| &s.rows))
        .find(|r| r.label.contains(title))
        .unwrap()
        .id
        .clone();
    a.act(&row, Ev::Click, "");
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
